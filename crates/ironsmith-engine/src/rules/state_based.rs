//! State-based actions for MTG.
//!
//! State-based actions are checked whenever a player would receive priority.
//! They don't use the stack and happen simultaneously.

use crate::effects::permanents::attachment_can_attach_to_target;
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::object::AttachmentTarget;
use crate::object::CounterType;
use crate::snapshot::ObjectSnapshot;
use crate::static_abilities::StaticAbilityId;
use crate::triggers::TriggerQueue;
use crate::types::{CardType, Subtype, Supertype};
use crate::zone::Zone;
use std::collections::{HashMap, HashSet};

/// Check each protection on the host independently. A grant can exempt an
/// existing attachment only from the protection that grant supplies.
fn protection_removes_attachment(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    host: ObjectId,
    attachment: ObjectId,
    is_aura: bool,
) -> bool {
    let Some(object) = game.object(attachment) else {
        return false;
    };
    crate::targeting::has_applicable_protection(
        game,
        host,
        crate::filter::ObjectSubject::Live(object),
        view,
        |effect| {
            let grant = effect.source();
            if !game.object(grant).is_some_and(|source| {
                source.attached_to == Some(AttachmentTarget::Object(host))
            }) {
                return false;
            }
            if is_aura
                && (view.object_has_static_ability_id(grant, StaticAbilityId::ProtectionDoesntRemoveAuras)
                    || grant == attachment && view.object_has_static_ability_id(grant, StaticAbilityId::ProtectionDoesntRemoveThisAura))
            {
                return true;
            }
            let effects = &game.effect_store.continuous_effects;
            if (!is_aura && !view.calculated_subtypes(attachment).contains(&Subtype::Equipment))
                || game.controller_of_id(grant) != game.controller_of_id(attachment)
                || effects.attachment_moment(attachment) > effects.attachment_moment(grant)
            {
                return false;
            }
            // The engine may already have bound "chosen color" to a specific
            // color. The originating ability identifies this grant either way.
            view.static_abilities_rc(grant).is_some_and(|abilities| {
                abilities.iter().any(|ability| {
                    Some(ability.instance_id()) == effect.static_ability()
                        && ability.compiled_model().is_some_and(|model| matches!(
                            &model.payload,
                            ironsmith_core::StaticAbilityPayload::AttachedAbilityGrant(grant)
                                if grant.protection_does_not_remove_controlled_attachments
                        ))
                })
            })
        },
    )
}

/// A state-based action that needs to be performed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateBasedAction {
    /// An object goes from battlefield to graveyard.
    ObjectDies(ObjectId),

    /// A planeswalker has 0 or less loyalty and is put into graveyard.
    PlaneswalkerDies(ObjectId),

    /// A battle has defense 0, or has no legal protector, and is put into its owner's graveyard.
    BattleDies(ObjectId),

    /// A battle's controller must choose a legal protector.
    BattleProtectorChoice(ObjectId),

    /// A player loses the game (life <= 0, poison >= 10, or tried to draw from empty library).
    PlayerLoses {
        player: PlayerId,
        reason: LoseReason,
    },

    /// Two or more legendary permanents with the same name are controlled by the same player.
    /// The player must choose which to keep; the others are put into graveyard.
    LegendRuleViolation {
        player: PlayerId,
        name: String,
        permanents: Vec<ObjectId>,
    },

    /// The world rule puts this already-determined simultaneous group into
    /// their owners' graveyards. Unlike the legend rule, no player choice is
    /// involved: the most recently acquired unique World supertype survives,
    /// and a tie for most recent removes every World permanent.
    WorldRuleViolation { permanents: Vec<ObjectId> },

    /// An Aura is not attached to anything or is attached to an illegal permanent.
    AuraFallsOff(ObjectId),

    /// A bestowed Aura is no longer legally attached and reverts to creature form.
    BestowBecomesCreature(ObjectId),

    /// A non-Aura attachment becomes unattached from an illegal or nonexistent target.
    AttachmentBecomesUnattached(ObjectId),

    /// +1/+1 and -1/-1 counters on a permanent annihilate (remove pairs).
    CountersAnnihilate { permanent: ObjectId, count: u32 },

    /// Remove counters above the smallest active static cap (CR 704.5r).
    CountersExceedMaximum {
        permanent: ObjectId,
        counter_type: CounterType,
        count: u32,
    },

    // Note: Undying and Persist are handled as triggered abilities, not SBAs.
    // See triggers.rs for the implementation.
    /// A token not on the battlefield ceases to exist.
    TokenCeasesToExist(ObjectId),

    /// A copy of a spell not on the stack ceases to exist.
    CopyCeasesToExist(ObjectId),

    /// A saga's final chapter ability has resolved; sacrifice it.
    SagaSacrifice(ObjectId),

    /// A commander in graveyard or exile returns to the command zone.
    CommanderReturnsToCommandZone(ObjectId),

    /// A player controlling Start your engines gets speed 1.
    StartEngines { player: PlayerId },

    /// All existing sector designations end because no space sculptor remains.
    ClearSectorDesignations,

    /// Controllers choose sectors for all currently undesignated creatures.
    ///
    /// The vector is already in the two CR 704.5u choice partitions, with
    /// APNAP order inside each partition. Every choice is collected before any
    /// designation is committed.
    SectorDesignationChoices {
        source: ObjectId,
        creatures: Vec<(PlayerId, ObjectId)>,
    },

    /// A soulbond pair no longer satisfies the pairing requirements.
    SoulbondUnpairs(ObjectId),

    /// A face-up phenomenon's encounter trigger has left the stack, so the
    /// planar controller planeswalks (CR 704.6f / 312.7).
    PlaneswalkFromPhenomenon(ObjectId),

    /// A face-up nonongoing scheme has no triggered ability pending or on the
    /// stack, so its owner turns it face down on the bottom of their scheme deck.
    RecycleScheme(ObjectId),
}

/// Reason why a player loses the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoseReason {
    /// Life total is 0 or less.
    ZeroLife,
    /// Has 10 or more poison counters.
    Poison,
    /// Attempted to draw from an empty library.
    DrewFromEmptyLibrary,
    /// Combat damage from a single commander at the variant's threshold
    /// (21; 16 in Pauper EDH).
    CommanderDamage,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StateBasedActionContext {
    pending_chapter_ability_sources: HashSet<ObjectId>,
    pending_battle_defeat_sources: HashSet<ObjectId>,
    pending_ability_sources: HashSet<ObjectId>,
}

impl StateBasedActionContext {
    pub(crate) fn from_trigger_queue(trigger_queue: &TriggerQueue) -> Self {
        let pending_chapter_ability_sources = trigger_queue
            .entries
            .iter()
            .filter(|entry| entry.ability.trigger.saga_chapters().is_some())
            .map(|entry| entry.source)
            .collect();
        let pending_battle_defeat_sources = trigger_queue
            .entries
            .iter()
            .filter(|entry| crate::triggers::check::is_intrinsic_siege_defeat_trigger(entry))
            .map(|entry| entry.source)
            .collect();
        let pending_ability_sources = trigger_queue
            .entries
            .iter()
            .map(|entry| entry.source)
            .collect();
        Self {
            pending_chapter_ability_sources,
            pending_battle_defeat_sources,
            pending_ability_sources,
        }
    }

    fn has_pending_chapter_ability_from(&self, source: ObjectId) -> bool {
        self.pending_chapter_ability_sources.contains(&source)
    }

    fn has_pending_battle_defeat_from(&self, source: ObjectId) -> bool {
        self.pending_battle_defeat_sources.contains(&source)
    }

    fn has_pending_ability_from(&self, source: ObjectId) -> bool {
        self.pending_ability_sources.contains(&source)
    }
}

// Categories depend on the exact calculated view, not printed card types.
// An unchanged Arc means the characteristic revision is still valid. A broad
// continuous invalidation supplies new Arcs and conservatively rebuilds flags.
fn stack_entry_is_triggered_ability(entry: &crate::game_state::StackEntry) -> bool {
    entry.is_ability && (entry.triggering_event.is_some() || entry.trigger_identity.is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ComplexSbaInputs {
    pending: StateBasedActionContext,
    stacked: Vec<(Option<ObjectId>, Option<ObjectId>, Option<ObjectId>)>,
    attacked_battles: Vec<ObjectId>,
    players: Vec<(PlayerId, bool)>,
}
impl ComplexSbaInputs {
    fn capture(game: &GameState, context: &StateBasedActionContext) -> Self {
        Self {
            pending: context.clone(),
            stacked: game
                .stack
                .iter()
                .filter_map(|entry| {
                    let triggered = stack_entry_is_triggered_ability(entry).then_some(entry.object_id);
                    (entry.chapter_ability_source.is_some()
                        || entry.battle_defeat_source.is_some()
                        || triggered.is_some())
                    .then_some((entry.chapter_ability_source, entry.battle_defeat_source, triggered))
                })
                .collect(),
            attacked_battles: game
                .combat
                .iter()
                .flat_map(|combat| combat.attackers.iter())
                .filter_map(|attacker| match attacker.target {
                    crate::combat_state::AttackTarget::Battle(id) => Some(id),
                    _ => None,
                })
                .collect(),
            players: game
                .players
                .iter()
                .map(|player| (player.id, player.is_in_game()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct SbaGroupResults {
    roles: Vec<StateBasedAction>,
    legends: Vec<StateBasedAction>,
    worlds: Vec<StateBasedAction>,
    engines: Vec<StateBasedAction>,
    sectors: Vec<StateBasedAction>,
    apnap: Vec<PlayerId>,
    engine_players: Vec<(PlayerId, bool, Option<u8>)>,
    sector_stack: bool,
    has_sectors: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SbaCandidateCache {
    cleanup: TokenCleanupCache,
    pairs: SbaPairCache,
    groups: SbaGroupResults,
    counter_actions: [im::OrdMap<u128, Vec<StateBasedAction>>; 2],
    complex_inputs: Option<ComplexSbaInputs>,
    order: crate::zone_sequence::ZoneOrder,
    cursor: Option<crate::incremental::ChangeCursor>,
    effects: Option<std::sync::Arc<Vec<crate::continuous::ContinuousEffect>>>,
    context_revision: Option<SbaContextKey>,
    /// An unchanged, effect-free board of ordinary permanents need not be
    /// reclassified when priority passes. A full rebuild starts a new proof.
    timing_independent: bool,
    entries: crate::game_state::PersistentMap<ObjectId, (u128, u16)>,
    categories: [im::OrdMap<u128, ObjectId>; 12],
    permanent_actions: im::OrdMap<u128, Vec<StateBasedAction>>,
    restriction_cursors: [Option<crate::incremental::ChangeCursor>; 2],
}
#[derive(Default)]
struct SbaCandidates {
    counters: Vec<ObjectId>,
    roles: Vec<ObjectId>,
    legends: Vec<ObjectId>,
    worlds: Vec<ObjectId>,
    permanent_actions: Vec<StateBasedAction>,
    engines: Vec<ObjectId>,
    sculptors: Vec<ObjectId>,
    creatures: Vec<ObjectId>,
    exemptions: Vec<ObjectId>,
    groups: SbaGroupResults,
    counter_actions: [Vec<StateBasedAction>; 2],
}
impl SbaCandidates {
    fn collect(
        game: &GameState,
        view: &crate::derived_view::DerivedGameView<'_>,
        context: &StateBasedActionContext,
    ) -> Self {
        let mut cache = game.sba_candidate_cache();
        let membership = cache.order.synchronize(&game.battlefield);
        let changes = cache
            .cursor
            .as_ref()
            .and_then(|cursor| game.object_changes_since(cursor));
        let effects = view.effects_arc();
        let key = sba_context_key(game);
        // A change of window alone cannot change fixed stats or turn a
        // plain permanent into an attachment. Keep all journal, revision,
        // controller, turn and restriction checks. Player SBAs, trigger
        // conditions and soulbond still have their own checks below.
        let timing_only = cache.timing_independent
            && membership.as_ref().is_some_and(Vec::is_empty)
            && changes.as_ref().is_some_and(Vec::is_empty)
            && cache.context_revision.is_some_and(|old| old.0 == key.0 && old.1 == key.1 && old.2 == key.2)
            && effects.is_empty()
            && game.effect_free_gate_open()
            && view.answers_as_the_game_alone();
        let rebuild = membership.is_none()
            || changes.is_none()
            || (cache.context_revision != Some(key) && !timing_only)
            || cache
                .effects
                .as_ref()
                .is_none_or(|old| !std::sync::Arc::ptr_eq(old, &effects));
        let dirty: Vec<_> = if rebuild {
            cache.timing_independent = effects.is_empty()
                && game.effect_free_gate_open()
                && view.answers_as_the_game_alone();
            cache.entries.clear();
            cache.permanent_actions.clear();
            for actions in &mut cache.counter_actions {
                actions.clear();
            }
            for category in &mut cache.categories {
                category.clear();
            }
            game.battlefield.iter().copied().collect()
        } else {
            let mut dirty = changes.unwrap_or_default();
            dirty.extend(membership.unwrap_or_default());
            dirty.sort_unstable();
            dirty.dedup();
            dirty
        };
        game.count_sba_scan_objects(dirty.len());
        view.prewarm_characteristics(&dirty);
        let any_object_change = !dirty.is_empty();
        let mut changed_flags = if rebuild { u16::MAX } else { 0 };
        let mut permanent_dirty = dirty;
        for &id in &permanent_dirty {
            if let Some((label, flags)) = cache.entries.remove(&id) {
                changed_flags |= flags;
                // Even a failed OrdMap::remove detaches the shared tree
                // root. Most boards have no pending actions at all.
                if !cache.permanent_actions.is_empty() {
                    cache.permanent_actions.remove(&label);
                }
                for actions in &mut cache.counter_actions {
                    if !actions.is_empty() {
                        actions.remove(&label);
                    }
                }
                for (i, category) in cache.categories.iter_mut().enumerate() {
                    if flags & (1 << i) != 0 {
                        category.remove(&label);
                    }
                }
            }
            let Some(label) = cache.order.label(id) else {
                continue;
            };
            if game.is_phased_out(id) {
                cache.timing_independent = false;
                continue;
            }
            let Some(object) = game.object(id) else {
                cache.timing_independent = false;
                continue;
            };
            let Some(chars) = view.calculated_characteristics_arc(id) else {
                cache.timing_independent = false;
                continue;
            };
            let flags = u16::from(!object.counters.is_empty())
                | (u16::from(
                    chars.card_types.contains(&CardType::Enchantment)
                        && chars.subtypes.contains(&Subtype::Aura)
                        && chars.subtypes.contains(&Subtype::Role),
                ) << 1)
                | (u16::from(chars.supertypes.contains(&Supertype::Legendary)) << 2)
                | (u16::from(chars.supertypes.contains(&Supertype::World)) << 3)
                | (u16::from(
                    object.attached_to.is_some()
                        || chars.subtypes.contains(&Subtype::Aura)
                        || chars.subtypes.contains(&Subtype::Saga)
                        || chars.card_types.contains(&CardType::Battle),
                ) << 4)
                | (u16::from(
                    chars
                        .static_abilities
                        .iter()
                        .any(|ability| ability.id() == StaticAbilityId::StartYourEngines
                            || ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::InitializeControllerSpeed)),
                ) << 5)
                | (u16::from(
                    chars
                        .static_abilities
                        .iter()
                        .any(|ability| ability.id() == StaticAbilityId::SpaceSculptor
                            || ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::AssignCreatureSectors)),
                ) << 6)
                | (u16::from(chars.card_types.contains(&CardType::Creature)) << 7)
                | (u16::from(chars.static_abilities.iter().any(|ability| {
                    matches!(
                        ability.id(),
                        StaticAbilityId::LegendRuleDoesntApply
                            | StaticAbilityId::LegendRuleDoesntApplyToController
                            | StaticAbilityId::LegendRuleDoesntApplyToControllerTokens
                            | StaticAbilityId::LegendRuleDoesntApplyToMatching
                    )
                })) << 8)
                | (u16::from(chars.static_abilities.iter().any(|ability| {
                    ability.id() == StaticAbilityId::LethalDamageToCreaturesYouControlUsesPower
                })) << 9)
                | (u16::from(chars.card_types.contains(&CardType::Planeswalker)) << 10)
                | (u16::from(chars.static_abilities.iter().any(|ability| {
                    ability.id() == StaticAbilityId::PlaneswalkersYouControlDontDieAtZeroLoyalty
                })) << 11);
            // Inspect the printed rules as well as the active result: an
            // inactive conditional keyword may switch on in another window.
            // Only counters, creatures and planeswalkers have local checks.
            cache.timing_independent = cache.timing_independent
                && flags & !(1 | (1 << 7) | (1 << 10)) == 0
                && object.attachments.is_empty()
                && object.temporary_static_ability_grants.is_empty()
                && !object.counters.has_ability_occurrences()
                && matches!(object.base_power, None | Some(ironsmith_core::PtValue::Fixed(_)))
                && matches!(object.base_toughness, None | Some(ironsmith_core::PtValue::Fixed(_)))
                && chars.static_abilities.is_empty()
                && !object.abilities.iter().any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Static(_)));
            changed_flags |= flags;
            cache.entries.insert(id, (label, flags));
            for (i, category) in cache.categories.iter_mut().enumerate() {
                if flags & (1 << i) != 0 {
                    category.insert(label, id);
                }
            }
        }
        // These rules also depend on attachment legality and live stack/combat
        // context. Their dependency indexes are independent of plain permanents.
        if !cache.categories[4].is_empty() {
            let inputs = ComplexSbaInputs::capture(game, context);
            if !permanent_dirty.is_empty() || cache.complex_inputs.as_ref() != Some(&inputs) {
                permanent_dirty.extend(cache.categories[4].values().copied());
            }
            cache.complex_inputs = Some(inputs);
        } else {
            cache.complex_inputs = None;
        }
        for (index, restrictions) in [
            &game.effect_store.cant_effects.cant_be_destroyed,
            &game.effect_store.cant_effects.cant_be_sacrificed,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(changes) = cache.restriction_cursors[index]
                .as_ref()
                .and_then(|cursor| restrictions.changes_since(cursor))
            {
                permanent_dirty.extend(changes);
            } else {
                permanent_dirty.extend(game.battlefield.iter().copied());
            }
            cache.restriction_cursors[index] = Some(restrictions.cursor());
        }
        let power_lethal_controllers: HashSet<_> = if permanent_dirty.is_empty() {
            HashSet::new()
        } else {
            cache.categories[9]
                .values()
                .copied()
                .filter(|id| {
                    view.object_has_static_ability_id(
                        *id,
                        StaticAbilityId::LethalDamageToCreaturesYouControlUsesPower,
                    )
                })
                .filter_map(|id| game.controller_of_id(id))
                .collect()
        };
        if !permanent_dirty.is_empty() && !cache.categories[9].is_empty() {
            permanent_dirty.extend(cache.categories[7].values().copied());
        }
        // The zero-loyalty rule is a live controller-scoped permission. A
        // source leaving, phasing, changing control, or losing the ability must
        // revisit otherwise unchanged planeswalkers, including after removal
        // of the last permission source. General object changes can alter the
        // permission's conditional/derived abilities as well.
        if changed_flags & (1 << 11) != 0 || (any_object_change && !cache.categories[11].is_empty())
        {
            permanent_dirty.extend(cache.categories[10].values().copied());
        }
        permanent_dirty.sort_unstable();
        permanent_dirty.dedup();
        game.count_sba_scan_objects(permanent_dirty.len());
        for id in permanent_dirty {
            let Some(label) = cache.order.label(id) else {
                continue;
            };
            let mut actions = Vec::new();
            check_permanent_sbas_for_ids(
                game,
                view,
                context,
                &[id],
                Some(&power_lethal_controllers),
                &mut actions,
            );
            if actions.is_empty() {
                if !cache.permanent_actions.is_empty() {
                    cache.permanent_actions.remove(&label);
                }
            } else {
                cache.permanent_actions.insert(label, actions);
            }
            let mut annihilation = Vec::new();
            let mut limits = Vec::new();
            // Zero counters cannot annihilate or exceed a limit. Still
            // clear both cached actions when the last counter disappears.
            if game.object(id).is_some_and(|obj| !obj.counters.is_empty()) {
                check_counter_annihilation(game, &[id], &mut annihilation);
                check_counter_limits_with_view(game, view, &[id], &mut limits);
            }
            for (index, actions) in [annihilation, limits].into_iter().enumerate() {
                if actions.is_empty() {
                    if !cache.counter_actions[index].is_empty() {
                        cache.counter_actions[index].remove(&label);
                    }
                } else {
                    cache.counter_actions[index].insert(label, actions);
                }
            }
        }
        // Only legend choices and sector assignment depend on this
        // ordering. Creating either group also dirties its candidates.
        let apnap = if cache.categories[2].len() >= 2 || !cache.categories[6].is_empty() {
            players_in_apnap_order(game)
        } else {
            Vec::new()
        };
        let order_changed = cache.groups.apnap != apnap;
        if changed_flags & (1 << 1) != 0 {
            let candidates: Vec<_> = cache.categories[1].values().copied().collect();
            cache.groups.roles.clear();
            check_role_sbas_with_view(game, view, &candidates, &mut cache.groups.roles);
        }
        if changed_flags & ((1 << 2) | (1 << 8)) != 0
            || order_changed
            || (any_object_change && !cache.categories[8].is_empty())
        {
            let candidates: Vec<_> = cache.categories[2].values().copied().collect();
            let exemptions: Vec<_> = cache.categories[8].values().copied().collect();
            cache.groups.legends.clear();
            check_legend_rule_with_view(
                game,
                view,
                &candidates,
                &exemptions,
                &mut cache.groups.legends,
            );
        }
        if changed_flags & (1 << 3) != 0 {
            let candidates: Vec<_> = cache.categories[3].values().copied().collect();
            cache.groups.worlds.clear();
            check_world_rule_with_view(game, view, &candidates, &mut cache.groups.worlds);
        }
        let engine_players: Vec<_> = if cache.categories[5].is_empty() {
            Vec::new()
        } else {
            game.players.iter().map(|p| (p.id, p.is_in_game(), p.speed)).collect()
        };
        if changed_flags & (1 << 5) != 0
            || cache.groups.engine_players != engine_players
            || (any_object_change && !cache.categories[5].is_empty())
        {
            let candidates: Vec<_> = cache.categories[5].values().copied().collect();
            cache.groups.engines.clear();
            check_start_engines_sbas_with_view(game, view, &candidates, &mut cache.groups.engines);
            cache.groups.engine_players = engine_players;
        }
        let has_sectors = game.has_sector_designations();
        let sector_stack = has_sectors
            && game.stack.iter().any(|entry| {
                entry.is_ability
                    && entry.source_snapshot.as_ref().is_some_and(|source| {
                        snapshot_has_sector_assignment_behavior(source)
                    })
            });
        if any_object_change
            || rebuild
            || order_changed
            || cache.groups.has_sectors != has_sectors
            || cache.groups.sector_stack != sector_stack
        {
            let sculptors: Vec<_> = cache.categories[6].values().copied().collect();
            let creatures: Vec<_> = if sculptors.is_empty() {
                Vec::new()
            } else {
                cache.categories[7].values().copied().collect()
            };
            cache.groups.sectors.clear();
            check_space_sculptor_sbas_with_view(
                game,
                view,
                &sculptors,
                &creatures,
                &mut cache.groups.sectors,
            );
            cache.groups.has_sectors = has_sectors;
            cache.groups.sector_stack = sector_stack;
        }
        cache.groups.apnap = apnap;
        cache.cursor = Some(game.object_change_cursor());
        cache.effects = Some(effects);
        cache.context_revision = Some(sba_context_key(game));
        Self {
            permanent_actions: cache
                .permanent_actions
                .values()
                .flatten()
                .cloned()
                .collect(),
            counter_actions: std::array::from_fn(|index| {
                cache.counter_actions[index]
                    .values()
                    .flatten()
                    .cloned()
                    .collect()
            }),
            groups: cache.groups.clone(),
            ..Self::default()
        }
    }
}

/// Check state-based actions and return a list of actions that need to be performed.
///
/// This should be called whenever a player would receive priority.
/// State-based actions happen simultaneously.
pub fn check_state_based_actions(game: &GameState) -> Vec<StateBasedAction> {
    let view = crate::derived_view::DerivedGameView::new(game);
    check_state_based_actions_with_view(game, &view)
}

pub(crate) fn check_state_based_actions_with_effects(
    game: &GameState,
    all_effects: &[crate::continuous::ContinuousEffect],
) -> Vec<StateBasedAction> {
    let view = crate::derived_view::DerivedGameView::from_effects(game, all_effects.to_vec());
    check_state_based_actions_with_view(game, &view)
}

pub(crate) fn check_state_based_actions_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<StateBasedAction> {
    check_state_based_actions_with_context(game, view, &StateBasedActionContext::default())
}

pub(crate) fn check_state_based_actions_with_context(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    context: &StateBasedActionContext,
) -> Vec<StateBasedAction> {
    let actions = collect_state_based_actions(game, view, context, true);
    #[cfg(feature = "shadow-continuous")]
    assert_eq!(
        actions,
        game.with_shadow_characteristic_evaluation(|| collect_state_based_actions(
            game, view, context, false
        )),
        "incremental SBA candidates differ from full scan"
    );
    actions
}

fn collect_state_based_actions(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    context: &StateBasedActionContext,
    incremental: bool,
) -> Vec<StateBasedAction> {
    if !incremental {
        game.count_sba_scan_objects(game.battlefield.len());
        view.prewarm_characteristics(&game.battlefield);
    }
    let mut actions = Vec::new();
    let candidates = if incremental {
        SbaCandidates::collect(game, view, context)
    } else {
        SbaCandidates {
            counters: game.battlefield.to_vec(),
            roles: game.battlefield.to_vec(),
            legends: game.battlefield.to_vec(),
            worlds: game.battlefield.to_vec(),
            permanent_actions: Vec::new(),
            engines: game.battlefield.to_vec(),
            sculptors: game.battlefield.to_vec(),
            creatures: game.battlefield.to_vec(),
            exemptions: game.battlefield.to_vec(),
            ..SbaCandidates::default()
        }
    };

    // Check player state-based actions
    check_player_sbas(game, &mut actions);
    check_commander_zone_sbas(game, &mut actions);
    if incremental {
        actions.extend(candidates.groups.engines.iter().cloned());
    } else {
        check_start_engines_sbas_with_view(game, view, &candidates.engines, &mut actions);
    }
    check_phenomenon_sba(game, context, &mut actions);
    check_scheme_sba(game, context, &mut actions);

    // Check permanent state-based actions
    if incremental {
        actions.extend(candidates.permanent_actions.iter().cloned());
    } else {
        check_permanent_sbas_with_view(game, view, context, &mut actions);
    }

    // Check Role Aura uniqueness (one Role Aura per controller per permanent)
    if incremental {
        actions.extend(candidates.groups.roles.iter().cloned());
    } else {
        check_role_sbas_with_view(game, view, &candidates.roles, &mut actions);
    }

    // Check token/copy cleanup
    if incremental {
        check_token_cleanup_incremental(game, &mut actions);
    } else {
        check_token_cleanup(game, &mut actions);
    }

    // Check counter annihilation
    if incremental {
        actions.extend(candidates.counter_actions[0].iter().cloned());
        actions.extend(candidates.counter_actions[1].iter().cloned());
    } else {
        check_counter_annihilation(game, &candidates.counters, &mut actions);
        check_counter_limits_with_view(game, view, &candidates.counters, &mut actions);
    }

    // Check soulbond pair validity
    if incremental {
        check_soulbond_incremental(game, view, &mut actions);
    } else {
        check_soulbond_pair_sbas_with_view(game, view, &mut actions);
    }

    // Check legend rule
    if incremental {
        actions.extend(candidates.groups.legends.iter().cloned());
    } else {
        check_legend_rule_with_view(
            game,
            view,
            &candidates.legends,
            &candidates.exemptions,
            &mut actions,
        );
    }

    // Check world rule
    if incremental {
        actions.extend(candidates.groups.worlds.iter().cloned());
    } else {
        check_world_rule_with_view(game, view, &candidates.worlds, &mut actions);
    }

    // Space sculptor designation assignment/expiry (CR 704.5u, 702.158b-c).
    if incremental {
        actions.extend(candidates.groups.sectors.iter().cloned());
    } else {
        check_space_sculptor_sbas_with_view(
            game,
            view,
            &candidates.sculptors,
            &candidates.creatures,
            &mut actions,
        );
    }

    actions
}

fn check_phenomenon_sba(
    game: &GameState,
    context: &StateBasedActionContext,
    actions: &mut Vec<StateBasedAction>,
) {
    use crate::events::{KeywordActionEvent, KeywordActionKind};
    use crate::game_state::PlanarCardKind;

    for &object in game.face_up_planar_objects() {
        if game.planar_card_kind(object) != Some(PlanarCardKind::Phenomenon) {
            continue;
        }
        let encounter_event_pending =
            game.effect_store
                .pending_trigger_events
                .iter()
                .any(|event| {
                    event.downcast::<KeywordActionEvent>().is_some_and(|event| {
                        event.action == KeywordActionKind::EncounterPhenomenon
                            && event.source == object
                    })
                });
        let ability_pending = context.has_pending_ability_from(object)
            || game
                .effect_store
                .pending_trigger_entries
                .iter()
                .any(|entry| entry.source == object)
            || game
                .stack
                .iter()
                .any(|entry| entry.is_ability && entry.object_id == object);
        if !encounter_event_pending && !ability_pending {
            actions.push(StateBasedAction::PlaneswalkFromPhenomenon(object));
        }
    }
}

fn check_scheme_sba(
    game: &GameState,
    context: &StateBasedActionContext,
    actions: &mut Vec<StateBasedAction>,
) {
    use crate::events::{KeywordActionEvent, KeywordActionKind};

    let face_up = game
        .face_up_schemes()
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    if face_up.is_empty() {
        return;
    }
    // CR 704.6e considers triggered abilities of every scheme, rather than
    // only the nonongoing scheme that would be turned face down.
    let set_event_pending = game
        .effect_store
        .pending_trigger_events
        .iter()
        .any(|event| {
            event.downcast::<KeywordActionEvent>().is_some_and(|event| {
                event.action == KeywordActionKind::SetSchemeInMotion
                    && face_up.contains(&event.source)
            })
        });
    let scheme_ability_pending = face_up.iter().any(|source| {
        context.has_pending_ability_from(*source)
            || game
                .effect_store
                .pending_trigger_entries
                .iter()
                .any(|entry| entry.source == *source)
            || game
                .stack
                .iter()
                .any(|entry| entry.is_ability && entry.object_id == *source)
    });
    // A scheme's triggered ability still counts after that scheme stopped
    // being face up (e.g. an ongoing scheme abandoned while it waits).
    let is_scheme_source = |source: ObjectId,
                            snapshot: Option<&crate::snapshot::ObjectSnapshot>| {
        snapshot.is_some_and(|snapshot| snapshot.card_types.contains(&CardType::Scheme))
            || game
                .object(source)
                .is_some_and(|object| object.card_types.contains(&CardType::Scheme))
    };
    let any_scheme_ability_pending = game.stack.iter().any(|entry| {
        entry.is_ability && is_scheme_source(entry.object_id, entry.source_snapshot.as_ref())
    }) || game
        .effect_store
        .pending_trigger_entries
        .iter()
        .any(|entry| is_scheme_source(entry.source, entry.source_snapshot.as_ref()));
    if set_event_pending || scheme_ability_pending || any_scheme_ability_pending {
        return;
    }
    actions.extend(
        face_up
            .into_iter()
            .filter(|object| !game.scheme_is_ongoing(*object))
            .map(StateBasedAction::RecycleScheme),
    );
}

fn players_in_apnap_order(game: &GameState) -> Vec<PlayerId> {
    game.team_apnap_player_order()
}

fn snapshot_has_sector_assignment_behavior(source: &crate::snapshot::ObjectSnapshot) -> bool {
    source.has_static_ability_id(StaticAbilityId::SpaceSculptor)
        || source.abilities.iter().any(|ability| match &ability.kind {
            crate::ability::AbilityKind::Static(ability) => ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::AssignCreatureSectors),
            _ => false,
        })
}

/// Check the sector-assignment state-based action (CR 704.5u).
fn check_space_sculptor_sbas_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    sculptor_candidates: &[ObjectId],
    creature_candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    let mut sculptors = sculptor_candidates
        .iter()
        .copied()
        .filter(|&object| !game.is_phased_out(object))
        .filter(|&object| view.object_has_static_ability_id(object, StaticAbilityId::SpaceSculptor)
            || view.calculated_characteristics_arc(object).is_some_and(|chars| chars.static_abilities.iter().any(|ability|
                ability.is_active(game, object) && ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::AssignCreatureSectors))))
        .collect::<Vec<_>>();
    sculptors.sort_by_key(|object| object.0);

    if sculptors.is_empty() {
        // CR 702.158b also retains designations while a player controls an
        // ability whose source has space sculptor. The source snapshot is the
        // correct LKI surface after that permanent leaves the battlefield.
        let sculptor_source_ability_on_stack = game.stack.iter().any(|entry| {
            entry.is_ability
                && entry.source_snapshot.as_ref().is_some_and(|source| {
                    snapshot_has_sector_assignment_behavior(source)
                })
        });
        if !sculptor_source_ability_on_stack && game.has_sector_designations() {
            actions.push(StateBasedAction::ClearSectorDesignations);
        }
        return;
    }

    let sculptor_controllers = sculptors
        .iter()
        .filter_map(|&object| game.current_controller(object))
        .collect::<HashSet<_>>();
    let mut creatures_by_controller = HashMap::<PlayerId, Vec<ObjectId>>::new();
    for &object in creature_candidates {
        if game.is_phased_out(object)
            || game.sector_designation(object).is_some()
            || !view.object_has_card_type(object, CardType::Creature)
        {
            continue;
        }
        if let Some(controller) = game.current_controller(object) {
            creatures_by_controller
                .entry(controller)
                .or_default()
                .push(object);
        }
    }
    if creatures_by_controller.is_empty() {
        return;
    }

    let apnap = players_in_apnap_order(game);
    let mut creatures = Vec::new();
    // CR 704.5u's explicit first partition: players without a sculptor source.
    for controls_sculptor in [false, true] {
        for &player in &apnap {
            if sculptor_controllers.contains(&player) != controls_sculptor {
                continue;
            }
            if let Some(player_creatures) = creatures_by_controller.get(&player) {
                creatures.extend(player_creatures.iter().map(|&object| (player, object)));
            }
        }
    }

    if !creatures.is_empty() {
        actions.push(StateBasedAction::SectorDesignationChoices {
            source: sculptors[0],
            creatures,
        });
    }
}

// Conditional static abilities can read turn context without adding a layer
// effect. Include that context even when the effects snapshot stays identical.
type SbaContextKey = (u64, u32, PlayerId, Option<PlayerId>, u8, Option<u8>);
fn sba_context_key(game: &GameState) -> SbaContextKey {
    (
        game.continuous_context_revision(),
        game.turn.turn_number,
        game.turn.active_player,
        game.turn.priority_player,
        game.turn.phase as u8,
        game.turn.step.map(|step| step as u8),
    )
}

#[derive(Debug, Clone, Default)]
struct SbaPairCache {
    pairs_cursor: Option<crate::incremental::ChangeCursor>,
    objects_cursor: Option<crate::incremental::ChangeCursor>,
    effects: Option<std::sync::Arc<Vec<crate::continuous::ContinuousEffect>>>,
    context: Option<SbaContextKey>,
    membership: crate::game_state::PersistentMap<ObjectId, (usize, ObjectId, ObjectId)>,
    invalid: im::OrdMap<usize, ObjectId>,
}
fn check_soulbond_incremental(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    actions: &mut Vec<StateBasedAction>,
) {
    let mut cache = game.sba_candidate_cache();
    let cache = &mut cache.pairs;
    let pairs_cursor = game.soulbond_identity();
    let effects = view.effects_arc();
    let changes = cache
        .objects_cursor
        .as_ref()
        .and_then(|cursor| game.object_changes_since(cursor));
    let membership_changed = cache.pairs_cursor.as_ref() != Some(&pairs_cursor);
    let broad = membership_changed
        || changes.is_none()
        || cache.context != Some(sba_context_key(game))
        || cache
            .effects
            .as_ref()
            .is_none_or(|old| !std::sync::Arc::ptr_eq(old, &effects));
    if membership_changed {
        cache.membership.clear();
        cache.invalid.clear();
        let mut seen = HashSet::new();
        for (&left, &right) in game.soulbond_pairs() {
            if !seen.insert(left) {
                continue;
            }
            seen.insert(right);
            let ordinal = cache.membership.len();
            cache.membership.insert(left, (ordinal, left, right));
            cache.membership.insert(right, (ordinal, left, right));
        }
    }
    let dirty: std::collections::BTreeSet<_> = if broad {
        cache.membership.values().copied().collect()
    } else {
        changes
            .unwrap_or_default()
            .iter()
            .filter_map(|id| cache.membership.get(id).copied())
            .collect()
    };
    for (ordinal, left, right) in dirty {
        game.count_sba_scan_objects(2);
        let valid = match (game.object(left), game.object(right)) {
            (Some(left_obj), Some(right_obj)) => {
                left_obj.zone == Zone::Battlefield
                    && right_obj.zone == Zone::Battlefield
                    && game.controller_of(left_obj) == game.controller_of(right_obj)
                    && view.object_has_card_type(left, CardType::Creature)
                    && view.object_has_card_type(right, CardType::Creature)
            }
            _ => false,
        };
        if valid {
            cache.invalid.remove(&ordinal);
        } else {
            cache.invalid.insert(ordinal, left);
        }
    }
    cache.pairs_cursor = Some(pairs_cursor);
    cache.objects_cursor = Some(game.object_change_cursor());
    cache.effects = Some(effects);
    cache.context = Some(sba_context_key(game));
    actions.extend(
        cache
            .invalid
            .values()
            .copied()
            .map(StateBasedAction::SoulbondUnpairs),
    );
}

fn check_soulbond_pair_sbas_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    actions: &mut Vec<StateBasedAction>,
) {
    let mut seen = HashSet::new();
    for (&left, &right) in game.soulbond_pairs() {
        if !seen.insert(left) {
            continue;
        }
        seen.insert(right);

        let valid = match (game.object(left), game.object(right)) {
            (Some(left_obj), Some(right_obj)) => {
                left_obj.zone == Zone::Battlefield
                    && right_obj.zone == Zone::Battlefield
                    && game.controller_of(left_obj) == game.controller_of(right_obj)
                    && view.object_has_card_type(left, CardType::Creature)
                    && view.object_has_card_type(right, CardType::Creature)
            }
            _ => false,
        };
        if !valid {
            actions.push(StateBasedAction::SoulbondUnpairs(left));
        }
    }
}

/// Check permanent-specific counter caps (CR 704.5r).
fn check_counter_limits_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    for &permanent in candidates {
        if game.is_phased_out(permanent) {
            continue;
        }
        let Some(object) = game.object(permanent) else {
            continue;
        };
        // Exceeding a nonnegative counter limit requires at least one counter.
        if object.counters.is_empty() {
            continue;
        }
        let Some(chars) = view.calculated_characteristics_arc(permanent) else {
            continue;
        };

        let mut limits = Vec::<(CounterType, u32)>::new();
        for (counter_type, maximum) in chars
            .static_abilities
            .iter()
            .filter_map(|ability| ability.counter_limit())
        {
            if let Some((_, existing)) = limits
                .iter_mut()
                .find(|(existing_type, _)| *existing_type == counter_type)
            {
                *existing = (*existing).min(maximum);
            } else {
                limits.push((counter_type, maximum));
            }
        }
        limits.sort_by_key(|(counter_type, _)| counter_type.description());

        for (counter_type, maximum) in limits {
            let current = object.counters.get(&counter_type).copied().unwrap_or(0);
            if current > maximum {
                actions.push(StateBasedAction::CountersExceedMaximum {
                    permanent,
                    counter_type,
                    count: current - maximum,
                });
            }
        }
    }
}

/// Check player-related state-based actions.
fn check_player_sbas(game: &GameState, actions: &mut Vec<StateBasedAction>) {
    let mut checked_two_headed_teams = std::collections::HashSet::new();
    for player in &game.players {
        if !player.is_in_game() {
            continue;
        }

        // Check if player can actually lose the game (Platinum Angel effect)
        if !game.can_lose_game(player.id) {
            continue;
        }

        if let Some(team) = game
            .two_headed_giant()
            .and_then(|state| state.team_index(player.id))
        {
            if checked_two_headed_teams.insert(team) {
                if player.has_lethal_life()
                    && !game
                        .effect_store
                        .cant_effects
                        .cant_lose_game_for_zero_life
                        .contains(&player.id)
                {
                    actions.push(StateBasedAction::PlayerLoses {
                        player: player.id,
                        reason: LoseReason::ZeroLife,
                    });
                }
                if player.poison_counters
                    >= game
                        .two_headed_giant_poison_threshold(player.id)
                        .expect("Two-Headed Giant team has a poison threshold")
                {
                    actions.push(StateBasedAction::PlayerLoses {
                        player: player.id,
                        reason: LoseReason::Poison,
                    });
                }
            }
        } else {
            // Life total 0 or less
            if player.has_lethal_life()
                && !game
                    .effect_store
                    .cant_effects
                    .cant_lose_game_for_zero_life
                    .contains(&player.id)
            {
                actions.push(StateBasedAction::PlayerLoses {
                    player: player.id,
                    reason: LoseReason::ZeroLife,
                });
            }

            // 10 or more poison counters
            if player.has_lethal_poison() {
                actions.push(StateBasedAction::PlayerLoses {
                    player: player.id,
                    reason: LoseReason::Poison,
                });
            }
        }

        if game.commander_damage_loss_enabled()
            && player
                .commander_damage
                .values()
                .any(|&damage| damage >= game.commander_damage_loss_threshold())
        {
            actions.push(StateBasedAction::PlayerLoses {
                player: player.id,
                reason: LoseReason::CommanderDamage,
            });
        }

        if player.attempted_draw_from_empty_library {
            actions.push(StateBasedAction::PlayerLoses {
                player: player.id,
                reason: LoseReason::DrewFromEmptyLibrary,
            });
        }
    }
}

fn check_start_engines_sbas_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    for player in &game.players {
        if !player.is_in_game() || player.speed.is_some() {
            continue;
        }

        let controls_start_your_engines = candidates.iter().copied().any(|obj_id| {
            !game.is_phased_out(obj_id)
                && game.current_controller(obj_id) == Some(player.id)
                && (view.object_has_static_ability_id(obj_id, StaticAbilityId::StartYourEngines)
                    || view.calculated_characteristics_arc(obj_id).is_some_and(|chars| chars.static_abilities.iter().any(|ability|
                        ability.is_active(game, obj_id) && ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::InitializeControllerSpeed))))
        });

        if controls_start_your_engines {
            actions.push(StateBasedAction::StartEngines { player: player.id });
        }
    }
}

fn check_commander_zone_sbas(game: &GameState, actions: &mut Vec<StateBasedAction>) {
    for player in &game.players {
        for &obj_id in &player.graveyard {
            if game.is_commander(obj_id) && !game.commander_command_zone_move_declined(obj_id) {
                actions.push(StateBasedAction::CommanderReturnsToCommandZone(obj_id));
            }
        }
    }

    for &obj_id in &game.exile {
        if game.is_commander(obj_id) && !game.commander_command_zone_move_declined(obj_id) {
            actions.push(StateBasedAction::CommanderReturnsToCommandZone(obj_id));
        }
    }
}

/// Check permanent-related state-based actions.
fn check_permanent_sbas_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    context: &StateBasedActionContext,
    actions: &mut Vec<StateBasedAction>,
) {
    check_permanent_sbas_for_ids(game, view, context, &game.battlefield, None, actions);
}

fn check_permanent_sbas_for_ids(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    context: &StateBasedActionContext,
    ids: &[ObjectId],
    power_lethal_controllers: Option<&HashSet<PlayerId>>,
    actions: &mut Vec<StateBasedAction>,
) {
    for &obj_id in ids {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        // This pass already needs the layered subtypes. Borrow them and
        // resolve card types once, with the same printed-type fallback
        // as DerivedGameView::object_has_card_type.
        let characteristics = view.calculated_characteristics_arc(obj_id);
        let calculated_subtypes = characteristics.as_ref()
            .map_or(&[][..], |chars| chars.subtypes.as_slice());
        let types = if view.requires_battlefield_characteristic_calculation(obj_id) {
            characteristics.as_ref().map_or(&[][..], |chars| chars.card_types.as_slice())
        } else {
            obj.card_types.as_slice()
        };

        // Creature with 0 or less toughness dies. This is not destruction,
        // so indestructible and regeneration do not stop it.
        // IMPORTANT: Use calculated_toughness to account for counters and effects!
        if types.contains(&CardType::Creature) {
            // Use calculated toughness to include -1/-1 counters, pump effects, etc.
            // CR 208.3/704.5f: a creature with no toughness has toughness 0.
            let toughness = characteristics.as_ref()
                .and_then(|chars| chars.toughness)
                .or_else(|| obj.toughness());
            if toughness.unwrap_or(0) <= 0 {
                actions.push(StateBasedAction::ObjectDies(obj_id));
                continue;
            }

            // Creature with lethal damage dies (unless indestructible)
            let damage_marked = game.damage_on(obj_id);
            let deathtouch = game.has_deathtouch_damage_since_sba(obj_id);
            let is_indestructible = (damage_marked > 0 || deathtouch)
                && (!game.can_be_destroyed(obj_id) || view.object_resists_destruction(obj.id));
            if damage_marked > 0 {
                let lethal_damage_threshold = lethal_damage_threshold_for_creature_with_rule(
                    game,
                    view,
                    obj_id,
                    power_lethal_controllers
                        .map(|controllers| controllers.contains(&game.controller_of(obj))),
                );
                // Ogre Enforcer: only lethal damage from a single source
                // destroys it.
                let single_source_required = game.current_has_static_ability_id(
                    obj_id,
                    crate::static_abilities::StaticAbilityId::LethalDamageMustBeFromSingleSource,
                );
                if lethal_damage_threshold.is_some_and(|threshold| {
                    threshold > 0
                        && damage_marked >= threshold as u32
                        && (!single_source_required
                            || game.max_damage_marked_from_single_source(obj_id)
                                >= threshold as u32)
                }) && !is_indestructible
                {
                    actions.push(StateBasedAction::ObjectDies(obj_id));
                    continue;
                }
            }

            // Zero and absent toughness have already been handled above.
            if deathtouch && !is_indestructible {
                actions.push(StateBasedAction::ObjectDies(obj_id));
                continue;
            }
        }

        // Planeswalker with 0 or less loyalty
        if types.contains(&CardType::Planeswalker) {
            let loyalty_counters = obj
                .counters
                .get(&CounterType::Loyalty)
                .copied()
                .unwrap_or(0);
            if loyalty_counters == 0
                && !controller_ignores_zero_loyalty_sba(game, view, game.controller_of(obj))
            {
                actions.push(StateBasedAction::PlaneswalkerDies(obj_id));
                continue;
            }
        }

        if types.contains(&CardType::Battle) {
            let defense_counters = obj
                .counters
                .get(&CounterType::Defense)
                .copied()
                .unwrap_or(0);
            // CR 704.5v / 310.7 / 310.8: only a Siege is exempt, and only while
            // it is the source of a triggered ability that has triggered but
            // not yet left the stack (any of its triggered abilities, CR 122.1g).
            let is_siege = calculated_subtypes.contains(&Subtype::Siege);
            let defeat_ability_pending_or_stacked = is_siege
                && (context.has_pending_battle_defeat_from(obj_id)
                    || context.has_pending_ability_from(obj_id)
                    || game.stack.iter().any(|entry| {
                        entry.battle_defeat_source == Some(obj_id)
                            || (stack_entry_is_triggered_ability(entry) && entry.object_id == obj_id)
                    }));
            if defense_counters == 0 && !defeat_ability_pending_or_stacked {
                actions.push(StateBasedAction::BattleDies(obj_id));
                continue;
            }

            let is_being_attacked = game.combat.as_ref().is_some_and(|combat| {
                !crate::combat_state::attackers_targeting_battle(combat, obj_id).is_empty()
            });
            let protector_in_game = game
                .battle_protector(obj_id)
                .filter(|protector| game.player(*protector).is_some_and(|p| p.is_in_game()));
            let protector_is_legal = protector_in_game.is_some_and(|protector| {
                game.battle_type_allows_protector(game.controller_of(obj), is_siege, protector)
            });
            // CR 704.5x: a missing protector is replaced only while no
            // creature attacks the battle; CR 704.5y: an existing protector
            // who can't be its protector is replaced regardless.
            let needs_protector = if protector_in_game.is_none() {
                !is_being_attacked
            } else {
                !protector_is_legal
            };
            if needs_protector {
                if game.legal_battle_protectors(obj_id).is_empty() {
                    actions.push(StateBasedAction::BattleDies(obj_id));
                } else {
                    actions.push(StateBasedAction::BattleProtectorChoice(obj_id));
                }
                continue;
            }
        }

        // Aura not attached to anything or attached to an illegal object or player
        if types.contains(&CardType::Enchantment)
            && calculated_subtypes.contains(&Subtype::Aura)
            && obj.attached_to.is_none()
        {
            if obj.is_bestow_overlay_active() {
                actions.push(StateBasedAction::BestowBecomesCreature(obj_id));
            } else {
                actions.push(StateBasedAction::AuraFallsOff(obj_id));
            }
        }

        if let Some(attached_target) = obj.attached_to {
            let is_aura = types.contains(&CardType::Enchantment)
                && calculated_subtypes.contains(&Subtype::Aura);
            if types.contains(&CardType::Battle)
                || types.contains(&CardType::Creature)
            {
                actions.push(StateBasedAction::AttachmentBecomesUnattached(obj_id));
            } else if is_aura {
                if !attachment_can_attach_to_target(game, obj_id, attached_target)
                    || matches!(
                        attached_target,
                        AttachmentTarget::Object(attached_id)
                            if protection_removes_attachment(game, view, attached_id, obj_id, true)
                    )
                {
                    if obj.is_bestow_overlay_active() {
                        actions.push(StateBasedAction::BestowBecomesCreature(obj_id));
                    } else {
                        actions.push(StateBasedAction::AuraFallsOff(obj_id));
                    }
                }
            } else {
                // CR 702.16d: protection also stops being equipped or
                // fortified by Equipment / Fortifications with the quality.
                let is_equipment = calculated_subtypes.contains(&Subtype::Equipment)
                    || calculated_subtypes.contains(&Subtype::Fortification);
                let protection_makes_attachment_illegal = is_equipment
                    && matches!(
                        attached_target,
                        AttachmentTarget::Object(attached_id)
                            if protection_removes_attachment(game, view, attached_id, obj_id, false)
                    );
                if !attachment_can_attach_to_target(game, obj_id, attached_target)
                    || protection_makes_attachment_illegal
                {
                    actions.push(StateBasedAction::AttachmentBecomesUnattached(obj_id));
                }
            }
        }

        if calculated_subtypes.contains(&Subtype::Saga)
            && let Some(max_chapter) =
                crate::game_loop::final_chapter_number_with_view(view, obj_id)
        {
            let lore_count = obj
                .counters
                .get(&crate::object::CounterType::Lore)
                .copied()
                .unwrap_or(0);
            let chapter_ability_pending_or_stacked = context
                .has_pending_chapter_ability_from(obj_id)
                || game
                    .stack
                    .iter()
                    .any(|entry| entry.chapter_ability_source == Some(obj_id));
            if lore_count >= max_chapter
                && !chapter_ability_pending_or_stacked
                && game.can_be_sacrificed(obj_id)
            {
                actions.push(StateBasedAction::SagaSacrifice(obj_id));
            }
        }
    }
}

fn lethal_damage_threshold_for_creature(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    creature_id: ObjectId,
) -> Option<i32> {
    lethal_damage_threshold_for_creature_with_rule(game, view, creature_id, None)
}

fn controller_ignores_zero_loyalty_sba(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    controller: PlayerId,
) -> bool {
    game.battlefield.iter().copied().any(|source| {
        !game.is_phased_out(source)
            && game.controller_of_id(source) == Some(controller)
            && view.object_has_static_ability_id(
                source,
                StaticAbilityId::PlaneswalkersYouControlDontDieAtZeroLoyalty,
            )
    })
}

fn lethal_damage_threshold_for_creature_with_rule(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    creature_id: ObjectId,
    power_rule: Option<bool>,
) -> Option<i32> {
    let creature = game.object(creature_id)?;
    let creature_controller = game.controller_of(creature);
    let uses_power = power_rule.unwrap_or_else(|| {
        game.battlefield.iter().any(|&source_id| {
            !game.is_phased_out(source_id)
                && game.controller_of_id(source_id) == Some(creature_controller)
                && view.object_has_static_ability_id(
                    source_id,
                    StaticAbilityId::LethalDamageToCreaturesYouControlUsesPower,
                )
        })
    });

    if uses_power {
        view.calculated_characteristics_arc(creature_id)
            .and_then(|chars| chars.power)
            .or_else(|| creature.power())
            .map(|power| power.max(1))
    } else {
        view.calculated_toughness(creature_id)
            .or_else(|| creature.toughness())
    }
}

fn is_damage_based_creature_death_sba(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    creature_id: ObjectId,
) -> bool {
    if game.object(creature_id).is_none() {
        return false;
    }
    if !view.object_has_card_type(creature_id, CardType::Creature) {
        return false;
    }
    let toughness = view.calculated_toughness(creature_id).or_else(|| {
        game.object(creature_id)
            .and_then(|object| object.toughness())
    });
    if toughness.is_none_or(|toughness| toughness <= 0) {
        return false;
    }

    let Some(threshold) = lethal_damage_threshold_for_creature(game, view, creature_id) else {
        return false;
    };
    threshold > 0
        && (game.damage_on(creature_id) >= threshold as u32
            || game.has_deathtouch_damage_since_sba(creature_id))
}

fn check_role_sbas_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    // Ordered map: SBA action order must be identical on every peer.
    let mut roles_by_target_and_controller: std::collections::BTreeMap<
        (ObjectId, PlayerId),
        Vec<ObjectId>,
    > = std::collections::BTreeMap::new();

    for &obj_id in candidates {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        if !view.object_has_card_type(obj_id, CardType::Enchantment) {
            continue;
        }
        let calculated_subtypes = view.calculated_subtypes(obj_id);
        if !calculated_subtypes.contains(&Subtype::Aura)
            || !calculated_subtypes.contains(&Subtype::Role)
        {
            continue;
        }
        let Some(AttachmentTarget::Object(attached_id)) = obj.attached_to else {
            continue;
        };
        if game
            .object(attached_id)
            .is_none_or(|attached| attached.zone != Zone::Battlefield)
        {
            continue;
        }
        roles_by_target_and_controller
            .entry((
                attached_id,
                game.current_controller(obj_id)
                    .unwrap_or_else(|| game.controller_of(obj)),
            ))
            .or_default()
            .push(obj_id);
    }

    for (_group, mut roles) in roles_by_target_and_controller {
        if roles.len() < 2 {
            continue;
        }

        roles.sort_by_key(|role_id| {
            let timestamp = game
                .effect_store
                .continuous_effects
                .get_attachment_timestamp(*role_id)
                .or_else(|| {
                    game.effect_store
                        .continuous_effects
                        .get_entry_timestamp(*role_id)
                })
                .unwrap_or(0);
            (timestamp, role_id.0)
        });
        let keep_role = roles.last().copied();

        for role_id in roles {
            if Some(role_id) == keep_role {
                continue;
            }
            if !actions.iter().any(
                |action| matches!(action, StateBasedAction::AuraFallsOff(id) if *id == role_id),
            ) {
                actions.push(StateBasedAction::AuraFallsOff(role_id));
            }
        }
    }
}

/// Check for tokens not on battlefield and spell copies not on stack.
#[derive(Debug, Clone, Default)]
struct TokenZoneIndex {
    order: crate::zone_sequence::ZoneOrder,
    candidates: im::OrdMap<u128, ObjectId>,
    labels: crate::game_state::PersistentMap<ObjectId, u128>,
}
impl TokenZoneIndex {
    fn update(
        &mut self,
        game: &GameState,
        zone: &crate::zone_sequence::ZoneSequence,
        changed: Option<&[ObjectId]>,
    ) {
        let membership = self.order.synchronize(zone);
        let dirty = if membership.is_none() || changed.is_none() {
            self.candidates.clear();
            self.labels.clear();
            zone.iter().copied().collect::<Vec<_>>()
        } else {
            let mut dirty = membership.unwrap_or_default();
            dirty.extend_from_slice(changed.unwrap_or_default());
            dirty.sort_unstable();
            dirty.dedup();
            dirty
        };
        for id in dirty {
            if let Some(label) = self.labels.remove(&id) {
                self.candidates.remove(&label);
            }
            if let Some(label) = self.order.label(id)
                && game
                    .object(id)
                    .is_some_and(|object| object.kind == crate::object::ObjectKind::Token)
            {
                self.labels.insert(id, label);
                self.candidates.insert(label, id);
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct TokenCleanupCache {
    cursor: Option<crate::incremental::ChangeCursor>,
    player_zones: crate::game_state::PersistentMap<(PlayerId, Zone), TokenZoneIndex>,
    exile: TokenZoneIndex,
    command: TokenZoneIndex,
    copies: im::OrdSet<ObjectId>,
}
/// Both cleanup paths must recognize copies of cards as well as spell copies.
fn copy_ceases_outside_stack(game: &GameState, object: &crate::object::Object) -> bool {
    (object.kind == crate::object::ObjectKind::SpellCopy && object.zone != Zone::Stack)
        || (!matches!(object.zone, Zone::Stack | Zone::Battlefield)
            && game.is_prepare_spell_copy_object(object.id)
            && !(object.zone == Zone::Exile && game.is_prepared_spell_copy(object.id)))
}

fn check_token_cleanup_incremental(game: &GameState, actions: &mut Vec<StateBasedAction>) {
    // Ordinary cards cannot cease to exist under CR 704.5d-e. Leave both
    // object and zone cursors untouched so the next token sees every edit
    // since the last scan (or rebuilds if that journal has expired).
    if !game.may_have_token_or_copy() {
        return;
    }
    let mut cache = game.sba_candidate_cache();
    let cache = &mut cache.cleanup;
    let changed = cache
        .cursor
        .as_ref()
        .and_then(|cursor| game.object_changes_since(cursor));
    for player in &game.players {
        for (zone, ids) in [
            (Zone::Graveyard, &player.graveyard),
            (Zone::Hand, &player.hand),
            (Zone::Library, &player.library),
        ] {
            let index = cache.player_zones.entry((player.id, zone)).or_default();
            index.update(game, ids, changed.as_deref());
            actions.extend(
                index
                    .candidates
                    .values()
                    .copied()
                    .map(StateBasedAction::TokenCeasesToExist),
            );
        }
    }
    // Removed players cannot keep historical zone trees alive indefinitely.
    cache
        .player_zones
        .retain(|(player, _), _| game.players.iter().any(|current| current.id == *player));
    cache.exile.update(game, &game.exile, changed.as_deref());
    actions.extend(
        cache
            .exile
            .candidates
            .values()
            .copied()
            .map(StateBasedAction::TokenCeasesToExist),
    );
    // CR 704.5d: a token in any zone other than the battlefield, including
    // the command zone, ceases to exist.
    cache.command.update(game, &game.command_zone, changed.as_deref());
    actions.extend(
        cache
            .command
            .candidates
            .values()
            .copied()
            .map(StateBasedAction::TokenCeasesToExist),
    );
    if let Some(changed) = changed {
        for id in changed {
            if game.object(id).is_some_and(|object| {
                copy_ceases_outside_stack(game, object)
            }) {
                cache.copies.insert(id);
            } else {
                cache.copies.remove(&id);
            }
        }
    } else {
        cache.copies = game
            .objects_map()
            .values()
            .filter(|object| {
                copy_ceases_outside_stack(game, object)
            })
            .map(|object| object.id)
            .collect();
    }
    actions.extend(
        cache
            .copies
            .iter()
            .copied()
            .map(StateBasedAction::CopyCeasesToExist),
    );
    cache.cursor = Some(game.object_change_cursor());
}

fn check_token_cleanup(game: &GameState, actions: &mut Vec<StateBasedAction>) {
    // Check all zones except battlefield for tokens
    for player in &game.players {
        for &obj_id in &player.graveyard {
            if let Some(obj) = game.object(obj_id)
                && obj.kind == crate::object::ObjectKind::Token
            {
                actions.push(StateBasedAction::TokenCeasesToExist(obj_id));
            }
        }
        for &obj_id in &player.hand {
            if let Some(obj) = game.object(obj_id)
                && obj.kind == crate::object::ObjectKind::Token
            {
                actions.push(StateBasedAction::TokenCeasesToExist(obj_id));
            }
        }
        for &obj_id in &player.library {
            if let Some(obj) = game.object(obj_id)
                && obj.kind == crate::object::ObjectKind::Token
            {
                actions.push(StateBasedAction::TokenCeasesToExist(obj_id));
            }
        }
    }

    for &obj_id in game.exile.iter().chain(game.command_zone.iter()) {
        if let Some(obj) = game.object(obj_id)
            && obj.kind == crate::object::ObjectKind::Token
        {
            actions.push(StateBasedAction::TokenCeasesToExist(obj_id));
        }
    }

    // CR 704.5e applies to a spell copy in every zone other than the stack,
    // including destinations selected by a countering replacement effect.
    let mut copies: Vec<_> = game
        .objects_map()
        .values()
        .filter(|object| copy_ceases_outside_stack(game, object))
        .map(|object| object.id)
        .collect();
    copies.sort_unstable();
    actions.extend(copies.into_iter().map(StateBasedAction::CopyCeasesToExist));
}

/// Check for +1/+1 and -1/-1 counter annihilation.
fn check_counter_annihilation(
    game: &GameState,
    candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    for &obj_id in candidates {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };

        let plus_counters = obj
            .counters
            .get(&CounterType::PlusOnePlusOne)
            .copied()
            .unwrap_or(0);
        let minus_counters = obj
            .counters
            .get(&CounterType::MinusOneMinusOne)
            .copied()
            .unwrap_or(0);

        if plus_counters > 0 && minus_counters > 0 {
            let count = plus_counters.min(minus_counters);
            actions.push(StateBasedAction::CountersAnnihilate {
                permanent: obj_id,
                count,
            });
        }
    }
}

/// Check the legend rule (no player can control two legendary permanents with the same name).
fn check_legend_rule_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    candidates: &[ObjectId],
    exemptions: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    if candidates.len() < 2 {
        return;
    }
    let mut controller_exemptions = Vec::new();
    for &obj_id in exemptions {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(object) = game.object(obj_id) else {
            continue;
        };
        let controller = game.controller_of(object);
        if let Some(abilities) = view.static_abilities_rc(obj_id) {
            for ability in abilities.iter().filter(|ability| {
                ability.is_active(game, obj_id)
                    && matches!(
                        ability.id(),
                        StaticAbilityId::LegendRuleDoesntApply
                            | StaticAbilityId::LegendRuleDoesntApplyToController
                            | StaticAbilityId::LegendRuleDoesntApplyToControllerTokens
                            | StaticAbilityId::LegendRuleDoesntApplyToMatching
                    )
            }) {
                let fallback =
                    if ability.id() == StaticAbilityId::LegendRuleDoesntApplyToControllerTokens {
                        let mut filter = crate::target::ObjectFilter::permanent();
                        filter.token = true;
                        filter
                    } else {
                        crate::target::ObjectFilter::permanent()
                    };
                // A cross-controller exemption covers every controller's
                // group; the others cover only the source controller's.
                let any_controller =
                    matches!(ability.id(), StaticAbilityId::LegendRuleDoesntApply | StaticAbilityId::LegendRuleDoesntApplyToMatching);
                controller_exemptions.push((
                    controller,
                    obj_id,
                    ability
                        .legend_rule_exemption_filter()
                        .cloned()
                        .unwrap_or(fallback),
                    any_controller,
                ));
            }
        }
    }

    // Group legendary permanents by current controller and current name. Copy effects and
    // other continuous effects can make an object legendary or change its name.
    // Groups preserve battlefield order: violation order feeds the decision-prompt
    // order, which must be identical on every peer for multiplayer replay.
    let mut by_player = std::collections::BTreeMap::<PlayerId, Vec<_>>::new();

    for &obj_id in candidates {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(chars) = view.calculated_characteristics_arc(obj_id) else {
            continue;
        };
        // A resolved rule modification ("The \"legend rule\" doesn't apply
        // to permanents you control this turn", Hall of Echoes).
        if game.effect_store.cant_effects.object_has_rule(
            obj_id,
            &ironsmith_core::ObjectRule::LegendRuleDoesntApply,
        ) {
            continue;
        }
        if controller_exemptions
            .iter()
            .any(|(controller, source, filter, any_controller)| {
                (*any_controller || *controller == chars.controller)
                    && game.object_is_within_range(*controller, obj_id, Some(*source))
                    && game.object(obj_id).is_some_and(|candidate| {
                        filter.matches(
                            candidate,
                            &game.filter_context_for(*controller, Some(*source)),
                            game,
                        )
                    })
            })
        {
            continue;
        }

        if chars.supertypes.contains(&Supertype::Legendary)
            && let Some(object) = game.object(obj_id)
        {
            let names = crate::filter::ObjectNames::layered(object, &chars, game);
            by_player.entry(chars.controller).or_default().push((obj_id, names.into()));
        }
    }
    let mut legends: Vec<_> = by_player.into_iter().flat_map(|(player, objects)| {
        crate::filter::name_groups::shared_groups(&objects, game).into_iter()
            .map(move |(name, members)| ((player, name), members))
    }).collect();

    // Simultaneous choices by different players happen in APNAP order (rule 101.4).
    let apnap = game.team_apnap_player_order();
    let apnap_position = |player: PlayerId| {
        apnap
            .iter()
            .position(|candidate| *candidate == player)
            .unwrap_or(usize::MAX)
    };
    legends.sort_by_key(|&((player, _), _)| apnap_position(player));

    // Find violations (more than one legendary with same name under same controller)
    for ((player, name), permanents) in legends {
        if permanents.len() > 1 {
            actions.push(StateBasedAction::LegendRuleViolation {
                player,
                name,
                permanents,
            });
        }
    }
}

/// Check the world rule (CR 704.5k).
///
/// `world_supertype_since` is calculated through layers. That makes a later
/// copy/type-changing effect newer than a printed World permanent and gives
/// every object affected by one simultaneous grant the same timestamp.
fn check_world_rule_with_view(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    candidates: &[ObjectId],
    actions: &mut Vec<StateBasedAction>,
) {
    let mut worlds = candidates
        .iter()
        .copied()
        .filter(|&id| !game.is_phased_out(id))
        .filter_map(|id| {
            let chars = view.calculated_characteristics_arc(id)?;
            chars.supertypes.contains(&Supertype::World).then_some((
                id,
                chars.world_supertype_since().unwrap_or(0),
                chars.controller,
            ))
        })
        .collect::<Vec<_>>();
    if worlds.len() < 2 {
        return;
    }

    worlds.sort_by_key(|&(id, timestamp, _)| (timestamp, id.0));
    let mut permanents: Vec<ObjectId> = if game.limited_range_of_influence().is_none() {
        let newest_timestamp = worlds
            .last()
            .map(|(_, timestamp, _)| *timestamp)
            .unwrap_or(0);
        let newest_count = worlds
            .iter()
            .filter(|(_, timestamp, _)| *timestamp == newest_timestamp)
            .count();
        if newest_count == 1 {
            worlds
                .iter()
                .filter_map(|(id, timestamp, _)| (*timestamp != newest_timestamp).then_some(*id))
                .collect()
        } else {
            worlds.iter().map(|(id, _, _)| *id).collect()
        }
    } else {
        // CR 801.12 applies the world rule to each permanent only when another
        // World is in its controller's (potentially asymmetric) range.
        worlds
            .iter()
            .filter_map(|&(world, timestamp, controller)| {
                let local = worlds
                    .iter()
                    .filter(|&&(candidate, _, _)| {
                        candidate == world
                            || game.object_is_within_range(controller, candidate, None)
                    })
                    .collect::<Vec<_>>();
                if local.len() < 2 {
                    return None;
                }
                let newest_timestamp = local
                    .iter()
                    .map(|(_, timestamp, _)| *timestamp)
                    .max()
                    .unwrap_or(timestamp);
                let newest_count = local
                    .iter()
                    .filter(|(_, candidate_timestamp, _)| *candidate_timestamp == newest_timestamp)
                    .count();
                (timestamp != newest_timestamp || newest_count > 1).then_some(world)
            })
            .collect()
    };
    permanents.sort_by_key(|id| id.0);
    permanents.dedup();
    if permanents.is_empty() {
        return;
    }
    actions.push(StateBasedAction::WorldRuleViolation { permanents });
}

/// Apply state-based actions to the game state.
///
/// Returns true if any state-based actions were applied.
/// Should be called repeatedly until it returns false.
///
/// Per MTG Rule 704.8: "If a state-based action results in a permanent leaving the
/// battlefield at the same time other state-based actions were performed, that
/// permanent's last known information is derived from the game state before any
/// of those state-based actions were performed."
///
/// To implement this correctly, we pre-capture snapshots for all dying creatures
/// BEFORE any of them are moved to the graveyard. This ensures that if creature A
/// gives +1/+1 to creature B, and both die simultaneously, B's snapshot correctly
/// includes A's buff.
///
/// Note: Legend rule violations are skipped by this function. Use
/// `get_legend_rule_decisions()` and `apply_legend_rule_choice()` to handle
/// those interactively.
///
/// Note: This version uses the CLI decision maker for any interactive choices
/// that arise while applying SBAs.
pub fn apply_state_based_actions(
    game: &mut GameState,
) -> Result<bool, crate::effects::ExecutionError> {
    let mut auto_dm = crate::decision::CliDecisionMaker;
    apply_state_based_actions_with(game, &mut auto_dm)
}

/// Apply all pending state-based actions with a decision maker for replacement effects.
///
/// This version allows the decision maker to choose between multiple applicable
/// replacement effects during zone changes (e.g., choosing between Yawgmoth's Will
/// and another effect that wants to replace going to graveyard).
///
/// Note: Legend rule violations are skipped by this function. Use
/// `get_legend_rule_decisions()` and `apply_legend_rule_choice()` to handle
/// those interactively.
pub fn apply_state_based_actions_with(
    game: &mut GameState,
    decision_maker: &mut dyn crate::decision::DecisionMaker,
) -> Result<bool, crate::effects::ExecutionError> {
    game.refresh_continuous_state()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    let all_effects = crate::static_ability_processor::get_all_continuous_effects(game);
    let actions = check_state_based_actions_with_effects(game, &all_effects);
    apply_state_based_actions_from_actions_with(game, actions, &all_effects, decision_maker)
}

pub(crate) fn apply_state_based_actions_from_actions_with(
    game: &mut GameState,
    actions: Vec<StateBasedAction>,
    all_effects: &[crate::continuous::ContinuousEffect],
    decision_maker: &mut dyn crate::decision::DecisionMaker,
) -> Result<bool, crate::effects::ExecutionError> {
    let checkpoint = game.clone();
    let applied =
        prepare_and_apply_state_based_actions(game, actions, all_effects, decision_maker, &[]);
    if applied.is_err() || decision_maker.awaiting_choice() {
        *game = checkpoint;
    }
    if decision_maker.awaiting_choice() {
        return applied.map(|_| false);
    }
    applied
}

fn prepare_and_apply_state_based_actions(
    game: &mut GameState,
    actions: Vec<StateBasedAction>,
    all_effects: &[crate::continuous::ContinuousEffect],
    decision_maker: &mut dyn crate::decision::DecisionMaker,
    legend_keeps: &[(ObjectId, Vec<ObjectId>)],
) -> Result<bool, crate::effects::ExecutionError> {
    if decision_maker.awaiting_choice() {
        return Ok(false);
    }
    game.clear_empty_library_draw_attempts_since_sba();
    if actions.is_empty() && legend_keeps.is_empty() {
        return Ok(false);
    }

    let mut legend_plans = Vec::new();
    for (keep, group) in legend_keeps {
        legend_plans.extend(legend_zone_plans(game, *keep, group)?);
    }
    if legend_keeps.len() > 1 {
        let mut moving = std::collections::HashSet::new();
        legend_plans.retain(|(id, _, _)| moving.insert(*id));
    }
    let lookback = game.try_trigger_source_lookback_snapshots()?;
    let mut simultaneous_zone_changes: HashMap<ObjectId, Zone> = HashMap::new();
    for action in &actions {
        match action {
            StateBasedAction::ObjectDies(object)
            | StateBasedAction::PlaneswalkerDies(object)
            | StateBasedAction::BattleDies(object)
            | StateBasedAction::AuraFallsOff(object)
            | StateBasedAction::SagaSacrifice(object) => {
                simultaneous_zone_changes.insert(*object, Zone::Graveyard);
            }
            StateBasedAction::WorldRuleViolation { permanents } => {
                simultaneous_zone_changes.extend(
                    permanents
                        .iter()
                        .copied()
                        .map(|object| (object, Zone::Graveyard)),
                );
            }
            _ => {}
        }
    }

    simultaneous_zone_changes.extend(legend_plans.iter().map(|(id, _, _)| (*id, Zone::Graveyard)));

    // Per Rule 704.8, pre-capture snapshots for all dying creatures BEFORE
    // any state-based actions are applied. This ensures LKI is derived from
    // the game state before any SBAs were performed.
    // One layer batch answers every permanent; a capture per permanent ran
    // that same whole-board pass once for each of them.
    let batch_ids: Vec<ObjectId> = game
        .battlefield
        .iter()
        .copied()
        .filter(|id| {
            game.object(*id).is_some()
                && !game.is_phased_out(*id)
                && game.characteristicless_face_down_characteristics(*id).is_none()
                && !crate::continuous::characteristics_calculation_in_progress(game, *id)
        })
        .collect();
    let mut batch = if batch_ids.len() > 1
        && game.cached_characteristics_for_effects(batch_ids[0], all_effects).is_none()
    {
        game.calculated_characteristics_batch_with_effects(&batch_ids, all_effects)
    } else {
        HashMap::new()
    };
    let pre_captured_snapshots: HashMap<ObjectId, ObjectSnapshot> = game
        .battlefield
        .iter()
        .filter_map(|id| {
            game.object(*id).map(|object| {
                match batch.remove(id) {
                    Some(calculated) => ObjectSnapshot::try_from_object_with_known_characteristics_and_effects(
                        object,
                        game,
                        Some(&calculated),
                        all_effects,
                    ),
                    None => ObjectSnapshot::try_from_object_with_calculated_characteristics_and_effects(
                        object,
                        game,
                        all_effects,
                    ),
                }
                .map(|snapshot| (*id, snapshot))
            })
        })
        .collect::<Result<_, crate::effects::ExecutionError>>()?;
    let damage_destroyed_object_ids: HashSet<ObjectId> = {
        let view = crate::derived_view::DerivedGameView::from_effects(game, all_effects.to_vec());
        actions
            .iter()
            .filter_map(|action| match action {
                StateBasedAction::ObjectDies(obj_id) => Some(*obj_id),
                _ => None,
            })
            .filter(|&obj_id| is_damage_based_creature_death_sba(game, &view, obj_id))
            .collect()
    };

    // All decisions about whether these permanents can be destroyed use the
    // same pre-SBA battlefield, even if another dying permanent removes or
    // grants indestructible (CR 704.3).
    let before_destruction = (!damage_destroyed_object_ids.is_empty()).then(|| game.clone());
    let mut any_applied = !legend_plans.is_empty();
    let mut processed_player_losses = HashSet::new();
    // CR 704.3 / 800.4a: every SBA of one check happens at once, and a losing
    // player's objects leave the game only after that event. Perform the
    // permanent SBAs first so the loser's creatures still die (and a stolen
    // one still reaches its owner's graveyard) before the departure sweep.
    let (player_losses, other_actions): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .partition(|action| matches!(action, StateBasedAction::PlayerLoses { .. }));
    // CR 704.3 / 614: a loss replacement (Exquisite Archangel) applies if its
    // source is on the battlefield when the check begins, even when that
    // source dies in the same check. Apply loss replacements first, while
    // every object is still in place, and commit unreplaced losses after the
    // check's other actions.
    // Prepare all would-remove events in the original SBA world, while their
    // replacement sources and the affected incarnations are still present.
    let mut counter_requests = Vec::new();
    for action in &other_actions {
        match action {
            StateBasedAction::CountersAnnihilate { permanent, count } => {
                for kind in [CounterType::PlusOnePlusOne, CounterType::MinusOneMinusOne] {
                    counter_requests.push((*permanent, kind, *count));
                }
            }
            StateBasedAction::CountersExceedMaximum {
                permanent,
                counter_type,
                count,
            } => {
                counter_requests.push((*permanent, *counter_type, *count));
            }
            _ => {}
        }
    }
    let controller = game.turn.active_player;
    let mut prepared_counters = Vec::new();
    {
        let mut ctx =
            crate::effects::ExecutionContext::new(ObjectId(0), controller, &mut *decision_maker)
                .with_cause(crate::events::cause::EventCause::from_sba());
        for (object, kind, count) in counter_requests {
            let event = crate::events::Event::remove_counters(object, kind, count)
                .with_provenance(ctx.provenance);
            prepared_counters.push(crate::effects::counters::prepare_game_rule_counter_removal(
                game, &mut ctx, event,
            )?);
            if ctx.decision_maker.awaiting_choice() {
                return Ok(false);
            }
        }
    }
    let mut loss_receipts = Vec::new();
    for action in &player_losses {
        let StateBasedAction::PlayerLoses { player, .. } = action else {
            continue;
        };
        if !processed_player_losses.insert(*player) {
            continue;
        }
        let Some(receipt) =
            crate::events::processing::process_player_loss_replacements_before_commit(
                game,
                *player,
                decision_maker,
                &simultaneous_zone_changes,
            )?
        else {
            return Ok(false);
        };
        loss_receipts.push(receipt);
        if decision_maker.awaiting_choice() {
            return Ok(false);
        }
        any_applied = true;
    }
    // Select every loss replacement in the original loss world, then commit
    // their programmes before preparing departures, as in the native SBA order.
    {
        let mut ctx =
            crate::effects::ExecutionContext::new(ObjectId(0), controller, &mut *decision_maker)
                .with_cause(crate::events::cause::EventCause::from_sba());
        crate::events::processing::commit_player_loss_replacement_originals(
            game,
            &mut ctx,
            &mut loss_receipts,
        )?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(false);
        }
    }
    let mut zone_plans = legend_plans.clone();
    for action in &other_actions {
        let ids = match action {
            StateBasedAction::ObjectDies(id) if !damage_destroyed_object_ids.contains(id) => {
                vec![*id]
            }
            StateBasedAction::PlaneswalkerDies(id)
            | StateBasedAction::BattleDies(id)
            | StateBasedAction::AuraFallsOff(id) => vec![*id],
            StateBasedAction::SagaSacrifice(id)
                if game.battlefield.contains(id)
                    && game.can_be_sacrificed_with_cause(
                        *id,
                        &crate::events::cause::EventCause::from_sba(),
                    ) =>
            {
                vec![*id]
            }
            StateBasedAction::WorldRuleViolation { permanents } => permanents.clone(),
            _ => Vec::new(),
        };
        zone_plans.extend(ids.into_iter().map(|id| {
            (
                id,
                crate::events::cause::EventCause::from_sba(),
                pre_captured_snapshots.get(&id).cloned(),
            )
        }));
    }
    let mut prepared_zones = prepare_sba_zone_plans(game, zone_plans, decision_maker, &lookback)?;
    if decision_maker.awaiting_choice() {
        return Ok(false);
    }
    // Counter originals precede departures so simultaneous removals have
    // receipts even when the affected permanent leaves in this same check.
    // Dying objects' LKI remains the pre-captured, pre-SBA snapshot above.
    let mut counter_receipts = Vec::new();
    {
        let mut ctx =
            crate::effects::ExecutionContext::new(ObjectId(0), controller, &mut *decision_maker)
                .with_cause(crate::events::cause::EventCause::from_sba());
        for prepared in prepared_counters {
            counter_receipts.push(
                crate::effects::counters::commit_prepared_counter_removal_original_with_outputs(
                    game, &mut ctx, prepared,
                )?,
            );
            if ctx.decision_maker.awaiting_choice() {
                return Ok(false);
            }
        }
    }
    let mut committed_zones = Vec::new();
    let mut destroy_receipts = Vec::new();
    // Damage destructions commit one at a time; replacement sources dying in
    // this same check still apply to the others (CR 704.3, 614.1).
    let pinned_replacements = game
        .begin_simultaneous_replacement_pins()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    let order = crate::effects::zones::GraveyardOrderBatch::begin(game, simultaneous_zone_changes.len() > 1);
    let committed = (|| -> Result<bool, crate::effects::ExecutionError> {
        for (id, _, _) in &legend_plans {
            commit_sba_zone(
                game,
                *id,
                &mut prepared_zones,
                &mut committed_zones,
                decision_maker,
            )?;
            if decision_maker.awaiting_choice() {
                return Ok(false);
            }
        }
        for action in other_actions {
            // Skip legend rule - it requires player choice
            if matches!(action, StateBasedAction::LegendRuleViolation { .. }) {
                continue;
            }
            // CR 704.7: one replacement effect replaces every simultaneous SBA
            // that would make the same player lose. Collapse all loss reasons for
            // that player into one replaceable game-loss event.
            if let StateBasedAction::PlayerLoses { player, .. } = &action
                && !processed_player_losses.insert(*player)
            {
                continue;
            }
            apply_single_sba_with_snapshots(
                game,
                action,
                &pre_captured_snapshots,
                &lookback,
                &damage_destroyed_object_ids,
                before_destruction.as_ref(),
                &simultaneous_zone_changes,
                decision_maker,
                &mut prepared_zones,
                &mut committed_zones,
                &mut destroy_receipts,
            )?;
            if decision_maker.awaiting_choice() {
                return Ok(false);
            }
            any_applied = true;
        }
        Ok(true)
    })();
    game.end_simultaneous_replacement_pins(pinned_replacements)
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    order.finish(game, decision_maker, None, matches!(committed, Ok(true)));
    if !committed? || decision_maker.awaiting_choice() {
        return Ok(false);
    }
    // CR 401.4. Replacement effects can put multiple dying permanents
    // onto the same library. Order only the arriving cards, in private,
    // before any follow-up instruction can inspect the library.
    if simultaneous_zone_changes.len() > 1 {
        let arrivals: std::collections::HashSet<_> = simultaneous_zone_changes.keys()
            .flat_map(|id| game.zone_change_result_ids(*id).iter().copied())
            .filter(|id| game.object(*id).is_some_and(|object| object.zone == Zone::Library))
            .collect();
        if arrivals.len() > 1 {
            for owner in game.team_apnap_player_order() {
                let Some(player) = game.player(owner) else { continue };
                let mut library = player.library.to_vec();
                let top = library.iter().rev().take_while(|id| arrivals.contains(*id))
                    .copied().collect::<Vec<_>>();
                if top.len() < 2 { continue; }
                let mut ctx = crate::effects::ExecutionContext::new(top[0], owner, decision_maker);
                let ordered = crate::effects::cards::order_library_cards_top_to_bottom(
                    game, &mut ctx, owner, "Order cards on top of your library", &top,
                );
                if decision_maker.awaiting_choice() { return Ok(false); }
                library.truncate(library.len() - top.len());
                library.extend(ordered.into_iter().rev());
                game.set_player_library_order_with_audit(owner, library, "simultaneous top placements");
            }
        }
    }
    crate::events::processing::commit_player_loss_receipts(game, &mut loss_receipts)?;
    let sibling_additions = committed_zones
        .iter()
        .any(|(_, receipt)| !receipt.programs.is_empty())
        || destroy_receipts
            .iter()
            .any(|receipt| receipt.has_deferred_programs())
        || loss_receipts
            .iter()
            .any(|receipt| receipt.has_deferred_programs());
    // Freeze both event families before any addition can move another arrival.
    let zone_originals_have_work = !prepared_zones.draws.draws.0.is_empty();
    let controller = game.turn.active_player;
    let mut ctx = crate::effects::ExecutionContext::new(ObjectId(0), controller, decision_maker)
        .with_cause(crate::events::cause::EventCause::from_sba());
    let (mut zone_original, mut zone_completion) = prepared_zones.draws.finish_original(
        crate::effect::EffectOutcome::resolved(),
        committed_zones,
        &ctx,
    );
    crate::effects::SimultaneousEffectCompletion::freeze(zone_completion.as_mut(), game)?;
    let frozen_destroy = crate::events::processing::freeze_destroy_receipts(game, &ctx, destroy_receipts);
    crate::effects::SimultaneousEffectCompletion::observe_original(
        zone_completion.as_mut(),
        game,
        &mut ctx,
        &mut zone_original,
    )?;
    if zone_originals_have_work {
        // Retain counter qualification before a sibling replacement tail changes sources.
        crate::effects::capture_triggers_before_added_program(
            game,
            &mut ctx,
            None,
            counter_receipts
                .iter_mut()
                .flat_map(|receipt| receipt.outcome.outcome.events.iter_mut()),
        )?;
        for receipt in &mut counter_receipts {
            receipt.outcome.synchronize_observations();
        }
    }
    let mut completed_zones =
        zone_completion.complete_original_with_outputs(game, &mut ctx, zone_original)?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(false);
    }
    let counter_outcomes =
        crate::effects::composition::execute_simultaneous_originals_with_outputs(
            game,
            &mut ctx,
            false,
            |_, _| Ok(counter_receipts),
            |game, ctx, receipts| {
                if !sibling_additions && !zone_originals_have_work {
                    return Ok(crate::effects::composition::OriginalTriggerObservation::Capture);
                }
                // Counter originals must be observed before any sibling's added
                // program, even when no counter removal has its own continuation.
                crate::effects::capture_triggers_before_added_program(
                    game,
                    ctx,
                    None,
                    receipts
                        .iter_mut()
                        .flat_map(|receipt| receipt.outcome.outcome.events.iter_mut()),
                )?;
                Ok(crate::effects::composition::OriginalTriggerObservation::OwnerPublished)
            },
        )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(false);
    }
    // Carry the actual original packets through each completion owner. Scalar
    // projection belongs at the native publication boundary, after additions.
    let outcome = crate::events::processing::finish_destroy_receipts_frozen_with_outputs(
        game,
        &mut ctx,
        crate::effects::CompletedEffectOutputs::with_primary_result(
            crate::effect::EffectOutcome::resolved(),
            counter_outcomes
                .into_iter()
                .chain(std::iter::once(completed_zones.outputs)),
        ),
        frozen_destroy,
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(false);
    }
    completed_zones.outputs = outcome;
    let outcome = completed_zones.complete_added_programs_with_outputs(game, &mut ctx)?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(false);
    }
    let outputs = crate::events::processing::finish_player_loss_receipts_with_outputs(
        game,
        &mut ctx,
        outcome,
        loss_receipts,
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(false);
    }
    let mut outcome = outputs.into_outcome();
    crate::effects::retain_unmatched_outcome_events(game, &mut outcome.events);
    for event in outcome.events {
        game.queue_trigger_event(event.provenance(), event);
    }
    Ok(any_applied)
}

/// Apply one state-based-action check as a single simultaneous event
/// (CR 704.3): the chosen legend-rule removals and every other action found
/// by the same check are performed together, all looking back at the same
/// pre-batch trigger sources (CR 603.10a). A legend put into the graveyard by
/// the legend rule still sees a creature dying from lethal damage in that
/// batch, and a creature kept alive only by a leaving legend's anthem isn't
/// killed until the next check.
pub(crate) fn apply_state_based_actions_with_legend_choices(
    game: &mut GameState,
    actions: Vec<StateBasedAction>,
    legend_keeps: &[(ObjectId, Vec<ObjectId>)],
    all_effects: &[crate::continuous::ContinuousEffect],
    dm: &mut dyn crate::decision::DecisionMaker,
) -> Result<bool, crate::effects::ExecutionError> {
    if dm.awaiting_choice() {
        return Ok(false);
    }
    let checkpoint = game.clone();
    let lookback = game.try_trigger_source_lookback_snapshots()?;
    game.set_simultaneous_event_lookback(Some(lookback));
    let result =
        prepare_and_apply_state_based_actions(game, actions, all_effects, dm, legend_keeps);
    if result.is_err() || dm.awaiting_choice() {
        *game = checkpoint;
    }
    if dm.awaiting_choice() {
        return result.map(|_| false);
    }
    let applied = result?;
    game.set_simultaneous_event_lookback(None);
    Ok(applied)
}

/// Get legend rule violations that require player decisions.
///
/// Returns a list of (player, spec) tuples for legend rule violations.
pub fn get_legend_rule_specs(
    game: &GameState,
) -> Vec<(
    crate::ids::PlayerId,
    crate::decisions::specs::LegendRuleSpec,
)> {
    let actions = check_state_based_actions(game);
    legend_rule_specs_from_actions(&actions)
}

pub(crate) fn legend_rule_specs_from_actions(
    actions: &[StateBasedAction],
) -> Vec<(
    crate::ids::PlayerId,
    crate::decisions::specs::LegendRuleSpec,
)> {
    use crate::decisions::specs::LegendRuleSpec;

    let mut specs = Vec::new();

    for action in actions {
        if let StateBasedAction::LegendRuleViolation {
            player,
            name,
            permanents,
        } = action
        {
            specs.push((
                *player,
                LegendRuleSpec::new(name.clone(), permanents.clone()),
            ));
        }
    }

    specs
}

/// Apply the legend rule with a specific choice of which permanent to keep.
///
/// All other legends with the same name controlled by the same player
/// are put into the graveyard.
pub fn apply_legend_rule_choice(
    game: &mut GameState,
    keep: ObjectId,
) -> Result<(), crate::effects::ExecutionError> {
    let candidates = get_legend_rule_specs(game).into_iter()
        .flat_map(|(_, spec)| spec.legends.contains(&keep).then_some(spec.legends))
        .flatten().collect::<Vec<_>>();

    apply_legend_rule_choice_from_group(game, keep, &candidates)
}

/// Apply one already-identified legend-rule violation.
///
/// The candidate order comes from the SBA scan and is kept stable for replay.
/// Every candidate is revalidated against one pre-move derived view so a stale
/// decision cannot move an unrelated permanent.
pub fn apply_legend_rule_choice_from_group(
    game: &mut GameState,
    keep: ObjectId,
    candidates: &[ObjectId],
) -> Result<(), crate::effects::ExecutionError> {
    let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
    apply_legend_rule_choice_from_group_with_decision_maker(
        game,
        keep,
        candidates,
        &mut decision_maker,
    )
}

/// [`apply_legend_rule_choice_from_group`] with the decision maker that answers
/// choices among zone-change replacement effects for the removed legends.
pub fn apply_legend_rule_choice_from_group_with_decision_maker(
    game: &mut GameState,
    keep: ObjectId,
    candidates: &[ObjectId],
    dm: &mut dyn crate::decision::DecisionMaker,
) -> Result<(), crate::effects::ExecutionError> {
    if dm.awaiting_choice() {
        return Ok(());
    }
    let checkpoint = game.clone();
    let result = (|| {
        let plans = legend_zone_plans(game, keep, candidates)?;
        let ids = plans.iter().map(|(id, _, _)| *id).collect::<Vec<_>>();
        let lookback = game.try_trigger_source_lookback_snapshots()?;
        let mut prepared = prepare_sba_zone_plans(game, plans, dm, &lookback)?;
        if dm.awaiting_choice() {
            return Ok(());
        }
        let mut committed = Vec::new();
        for id in ids {
            commit_sba_zone(game, id, &mut prepared, &mut committed, dm)?;
            if dm.awaiting_choice() {
                return Ok(());
            }
        }
        finish_sba_zone_receipts(game, committed, prepared.draws, dm)
    })();
    if result.is_err() || dm.awaiting_choice() {
        *game = checkpoint;
    }
    result
}

type SbaPreparedZone =
    crate::events::processing::PreparedEventOutcome<crate::events::processing::PreparedZoneChange>;
#[derive(Default)]
struct SbaPreparedZones {
    proposals: HashMap<ObjectId, SbaPreparedZone>,
    draws: crate::effects::zones::ZoneInstructionDraws,
}

type SbaCommittedZone = (
    ObjectId,
    crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
);
type SbaZonePlan = (
    ObjectId,
    crate::events::cause::EventCause,
    Option<ObjectSnapshot>,
);

fn legend_zone_plans(
    game: &GameState,
    keep: ObjectId,
    candidates: &[ObjectId],
) -> Result<Vec<SbaZonePlan>, crate::effects::ExecutionError> {
    if !candidates.contains(&keep) {
        return Ok(Vec::new());
    }
    let view = crate::derived_view::DerivedGameView::new(game);
    let Some(chars) = view.calculated_characteristics(keep) else {
        return Ok(Vec::new());
    };
    chars
        .validate_numeric_range()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    if !chars.supertypes.contains(&Supertype::Legendary) {
        return Ok(Vec::new());
    }
    let Some(kept_object) = game.object(keep) else { return Ok(Vec::new()); };
    let kept_names = crate::filter::ObjectNames::layered(kept_object, &chars, game);
    let mut seen = HashSet::new();
    let mut plans = Vec::new();
    for id in candidates
        .iter()
        .copied()
        .filter(|id| *id != keep && seen.insert(*id))
    {
        let Some(candidate) = view.calculated_characteristics(id) else {
            continue;
        };
        candidate
            .validate_numeric_range()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let Some(object) = game.object(id) else {
            continue;
        };
        if candidate.controller != chars.controller
            || !candidate.supertypes.contains(&Supertype::Legendary)
            || !kept_names.shares(crate::filter::ObjectNames::layered(object, &candidate, game), game)
        {
            continue;
        }
        plans.push((
            id,
            crate::events::cause::EventCause::from_legend_rule(chars.controller),
            Some(ObjectSnapshot::try_from_object_with_known_characteristics(
                object,
                game,
                Some(&candidate),
            )?),
        ));
    }
    Ok(plans)
}

fn prepare_sba_zone_plans(
    game: &mut GameState,
    plans: Vec<SbaZonePlan>,
    dm: &mut dyn crate::decision::DecisionMaker,
    lookback: &[ObjectSnapshot],
) -> Result<SbaPreparedZones, crate::effects::ExecutionError> {
    let mut prepared = SbaPreparedZones::default();
    for (id, cause, snapshot) in plans {
        if prepared.proposals.contains_key(&id) {
            continue;
        }
        let start = prepared.draws.draws.0.len();
        let receipt = crate::events::processing::prepare_zone_change_scoped_with_draws(
            game,
            id,
            Zone::Battlefield,
            Zone::Graveyard,
            cause,
            dm,
            &[],
            snapshot,
            None,
            Vec::new(),
            Some(lookback),
            Some(&mut prepared.draws.draws),
        )?;
        if dm.awaiting_choice() {
            return Ok(SbaPreparedZones::default());
        }
        prepared.draws.record(id, start);
        prepared.proposals.insert(id, receipt);
    }
    Ok(prepared)
}

fn commit_sba_zone(
    game: &mut GameState,
    id: ObjectId,
    prepared: &mut SbaPreparedZones,
    committed: &mut Vec<SbaCommittedZone>,
    dm: &mut dyn crate::decision::DecisionMaker,
) -> Result<bool, crate::effects::ExecutionError> {
    let Some(proposal) = prepared.proposals.remove(&id) else {
        return Ok(false);
    };
    prepared.draws.commit_pending_replacement(game, id, dm)?;
    if dm.awaiting_choice() {
        return Ok(false);
    }
    // A prior action's replacement can already have removed this identity.
    // Its later SBA has no original battlefield departure left to commit.
    // Retain captured replacement instructions for the owner's finish phase.
    if matches!(
        &proposal.original,
        crate::events::processing::EventOutcome::Proceed(_)
    ) && !game
        .object(id)
        .is_some_and(|object| object.zone == Zone::Battlefield)
    {
        committed.push((
            id,
            crate::events::processing::PreparedEventOutcome {
                original: crate::events::processing::EventOutcome::NotApplicable,
                programs: proposal.programs,
            },
        ));
        return Ok(false);
    }
    let receipt = crate::effects::zones::commit_zone_change_proposal(game, id, proposal, dm)?;
    if dm.awaiting_choice() {
        return Ok(false);
    }
    let performed = matches!(&receipt.original, crate::events::processing::EventOutcome::Proceed(change) if !change.new_object_ids.is_empty());
    committed.push((id, receipt));
    Ok(performed)
}

fn finish_sba_zone_receipts(
    game: &mut GameState,
    receipts: Vec<SbaCommittedZone>,
    draws: crate::effects::zones::ZoneInstructionDraws,
    dm: &mut dyn crate::decision::DecisionMaker,
) -> Result<(), crate::effects::ExecutionError> {
    let controller = game.turn.active_player;
    let mut ctx = crate::effects::ExecutionContext::new(ObjectId(0), controller, dm)
        .with_cause(crate::events::cause::EventCause::from_sba());
    let original = draws.finish(crate::effect::EffectOutcome::resolved(), receipts, &ctx);
    let mut outcome = crate::effects::composition::complete_standalone_original_with_outputs(
        game, &mut ctx, original,
    )?
    .into_outcome();
    if ctx.decision_maker.awaiting_choice() {
        return Ok(());
    }
    crate::effects::retain_unmatched_outcome_events(game, &mut outcome.events);
    for event in outcome.events {
        game.queue_trigger_event(event.provenance(), event);
    }
    Ok(())
}

/// Commit one already-collected CR 704.5u assignment batch atomically.
///
/// Revalidating the whole candidate vector before the first write prevents a
/// stale asynchronous answer from partially designating a changed battlefield.
pub(crate) fn apply_sector_designation_choices_from_group(
    game: &mut GameState,
    source: ObjectId,
    creatures: &[(PlayerId, ObjectId)],
    choices: &[crate::marker::SectorDesignation],
) -> bool {
    if creatures.is_empty() || creatures.len() != choices.len() {
        return false;
    }
    let current = check_state_based_actions(game);
    let still_current = current.iter().any(|action| {
        matches!(
            action,
            StateBasedAction::SectorDesignationChoices {
                source: current_source,
                creatures: current_creatures,
            } if *current_source == source && current_creatures == creatures
        )
    });
    if !still_current {
        return false;
    }

    for (&(_, creature), &sector) in creatures.iter().zip(choices) {
        game.set_sector_designation(creature, sector);
    }
    true
}

/// Apply a single state-based action with pre-captured snapshots.
///
/// Per Rule 704.8, creature death snapshots must be captured BEFORE any SBAs are applied.
/// The `pre_captured_snapshots` map contains these pre-captured snapshots.
fn apply_single_sba_with_snapshots(
    game: &mut GameState,
    action: StateBasedAction,
    pre_captured_snapshots: &std::collections::HashMap<ObjectId, ObjectSnapshot>,
    lookback: &[ObjectSnapshot],
    damage_destroyed_object_ids: &HashSet<ObjectId>,
    before_destruction: Option<&GameState>,
    simultaneous_zone_changes: &HashMap<ObjectId, Zone>,
    decision_maker: &mut dyn crate::decision::DecisionMaker,
    prepared_zones: &mut SbaPreparedZones,
    committed_zones: &mut Vec<SbaCommittedZone>,
    destroy_receipts: &mut Vec<crate::events::processing::DestroyExecutionReceipt>,
) -> Result<(), crate::effects::ExecutionError> {
    match action {
        StateBasedAction::ObjectDies(obj_id) => {
            // Determine if this is from destruction (lethal damage or deathtouch)
            // or from 0 toughness.
            // Per MTG rules:
            // - Rule 704.5f: 0 toughness -> put into graveyard directly, regeneration can't help
            // - Rules 704.5g-h: lethal damage or deathtouch damage -> destroyed,
            //   regeneration CAN replace this
            let is_destroyed_by_damage_sba = damage_destroyed_object_ids.contains(&obj_id);

            if is_destroyed_by_damage_sba {
                // Damage-based SBAs are destruction, so process through the event
                // system to allow replacement effects like regeneration.
                let controller = pre_captured_snapshots
                    .get(&obj_id)
                    .map(|snapshot| snapshot.controller)
                    .unwrap_or(game.turn.active_player);
                let mut ctx =
                    crate::effects::ExecutionContext::new(obj_id, controller, decision_maker)
                        .with_cause(crate::events::cause::EventCause::from_sba());
                if let Some(receipt) = crate::events::processing::process_destroy_scoped_with_batch(
                    game,
                    obj_id,
                    None,
                    &mut ctx,
                    pre_captured_snapshots.get(&obj_id).cloned(),
                    before_destruction,
                )? {
                    destroy_receipts.push(receipt);
                }
            } else {
                commit_sba_zone(
                    game,
                    obj_id,
                    prepared_zones,
                    committed_zones,
                    decision_maker,
                )?;
            }
        }

        StateBasedAction::PlaneswalkerDies(obj_id) => {
            commit_sba_zone(
                game,
                obj_id,
                prepared_zones,
                committed_zones,
                decision_maker,
            )?;
        }

        StateBasedAction::BattleDies(obj_id) => {
            commit_sba_zone(
                game,
                obj_id,
                prepared_zones,
                committed_zones,
                decision_maker,
            )?;
        }

        StateBasedAction::PlaneswalkFromPhenomenon(source) => {
            if let Some(controller) = game
                .planar_controller_of_face(source)
                .or_else(|| game.planar_controller())
            {
                let mut ctx =
                    crate::effects::ExecutionContext::new(source, controller, decision_maker);
                let effect = crate::effect::Effect::emit_keyword_action(
                    crate::events::KeywordActionKind::Planeswalk,
                    1,
                );
                crate::effects::execute_effect(game, &effect, &mut ctx)?;
            }
        }

        StateBasedAction::RecycleScheme(source) => {
            let _ = game.turn_face_up_scheme_down(source);
        }

        StateBasedAction::BattleProtectorChoice(obj_id) => {
            game.choose_battle_protector(obj_id, decision_maker);
        }

        StateBasedAction::PlayerLoses { player, reason: _ } => {
            crate::events::processing::process_player_loss_with_simultaneous_zone_changes(
                game,
                player,
                decision_maker,
                simultaneous_zone_changes,
            )?;
        }

        StateBasedAction::StartEngines { player } => {
            game.start_engines(player);
        }

        StateBasedAction::ClearSectorDesignations => {
            game.clear_sector_designations();
        }

        StateBasedAction::SectorDesignationChoices { source, creatures } => {
            let options = crate::marker::SectorDesignation::ALL
                .into_iter()
                .enumerate()
                .map(|(index, sector)| {
                    crate::decisions::context::SelectableOption::new(index, sector.description())
                })
                .collect::<Vec<_>>();
            let mut choices = Vec::with_capacity(creatures.len());
            for &(player, creature) in &creatures {
                let name = game
                    .object(creature)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| "this creature".to_string());
                let context = crate::decisions::context::SelectOptionsContext::new(
                    player,
                    Some(source),
                    format!("Choose a sector for {name}"),
                    options.clone(),
                    1,
                    1,
                );
                let index = decision_maker
                    .decide_options(game, &context)
                    .first()
                    .copied()
                    .unwrap_or(0);
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                choices.push(
                    crate::marker::SectorDesignation::from_option_index(index)
                        .unwrap_or(crate::marker::SectorDesignation::Alpha),
                );
            }
            apply_sector_designation_choices_from_group(game, source, &creatures, &choices);
        }

        StateBasedAction::SoulbondUnpairs(obj_id) => {
            game.clear_soulbond_pair(obj_id);
        }

        StateBasedAction::LegendRuleViolation {
            player,
            name: _,
            permanents,
        } => {
            // In a full implementation, the player would choose which to keep
            // For now, keep the first one; the rest go through the same
            // replacement-aware legend-rule path (CR 704.5j, 614.6).
            let _ = player;
            if let Some(&keep) = permanents.first() {
                let plans = legend_zone_plans(game, keep, &permanents)?;
                let ids = plans.iter().map(|(id, _, _)| *id).collect::<Vec<_>>();
                let lookback = game.try_trigger_source_lookback_snapshots()?;
                let mut prepared = prepare_sba_zone_plans(game, plans, decision_maker, &lookback)?;
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                for id in ids {
                    commit_sba_zone(game, id, &mut prepared, committed_zones, decision_maker)?;
                    if decision_maker.awaiting_choice() {
                        return Ok(());
                    }
                }
                prepared_zones
                    .draws
                    .append_committed_originals(prepared.draws)?;
            }
        }

        StateBasedAction::WorldRuleViolation { permanents } => {
            for id in permanents {
                commit_sba_zone(game, id, prepared_zones, committed_zones, decision_maker)?;
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
            }
        }

        StateBasedAction::AuraFallsOff(obj_id) => {
            commit_sba_zone(
                game,
                obj_id,
                prepared_zones,
                committed_zones,
                decision_maker,
            )?;
        }

        StateBasedAction::AttachmentBecomesUnattached(obj_id) => {
            game.detach_object_from_current_target(obj_id);
        }

        StateBasedAction::BestowBecomesCreature(obj_id) => {
            game.detach_object_from_current_target(obj_id);
            if let Some(obj) = game.object_mut(obj_id) {
                obj.end_bestow_cast_overlay();
            }
        }

        StateBasedAction::CountersAnnihilate { .. }
        | StateBasedAction::CountersExceedMaximum { .. } => {
            // Prepared/committed by the shared removal owner in the enclosing
            // simultaneous SBA check; deferred programs complete after originals.
        }

        // Note: Undying/Persist are handled as triggered abilities,
        // not through SBAs. See triggers.rs.
        StateBasedAction::TokenCeasesToExist(token_id)
        | StateBasedAction::CopyCeasesToExist(token_id) => {
            // Remove from the game entirely (not to any zone)
            game.remove_object(token_id);
        }

        StateBasedAction::SagaSacrifice(obj_id) => {
            let snapshot = pre_captured_snapshots.get(&obj_id).cloned();
            let performed = commit_sba_zone(
                game,
                obj_id,
                prepared_zones,
                committed_zones,
                decision_maker,
            )?;
            if decision_maker.awaiting_choice() {
                return Ok(());
            }
            if performed {
                let controller = snapshot.as_ref().map(|snapshot| snapshot.controller);
                let event = crate::triggers::TriggerEvent::new_with_provenance(
                    crate::events::permanents::SacrificeEvent::new(obj_id, Some(obj_id))
                        .with_snapshot(snapshot, controller),
                    crate::provenance::ProvNodeId::default(),
                ).with_lookback_source_snapshots(lookback.to_vec());
                game.queue_trigger_event(event.provenance(), event);
            }
        }

        StateBasedAction::CommanderReturnsToCommandZone(obj_id) => {
            let Some(obj) = game.object(obj_id) else {
                return Ok(());
            };
            let from = obj.zone;
            let owner = obj.owner;
            let name = obj.name.to_string();
            let choice_ctx = crate::decisions::context::BooleanContext::new(
                owner,
                Some(obj_id),
                "move it to the command zone",
            )
            .with_source_name(name);

            if decision_maker.decide_boolean(game, &choice_ctx) {
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                let proposal = crate::events::processing::process_zone_change_with_snapshot(
                    game,
                    obj_id,
                    from,
                    Zone::Command,
                    crate::events::cause::EventCause::from_sba(),
                    decision_maker,
                    pre_captured_snapshots.get(&obj_id).cloned(),
                )?;
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                let receipt = crate::effects::zones::commit_zone_change_proposal(
                    game,
                    obj_id,
                    proposal,
                    decision_maker,
                )?;
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                committed_zones.push((obj_id, receipt));
            } else {
                game.decline_commander_command_zone_move(obj_id);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::decision::DecisionMaker;
    use crate::effect::Until;
    use crate::ids::CardId;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::static_abilities::{Anthem, StaticAbility};
    use crate::types::CardType;

    #[derive(Default)]
    struct AlwaysYesDecisionMaker;

    impl DecisionMaker for AlwaysYesDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            true
        }
    }

    struct SequenceDecisionMaker {
        answers: std::collections::VecDeque<bool>,
        calls: usize,
    }

    impl SequenceDecisionMaker {
        fn new(answers: impl IntoIterator<Item = bool>) -> Self {
            Self {
                answers: answers.into_iter().collect(),
                calls: 0,
            }
        }
    }

    impl DecisionMaker for SequenceDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.calls += 1;
            self.answers.pop_front().unwrap_or(false)
        }
    }

    fn creature_card(card_id: u32, name: &str, power: i32, toughness: i32) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness))
            .build()
    }

    fn legendary_creature_definition(card_id: u32, name: &str) -> crate::cards::CardDefinition {
        crate::cards::builders::CardDefinitionBuilder::new(CardId::from_raw(card_id), name)
            .supertypes(vec![crate::types::Supertype::Legendary])
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2))
            .build()
    }

    fn controller_legend_rule_exemption_definition(card_id: u32) -> crate::cards::CardDefinition {
        crate::cards::builders::CardDefinitionBuilder::new(
            CardId::from_raw(card_id),
            "Scoped Legend Exemption",
        )
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(
            StaticAbility::legend_rule_doesnt_apply_to_controller(),
        ))
        .build()
    }

    fn creature_legend_rule_exemption_definition(card_id: u32) -> crate::cards::CardDefinition {
        crate::cards::builders::CardDefinitionBuilder::new(
            CardId::from_raw(card_id),
            "Creature Legend Exemption",
        )
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(
            StaticAbility::legend_rule_doesnt_apply_to_controller_matching(
                crate::target::ObjectFilter::creature(),
            ),
        ))
        .build()
    }

    fn legendary_artifact_definition(card_id: u32, name: &str) -> crate::cards::CardDefinition {
        crate::cards::builders::CardDefinitionBuilder::new(CardId::from_raw(card_id), name)
            .supertypes(vec![crate::types::Supertype::Legendary])
            .card_types(vec![CardType::Artifact])
            .build()
    }

    fn controller_token_legend_rule_exemption_definition(
        card_id: u32,
    ) -> crate::cards::CardDefinition {
        crate::cards::builders::CardDefinitionBuilder::new(
            CardId::from_raw(card_id),
            "Token Legend Exemption",
        )
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(
            StaticAbility::legend_rule_doesnt_apply_to_tokens_you_control(),
        ))
        .build()
    }

    fn create_final_chapter_saga(game: &mut GameState, owner: PlayerId, name: &str) -> ObjectId {
        let saga = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Saga])
            .build();
        let saga_id = game.create_object_from_card(&saga, owner, Zone::Battlefield);
        game.object_mut(saga_id)
            .expect("Saga should exist")
            .abilities_mut()
            .push(Ability::triggered(
                crate::triggers::Trigger::saga_chapter(vec![1]),
                Vec::<crate::effect::Effect>::new(),
            ));
        game.object_mut(saga_id)
            .expect("Saga should exist")
            .add_counters(CounterType::Lore, 1);
        saga_id
    }

    #[test]
    fn incremental_sba_unchanged_and_local_damage_work_does_not_scale_with_board() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(9981, "Work counter creature", 2, 2);
        let ids: Vec<_> = (0..512)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Battlefield))
            .collect();
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let incremental = |game: &GameState| {
            let view = crate::derived_view::DerivedGameView::new(game);
            collect_state_based_actions(game, &view, &StateBasedActionContext::default(), true)
        };
        assert!(incremental(&game).is_empty());
        let before = game.work_counters().objects_scanned_in_sba;
        assert!(incremental(&game).is_empty());
        assert_eq!(game.work_counters().objects_scanned_in_sba, before);
        game.turn.priority_player = Some(PlayerId::from_index(1));
        assert!(incremental(&game).is_empty());
        game.turn.phase = crate::game_state::Phase::Combat;
        assert!(incremental(&game).is_empty());
        assert_eq!(
            game.work_counters().objects_scanned_in_sba, before,
            "a timing change alone cannot alter these creatures"
        );
        game.mark_damage(ids[123], 2);
        assert_eq!(
            incremental(&game),
            vec![StateBasedAction::ObjectDies(ids[123])]
        );
        assert!(
            game.work_counters().objects_scanned_in_sba - before <= 4,
            "local damage must not rescan 512 permanents"
        );
        game.effect_store
            .cant_effects
            .cant_be_destroyed
            .insert(ids[123]);
        assert!(
            incremental(&game).is_empty(),
            "direct restriction mutation must invalidate a cached death"
        );
        let checkpoint = game.clone();
        game.effect_store
            .cant_effects
            .cant_be_destroyed
            .remove(&ids[123]);
        assert_eq!(
            incremental(&game),
            vec![StateBasedAction::ObjectDies(ids[123])]
        );
        game = checkpoint;
        game.clear_damage(ids[123]);
        game.mark_damage(ids[321], 2);
        let actual = incremental(&game);
        let view = crate::derived_view::DerivedGameView::new(&game);
        assert_eq!(
            actual,
            collect_state_based_actions(&game, &view, &StateBasedActionContext::default(), false)
        );
        assert_eq!(actual, vec![StateBasedAction::ObjectDies(ids[321])]);
    }

    #[test]
    fn incremental_soulbond_rechecks_changed_pairs_and_preserves_branch_order() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(9983, "Paired creature", 2, 2);
        let ids: Vec<_> = (0..128)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Battlefield))
            .collect();
        for pair in ids.chunks_exact(2) {
            game.set_soulbond_pair(pair[0], pair[1]);
        }
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let compare = |game: &GameState| {
            let view = crate::derived_view::DerivedGameView::new(game);
            let mut actual = Vec::new();
            let mut expected = Vec::new();
            check_soulbond_incremental(game, &view, &mut actual);
            check_soulbond_pair_sbas_with_view(game, &view, &mut expected);
            assert_eq!(actual, expected);
        };
        compare(&game);
        let before = game.work_counters().objects_scanned_in_sba;
        compare(&game);
        assert_eq!(game.work_counters().objects_scanned_in_sba, before);
        game.mark_damage(ids[0], 1);
        compare(&game);
        assert_eq!(game.work_counters().objects_scanned_in_sba - before, 2);
        let checkpoint = game.clone();
        game.set_current_controller(ids[1], PlayerId::from_index(1))
            .expect("finite controller fixture must refresh successfully");
        compare(&game);
        game.clear_soulbond_pair(ids[2]);
        compare(&game);
        game = checkpoint;
        game.object_mut(ids[3]).unwrap().card_types.clear();
        compare(&game);
    }

    #[test]
    fn incremental_sba_observes_conditional_keyword_turn_changes_without_layer_effects() {
        #[derive(Debug, Clone)]
        struct IndestructibleOnYourTurn;
        impl crate::static_abilities::StaticAbilityKind for IndestructibleOnYourTurn {
            fn id(&self) -> StaticAbilityId {
                StaticAbilityId::Indestructible
            }
            fn display(&self) -> String {
                "Indestructible during your turn".into()
            }
            fn activity_is_constant(&self) -> bool {
                false
            }

            fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
                game.controller_of_id(source) == Some(game.turn.active_player)
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(9987, "Turn conditional creature", 2, 2);
        let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.object_mut(id)
            .unwrap()
            .abilities_mut()
            .push(crate::ability::Ability::static_ability(
                crate::static_abilities::StaticAbility::new(IndestructibleOnYourTurn),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        game.mark_damage(id, 2);
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        game.turn.active_player = PlayerId::from_index(1);
        assert!(check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        game.turn.active_player = alice;
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
    }

    #[test]
    fn incremental_sba_rechecks_inactive_static_on_priority_pass() {
        #[derive(Debug, Clone)]
        struct IndestructibleWithPriority;
        impl crate::static_abilities::StaticAbilityKind for IndestructibleWithPriority {
            fn id(&self) -> StaticAbilityId {
                StaticAbilityId::Indestructible
            }
            fn display(&self) -> String {
                "Indestructible while you have priority".into()
            }
            fn activity_is_constant(&self) -> bool {
                false
            }

            fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
                game.controller_of_id(source) == game.turn.priority_player
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        game.turn.priority_player = Some(alice);
        let card = creature_card(9988, "Priority conditional creature", 2, 2);
        let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.object_mut(id)
            .unwrap()
            .abilities_mut()
            .push(crate::ability::Ability::static_ability(
                crate::static_abilities::StaticAbility::new(IndestructibleWithPriority),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        game.mark_damage(id, 2);
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        game.turn.priority_player = Some(PlayerId::from_index(1));
        assert!(check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        game.turn.priority_player = Some(alice);
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
    }

    #[test]
    fn direct_player_mutation_invalidates_dynamic_sba_characteristics() {
        use crate::continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer};
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(9984, "Life dependent creature", 2, 2);
        let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                id,
                alice,
                EffectTarget::Specific(id),
                Modification::SetPowerToughness {
                    power: crate::effect::Value::Fixed(2),
                    toughness: crate::effect::Value::LifeTotal(crate::target::PlayerFilter::You),
                    sublayer: PtSublayer::CharacteristicDefining,
                },
            ));
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        let checkpoint = game.clone();
        game.players[0].life = 0;
        assert!(check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        game = checkpoint;
        game.players[0].life = 3;
        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::ObjectDies(id)));
        assert_eq!(game.calculated_toughness(id), Some(3));
    }

    #[test]
    fn cleanup_indexes_match_full_scan_across_kind_changes_reorders_and_rollback() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = creature_card(9982, "Cleanup candidate", 2, 2);
        let mut ids = Vec::new();
        for player in [PlayerId::from_index(0), PlayerId::from_index(1)] {
            for zone in [
                Zone::Graveyard,
                Zone::Hand,
                Zone::Library,
                Zone::Exile,
                Zone::Command,
            ] {
                for _ in 0..3 {
                    ids.push(game.create_object_from_card(&card, player, zone));
                }
            }
        }
        let compare = |game: &GameState| {
            let mut actual = Vec::new();
            let mut expected = Vec::new();
            check_token_cleanup_incremental(game, &mut actual);
            check_token_cleanup(game, &mut expected);
            assert_eq!(actual, expected);
        };
        assert!(!game.may_have_token_or_copy());
        let mut fork = game.clone();
        fork.object_mut(ids[0]).unwrap().kind = crate::object::ObjectKind::Token;
        compare(&fork);
        fork.remove_object(ids[0]);
        assert!(!fork.may_have_token_or_copy());
        compare(&fork);
        fork.players[0].hand.reverse();
        fork.object_mut(ids[4]).unwrap().kind = crate::object::ObjectKind::Token;
        compare(&fork);
        assert!(!game.may_have_token_or_copy());
        compare(&game);
        for (index, id) in ids.iter().copied().enumerate() {
            game.object_mut(id).unwrap().kind = if index % 2 == 0 {
                crate::object::ObjectKind::Token
            } else {
                crate::object::ObjectKind::SpellCopy
            };
            compare(&game);
        }
        let checkpoint = game.clone();
        game.players[0].library.reverse();
        game.exile_order_mut().reverse();
        compare(&game);
        for id in ids.iter().take(5) {
            game.remove_object(*id);
            compare(&game);
        }
        game = checkpoint;
        game.players[1].graveyard.reverse();
        compare(&game);
    }

    #[test]
    fn legend_rule_violations_use_stable_apnap_order() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let alice_legend = legendary_creature_definition(401, "Alice Twin");
        let bob_legend = legendary_creature_definition(402, "Bob Twin");
        game.create_object_from_definition(&alice_legend, alice, Zone::Battlefield);
        game.create_object_from_definition(&alice_legend, alice, Zone::Battlefield);
        game.create_object_from_definition(&bob_legend, bob, Zone::Battlefield);
        game.create_object_from_definition(&bob_legend, bob, Zone::Battlefield);

        // Bob is the active player, so APNAP puts his violation first.
        game.turn.active_player = bob;

        let expected = vec![
            (bob, "Bob Twin".to_string()),
            (alice, "Alice Twin".to_string()),
        ];
        // Violation order feeds decision-prompt order, which multiplayer replay
        // consumes positionally — it must be identical on every check.
        for _ in 0..50 {
            let order: Vec<(PlayerId, String)> = check_state_based_actions(&game)
                .into_iter()
                .filter_map(|action| match action {
                    StateBasedAction::LegendRuleViolation { player, name, .. } => {
                        Some((player, name))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(order, expected);
        }
    }

    #[test]
    fn controller_scoped_legend_rule_exemption_does_not_protect_opponents() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let alice_legend = legendary_creature_definition(411, "Alice Twin");
        let bob_legend = legendary_creature_definition(412, "Bob Twin");
        game.create_object_from_definition(&alice_legend, alice, Zone::Battlefield);
        game.create_object_from_definition(&alice_legend, alice, Zone::Battlefield);
        game.create_object_from_definition(&bob_legend, bob, Zone::Battlefield);
        game.create_object_from_definition(&bob_legend, bob, Zone::Battlefield);
        let exemption = controller_legend_rule_exemption_definition(413);
        game.create_object_from_definition(&exemption, alice, Zone::Battlefield);

        let violations = check_state_based_actions(&game)
            .into_iter()
            .filter_map(|action| match action {
                StateBasedAction::LegendRuleViolation { player, name, .. } => Some((player, name)),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(violations, vec![(bob, "Bob Twin".to_string())]);
    }

    #[test]
    fn creature_filtered_legend_rule_exemption_leaves_noncreatures_subject_to_the_rule() {
        let mut game = GameState::new(vec!["Alice".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let creature = legendary_creature_definition(417, "Creature Twin");
        let artifact = legendary_artifact_definition(418, "Relic Twin");
        for _ in 0..2 {
            game.create_object_from_definition(&creature, alice, Zone::Battlefield);
            game.create_object_from_definition(&artifact, alice, Zone::Battlefield);
        }
        let exemption = creature_legend_rule_exemption_definition(419);
        game.create_object_from_definition(&exemption, alice, Zone::Battlefield);

        let violations = check_state_based_actions(&game)
            .into_iter()
            .filter_map(|action| match action {
                StateBasedAction::LegendRuleViolation { name, .. } => Some(name),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(violations, vec!["Relic Twin".to_string()]);
    }

    #[test]
    fn token_scoped_legend_rule_exemption_leaves_nontoken_duplicates_subject_to_rule() {
        let mut game = GameState::new(vec!["Alice".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let token_legend = legendary_creature_definition(414, "Token Twin");
        let nontoken_legend = legendary_creature_definition(415, "Nontoken Twin");

        for _ in 0..2 {
            let token = game.create_object_from_definition(&token_legend, alice, Zone::Battlefield);
            game.object_mut(token)
                .expect("token legend should exist")
                .kind = crate::object::ObjectKind::Token;
        }
        game.create_object_from_definition(&nontoken_legend, alice, Zone::Battlefield);
        game.create_object_from_definition(&nontoken_legend, alice, Zone::Battlefield);
        let exemption = controller_token_legend_rule_exemption_definition(416);
        game.create_object_from_definition(&exemption, alice, Zone::Battlefield);

        let violations = check_state_based_actions(&game)
            .into_iter()
            .filter_map(|action| match action {
                StateBasedAction::LegendRuleViolation { name, .. } => Some(name),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(violations, vec!["Nontoken Twin".to_string()]);
    }

    #[test]
    fn legend_rule_batch_keeps_characteristic_recomputation_linear() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let legend = legendary_creature_definition(403, "Many Memorials");
        let legends: Vec<_> = (0..6)
            .map(|_| game.create_object_from_definition(&legend, alice, Zone::Battlefield))
            .collect();

        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        game.prewarm_calculated_characteristics(&game.battlefield.to_vec());
        let before = game.work_counters();

        apply_legend_rule_choice_from_group(&mut game, legends[0], &legends).expect("selected legend group is applied successfully");

        let after = game.work_counters();
        assert!(
            after.characteristics_full_recomputes - before.characteristics_full_recomputes
                <= legends.len() as u64,
            "departure LKI reuses the batch; exact arrival receipts and the survivor need at most one recomputation per object"
        );
        assert_eq!(
            game.battlefield
                .iter()
                .filter(|&&id| game
                    .object(id)
                    .is_some_and(|object| object.name == "Many Memorials"))
                .count(),
            1
        );
    }

    #[test]
    fn known_legend_group_does_not_recalculate_unrelated_battlefield_objects() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let creature = creature_card(404, "Unrelated Creature", 1, 1);
        let unrelated: Vec<_> = (0..128)
            .map(|_| game.create_object_from_card(&creature, alice, Zone::Battlefield))
            .collect();
        let legend = legendary_creature_definition(405, "Scoped Legends");
        let legends: Vec<_> = (0..6)
            .map(|_| game.create_object_from_definition(&legend, alice, Zone::Battlefield))
            .collect();
        let other_legend = game.create_object_from_definition(
            &legendary_creature_definition(406, "Different Legend"),
            alice,
            Zone::Battlefield,
        );
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                unrelated[0],
                alice,
                EffectTarget::AllCreatures,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 1,
                },
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let before = game.work_counters();
        let mut supplied_group = legends.clone();
        supplied_group.push(other_legend);

        apply_legend_rule_choice_from_group(&mut game, legends[0], &supplied_group).expect("selected legend group is applied successfully");

        let after = game.work_counters();
        assert!(
            after
                .characteristics_full_recomputes
                .saturating_sub(before.characteristics_full_recomputes)
                <= (legends.len() * 2) as u64,
            "only the supplied same-name legend group should need layered characteristics"
        );
        assert!(game.battlefield.contains(&other_legend));
        assert_eq!(
            legends
                .iter()
                .filter(|id| game.battlefield.contains(id))
                .count(),
            1
        );
    }

    #[test]
    fn sba_scan_reuses_supplied_view_for_indestructible_checks() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let creature = creature_card(408, "SBA Creature", 2, 2);
        let creatures: Vec<_> = (0..128)
            .map(|_| game.create_object_from_card(&creature, alice, Zone::Battlefield))
            .collect();
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                creatures[0],
                alice,
                EffectTarget::AllCreatures,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 1,
                },
            ));
        let effects = game.all_continuous_effects();
        let view = crate::derived_view::DerivedGameView::from_effects(&game, effects);
        view.prewarm_characteristics(&game.battlefield);
        let before = game.work_counters();

        let actions = check_state_based_actions_with_view(&game, &view);

        let after = game.work_counters();
        assert!(actions.is_empty());
        assert_eq!(
            after.characteristics_full_recomputes, before.characteristics_full_recomputes,
            "the indestructible check should reuse the SBA view instead of recalculating through GameState"
        );
    }

    #[test]
    fn legend_rule_leavers_share_lookback_but_keep_per_object_trigger_events() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let legend = legendary_creature_definition(407, "Doomed Legends");
        let legends: Vec<_> = (0..3)
            .map(|_| game.create_object_from_definition(&legend, alice, Zone::Battlefield))
            .collect();
        for &legend_id in &legends {
            game.object_mut(legend_id)
                .expect("legend should exist")
                .abilities_mut()
                .push(crate::ability::dies_trigger(vec![
                    crate::effect::Effect::gain_life(1),
                ]));
        }
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        apply_legend_rule_choice_from_group(&mut game, legends[0], &legends).expect("selected legend group is applied successfully");
        let mut trigger_queue = TriggerQueue::new();
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut trigger_queue);

        assert_eq!(trigger_queue.entries.len(), 2);
        for entry in &trigger_queue.entries {
            let zone_change = entry
                .triggering_event
                .downcast::<crate::events::zones::ZoneChangeEvent>()
                .expect("dies trigger should retain its zone-change event");
            assert_eq!(
                zone_change.snapshots().len(),
                1,
                "each self-dies trigger must refer to its own departing object"
            );
            assert_eq!(zone_change.snapshots()[0].stable_id, entry.source_stable_id);
            let lookback = entry.triggering_event.lookback_source_snapshots();
            for departed in &legends[1..] {
                assert!(
                    lookback
                        .iter()
                        .any(|snapshot| snapshot.object_id == *departed),
                    "every trigger must retain both departing sources' pre-event information"
                );
            }
        }
    }

    #[test]
    fn zero_toughness_sba_ignores_indestructible() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let card = creature_card(399, "Indestructible Zero", 1, 0);
        let creature_id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.object_mut(creature_id)
            .expect("indestructible zero should exist")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::indestructible()));

        let actions = check_state_based_actions(&game);
        assert!(actions.contains(&StateBasedAction::ObjectDies(creature_id)));
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );

        assert!(
            game.current_object_id_after_zone_change(creature_id)
                .and_then(|id| game.object(id))
                .is_some_and(|object| object.zone == Zone::Graveyard),
            "0-toughness creature should go to the graveyard even with indestructible"
        );
    }

    #[test]
    fn counter_annihilation_queues_both_counter_removed_events() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(408, "Counter Collision", 2, 2);
        let permanent = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.object_mut(permanent)
            .expect("permanent should exist")
            .add_counters(CounterType::PlusOnePlusOne, 3);
        game.object_mut(permanent)
            .expect("permanent should exist")
            .add_counters(CounterType::MinusOneMinusOne, 2);

        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(
            game.counter_count(permanent, CounterType::PlusOnePlusOne),
            1
        );
        assert_eq!(
            game.counter_count(permanent, CounterType::MinusOneMinusOne),
            0
        );

        let marker_events = game
            .take_pending_trigger_events()
            .into_iter()
            .filter_map(|event| {
                event
                    .downcast::<crate::events::MarkersChangedEvent>()
                    .cloned()
            })
            .collect::<Vec<_>>();
        assert_eq!(marker_events.len(), 2);
        for counter_type in [CounterType::PlusOnePlusOne, CounterType::MinusOneMinusOne] {
            assert!(marker_events.iter().any(|event| {
                event.is_removed()
                    && event.marker.as_counter() == Some(counter_type)
                    && event.object() == Some(permanent)
                    && event.amount == 2
                    && event.source.is_none()
                    && event.source_controller.is_none()
            }));
        }
    }

    #[test]
    fn final_chapter_saga_sba_uses_the_sacrifice_event_pipeline() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let saga_id = create_final_chapter_saga(&mut game, alice, "Final Chapter Probe");

        assert!(
            check_state_based_actions(&game).contains(&StateBasedAction::SagaSacrifice(saga_id))
        );
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );

        let moved_saga = game
            .current_object_id_after_zone_change(saga_id)
            .expect("the Saga should move to its owner's graveyard");
        assert!(game.object(moved_saga).is_some_and(|object| {
            object.zone == Zone::Graveyard && object.name == "Final Chapter Probe"
        }));
        assert!(game.turn_store.turn_history.event_records.iter().any(|record| {
            record.event
                .downcast::<crate::events::permanents::SacrificeEvent>()
                .is_some_and(|sacrifice| sacrifice.permanent == saga_id)
        }));
    }

    #[test]
    fn final_chapter_saga_sacrifice_honors_zone_change_replacement() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let saga_id = create_final_chapter_saga(&mut game, alice, "Replaced Saga");
        let register =
            crate::effect::Effect::new(crate::effects::RegisterZoneReplacementEffect::new(
                crate::target::ChooseSpec::SpecificObject(saga_id),
                Some(Zone::Battlefield),
                Some(Zone::Graveyard),
                Zone::Exile,
                crate::effects::ReplacementApplyMode::OneShot,
            ));
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        {
            let mut ctx = crate::effects::ExecutionContext::new(saga_id, alice, &mut dm);
            crate::effects::execute_effect(&mut game, &register, &mut ctx)
                .expect("replacement should register");
        }

        assert!(
            apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );
        let moved_saga = game
            .current_object_id_after_zone_change(saga_id)
            .expect("the replacement should retain the Saga in exile");
        assert_eq!(
            game.object(moved_saga)
                .expect("moved Saga should exist")
                .zone,
            Zone::Exile
        );
        assert!(game.turn_store.turn_history.event_records.iter().any(|record| {
            record.event
                .downcast::<crate::events::permanents::SacrificeEvent>()
                .is_some_and(|sacrifice| sacrifice.permanent == saga_id)
        }));
    }

    #[test]
    fn simultaneous_sba_death_lki_uses_pre_sba_continuous_effects() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let anthem_card = creature_card(400, "Doomed Marshal", 1, 1);
        let anthem_id = game.create_object_from_card(&anthem_card, alice, Zone::Battlefield);
        game.object_mut(anthem_id)
            .expect("anthem creature should exist")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::new(
                Anthem::creatures_you_control(1, 1),
            )));

        let bear_card = creature_card(401, "Doomed Bear", 1, 1);
        let bear_id = game.create_object_from_card(&bear_card, alice, Zone::Battlefield);

        assert_eq!(game.calculated_toughness(anthem_id), Some(2));
        assert_eq!(game.calculated_toughness(bear_id), Some(2));
        game.mark_damage(anthem_id, 2);
        game.mark_damage(bear_id, 2);

        let actions = check_state_based_actions(&game);
        assert!(actions.contains(&StateBasedAction::ObjectDies(anthem_id)));
        assert!(actions.contains(&StateBasedAction::ObjectDies(bear_id)));

        let mut dm = AlwaysYesDecisionMaker;
        let all_effects = game.all_continuous_effects();
        assert!(
            apply_state_based_actions_from_actions_with(&mut game, actions, &all_effects, &mut dm,)
                .expect("replacement operation must finish without execution error")
        );

        let bear_death = game.turn_store.turn_history.event_records
            .iter()
            .filter_map(|record| record.event.downcast::<crate::events::zones::ZoneChangeEvent>())
            .find(|event| event.objects.first().copied() == Some(bear_id))
            .expect("bear death should retain a committed zone-change event");
        let snapshot = bear_death
            .snapshot
            .as_ref()
            .expect("bear death should carry LKI");

        assert_eq!(
            snapshot.toughness,
            Some(2),
            "704.8 requires LKI from before any simultaneous SBAs, while the anthem still applied"
        );
    }

    #[test]
    fn simultaneous_loss_reasons_are_one_replaceable_event() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Loss Replacement")
                .card_types(vec![CardType::Artifact])
                .build(),
            alice,
            Zone::Battlefield,
        );
        game.effect_store.replacement_effects.add_resolution_effect(
            crate::replacement::ReplacementEffect::with_matcher(
                source,
                alice,
                crate::events::other::WouldLoseGameMatcher,
                crate::replacement::ReplacementAction::Instead(vec![
                    crate::effect::Effect::energy_counters(1),
                ]),
            ),
        );
        {
            let player = game.player_mut(alice).expect("alice");
            player.life = 0;
            player.poison_counters = 10;
        }

        let actions = check_state_based_actions(&game);
        assert_eq!(
            actions
                .iter()
                .filter(|action| matches!(action, StateBasedAction::PlayerLoses { .. }))
                .count(),
            2
        );
        let all_effects = game.all_continuous_effects();
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        assert!(
            apply_state_based_actions_from_actions_with(&mut game, actions, &all_effects, &mut dm,)
                .expect("replacement operation must finish without execution error")
        );

        let player = game.player(alice).expect("alice");
        assert!(player.is_in_game());
        assert_eq!(
            player.energy_counters, 1,
            "CR 704.7 requires one replacement to cover both simultaneous loss reasons"
        );
    }

    #[test]
    fn loss_replacement_source_controller_chooses_simultaneous_death_destination() {
        struct ChooseZone {
            player: PlayerId,
            option: usize,
        }

        impl DecisionMaker for ChooseZone {
            fn decide_options(
                &mut self,
                _game: &GameState,
                ctx: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                assert_eq!(ctx.player, self.player);
                assert_eq!(ctx.options.len(), 2);
                vec![self.option]
            }
        }

        for (option, expected_zone) in [(0, Zone::Exile), (1, Zone::Graveyard)] {
            let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
            let alice = PlayerId::from_index(0);
            let angel = game.create_object_from_card(
                &CardBuilder::new(CardId::new(), "Loss-Replacement Angel")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(5, 5))
                    .build(),
                alice,
                Zone::Battlefield,
            );
            game.effect_store.replacement_effects.add_resolution_effect(
                crate::replacement::ReplacementEffect::with_matcher(
                    angel,
                    alice,
                    crate::events::other::WouldLoseGameMatcher,
                    crate::replacement::ReplacementAction::Instead(vec![
                        crate::effect::Effect::exile(crate::target::ChooseSpec::Source),
                        crate::effect::Effect::set_life_total(20),
                    ]),
                ),
            );
            game.player_mut(alice).expect("alice").life = 0;
            game.mark_damage(angel, 5);

            let actions = check_state_based_actions(&game);
            assert!(actions.contains(&StateBasedAction::ObjectDies(angel)));
            assert!(actions.iter().any(|action| matches!(
                action,
                StateBasedAction::PlayerLoses { player, .. } if *player == alice
            )));
            let all_effects = game.all_continuous_effects();
            let mut dm = ChooseZone {
                player: alice,
                option,
            };
            assert!(
                apply_state_based_actions_from_actions_with(
                    &mut game,
                    actions,
                    &all_effects,
                    &mut dm,
                )
                .expect("replacement operation must finish without execution error")
            );

            let player = game.player(alice).expect("alice");
            assert!(player.is_in_game());
            assert_eq!(player.life, 20);
            assert!(game.objects_in_zone(expected_zone).iter().any(|object_id| {
                game.object(*object_id)
                    .is_some_and(|object| object.name == "Loss-Replacement Angel")
            }));
            let other_zone = if expected_zone == Zone::Exile {
                Zone::Graveyard
            } else {
                Zone::Exile
            };
            assert!(!game.objects_in_zone(other_zone).iter().any(|object_id| {
                game.object(*object_id)
                    .is_some_and(|object| object.name == "Loss-Replacement Angel")
            }));
        }
    }

    #[test]
    fn commander_damage_loss_requires_twenty_one_from_one_commander() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 40);
        let bob = PlayerId::from_index(1);

        {
            let player = game.player_mut(bob).expect("bob should exist");
            player.record_commander_damage(ObjectId::from_raw(100), 11);
            player.record_commander_damage(ObjectId::from_raw(200), 10);
        }

        let actions = check_state_based_actions(&game);
        assert!(
            !actions.iter().any(|action| {
                matches!(
                    action,
                    StateBasedAction::PlayerLoses {
                        player,
                        reason: LoseReason::CommanderDamage,
                    } if *player == bob
                )
            }),
            "combined damage from different commanders should not be lethal"
        );

        game.player_mut(bob)
            .expect("bob should exist")
            .record_commander_damage(ObjectId::from_raw(100), 10);

        let actions = check_state_based_actions(&game);
        assert!(actions.iter().any(|action| {
            matches!(
                action,
                StateBasedAction::PlayerLoses {
                    player,
                    reason: LoseReason::CommanderDamage,
                } if *player == bob
            )
        }));
    }

    #[test]
    fn pauper_commander_threshold_makes_sixteen_commander_damage_lethal() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 30);
        let bob = PlayerId::from_index(1);
        let bob_loses = |game: &GameState| {
            check_state_based_actions(game).iter().any(|action| {
                matches!(
                    action,
                    StateBasedAction::PlayerLoses {
                        player,
                        reason: LoseReason::CommanderDamage,
                    } if *player == bob
                )
            })
        };
        game.player_mut(bob)
            .expect("bob should exist")
            .record_commander_damage(ObjectId::from_raw(100), 16);
        assert!(!bob_loses(&game), "16 damage is not lethal at the default threshold");

        game.set_commander_damage_loss_threshold(16);
        assert!(bob_loses(&game), "16 damage is lethal in Pauper EDH");
    }

    #[test]
    fn brawl_profile_disables_commander_damage_loss() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 25);
        let bob = PlayerId::from_index(1);
        game.player_mut(bob)
            .expect("bob should exist")
            .record_commander_damage(ObjectId::from_raw(100), 21);
        game.set_commander_damage_loss_enabled(false);

        assert!(!check_state_based_actions(&game).iter().any(|action| {
            matches!(
                action,
                StateBasedAction::PlayerLoses {
                    player,
                    reason: LoseReason::CommanderDamage,
                } if *player == bob
            )
        }));
    }

    #[test]
    fn empty_library_draw_attempt_becomes_loss_at_next_sba_pass() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let card = creature_card(299, "Only Card", 1, 1);
        game.create_object_from_card(&card, alice, Zone::Library);

        let drawn = game.draw_cards(alice, 3);

        assert_eq!(drawn.len(), 1, "the remaining card is drawn first");
        assert!(
            game.player(alice)
                .expect("Alice exists")
                .attempted_draw_from_empty_library
        );
        assert!(check_state_based_actions(&game).iter().any(|action| {
            matches!(
                action,
                StateBasedAction::PlayerLoses {
                    player,
                    reason: LoseReason::DrewFromEmptyLibrary,
                } if *player == alice
            )
        }));

        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert!(game.player(alice).expect("Alice exists").has_lost);
        assert!(
            !game
                .player(alice)
                .expect("Alice exists")
                .attempted_draw_from_empty_library
        );
    }

    #[test]
    fn empty_draw_attempt_expires_when_player_cannot_lose() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        game.draw_cards(alice, 1);
        let protection =
            crate::cards::builders::CardDefinitionBuilder::new(CardId::new(), "Loss Prohibition")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::static_ability(StaticAbility::you_cant_lose_game()))
                .build();
        let source = game.create_object_from_definition(&protection, alice, Zone::Battlefield);

        assert!(
            !apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert!(!game.player(alice).expect("Alice exists").has_lost);
        assert!(
            !game
                .player(alice)
                .expect("Alice exists")
                .attempted_draw_from_empty_library,
            "the attempt expires when SBAs are checked even if losing is prohibited"
        );

        game.move_object_by_effect(source, Zone::Graveyard);
        assert!(
            !check_state_based_actions(&game)
                .iter()
                .any(|action| matches!(
                    action,
                    StateBasedAction::PlayerLoses {
                        player,
                        reason: LoseReason::DrewFromEmptyLibrary,
                    } if *player == alice
                )),
            "removing the prohibition later must not revive an expired draw attempt"
        );
    }

    #[test]
    fn commander_in_graveyard_returns_to_command_zone() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 40);
        let alice = PlayerId::from_index(0);

        let commander = CardBuilder::new(CardId::from_raw(300), "Returned Commander")
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let commander_id = game.create_object_from_card(&commander, alice, Zone::Graveyard);
        game.set_as_commander(commander_id, alice);

        let mut dm = AlwaysYesDecisionMaker;
        assert!(
            apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );

        let command_zone_ids = game.objects_in_zone(Zone::Command);
        assert_eq!(command_zone_ids.len(), 1);
        assert!(game.is_commander(command_zone_ids[0]));
        assert_eq!(
            game.object(command_zone_ids[0])
                .map(|obj| obj.name.as_str()),
            Some("Returned Commander")
        );
    }

    #[test]
    fn commander_decline_is_sticky_until_that_object_changes_zones() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 40);
        let alice = PlayerId::from_index(0);

        let commander = CardBuilder::new(CardId::from_raw(301), "Sticky Commander")
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let commander_id = game.create_object_from_card(&commander, alice, Zone::Graveyard);
        game.set_as_commander(commander_id, alice);

        let mut dm = SequenceDecisionMaker::new([false, false]);
        assert!(
            apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(dm.calls, 1, "first graveyard SBA should ask once");
        assert_eq!(game.objects_in_zone(Zone::Graveyard), vec![commander_id]);

        assert!(
            !apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(
            dm.calls, 1,
            "declined commander should not reprompt while it stays put"
        );

        let exile_id = game
            .move_object_by_effect(commander_id, Zone::Exile)
            .expect("commander should move to exile");
        assert!(
            apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(dm.calls, 2, "new object in exile should prompt again");
        assert_eq!(game.objects_in_zone(Zone::Exile), vec![exile_id]);
    }

    #[test]
    fn soulbond_pair_stays_valid_while_land_is_animated() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let creature = CardBuilder::new(CardId::new(), "Soulbond Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let land = CardBuilder::new(CardId::new(), "Animated Land")
            .card_types(vec![CardType::Land])
            .build();
        let creature_id = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let land_id = game.create_object_from_card(&land, alice, Zone::Battlefield);

        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                land_id,
                alice,
                EffectTarget::Specific(land_id),
                Modification::AddCardTypes(vec![CardType::Creature]),
            )
            .until(Until::EndOfTurn),
        );
        game.set_soulbond_pair(creature_id, land_id);

        let actions = check_state_based_actions(&game);
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, StateBasedAction::SoulbondUnpairs(_))),
            "animated land should still satisfy soulbond creature requirement"
        );
    }

    #[test]
    fn soulbond_pair_unpairs_when_land_stops_being_creature() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let creature = CardBuilder::new(CardId::new(), "Soulbond Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let land = CardBuilder::new(CardId::new(), "Former Creature Land")
            .card_types(vec![CardType::Land])
            .build();
        let creature_id = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let land_id = game.create_object_from_card(&land, alice, Zone::Battlefield);

        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                land_id,
                alice,
                EffectTarget::Specific(land_id),
                Modification::AddCardTypes(vec![CardType::Creature]),
            )
            .until(Until::EndOfTurn),
        );
        game.set_soulbond_pair(creature_id, land_id);
        game.effect_store.continuous_effects.cleanup_end_of_turn();

        game.refresh_continuous_state().expect("type expiry refresh completes");
        assert!(game.soulbond_pairs().is_empty(),
            "CR 702.95e: the pair ends during the world refresh, before SBAs");
        let actions = check_state_based_actions(&game);
        assert!(!actions.iter().any(|action| matches!(action, StateBasedAction::SoulbondUnpairs(_))),
            "there is no lingering pair for the SBA pass to remove");
        let mut dm = AlwaysYesDecisionMaker;
        assert!(!apply_state_based_actions_with(&mut game, &mut dm)
            .expect("replacement operation must finish without execution error"));
        assert_eq!(game.soulbond_partner(creature_id), None);
        assert_eq!(game.soulbond_partner(land_id), None);
    }

    fn siege_card(name: &str, defense: u32) -> crate::card::Card {
        CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Battle])
            .subtypes(vec![Subtype::Siege])
            .defense(defense)
            .build()
    }

    #[test]
    fn battle_intrinsics_seed_defense_and_siege_protector() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let battle =
            game.create_object_from_card(&siege_card("Test Siege", 4), alice, Zone::Battlefield);

        assert_eq!(game.counter_count(battle, CounterType::Defense), 4);
        assert_eq!(game.battle_protector(battle), Some(bob));
    }

    #[test]
    fn zero_defense_battle_waits_for_defeat_ability_on_stack() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let battle = game.create_object_from_card(
            &siege_card("Defeated Siege", 1),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(battle)
            .expect("battle")
            .counters
            .remove(&CounterType::Defense);
        game.stack.push(
            crate::game_state::StackEntry::new(battle, alice).with_battle_defeat_source(battle),
        );

        assert!(!check_state_based_actions(&game).contains(&StateBasedAction::BattleDies(battle)));
        game.stack.clear();
        assert!(check_state_based_actions(&game).contains(&StateBasedAction::BattleDies(battle)));
    }

    #[test]
    fn removing_last_siege_defense_counter_queues_intrinsic_defeat_ability() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let battle = game.create_object_from_card(
            &siege_card("Triggered Siege", 1),
            alice,
            Zone::Battlefield,
        );
        let (_, markers_event) = game
            .remove_counters(battle, CounterType::Defense, 1, None, Some(alice))
            .expect("the defense counter should be removed");
        let trigger_event = markers_event;
        let entries = crate::triggers::check_triggers(&game, &trigger_event);
        assert_eq!(entries.len(), 1);
        assert!(crate::triggers::check::is_intrinsic_siege_defeat_trigger(
            &entries[0]
        ));

        let mut queue = TriggerQueue::new();
        queue.add(entries[0].clone());
        let context = StateBasedActionContext::from_trigger_queue(&queue);
        let view = crate::derived_view::DerivedGameView::new(&game);
        assert!(
            !check_state_based_actions_with_context(&game, &view, &context)
                .contains(&StateBasedAction::BattleDies(battle)),
            "the zero-defense SBA must wait while the intrinsic trigger is pending"
        );
    }

    #[test]
    fn siege_defeat_trigger_uses_the_event_time_defense_count() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let battle = game.create_object_from_card(
            &siege_card("Event-Time Siege", 1),
            alice,
            Zone::Battlefield,
        );
        let (_, removal_event) = game
            .remove_counters(battle, CounterType::Defense, 1, None, Some(alice))
            .expect("the last defense counter should be removed");

        game.add_counters(battle, CounterType::Defense, 1)
            .expect("the later counter should be added");
        let entries = crate::triggers::check_triggers(&game, &removal_event);

        assert_eq!(entries.len(), 1);
        assert!(crate::triggers::check::is_intrinsic_siege_defeat_trigger(
            &entries[0]
        ));
    }

    #[test]
    fn intrinsic_siege_defeat_exiles_and_casts_the_linked_face() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let front_id = CardId::from_raw(991_001);
        let back_id = CardId::from_raw(991_002);
        let front = crate::cards::CardDefinitionBuilder::new(front_id, "Resolving Siege")
            .card_types(vec![CardType::Battle])
            .subtypes(vec![Subtype::Siege])
            .defense(1)
            .other_face(back_id)
            .other_face_name("Resolving Victory")
            .linked_face_layout(crate::card::LinkedFaceLayout::TransformLike)
            .build();
        let back = crate::cards::CardDefinitionBuilder::new(back_id, "Resolving Victory")
            .card_types(vec![CardType::Sorcery])
            .other_face(front_id)
            .other_face_name("Resolving Siege")
            .linked_face_layout(crate::card::LinkedFaceLayout::TransformLike)
            .build();
        game.register_linked_face_definition(&back);
        let battle = game.create_object_from_definition(&front, alice, Zone::Battlefield);
        let (_, markers_event) = game
            .remove_counters(battle, CounterType::Defense, 1, None, Some(alice))
            .expect("last defense counter");
        let mut queue = TriggerQueue::new();
        for entry in crate::triggers::check_triggers(&game, &markers_event) {
            queue.add(entry);
        }
        crate::game_loop::put_triggers_on_stack(&mut game, &mut queue)
            .expect("intrinsic defeat trigger should stack");
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.stack[0].battle_defeat_source, Some(battle));

        let mut dm = crate::decision::SelectFirstDecisionMaker;
        crate::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
            .expect("intrinsic defeat trigger should resolve").expect_complete();

        assert_eq!(game.stack.len(), 1, "the linked face should be cast");
        let spell = game
            .object(game.stack[0].object_id)
            .expect("linked-face spell on stack");
        assert_eq!(spell.name, "Resolving Victory");
        assert!(spell.has_card_type(CardType::Sorcery));
    }

    #[test]
    fn battle_becomes_unattached_even_if_attachment_would_otherwise_be_legal() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let battle = game.create_object_from_card(
            &siege_card("Attached Siege", 3),
            alice,
            Zone::Battlefield,
        );
        let target = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Target")
                .card_types(vec![CardType::Artifact])
                .build(),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(battle).expect("battle").attached_to =
            Some(AttachmentTarget::Object(target));
        game.object_mut(target)
            .expect("target")
            .attachments
            .push(battle);

        assert!(
            check_state_based_actions(&game)
                .contains(&StateBasedAction::AttachmentBecomesUnattached(battle))
        );
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(game.object(battle).expect("battle").attached_to, None);
    }

    #[test]
    fn siege_controller_chooses_a_new_protector_when_the_old_one_leaves() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let battle = game.create_object_from_card(
            &siege_card("Multiplayer Siege", 3),
            alice,
            Zone::Battlefield,
        );
        assert_eq!(game.battle_protector(battle), Some(bob));
        game.player_mut(bob).expect("Bob").has_left_game = true;

        let actions = check_state_based_actions(&game);
        assert!(actions.contains(&StateBasedAction::BattleProtectorChoice(battle)));
        let all_effects = game.all_continuous_effects();
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        assert!(
            apply_state_based_actions_from_actions_with(&mut game, actions, &all_effects, &mut dm,)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(game.battle_protector(battle), Some(charlie));
    }

    #[test]
    fn siege_with_no_legal_protector_goes_to_its_owners_graveyard() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let battle = game.create_object_from_card(
            &siege_card("Unprotected Siege", 3),
            alice,
            Zone::Battlefield,
        );
        game.player_mut(bob).expect("Bob").has_left_game = true;

        assert!(check_state_based_actions(&game).contains(&StateBasedAction::BattleDies(battle)));
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert!(game.object(battle).is_none());
        assert!(
            game.player(alice)
                .expect("Alice")
                .graveyard
                .iter()
                .any(|id| {
                    game.object(*id)
                        .is_some_and(|object| object.name == "Unprotected Siege")
                })
        );
    }

    #[test]
    fn battle_protector_designation_persists_through_type_changes() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let battle = game.create_object_from_card(
            &siege_card("Changing Siege", 3),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(battle)
            .expect("battle")
            .card_types
            .retain(|card_type| *card_type != CardType::Battle);
        assert_eq!(game.battle_protector(battle), Some(bob));
        game.object_mut(battle)
            .expect("battle")
            .card_types
            .push(CardType::Battle);
        assert_eq!(game.battle_protector(battle), Some(bob));
    }

    fn world_permanent(game: &mut GameState, owner: PlayerId, name: &str) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .supertypes(vec![Supertype::World])
            .card_types(vec![CardType::Enchantment])
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    fn ordinary_enchantment(game: &mut GameState, owner: PlayerId, name: &str) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Enchantment])
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    fn grant_world_at(game: &mut GameState, object: ObjectId, timestamp: u64) {
        let controller = game.current_controller(object).expect("controller");
        let mut effect = ContinuousEffect::new(
            object,
            controller,
            EffectTarget::Specific(object),
            Modification::AddSupertypes(vec![Supertype::World]),
        );
        effect.timestamp = timestamp;
        game.effect_store.continuous_effects.add_effect(effect);
        game.mark_continuous_state_dirty();
    }

    fn counter_limited_permanent(
        game: &mut GameState,
        owner: PlayerId,
        limits: &[(CounterType, u32)],
    ) -> ObjectId {
        let mut builder = crate::cards::builders::CardDefinitionBuilder::new(
            CardId::new(),
            "Counter-Limited Permanent",
        )
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2));
        for &(counter_type, maximum) in limits {
            builder =
                builder.with_ability(Ability::static_ability(StaticAbility::counter_limit_rule(
                    counter_type,
                    maximum,
                    format!(
                        "This permanent can't have more than {maximum} {} counters on it",
                        counter_type.description()
                    ),
                )));
        }
        let definition = builder.build();
        game.create_object_from_definition(&definition, owner, Zone::Battlefield)
    }

    #[test]
    fn u034_world_rule_keeps_only_the_unique_newest_world_permanent() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let old_world = world_permanent(&mut game, alice, "Old World");
        let new_world = world_permanent(&mut game, alice, "New World");

        assert_eq!(
            check_state_based_actions(&game)
                .into_iter()
                .find(|action| matches!(action, StateBasedAction::WorldRuleViolation { .. })),
            Some(StateBasedAction::WorldRuleViolation {
                permanents: vec![old_world]
            })
        );

        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert!(
            game.object(new_world)
                .is_some_and(|object| object.zone == Zone::Battlefield)
        );
        assert!(
            game.object(old_world).is_none(),
            "zone changes use a new object id"
        );
        assert!(
            game.player(alice)
                .expect("Alice")
                .graveyard
                .iter()
                .any(|id| {
                    game.object(*id)
                        .is_some_and(|object| object.name == "Old World")
                })
        );
    }

    #[test]
    fn u034_simultaneous_world_grants_tie_and_remove_every_world_permanent() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let printed_world = world_permanent(&mut game, alice, "Printed World");
        let first = ordinary_enchantment(&mut game, alice, "Granted World One");
        let second = ordinary_enchantment(&mut game, alice, "Granted World Two");
        let printed_world_timestamp = crate::derived_view::DerivedGameView::new(&game)
            .calculated_characteristics(printed_world)
            .and_then(|chars| chars.world_supertype_since())
            .expect("printed World timestamp");
        let simultaneous_grant_timestamp =
            game.effect_store.continuous_effects.current_timestamp() + 1;
        grant_world_at(&mut game, first, simultaneous_grant_timestamp);
        grant_world_at(&mut game, second, simultaneous_grant_timestamp);

        let effects = crate::static_ability_processor::get_all_continuous_effects(&game);
        let view = crate::derived_view::DerivedGameView::from_effects(&game, effects);
        let printed_chars = view
            .calculated_characteristics(printed_world)
            .expect("printed World characteristics");
        assert!(printed_chars.supertypes.contains(&Supertype::World));
        assert_eq!(
            printed_chars.world_supertype_since(),
            Some(printed_world_timestamp)
        );
        assert_eq!(
            view.calculated_characteristics(first)
                .and_then(|chars| chars.world_supertype_since()),
            Some(simultaneous_grant_timestamp)
        );
        assert_eq!(
            view.calculated_characteristics(second)
                .and_then(|chars| chars.world_supertype_since()),
            Some(simultaneous_grant_timestamp)
        );

        let action = check_state_based_actions(&game)
            .into_iter()
            .find(|action| matches!(action, StateBasedAction::WorldRuleViolation { .. }))
            .expect("world rule violation");
        let StateBasedAction::WorldRuleViolation { permanents } = action else {
            unreachable!()
        };
        assert_eq!(permanents, vec![printed_world, first, second]);

        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert!(game.battlefield.is_empty());
        assert_eq!(game.player(alice).expect("Alice").graveyard.len(), 3);
    }

    #[test]
    fn u034_later_world_grant_uses_the_grant_timestamp_not_entry_timestamp() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let older_object = ordinary_enchantment(&mut game, alice, "Older Object");
        let later_printed_world = world_permanent(&mut game, alice, "Later Printed World");
        let later_grant_timestamp = game.effect_store.continuous_effects.current_timestamp() + 1;
        grant_world_at(&mut game, older_object, later_grant_timestamp);

        assert_eq!(
            check_state_based_actions(&game)
                .into_iter()
                .find(|action| matches!(action, StateBasedAction::WorldRuleViolation { .. })),
            Some(StateBasedAction::WorldRuleViolation {
                permanents: vec![later_printed_world]
            })
        );
    }

    #[test]
    fn u034_new_permanent_under_older_world_grant_uses_its_entry_timestamp() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let printed_world = world_permanent(&mut game, alice, "Printed World");
        let mut grant = ContinuousEffect::new(
            printed_world,
            alice,
            EffectTarget::AllPermanents,
            Modification::AddSupertypes(vec![Supertype::World]),
        );
        grant.timestamp = game.effect_store.continuous_effects.current_timestamp() + 1;
        game.effect_store.continuous_effects.add_effect(grant);
        game.mark_continuous_state_dirty();

        let newcomer = ordinary_enchantment(&mut game, alice, "Newly Affected World");
        let newcomer_entry = game
            .effect_store
            .continuous_effects
            .get_entry_timestamp(newcomer)
            .expect("newcomer entry timestamp");
        let newcomer_world_since = crate::derived_view::DerivedGameView::new(&game)
            .calculated_characteristics(newcomer)
            .and_then(|chars| chars.world_supertype_since());
        assert_eq!(newcomer_world_since, Some(newcomer_entry));
        assert_eq!(
            check_state_based_actions(&game)
                .into_iter()
                .find(|action| matches!(action, StateBasedAction::WorldRuleViolation { .. })),
            Some(StateBasedAction::WorldRuleViolation {
                permanents: vec![printed_world]
            })
        );
    }

    #[test]
    fn u035_counter_limit_removes_only_excess_and_queues_removal_event() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let permanent = counter_limited_permanent(&mut game, alice, &[(CounterType::Dream, 7)]);
        game.add_counters(permanent, CounterType::Dream, 10);

        assert!(check_state_based_actions(&game).contains(
            &StateBasedAction::CountersExceedMaximum {
                permanent,
                counter_type: CounterType::Dream,
                count: 3,
            }
        ));
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(
            game.object(permanent)
                .and_then(|object| object.counters.get(&CounterType::Dream).copied()),
            Some(7)
        );
        assert_eq!(game.effect_store.pending_trigger_events.len(), 1);
    }

    #[test]
    fn u035_smallest_active_limit_wins_without_touching_other_counter_kinds() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let permanent = counter_limited_permanent(
            &mut game,
            alice,
            &[(CounterType::Dream, 7), (CounterType::Dream, 5)],
        );
        game.add_counters(permanent, CounterType::Dream, 8);
        game.add_counters(permanent, CounterType::Time, 9);

        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        let object = game.object(permanent).expect("limited permanent");
        assert_eq!(object.counters.get(&CounterType::Dream), Some(&5));
        assert_eq!(object.counters.get(&CounterType::Time), Some(&9));
    }

    #[test]
    fn u035_lost_counter_limit_does_not_generate_a_state_based_action() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let permanent = counter_limited_permanent(&mut game, alice, &[(CounterType::Dream, 7)]);
        game.add_counters(permanent, CounterType::Dream, 10);
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::from_resolution(
                permanent,
                alice,
                vec![permanent],
                Modification::RemoveAllAbilities,
            ));

        assert!(!check_state_based_actions(&game).iter().any(|action| {
            matches!(
                action,
                StateBasedAction::CountersExceedMaximum {
                    permanent: candidate,
                    ..
                } if *candidate == permanent
            )
        }));
    }

    fn u036_space_sculptor_source(
        game: &mut GameState,
        controller: PlayerId,
        name: &str,
    ) -> ObjectId {
        let definition = crate::cards::CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(StaticAbility::space_sculptor()))
            .build();
        game.create_object_from_definition(&definition, controller, Zone::Battlefield)
    }

    fn u036_creature(game: &mut GameState, controller: PlayerId, name: &str) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    #[test]
    fn u036_sector_sba_uses_opponent_first_partitions_and_apnap_within_them() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Bob".into(),
                "Charlie".into(),
                "Dana".into(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let dana = PlayerId::from_index(3);
        game.turn.active_player = alice;
        let source = u036_space_sculptor_source(&mut game, alice, "Alice Sculptor");
        u036_space_sculptor_source(&mut game, charlie, "Charlie Sculptor");
        let alice_creature = u036_creature(&mut game, alice, "Alice Creature");
        let bob_creature = u036_creature(&mut game, bob, "Bob Creature");
        let charlie_creature = u036_creature(&mut game, charlie, "Charlie Creature");
        let dana_creature = u036_creature(&mut game, dana, "Dana Creature");

        let action = check_state_based_actions(&game)
            .into_iter()
            .find(|action| matches!(action, StateBasedAction::SectorDesignationChoices { .. }))
            .expect("sector assignment SBA");
        assert_eq!(
            action,
            StateBasedAction::SectorDesignationChoices {
                source,
                creatures: vec![
                    (bob, bob_creature),
                    (dana, dana_creature),
                    (alice, alice_creature),
                    (charlie, charlie_creature),
                ],
            }
        );
    }

    struct SectorDecisionMaker {
        choices: std::collections::VecDeque<usize>,
    }

    impl DecisionMaker for SectorDecisionMaker {
        fn decide_options(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            vec![self.choices.pop_front().unwrap_or(0)]
        }
    }

    #[test]
    fn u036_designations_are_noncopying_zone_scoped_and_expire_without_sculptor() {
        use crate::marker::SectorDesignation::{Alpha, Beta};

        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let source = u036_space_sculptor_source(&mut game, alice, "Space Sculptor");
        let copied_card = CardBuilder::new(CardId::new(), "Original")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let creature = game.create_object_from_card(&copied_card, alice, Zone::Battlefield);
        assert!(game.set_sector_designation(creature, Alpha));
        let independent_copy = game.create_object_from_card(&copied_card, alice, Zone::Battlefield);
        assert_eq!(game.sector_designation(creature), Some(Alpha));
        assert_eq!(game.sector_designation(independent_copy), None);
        let mut dm = SectorDecisionMaker {
            choices: [1].into_iter().collect(),
        };

        assert!(
            apply_state_based_actions_with(&mut game, &mut dm)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(game.sector_designation(creature), Some(Alpha));
        assert_eq!(game.sector_designation(independent_copy), Some(Beta));
        assert!(!game.permanents_are_in_same_sector(creature, independent_copy));

        let new_id = game
            .move_object_by_effect(creature, Zone::Exile)
            .expect("zone change creates a new object");
        assert_eq!(game.sector_designation(creature), None);
        assert_eq!(game.sector_designation(new_id), None);

        let source_snapshot =
            crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                game.object(source).expect("sculptor source"),
                &game,
            );
        game.stack.push(
            crate::game_state::StackEntry::ability(
                source,
                alice,
                crate::resolution::ResolutionProgram::default(),
            )
            .with_source_snapshot(source_snapshot),
        );
        game.move_object_by_effect(source, Zone::Graveyard);
        assert!(
            !check_state_based_actions(&game).contains(&StateBasedAction::ClearSectorDesignations),
            "a controlled ability whose source had space sculptor retains designations"
        );
        game.stack.pop();
        assert!(
            check_state_based_actions(&game).contains(&StateBasedAction::ClearSectorDesignations)
        );
        assert!(
            apply_state_based_actions(&mut game)
                .expect("replacement operation must finish without execution error")
        );
        assert_eq!(game.sector_designation(independent_copy), None);
    }
    fn check_sba_replacement_pause(mode: u8) {
        struct Answers {
            calls: usize,
            pause: bool,
            pending: bool,
        }
        impl crate::decision::DecisionMaker for Answers {
            fn decide_options(
                &mut self,
                _: &GameState,
                _: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                self.calls += 1;
                self.pending = self.pause && self.calls == 2;
                if self.pending { Vec::new() } else { vec![0] }
            }
            fn awaiting_choice(&self) -> bool {
                self.pending
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = legendary_creature_definition(90407, "Pending Legends");
        let mut legends = (0..4)
            .map(|index| {
                if mode == 1 {
                    world_permanent(&mut game, alice, "Pending World")
                } else if (mode == 2 && index > 0) || (mode == 3 && index > 1) {
                    let card = creature_card(90408 + index, "Pending Death", 2, 0);
                    game.create_object_from_card(&card, alice, Zone::Battlefield)
                } else {
                    game.create_object_from_definition(&definition, alice, Zone::Battlefield)
                }
            })
            .collect::<Vec<_>>();
        if mode == 1 {
            legends.rotate_right(1);
        }
        let apply = |game: &mut GameState, dm: &mut Answers| {
            if mode == 0 {
                apply_legend_rule_choice_from_group_with_decision_maker(
                    game, legends[0], &legends, dm,
                ).expect("legend choice transaction completes or suspends successfully");
            } else {
                let effects = crate::static_ability_processor::get_all_continuous_effects(game);
                let actions = check_state_based_actions_with_effects(game, &effects);
                let applied = if mode == 3 {
                    apply_state_based_actions_with_legend_choices(
                        game,
                        actions,
                        &[(legends[0], legends[..2].to_vec())],
                        &effects,
                        dm,
                    )
                    .expect("replacement operation must finish without execution error")
                } else {
                    apply_state_based_actions_from_actions_with(game, actions, &effects, dm)
                        .expect("replacement operation must finish without execution error")
                };
                assert_eq!(applied, !dm.awaiting_choice());
            }
        };
        let mut shields = Vec::new();
        for object in &legends[1..] {
            shields.push(game.effect_store.replacement_effects.add_one_shot_effect(
                crate::replacement::ReplacementEffect::with_matcher(
                    *object,
                    alice,
                    crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                        crate::target::ObjectFilter::specific(*object),
                        Some(Zone::Battlefield),
                        Some(Zone::Graveyard),
                    ),
                    crate::replacement::ReplacementAction::InteractiveChooseDestination {
                        destinations: vec![Zone::Exile, Zone::Graveyard],
                        description: "Choose destination".into(),
                    },
                ),
            ));
        }
        let mut dm = Answers {
            calls: 0,
            pause: true,
            pending: false,
        };
        apply(&mut game, &mut dm);
        assert!(dm.pending);
        assert_eq!(dm.calls, 2);
        for object in &legends {
            assert_eq!(
                game.object(*object).map(|object| object.zone),
                Some(Zone::Battlefield)
            );
        }
        for shield in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*shield)
                    .is_some()
            );
        }
        assert!(game.take_pending_trigger_events().is_empty());
        dm.calls = 0;
        dm.pause = false;
        dm.pending = false;
        apply(&mut game, &mut dm);
        assert_eq!(game.battlefield.len(), 1);
        for object in &legends[1..] {
            let moved = game.current_object_id_after_zone_change(*object).unwrap();
            assert_eq!(game.object(moved).unwrap().zone, Zone::Exile);
        }
        for shield in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*shield)
                    .is_none()
            );
        }
    }

    #[test]
    fn legend_rule_pending_replacement_keeps_every_candidate_and_one_shot() {
        check_sba_replacement_pause(0);
    }

    #[test]
    fn world_rule_pending_replacement_keeps_every_candidate_and_one_shot() {
        check_sba_replacement_pause(1);
    }

    #[test]
    fn creature_deaths_pending_replacement_roll_back_the_whole_sba_check() {
        check_sba_replacement_pause(2);
    }

    #[test]
    fn pending_nonlegend_replacement_restores_earlier_legend_group() {
        check_sba_replacement_pause(3);
    }
}

#[cfg(test)]
mod replacement_sba_zone_owner_contract_tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::decision::DecisionMaker;
    use crate::effect::{Effect, Value};
    use crate::ids::{CardId, StableId};
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::target::{ChooseSpec, ObjectFilter};
    struct Answers {
        originals: Vec<ObjectId>,
        stable: Vec<StableId>,
        keep: Option<ObjectId>,
        pause: bool,
        pending: bool,
        calls: usize,
        binding: bool,
    }
    impl DecisionMaker for Answers {
        fn decide_objects(
            &mut self,
            _: &GameState,
            ctx: &crate::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            if let Some(keep) = self.keep
                && ctx
                    .candidates
                    .iter()
                    .any(|candidate| candidate.legal && candidate.id == keep)
            {
                return vec![keep];
            }
            ctx.candidates
                .iter()
                .filter(|candidate| candidate.legal)
                .map(|candidate| candidate.id)
                .take(ctx.min)
                .collect()
        }
        fn decide_boolean(
            &mut self,
            game: &GameState,
            _: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.calls += 1;
            assert!(
                self.originals.iter().all(|id| game.object(*id).is_none()),
                "finish every original SBA before additions"
            );
            for stable in &self.stable {
                assert!(game.objects_in_deterministic_order().iter().any(|object| object.stable_id == *stable && object.zone == Zone::Graveyard));
            }
            if self.binding {
                let arrival = game
                    .objects_in_deterministic_order()
                    .into_iter()
                    .find(|object| object.stable_id == self.stable[0])
                    .unwrap();
                assert_eq!(
                    game.counter_count(arrival.id, CounterType::PlusOnePlusOne),
                    1
                );
            }
            self.pending = self.pause;
            !self.pending
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }
    fn creature(game: &mut GameState, player: PlayerId, toughness: i32) -> ObjectId {
        game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "SBA creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, toughness))
                .build(),
            player,
            Zone::Battlefield,
        )
    }
    fn check(path: u8, mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "SBA replacement")
                .card_types(vec![CardType::Artifact])
                .build(),
            bob,
            Zone::Battlefield,
        );
        let mut keep = None;
        let originals = match path {
            0 => vec![creature(&mut game, alice, 0), creature(&mut game, alice, 0)],
            1 => {
                let ids = vec![creature(&mut game, alice, 2), creature(&mut game, alice, 2)];
                for id in &ids {
                    game.mark_damage(*id, 2);
                }
                ids
            }
            2 => {
                let world = |game: &mut GameState| {
                    game.create_object_from_card(
                        &CardBuilder::new(CardId::new(), "SBA world")
                            .card_types(vec![CardType::Enchantment])
                            .supertypes(vec![Supertype::World])
                            .build(),
                        alice,
                        Zone::Battlefield,
                    )
                };
                let ids = vec![world(&mut game), world(&mut game)];
                world(&mut game);
                ids
            }
            3 => {
                let definition = crate::CardDefinitionBuilder::new(CardId::new(), "SBA legends")
                    .card_types(vec![CardType::Creature])
                    .supertypes(vec![Supertype::Legendary])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                keep =
                    Some(game.create_object_from_definition(&definition, alice, Zone::Battlefield));
                vec![
                    game.create_object_from_definition(&definition, alice, Zone::Battlefield),
                    creature(&mut game, alice, 0),
                ]
            }
            _ => {
                let definition = crate::CardDefinitionBuilder::new(CardId::new(), "SBA saga")
                    .card_types(vec![CardType::Enchantment])
                    .subtypes(vec![Subtype::Saga])
                    .with_chapter(1, vec![Effect::gain_life(0)])
                    .build();
                (0..2)
                    .map(|_| {
                        let id = game.create_object_from_definition(
                            &definition,
                            alice,
                            Zone::Battlefield,
                        );
                        game.object_mut(id)
                            .unwrap()
                            .add_counters(CounterType::Lore, 1);
                        id
                    })
                    .collect()
            }
        };
        let stable = originals
            .iter()
            .map(|id| game.object(*id).unwrap().stable_id)
            .collect::<Vec<_>>();
        let effects = match mode {
            1 => vec![Effect::gain_life(3), Effect::lose_life(Value::X)],
            3 => vec![
                Effect::new(crate::effects::PutCountersEffect::new(
                    CounterType::PlusOnePlusOne,
                    1,
                    ChooseSpec::tagged("it"),
                )),
                Effect::may(vec![Effect::gain_life(0)]),
            ],
            _ => vec![
                Effect::gain_life(3),
                Effect::may(vec![Effect::gain_life(4)]),
            ],
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                source,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::specific(originals[0]),
                    Some(Zone::Battlefield),
                    Some(Zone::Graveyard),
                ),
                ReplacementAction::Additionally(effects),
            ),
        );
        game.take_pending_trigger_events();
        let ids = game.next_object_id_counter();
        let objects = game.objects_in_deterministic_order().len();
        let mut queue = TriggerQueue::new();
        let mut dm = Answers {
            originals: originals.clone(),
            stable: stable.clone(),
            keep,
            pause: mode == 2,
            pending: false,
            calls: 0,
            binding: mode == 3,
        };
        let result = crate::game_loop::check_and_apply_sbas_with(&mut game, &mut queue, &mut dm);
        if mode == 1 {
            assert!(result.is_err(), "surface added SBA error");
            assert!(format!("{:?}", result.unwrap_err()).contains("UnresolvableValue"));
        } else if mode == 2 {
            assert!(result.is_ok());
            assert!(dm.awaiting_choice());
        } else {
            assert!(result.is_ok());
            assert!(originals.iter().all(|id| game.object(*id).is_none()));
            for id in &stable {
                assert!(
                    game.objects_in_deterministic_order()
                        .iter()
                        .any(|object| object.stable_id == *id && object.zone == Zone::Graveyard)
                );
            }
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(
                game.player(bob).unwrap().life,
                if mode == 3 { 20 } else { 27 }
            );
            assert_eq!(dm.calls, 1);
            if mode == 3 {
                let arrival = game
                    .objects_in_deterministic_order()
                    .into_iter()
                    .find(|object| object.stable_id == stable[0])
                    .unwrap();
                assert_eq!(
                    game.counter_count(arrival.id, CounterType::PlusOnePlusOne),
                    1
                );
            }
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
        }
        if mode == 1 || mode == 2 {
            assert!(originals.iter().all(|id| {
                game.object(*id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
            }));
            assert_eq!(game.player(bob).unwrap().life, 20);
            assert_eq!(game.next_object_id_counter(), ids);
            assert_eq!(game.objects_in_deterministic_order().len(), objects);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
            assert!(queue.entries.is_empty());
        }
        if mode == 2 {
            dm.pause = false;
            dm.pending = false;
            assert!(
                crate::game_loop::check_and_apply_sbas_with(&mut game, &mut queue, &mut dm).is_ok()
            );
            assert_eq!(game.player(bob).unwrap().life, 27);
            assert_eq!(dm.calls, 2);
            assert!(originals.iter().all(|id| game.object(*id).is_none()));
        }
    }
    #[test]
    fn zero_toughness_addition_follows_whole_batch() {
        check(0, 0);
    }
    #[test]
    fn zero_toughness_error_restores_batch() {
        check(0, 1);
    }
    #[test]
    fn zero_toughness_pending_replays_once() {
        check(0, 2);
    }
    #[test]
    fn zero_toughness_addition_binds_actual_arrival() {
        check(0, 3);
    }
    #[test]
    fn lethal_damage_addition_follows_whole_batch() {
        check(1, 0);
    }
    #[test]
    fn lethal_damage_error_restores_batch() {
        check(1, 1);
    }
    #[test]
    fn lethal_damage_pending_replays_once() {
        check(1, 2);
    }
    #[test]
    fn lethal_damage_addition_binds_actual_arrival() {
        check(1, 3);
    }
    #[test]
    fn world_addition_follows_whole_batch() {
        check(2, 0);
    }
    #[test]
    fn world_error_restores_batch() {
        check(2, 1);
    }
    #[test]
    fn world_pending_replays_once() {
        check(2, 2);
    }
    #[test]
    fn world_addition_binds_actual_arrival() {
        check(2, 3);
    }
    #[test]
    fn legend_and_death_addition_follows_whole_batch() {
        check(3, 0);
    }
    #[test]
    fn legend_and_death_error_restores_batch() {
        check(3, 1);
    }
    #[test]
    fn legend_and_death_pending_replays_once() {
        check(3, 2);
    }
    #[test]
    fn legend_and_death_addition_binds_actual_arrival() {
        check(3, 3);
    }
    #[test]
    fn saga_addition_follows_whole_batch() {
        check(4, 0);
    }
    #[test]
    fn saga_error_restores_batch() {
        check(4, 1);
    }
    #[test]
    fn saga_pending_replays_once() {
        check(4, 2);
    }
    #[test]
    fn saga_addition_binds_actual_arrival() {
        check(4, 3);
    }
}
