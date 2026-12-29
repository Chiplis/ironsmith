//! Trigger checking and queue management.
//!
//! This module contains the `check_triggers()` function that scans all permanents
//! for triggered abilities that match a game event.

use crate::filter::{ObjectFilterExt as _, PlayerFilterExt as _};
use std::collections::{HashMap, HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};

use crate::Effect;
use crate::FxMap;
use crate::ability::{AbilityKind, PresentationLabel, TriggeredAbility};
use crate::continuous::ContinuousEffect;
use crate::effect::Value;
use crate::events::EventKind;
use crate::filter::ObjectRef;
use crate::filter::{Comparison, ObjectFilter, player_filter_matches_game};
use crate::game_state::{GameState, Phase, Step};
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::resolution::ResolutionProgram;
use crate::snapshot::ObjectSnapshot;
use crate::static_abilities::{StaticAbilityId, TriggerDuplicationSourceMatcher};
use crate::target::{ChooseSpec, PlayerFilter};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

use super::Trigger;
use super::TriggerEvent;
use super::matcher_trait::{TriggerContext, TriggerMatcher};

const SPEED_RULE_SOURCE_NAME: &str = "Start your engines";
const SIEGE_DEFEAT_TRIGGER_ID: &str = "intrinsic_siege_defeat";

/// CR 801.7: the trigger event must happen entirely within range. A passive
/// "[player] is attacked" trigger that doesn't name the attacker observes only
/// the defending player being attacked (like the rule's "becomes blocked"
/// example, which excludes the unnamed blocker), so an attacking player
/// outside the controller's range doesn't stop it.
fn trigger_event_is_in_range_for(
    trigger: &crate::triggers::Trigger,
    game: &GameState,
    trigger_event: &TriggerEvent,
    controller: PlayerId,
    source: ObjectId,
    source_snapshot: Option<&ObjectSnapshot>,
) -> bool {
    if let Some(event) = trigger_event.downcast::<crate::events::PlayerAttackDeclarationEvent>()
        && trigger
            .downcast_ref::<crate::triggers::PlayerAttackDeclarationTrigger>()
            .is_some_and(|matcher| {
                matcher.grouping == ironsmith_core::trigger_model::PlayerAttackGrouping::Defender
                    && matcher.attacker == crate::target::PlayerFilter::Any
            })
    {
        return game.defender_event_is_within_range(
            controller,
            event.defender,
            Some(source),
            source_snapshot,
        );
    }
    trigger_event_is_in_range(game, trigger_event, controller, source, source_snapshot)
}

fn trigger_event_is_in_range(
    game: &GameState,
    trigger_event: &TriggerEvent,
    controller: PlayerId,
    source: ObjectId,
    source_snapshot: Option<&ObjectSnapshot>,
) -> bool {
    game.trigger_event_is_entirely_within_range(
        controller,
        trigger_event.inner(),
        Some(source),
        source_snapshot,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TriggerRegistryKey {
    effects_revision: u64,
    mutation_revision: u64,
    zone_revision: u64,
    continuous_context_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: Phase,
    step: Option<Step>,
    combat_phases_started_this_turn: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct TriggerRegistry {
    pub(crate) key: TriggerRegistryKey,
    by_kind: FxMap<EventKind, Vec<TriggerSubscriber>>,
    source_local_by_kind: FxMap<EventKind, FxMap<ObjectId, Vec<TriggerSubscriber>>>,
    wildcard: Vec<TriggerSubscriber>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TriggerSubscriber {
    ordinal: u32,
    source: ObjectId,
    ability_index: usize,
}

impl TriggerRegistry {
    fn subscribers_for(
        &self,
        kind: EventKind,
        event_object: Option<ObjectId>,
    ) -> Vec<TriggerSubscriber> {
        let mut subscribers = self.wildcard.clone();
        if let Some(kind_subscribers) = self.by_kind.get(&kind) {
            subscribers.extend(kind_subscribers.iter().copied());
        }
        if let Some(event_object) = event_object
            && let Some(source_subscribers) = self
                .source_local_by_kind
                .get(&kind)
                .and_then(|by_source| by_source.get(&event_object))
        {
            subscribers.extend(source_subscribers.iter().copied());
        }
        subscribers.sort_by_key(|subscriber| subscriber.ordinal);
        subscribers.dedup_by_key(|subscriber| subscriber.ordinal);
        subscribers
    }
}

pub(crate) fn speed_rule_source_id() -> ObjectId {
    ObjectId::from_raw(0)
}

pub(crate) fn is_speed_rule_trigger(entry: &TriggeredAbilityEntry) -> bool {
    entry.source == speed_rule_source_id() && entry.source_name == SPEED_RULE_SOURCE_NAME
}

pub(crate) fn is_intrinsic_siege_defeat_trigger(entry: &TriggeredAbilityEntry) -> bool {
    entry
        .ability
        .trigger
        .downcast_ref::<crate::triggers::CustomTrigger>()
        .is_some_and(|trigger| trigger.id == SIEGE_DEFEAT_TRIGGER_ID)
}

/// CR 107.3g/107.3m: a permanent's X is 0 except for the enters-the-battlefield
/// abilities of the object a cast X spell became.
pub(crate) fn source_entry_x(
    trigger_event: &TriggerEvent,
    source: ObjectId,
    zone: crate::zone::Zone,
    x: Option<u32>,
) -> Option<u32> {
    if zone != crate::zone::Zone::Battlefield {
        return x;
    }
    let entering = trigger_event
        .downcast::<crate::events::zones::EnterBattlefieldEvent>()
        .is_some_and(|event| event.object == source)
        || trigger_event
            .downcast::<crate::events::zones::ZoneChangeEvent>()
            .is_some_and(|event| {
                event.to == crate::zone::Zone::Battlefield
                    && (event.result_objects.contains(&source) || event.objects.contains(&source))
            });
    // CR 702.37f: X chosen while turning a morph face up is available to the
    // permanent's turned-face-up abilities.
    let turned_face_up = trigger_event
        .downcast::<crate::events::other::TurnedFaceUpEvent>()
        .is_some_and(|event| event.permanent == source);
    if entering || turned_face_up { x } else { None }
}

fn trigger_entry_x_value(trigger_event: &TriggerEvent, fallback: Option<u32>) -> Option<u32> {
    trigger_event
        .downcast::<crate::events::other::BecameMonstrousEvent>()
        .map(|event| event.n)
        .or_else(|| {
            trigger_event
                .downcast::<crate::events::spells::AbilityActivatedEvent>()
                .and_then(|event| event.x_value)
        })
        .or_else(|| {
            trigger_event
                .downcast::<crate::events::other::KeywordActionEvent>()
                .and_then(|event| event.x_value)
        })
        .or(fallback)
}

fn dynamic_soulshift_value_from_choose_spec(spec: &ChooseSpec) -> Option<&Value> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => dynamic_soulshift_value_from_choose_spec(spec),
        ChooseSpec::Object(filter) => {
            if filter.zone != Some(Zone::Graveyard)
                || filter.owner != Some(PlayerFilter::You)
                || !filter.subtypes.contains(&Subtype::Spirit)
            {
                return None;
            }
            match filter.mana_value.as_ref()? {
                Comparison::LessThanOrEqualExpr(value) => Some(value.as_ref()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn count_filter_from_trigger_lki(
    game: &GameState,
    trigger_event: &TriggerEvent,
    controller: PlayerId,
    source: ObjectId,
    filter: &ObjectFilter,
) -> i32 {
    let filter_ctx = game.filter_context_for(controller, Some(source));
    let mut seen = HashSet::new();
    let mut count = 0i32;

    for object in game.objects_in_deterministic_order() {
        if filter.matches(object, &filter_ctx, game) {
            seen.insert(object.stable_id);
            count = count.saturating_add(1);
        }
    }

    if let Some(zone_change) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>() {
        for snapshot in zone_change.snapshots() {
            if !seen.insert(snapshot.stable_id) {
                continue;
            }
            if filter.matches_snapshot(snapshot, &filter_ctx, game) {
                count = count.saturating_add(1);
            }
        }
    } else if let Some(snapshot) = trigger_event.snapshot()
        && seen.insert(snapshot.stable_id)
        && filter.matches_snapshot(snapshot, &filter_ctx, game)
    {
        count = count.saturating_add(1);
    }

    count
}

fn resolve_dynamic_soulshift_lki_value(
    game: &GameState,
    trigger_event: &TriggerEvent,
    controller: PlayerId,
    source: ObjectId,
    value: &Value,
) -> Option<i32> {
    match value {
        Value::SurfaceHinted { value, .. } => {
            resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, value)
        }
        Value::Fixed(value) => Some(*value),
        Value::Add(left, right) => Some(
            resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, left)?
                .saturating_add(resolve_dynamic_soulshift_lki_value(
                    game,
                    trigger_event,
                    controller,
                    source,
                    right,
                )?),
        ),
        Value::Scaled(value, multiplier) => {
            resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, value)
                .map(|value| value.saturating_mul(*multiplier))
        }
        Value::DividedRoundedDown(value, divisor) if *divisor != 0 => {
            resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, value)
                .map(|value| value.div_euclid(*divisor))
        }
        Value::Min(left, right) => Some(
            resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, left)?
                .min(resolve_dynamic_soulshift_lki_value(
                    game,
                    trigger_event,
                    controller,
                    source,
                    right,
                )?),
        ),
        Value::Count(filter) => Some(count_filter_from_trigger_lki(
            game,
            trigger_event,
            controller,
            source,
            filter,
        )),
        Value::CountScaled(filter, multiplier) => Some(
            count_filter_from_trigger_lki(game, trigger_event, controller, source, filter)
                .saturating_mul(*multiplier),
        ),
        _ => None,
    }
}

fn captured_dynamic_soulshift_x_value(
    game: &GameState,
    trigger_event: &TriggerEvent,
    controller: PlayerId,
    source: ObjectId,
    trigger_ability: &TriggeredAbility,
) -> Option<u32> {
    let value = trigger_ability
        .choices
        .iter()
        .find_map(dynamic_soulshift_value_from_choose_spec)?;
    let resolved =
        resolve_dynamic_soulshift_lki_value(game, trigger_event, controller, source, value)?;
    u32::try_from(resolved.max(0)).ok()
}

fn freeze_soulshift_object_filter(mut filter: ObjectFilter, x_value: u32) -> ObjectFilter {
    if matches!(filter.mana_value, Some(Comparison::LessThanOrEqualExpr(_))) {
        filter.mana_value = Some(Comparison::LessThanOrEqual(x_value as i32));
    }
    filter
}

fn freeze_soulshift_choose_spec(spec: &ChooseSpec, x_value: u32) -> ChooseSpec {
    match spec {
        ChooseSpec::SurfaceHinted { spec, hints } => ChooseSpec::SurfaceHinted {
            spec: Box::new(freeze_soulshift_choose_spec(spec, x_value)),
            hints: hints.clone(),
        },
        ChooseSpec::Target(spec) => {
            ChooseSpec::Target(Box::new(freeze_soulshift_choose_spec(spec, x_value)))
        }
        ChooseSpec::WithCount(spec, count) => ChooseSpec::WithCount(
            Box::new(freeze_soulshift_choose_spec(spec, x_value)),
            *count,
        ),
        ChooseSpec::WithCountValue(spec, count, value) => ChooseSpec::WithCountValue(
            Box::new(freeze_soulshift_choose_spec(spec, x_value)),
            *count,
            value.clone(),
        ),
        ChooseSpec::Object(filter) => {
            ChooseSpec::Object(freeze_soulshift_object_filter(filter.clone(), x_value))
        }
        _ => spec.clone(),
    }
}

fn freeze_soulshift_effect(effect: Effect, x_value: u32) -> Effect {
    // The return is optional. Target extraction reads the nested program
    // as well as the top-level choices, so both need the pre-death value.
    if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect>() {
        let mut may = may.clone();
        may.effects = may.effects.into_iter()
            .map(|nested| freeze_soulshift_effect(nested, x_value))
            .collect();
        return Effect::new(may);
    }
    if let Some(return_effect) =
        effect.downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
    {
        let mut return_effect = return_effect.clone();
        return_effect.target = freeze_soulshift_choose_spec(&return_effect.target, x_value);
        return Effect::new(return_effect);
    }
    effect
}

fn queued_triggered_ability(
    trigger_ability: &TriggeredAbility,
    dynamic_soulshift_x: Option<u32>,
) -> TriggeredAbility {
    let (effects, choices) = if let Some(x_value) = dynamic_soulshift_x {
        let effects = trigger_ability
            .effects
            .clone()
            .try_map_effects(|effect| Ok::<Effect, ()>(freeze_soulshift_effect(effect, x_value)))
            .expect("freezing soulshift effects should be infallible");
        let choices = trigger_ability
            .choices
            .iter()
            .map(|choice| freeze_soulshift_choose_spec(choice, x_value))
            .collect();
        (effects, choices)
    } else {
        (
            trigger_ability.effects.clone(),
            trigger_ability.choices.clone(),
        )
    };

    TriggeredAbility {
        trigger: trigger_ability.trigger.clone(),
        effects,
        choices,
        intervening_if: trigger_ability.intervening_if.clone(),
        presentation_label: trigger_ability.presentation_label.clone(),
    }
}

/// Stable, structural identity for a trigger definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TriggerIdentity(pub u64);

/// Stable key for remembering whether a state trigger is currently true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActiveStateTriggerKey {
    pub source_stable_id: StableId,
    pub trigger_identity: TriggerIdentity,
    pub watched_object: Option<ObjectId>,
}

/// A triggered ability that needs to go on the stack.
#[derive(Debug, Clone)]
pub struct TriggeredAbilityEntry {
    pub linked_exile_owner: Option<crate::linked_exile::LinkedExileOwner>,
    pub source_number_owner: Option<crate::linked_exile::LinkedExileOwner>,
    /// The source permanent that has the triggered ability.
    pub source: ObjectId,
    /// The controller of the triggered ability.
    pub controller: PlayerId,
    /// X value to use when resolving this trigger (if any).
    pub x_value: Option<u32>,
    /// Numeric value derived by the trigger from the matched event context.
    pub event_value_amount: Option<i32>,
    /// The triggered ability definition.
    pub ability: TriggeredAbility,
    /// The event that triggered this ability (for "intervening if" checks).
    pub triggering_event: TriggerEvent,
    /// Stable instance ID of the source (persists across zone changes).
    pub source_stable_id: StableId,
    /// Name of the source for display purposes.
    pub source_name: String,
    /// Source snapshot captured earlier when available.
    pub source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
    /// Tagged objects captured at trigger time for delayed/tagged follow-up effects.
    pub tagged_objects:
        std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    /// What kind of ability source produced this trigger.
    pub source_kind: TriggeredAbilitySourceKind,
    /// Structural identity of this trigger ability.
    pub trigger_identity: TriggerIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TriggeredAbilitySourceKind {
    #[default]
    Object,
    DungeonRoom,
    /// An inherent triggered ability created by the rules rather than an object.
    GameRule,
}

/// A pending cost that can be paid as a special action to cancel a delayed
/// trigger before its matching event occurs.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingDelayedTriggerPayment {
    pub player: PlayerId,
    pub cost: crate::cost::TotalCost,
    /// Source identity used for cost checks and payment provenance. This may
    /// name an object that has since changed zones; mana-only payments remain
    /// valid because the obligation belongs to the delayed registration.
    pub source: ObjectId,
}

/// A delayed trigger that waits for a specific event to occur.
#[derive(Debug, Clone)]
pub struct DelayedTrigger {
    pub source_collection_scope: Option<ironsmith_core::effect::SourceCollectionScope>,
    pub linked_exile_owner: Option<crate::linked_exile::LinkedExileOwner>,
    pub source_number_owner: Option<crate::linked_exile::LinkedExileOwner>,
    /// The trigger condition to wait for.
    pub trigger: Trigger,
    pub persistent_player_rule: Option<String>,
    pub intervening_if: Option<crate::effect::Condition>,
    /// Effects to execute when the trigger fires.
    pub effects: ResolutionProgram,
    /// Whether this is a one-shot trigger (fires once then is removed).
    pub one_shot: bool,
    /// X value captured when the delayed trigger was scheduled (if any).
    pub x_value: Option<u32>,
    /// Optional minimum turn number before this delayed trigger can fire.
    pub not_before_turn: Option<u32>,
    /// Optional turn number after which this delayed trigger expires.
    pub expires_at_turn: Option<u32>,
    /// Registration expires before events on its controller's first turn
    /// whose turn number is greater than this anchor.
    pub expires_before_controller_turn_after: Option<u32>,
    pub expires_after_controller_turn_after: Option<u32>,
    /// Whether this delayed trigger expires as the current combat ends.
    pub expires_at_end_of_combat: bool,
    /// "That turn": the registration belongs to the extra turn queued at this
    /// slot of `TurnStore::extra_turns` (CR 500.7, 603.7). It can't trigger
    /// until that turn begins, is rebound to that turn's number when it does,
    /// and ceases to exist if that turn is skipped.
    pub bound_extra_turn_index: Option<usize>,
    /// Collection-scoped lifetime captured when the trigger was registered.
    pub while_any_tagged_object_in_zone: Option<(crate::tag::TagKey, crate::zone::Zone)>,
    /// "For as long as this creature remains tapped": the registration ends
    /// once this permanent untaps or leaves the battlefield (CR 611.2b).
    pub while_source_tapped: Option<ObjectId>,
    /// Specific objects this trigger targets.
    pub target_objects: Vec<ObjectId>,
    /// Optional source object to use for the triggered ability when it fires.
    /// If unset, the watched/target object is used as the source.
    pub ability_source: Option<ObjectId>,
    /// Stable source identity captured when the delayed trigger was scheduled.
    pub ability_source_stable_id: Option<StableId>,
    /// Source display name captured when the delayed trigger was scheduled.
    pub ability_source_name: Option<String>,
    /// Source snapshot captured when the delayed trigger was scheduled.
    pub ability_source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
    /// The controller of this delayed trigger.
    pub controller: PlayerId,
    /// Target choices for when the trigger resolves (e.g., haunt effects that target a player).
    pub choices: Vec<crate::target::ChooseSpec>,
    /// Tagged objects captured when this delayed trigger was created.
    pub tagged_objects:
        std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    /// Player references captured when the delayed trigger was registered.
    pub tagged_players: std::collections::HashMap<crate::tag::TagKey, Vec<crate::ids::PlayerId>>,
    /// Selected actor inherited at delayed registration; a new combat observation leaves this absent.
    pub defending_player_reference: Option<crate::combat_state::DefendingPlayerReference>,
    /// Optional payment window that removes this registration when paid.
    pub prepayment: Option<PendingDelayedTriggerPayment>,
    /// Prevention shield whose accumulated prevented damage supplies the
    /// numeric value for this delayed ability.
    pub prevention_shield: Option<crate::prevention::PreventionShieldId>,
}

/// Whether a "for as long as this permanent remains tapped" delayed
/// registration is still live: the same object is on the battlefield, not
/// phased out, and tapped.
pub(crate) fn delayed_source_remains_tapped(game: &GameState, source: ObjectId) -> bool {
    game.object(source)
        .is_some_and(|object| object.zone == crate::zone::Zone::Battlefield)
        && !game.is_phased_out(source)
        && game.is_tapped(source)
}

impl DelayedTrigger {
    /// The player whose turns bound this registration's next-turn duration:
    /// a resolved `duration_player` (exposed as the delayed duration player
    /// tag) or else its controller.
    pub fn duration_owner(&self) -> PlayerId {
        self.tagged_players
            .get(ironsmith_core::DELAYED_DURATION_PLAYER_TAG)
            .and_then(|players| players.first().copied())
            .unwrap_or(self.controller)
    }
}

/// Queue of triggered abilities waiting to be put on the stack.
#[derive(Debug, Clone, Default)]
pub struct TriggerQueue {
    /// Pending triggered abilities.
    pub entries: Vec<TriggeredAbilityEntry>,
    /// Event-time frozen alternatives are not triggered occurrences until chosen.
    pub(crate) class_event_choices: Vec<super::class_event_choice::PendingTriggerClassChoice>,
    /// Ability-triggered events generated when entries first become pending.
    ability_triggered_events: Vec<(TriggerEvent, Vec<crate::ConditionExpr>)>,
}

const ATTACHED_SOURCE_TAG: &str = "attached_source";

impl TriggerQueue {
    /// Create a new empty trigger queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a triggered ability to the queue.
    pub fn add(&mut self, entry: TriggeredAbilityEntry) {
        // A retained instruction-boundary occurrence already notified its
        // observers. Crossing a nested queue must not trigger it again.
        if entry.triggering_event.trigger_entry_announced() {
            self.entries.push(entry);return;
        }
        let source_snapshot = entry.source_snapshot.clone();
        let zone_change_cause = entry
            .triggering_event
            .downcast::<crate::events::ZoneChangeEvent>()
            .map(|zone_change| crate::events::AbilityTriggerZoneChangeCause {
                from: zone_change.from,
                to: zone_change.to,
                destination_objects: zone_change.destination_objects().to_vec(),
            });
        let mut event = TriggerEvent::new(
            crate::events::AbilityTriggeredEvent::new(
                entry.source,
                entry.source_stable_id,
                entry.controller,
                entry.trigger_identity,
            )
            .with_source_snapshot(source_snapshot.clone()),
            entry.triggering_event.provenance(),
        );
        if !entry.triggering_event.is_direct_trigger_invocation() {
            let triggered=event.downcast::<crate::events::AbilityTriggeredEvent>().unwrap().clone()
                .with_cause(entry.triggering_event.kind(),entry.triggering_event.object_id(),zone_change_cause);
            event=event.with_inner_event(triggered);
        }
        if let Some(source_snapshot) = source_snapshot {
            event = event.with_source_snapshot(source_snapshot);
        }
        // "For the first time each turn" is an event-history gate checked at
        // match time, not a limit on how often the ability triggers.
        fn collect_limits(condition: &crate::ConditionExpr, limits: &mut Vec<crate::ConditionExpr>) {
            match condition {
                crate::ConditionExpr::MaxTimesEachTurn(_) | crate::ConditionExpr::MaxTriggersPerObject(_) => limits.push(condition.clone()),
                crate::ConditionExpr::And(left, right) => { collect_limits(left, limits); collect_limits(right, limits); }
                _ => {},
            }
        }
        let mut trigger_limit = Vec::new();
        if let Some(condition) = entry.ability.intervening_if.as_ref() { collect_limits(condition, &mut trigger_limit); }
        self.ability_triggered_events.push((event, trigger_limit));
        self.entries.push(entry);
    }

    /// Publish a successful action's pre-cost queue without creating new
    /// AbilityTriggered notifications for the same captured occurrences.
    pub(crate) fn append_captured(&mut self, mut captured: Self) {
        self.entries.append(&mut captured.entries);
        self.class_event_choices.append(&mut captured.class_event_choices);
        self.ability_triggered_events
            .append(&mut captured.ability_triggered_events);
    }

    /// Transfer a complete captured queue across a nested action boundary.
    pub(crate) fn defer_into_game(&mut self, game: &mut GameState) {
        game.effect_store.pending_trigger_class_choices.append(&mut self.class_event_choices);
        game.defer_trigger_entries(self.take_all());
    }

    /// Restore an already-announced trigger after an interactive choice paused stacking.
    pub(crate) fn requeue(&mut self, entry: TriggeredAbilityEntry) {
        self.entries.push(entry);
    }

    pub(crate) fn take_ability_triggered_events(&mut self) -> Vec<(TriggerEvent, Vec<crate::ConditionExpr>)> {
        std::mem::take(&mut self.ability_triggered_events)
    }

    pub(crate) fn has_ability_triggered_events(&self) -> bool {
        !self.ability_triggered_events.is_empty()
    }

    /// Returns true if the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.class_event_choices.is_empty()
    }

    /// No queued ability programs or still-undelivered AbilityTriggered
    /// notifications. Recovery boundaries must not use the entries-only
    /// `is_empty` check after entries have been drained for ordering.
    pub fn is_fully_empty(&self) -> bool {
        self.entries.is_empty() && self.class_event_choices.is_empty() && self.ability_triggered_events.is_empty()
    }

    /// Clear all entries from the queue.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.class_event_choices.clear();
        self.ability_triggered_events.clear();
    }

    /// Take all entries, leaving the queue empty.
    pub fn take_all(&mut self) -> Vec<TriggeredAbilityEntry> {
        std::mem::take(&mut self.entries)
    }
}

/// Authored occurrences use immutable acquisition evidence. Historical
/// unstamped definitions keep their old identity and execution semantics.
pub fn compute_trigger_identity(trigger_ability: &TriggeredAbility) -> TriggerIdentity {
    if let Some(identity) = trigger_ability.trigger
        .acquired_identity(trigger_ability.effects.retained_trigger_definition())
    {
        return identity;
    }
    trigger_ability.trigger.legacy_text_identity.unwrap_or_else(|| compute_trigger_matching_identity(trigger_ability))
}

/// Structural equivalence for optional UI ordering automation. Acquisition
/// identity includes the host and ability origin, so it must remain separate
/// for trigger history even when two sources have matching abilities.
pub(crate) fn compute_trigger_matching_identity(trigger_ability: &TriggeredAbility) -> TriggerIdentity {
    let mut hasher = DefaultHasher::new();
    trigger_ability.trigger.hash_matcher(&mut hasher);
    trigger_ability
        .effects
        .all_effects()
        .len()
        .hash(&mut hasher);
    trigger_ability.choices.len().hash(&mut hasher);
    trigger_ability.intervening_if.is_some().hash(&mut hasher);
    for effect in trigger_ability.effects.all_effects() {
        crate::trigger_identity::hash_effect(&mut hasher, effect);
    }
    for choice in &trigger_ability.choices {
        choice.hash(&mut hasher);
    }
    if let Some(condition) = &trigger_ability.intervening_if {
        condition.hash(&mut hasher);
    }
    TriggerIdentity(hasher.finish())
}

// An ability collection is immutable while its Arc is shared. Any mutable
// access through Arc::make_mut invalidates Weak identities, including when
// only one strong owner remains. Cache addresses never enter the public hash.
thread_local! {
    static SHARED_TRIGGER_IDENTITIES: std::cell::RefCell<HashMap<(usize, usize),
        (std::sync::Weak<Vec<crate::ability::Ability>>, TriggerIdentity)>> = Default::default();
}

fn shared_trigger_identity(
    abilities: &std::sync::Arc<Vec<crate::ability::Ability>>,
    index: usize,
) -> Option<TriggerIdentity> {
    let AbilityKind::Triggered(triggered) = &abilities.get(index)?.kind else {
        return None;
    };
    let key = (std::sync::Arc::as_ptr(abilities) as usize, index);
    if let Some(identity) = SHARED_TRIGGER_IDENTITIES.with(|cache| {
        cache.borrow().get(&key).and_then(|(weak, identity)| {
            weak.upgrade()
                .filter(|live| std::sync::Arc::ptr_eq(live, abilities))
                .map(|_| *identity)
        })
    }) {
        return Some(identity);
    }
    let identity = compute_trigger_identity(triggered);
    SHARED_TRIGGER_IDENTITIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        // Disposable cache capacity, not a bound on trigger discovery.
        if cache.len() >= 4096 {
            cache.retain(|_, (weak, _)| weak.strong_count() != 0);
            if cache.len() >= 4096 {
                cache.clear();
            }
        }
        cache.insert(key, (std::sync::Arc::downgrade(abilities), identity));
    });
    Some(identity)
}

/// Compute a structural identity for a delayed trigger.
pub fn compute_delayed_trigger_identity(delayed: &DelayedTrigger) -> TriggerIdentity {
    let mut hasher = DefaultHasher::new();
    delayed.trigger.hash_matcher(&mut hasher);
    delayed.effects.all_effects().len().hash(&mut hasher);
    // Distinct batches can share the source, cleanup event and effect shape.
    // Keep their simultaneous-match alternatives separate (CR 603.7b).
    delayed.target_objects.hash(&mut hasher);
    delayed.one_shot.hash(&mut hasher);
    delayed.not_before_turn.hash(&mut hasher);
    delayed.expires_at_turn.hash(&mut hasher);
    delayed.expires_at_end_of_combat.hash(&mut hasher);
    delayed.controller.hash(&mut hasher);
    delayed.persistent_player_rule.hash(&mut hasher);
    delayed.intervening_if.hash(&mut hasher);
    for effect in delayed.effects.all_effects() {
        crate::trigger_identity::hash_effect(&mut hasher, effect);
    }
    TriggerIdentity(hasher.finish())
}

fn battlefield_has_static_ability_with_effects(
    game: &GameState,
    ability_id: StaticAbilityId,
    all_effects: &[ContinuousEffect],
) -> bool {
    let view = crate::derived_view::DerivedGameView::from_effects(game, all_effects.to_vec());
    battlefield_has_static_ability_with_view(game, ability_id, &view)
}

fn battlefield_has_static_ability_with_view(
    game: &GameState,
    ability_id: StaticAbilityId,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    game.battlefield.iter().any(|&obj_id| {
        let Some(obj) = game.object(obj_id) else {
            return false;
        };
        let static_abilities = view
            .calculated_characteristics(obj_id)
            .map(|chars| chars.static_abilities)
            .unwrap_or_else(|| {
                obj.abilities
                    .iter()
                    .filter_map(|ability| {
                        let AbilityKind::Static(static_ability) = &ability.kind else {
                            return None;
                        };
                        Some(static_ability.clone())
                    })
                    .collect::<Vec<_>>()
                    .into()
            });
        static_abilities
            .iter()
            .any(|static_ability| static_ability.id() == ability_id)
    })
}

fn event_has_creature_entering_battlefield(game: &GameState, trigger_event: &TriggerEvent) -> bool {
    let Some(zone_change) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>()
    else {
        return false;
    };
    if !zone_change.is_etb() {
        return false;
    }

    zone_change.objects.iter().any(|object_id| {
        game.object(*object_id)
            .is_some_and(|obj| game.object_has_card_type(obj.id, CardType::Creature))
            || zone_change.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.object_id == *object_id
                    && snapshot.card_types.contains(&CardType::Creature)
            })
    })
}

fn suppresses_creature_etb_triggers(game: &GameState, trigger_event: &TriggerEvent) -> bool {
    suppresses_creature_etb_triggers_with_effects(game, trigger_event, None)
}

fn suppresses_creature_etb_triggers_with_effects(
    game: &GameState,
    trigger_event: &TriggerEvent,
    all_effects: Option<&[ContinuousEffect]>,
) -> bool {
    if !event_has_creature_entering_battlefield(game, trigger_event) {
        return false;
    }

    if let Some(effects) = all_effects {
        return battlefield_has_static_ability_with_effects(
            game,
            StaticAbilityId::CreaturesEnteringDontCauseAbilitiesToTrigger,
            effects,
        );
    }

    let effects = game.all_continuous_effects();
    battlefield_has_static_ability_with_effects(
        game,
        StaticAbilityId::CreaturesEnteringDontCauseAbilitiesToTrigger,
        &effects,
    )
}

fn trigger_source_matches_duplication_filter(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    entry: &TriggeredAbilityEntry,
    controller: PlayerId,
    static_source: ObjectId,
    filter: &ObjectFilter,
) -> bool {
    let ctx = game.filter_context_for(controller, Some(static_source));

    if let Some(snapshot) = entry.source_snapshot.as_ref() {
        return filter.matches_snapshot(snapshot, &ctx, game);
    }

    let Some(source_obj) = game.object(entry.source) else {
        return false;
    };
    let snapshot = match ObjectSnapshot::try_from_object_with_calculated_characteristics_and_effects(
        source_obj,
        game,
        view.effects(),
    ) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            game.record_token_resource_failure(&error);
            return false;
        }
    };
    filter.matches_snapshot(&snapshot, &ctx, game)
}

pub(crate) fn retain_unsuppressed_trigger_occurrences(game:&GameState,entries:&mut Vec<TriggeredAbilityEntry>) {
    let view=crate::derived_view::DerivedGameView::new(game);
    remove_suppressed_triggers(game,&view,entries);
}

fn trigger_event_matches_duplication_matcher(
    game: &GameState,
    entry: &TriggeredAbilityEntry,
    controller: PlayerId,
    static_source: ObjectId,
    matcher: &Trigger,
) -> bool {
    if entry.triggering_event.is_direct_trigger_invocation() {return false;}
    let ctx = TriggerContext::for_source(static_source, controller, game);
    matcher.matches(&entry.triggering_event, &ctx)
}

fn trigger_entry_matches_specs(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    entry: &TriggeredAbilityEntry,
    controller: PlayerId,
    static_source: ObjectId,
    source_filter: Option<&ObjectFilter>,
    event_matcher: Option<&Trigger>,
    source_matcher: TriggerDuplicationSourceMatcher,
) -> bool {
    match source_matcher {
        TriggerDuplicationSourceMatcher::ObjectAbility => {
            if entry.source_kind != TriggeredAbilitySourceKind::Object {
                return false;
            }
        }
        TriggerDuplicationSourceMatcher::DungeonRoomAbilityOwnedByStaticController => {
            if entry.source_kind != TriggeredAbilitySourceKind::DungeonRoom
                || entry.controller != controller
            {
                return false;
            }
        }
    }
    if let Some(filter) = source_filter
        && !trigger_source_matches_duplication_filter(
            game,
            view,
            entry,
            controller,
            static_source,
            filter,
        )
    {
        return false;
    }
    if let Some(matcher) = event_matcher
        && !trigger_event_matches_duplication_matcher(
            game,
            entry,
            controller,
            static_source,
            matcher,
        )
    {
        return false;
    }
    true
}

fn additional_trigger_copies_for_entry(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    entry: &TriggeredAbilityEntry,
) -> usize {
    let mut copies = 0usize;

    let mut trigger_sources = game.battlefield.clone();
    trigger_sources.extend_from_slice(game.face_up_planar_objects());
    for obj_id in trigger_sources {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        let Some(static_abilities) = view.static_abilities_rc(obj_id) else {
            continue;
        };

        for static_ability in static_abilities.iter() {
            let Some(spec) = static_ability.trigger_duplication_spec() else {
                continue;
            };
            if !trigger_entry_matches_specs(
                game,
                view,
                entry,
                game.controller_of(obj),
                obj_id,
                spec.source_filter.as_ref(),
                spec.event_matcher.as_ref(),
                spec.source_matcher,
            ) {
                continue;
            }
            copies = copies.saturating_add(spec.copies);
        }
    }

    // Resolved rules keyed to the triggering object itself (Lwaxana Troi,
    // Charming Guest): they apply whatever abilities that object has.
    if entry.source_kind == TriggeredAbilitySourceKind::Object {
        let current_turn = game.turn.turn_number;
        for effect in &game.effect_store.trigger_multiplier_effects {
            if effect.object == entry.source && effect.is_active(game, current_turn) {
                copies = copies.saturating_add(effect.copies);
            }
        }
    }

    // CR 603.10a: a leaves-the-battlefield ability looks back in time, using
    // the abilities that existed immediately before the event. A duplicator
    // that left in the same event (Teysa Karlov dying alongside the other
    // creatures) still makes those death triggers trigger an additional time.
    for_each_departed_lookback_static(game, entry, |snapshot, static_ability| {
        let Some(spec) = static_ability.trigger_duplication_spec() else {
            return;
        };
        if trigger_entry_matches_specs(
            game,
            view,
            entry,
            snapshot.controller,
            snapshot.object_id,
            spec.source_filter.as_ref(),
            spec.event_matcher.as_ref(),
            spec.source_matcher,
        ) {
            copies = copies.saturating_add(spec.copies);
        }
    });

    copies
}

/// Visit the battlefield static abilities of permanents that left the
/// battlefield in the entry's triggering event, from their look-back
/// snapshots, when the triggered ability itself looks back (CR 603.10a).
/// Permanents still on the battlefield are covered by the live scans.
fn for_each_departed_lookback_static(
    game: &GameState,
    entry: &TriggeredAbilityEntry,
    mut visit: impl FnMut(&ObjectSnapshot, &crate::static_abilities::StaticAbility),
) {
    let event = &entry.triggering_event;
    if event.lookback_source_snapshots().is_empty()
        || !entry.ability.trigger.looks_back_for_source(event)
    {
        return;
    }
    for snapshot in event.lookback_source_snapshots() {
        if snapshot.zone != Zone::Battlefield || game.battlefield.contains(&snapshot.object_id) {
            continue;
        }
        for ability in snapshot.abilities.iter() {
            let AbilityKind::Static(static_ability) = &ability.kind else {
                continue;
            };
            if !ability.functions_in(&Zone::Battlefield) {
                continue;
            }
            visit(snapshot, static_ability);
        }
    }
}

fn trigger_is_suppressed(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    entry: &TriggeredAbilityEntry,
) -> bool {
    // "Changing targets this way doesn't trigger abilities of permanents
    // named <name>" (Psychic Battle).
    if let Some(targeted) = entry
        .triggering_event
        .downcast::<crate::events::spells::BecomesTargetedEvent>()
        && let Some(name) = targeted.untriggered_source_name.as_deref()
        && entry.source_name.eq_ignore_ascii_case(name)
    {
        return true;
    }
    for &obj_id in &game.battlefield {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        let Some(static_abilities) = view.static_abilities_rc(obj_id) else {
            continue;
        };

        for static_ability in static_abilities.iter() {
            let Some(spec) = static_ability.trigger_suppression_spec() else {
                continue;
            };
            // A ward-only suppression is applied where ward triggers are
            // created (`targeting::ward`), not to other triggered abilities.
            if spec.ward_only {
                continue;
            }
            if trigger_entry_matches_specs(
                game,
                view,
                entry,
                game.controller_of(obj),
                obj_id,
                spec.source_filter.as_ref(),
                spec.event_matcher.as_ref(),
                TriggerDuplicationSourceMatcher::ObjectAbility,
            ) {
                return true;
            }
        }
    }

    let mut suppressed = false;
    for_each_departed_lookback_static(game, entry, |snapshot, static_ability| {
        if suppressed {
            return;
        }
        let Some(spec) = static_ability.trigger_suppression_spec() else {
            return;
        };
        if spec.ward_only {
            return;
        }
        suppressed = trigger_entry_matches_specs(
            game,
            view,
            entry,
            snapshot.controller,
            snapshot.object_id,
            spec.source_filter.as_ref(),
            spec.event_matcher.as_ref(),
            TriggerDuplicationSourceMatcher::ObjectAbility,
        );
    });
    suppressed
}

fn remove_suppressed_triggers(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    triggered.retain(|entry| !trigger_is_suppressed(game, view, entry));
}

/// Apply CR 603.2d "triggers an additional time" effects to entries that are
/// queued directly instead of through [`check_triggers`] (dungeon room
/// abilities: Hama Pashar, Ruin Seeker; Dungeon Delver).
pub(crate) fn with_additional_trigger_copies(
    game: &GameState,
    mut entries: Vec<TriggeredAbilityEntry>,
) -> Vec<TriggeredAbilityEntry> {
    let view = crate::derived_view::DerivedGameView::new(game);
    append_additional_trigger_copies(game, &view, &mut entries);
    entries
}

fn append_additional_trigger_copies(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let base_entries = triggered.clone();
    for entry in &base_entries {
        let copies = additional_trigger_copies_for_entry(game, view, entry);
        for _ in 0..copies {
            triggered.push(entry.clone());
        }
    }
}

fn monarch_designation_source() -> (ObjectId, StableId, String) {
    let source = ObjectId::from_raw(0);
    (source, StableId::from(source), "The Monarch".to_string())
}

fn initiative_designation_source() -> (ObjectId, StableId, String) {
    let source = ObjectId::from_raw(u64::MAX - 1);
    (source, StableId::from(source), "The Initiative".to_string())
}

fn ring_designation_source() -> (ObjectId, StableId, String) {
    let source = ObjectId::from_raw(u64::MAX);
    (source, StableId::from(source), "The Ring".to_string())
}

fn push_monarch_trigger(
    triggered: &mut Vec<TriggeredAbilityEntry>,
    controller: PlayerId,
    ability: TriggeredAbility,
    trigger_event: &TriggerEvent,
) {
    let (source, source_stable_id, source_name) = monarch_designation_source();
    let trigger_identity = compute_trigger_identity(&ability);
    triggered.push(TriggeredAbilityEntry {
        linked_exile_owner: None,
        source_number_owner: None,
        source,
        controller,
        x_value: None,
        event_value_amount: None,
        ability,
        triggering_event: trigger_event.clone(),
        source_stable_id,
        source_name,
        source_snapshot: None,
        tagged_objects: std::collections::HashMap::new(),
        source_kind: TriggeredAbilitySourceKind::Object,
        trigger_identity,
    });
}

fn push_ring_trigger(
    triggered: &mut Vec<TriggeredAbilityEntry>,
    controller: PlayerId,
    ability: TriggeredAbility,
    trigger_event: &TriggerEvent,
) {
    let (source, source_stable_id, source_name) = ring_designation_source();
    let trigger_identity = compute_trigger_identity(&ability);
    triggered.push(TriggeredAbilityEntry {
        linked_exile_owner: None,
        source_number_owner: None,
        source,
        controller,
        x_value: None,
        event_value_amount: None,
        ability,
        triggering_event: trigger_event.clone(),
        source_stable_id,
        source_name,
        source_snapshot: None,
        tagged_objects: std::collections::HashMap::new(),
        source_kind: TriggeredAbilitySourceKind::Object,
        trigger_identity,
    });
}

fn push_initiative_trigger(
    triggered: &mut Vec<TriggeredAbilityEntry>,
    controller: PlayerId,
    ability: TriggeredAbility,
    trigger_event: &TriggerEvent,
) {
    let (source, source_stable_id, source_name) = initiative_designation_source();
    let trigger_identity = compute_trigger_identity(&ability);
    triggered.push(TriggeredAbilityEntry {
        linked_exile_owner: None,
        source_number_owner: None,
        source,
        controller,
        x_value: None,
        event_value_amount: None,
        ability,
        triggering_event: trigger_event.clone(),
        source_stable_id,
        source_name,
        source_snapshot: None,
        tagged_objects: std::collections::HashMap::new(),
        source_kind: TriggeredAbilitySourceKind::Object,
        trigger_identity,
    });
}

fn add_monarch_designation_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let Some(monarch) = game.monarch() else {
        return;
    };

    if trigger_event.kind() == crate::events::traits::EventKind::BeginningOfEndStep
        && let Some(end_step) =
            trigger_event.downcast::<crate::events::phase::BeginningOfEndStepEvent>()
        && end_step.player == monarch
    {
        push_monarch_trigger(
            triggered,
            monarch,
            TriggeredAbility {
                trigger: Trigger::custom(
                    "monarch_end_step",
                    "At the beginning of the monarch's end step".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![Effect::target_draws(
                    1,
                    PlayerFilter::Specific(monarch),
                )]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }

    if trigger_event.kind() == crate::events::traits::EventKind::Damage
        && let Some(damage_event) = trigger_event.downcast::<crate::events::damage::DamageEvent>()
        && damage_event.is_combat
        && damage_event.amount > 0
        && let crate::events::DamageTarget::Player(player_id) = damage_event.target
        && player_id == monarch
        && let Some(source_obj) = game.object(damage_event.source)
        && game.object_has_card_type(source_obj.id, CardType::Creature)
    {
        push_monarch_trigger(
            triggered,
            monarch,
            TriggeredAbility {
                trigger: Trigger::custom(
                    "monarch_combat_damage",
                    "Whenever a creature deals combat damage to the monarch".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![Effect::become_monarch_player(
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::Specific(source_obj.id)),
                )]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
        // CR 725.2 / 608.2h: obtain this creature's controller on resolution.
        // Retain an exact-object reference whose snapshot is refreshed on
        // departure, so a later incarnation cannot supply its controller.
        if let Some(entry) = triggered.last_mut() {
            entry.tagged_objects.insert(
                crate::tag::TagKey::from("__monarch_damage_source"),
                vec![game.cached_object_snapshot_with_calculated_characteristics(source_obj)],
            );
        }
    }
}

fn initiative_already_transferred_this_batch(
    game: &GameState,
    damaged_player: PlayerId,
    controller: PlayerId,
) -> bool {
    game.combat_damage_player_batch_hits()
        .iter()
        .filter(|(_, player)| *player == damaged_player)
        .filter_map(|(source, _)| game.object(*source))
        .any(|object| game.controller_of(object) == controller)
}

fn add_initiative_designation_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let Some(initiative) = game.initiative() else {
        return;
    };

    // CR 725.2: "Whenever a player takes the initiative, that player
    // ventures into Undercity."
    if let Some(action) = trigger_event.downcast::<crate::events::KeywordActionEvent>()
        && action.action == crate::events::KeywordActionKind::TakeInitiative
    {
        let player = action.player;
        push_initiative_trigger(
            triggered,
            player,
            TriggeredAbility {
                trigger: Trigger::custom(
                    "initiative_taken",
                    "Whenever a player takes the initiative".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![
                    Effect::venture_into_undercity_player(PlayerFilter::Specific(player)),
                ]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }

    if trigger_event.kind() == crate::events::traits::EventKind::BeginningOfUpkeep
        && let Some(upkeep) =
            trigger_event.downcast::<crate::events::phase::BeginningOfUpkeepEvent>()
        && upkeep.player == initiative
    {
        push_initiative_trigger(
            triggered,
            initiative,
            TriggeredAbility {
                trigger: Trigger::custom(
                    "initiative_upkeep",
                    "At the beginning of the upkeep of the player who has the initiative"
                        .to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![
                    Effect::venture_into_undercity_player(PlayerFilter::Specific(initiative)),
                ]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }

    if trigger_event.kind() == crate::events::traits::EventKind::Damage
        && let Some(damage_event) = trigger_event.downcast::<crate::events::damage::DamageEvent>()
        && damage_event.is_combat
        && damage_event.amount > 0
        && let crate::events::DamageTarget::Player(player_id) = damage_event.target
        && player_id == initiative
        && let Some(source_obj) = game.object(damage_event.source)
        && game.object_has_card_type(source_obj.id, CardType::Creature)
        && !initiative_already_transferred_this_batch(
            game,
            initiative,
            game.controller_of(source_obj),
        )
    {
        push_initiative_trigger(
            triggered,
            initiative,
            TriggeredAbility {
                trigger: Trigger::custom(
                    "initiative_combat_damage",
                    "Whenever one or more creatures a player controls deal combat damage to the player who has the initiative"
                        .to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![Effect::take_initiative_player(
                    PlayerFilter::Specific(game.controller_of(source_obj)),
                )]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }
}

fn add_ring_designation_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    if trigger_event.kind() == crate::events::traits::EventKind::CreatureAttacked
        && let Some(attacked) =
            trigger_event.downcast::<crate::events::combat::CreatureAttackedEvent>()
        && let Some(attacker) = game.object(attacked.attacker)
        && game.ring_level(game.controller_of(attacker)) >= 2
        && game.current_ring_bearer(game.controller_of(attacker)) == Some(attacked.attacker)
    {
        push_ring_trigger(
            triggered,
            game.controller_of(attacker),
            TriggeredAbility {
                trigger: Trigger::custom(
                    "ring_bearer_attacks",
                    "Whenever your Ring-bearer attacks".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![
                    Effect::target_draws(1, PlayerFilter::Specific(game.controller_of(attacker))),
                    Effect::discard_player(
                        1,
                        PlayerFilter::Specific(game.controller_of(attacker)),
                        false,
                    ),
                ]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }

    if trigger_event.kind() == crate::events::traits::EventKind::CreatureBlocked
        && let Some(blocked) =
            trigger_event.downcast::<crate::events::combat::CreatureBlockedEvent>()
        && let Some(attacker) = game.object(blocked.attacker)
        && game.ring_level(game.controller_of(attacker)) >= 3
        && game.current_ring_bearer(game.controller_of(attacker)) == Some(blocked.attacker)
    {
        let delayed = Effect::new(crate::effects::ScheduleDelayedTriggerEffect::new(
            Trigger::end_of_combat(),
            vec![Effect::new(crate::effects::SacrificeTargetEffect::new(
                ChooseSpec::SpecificObject(blocked.blocker),
            ))],
            true,
            vec![blocked.blocker],
            PlayerFilter::Specific(game.controller_of(attacker)),
        )
        .with_display_text("At end of combat, the creature that blocked your Ring-bearer is sacrificed."));
        push_ring_trigger(
            triggered,
            game.controller_of(attacker),
            TriggeredAbility {
                trigger: Trigger::custom(
                    "ring_bearer_becomes_blocked",
                    "Whenever your Ring-bearer becomes blocked by a creature".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![delayed]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }

    if trigger_event.kind() == crate::events::traits::EventKind::Damage
        && let Some(damage_event) = trigger_event.downcast::<crate::events::damage::DamageEvent>()
        && damage_event.is_combat
        && damage_event.amount > 0
        && matches!(damage_event.target, crate::events::DamageTarget::Player(_))
        && let Some(source_obj) = game.object(damage_event.source)
        && game.ring_level(game.controller_of(source_obj)) >= 4
        && game.current_ring_bearer(game.controller_of(source_obj)) == Some(damage_event.source)
    {
        push_ring_trigger(
            triggered,
            game.controller_of(source_obj),
            TriggeredAbility {
                trigger: Trigger::custom(
                    "ring_bearer_combat_damage",
                    "Whenever your Ring-bearer deals combat damage to a player".to_string(),
                ),
                effects: ResolutionProgram::from_effects(vec![Effect::for_each_opponent(vec![
                    Effect::lose_life_player(3, PlayerFilter::IteratedPlayer),
                ])]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            },
            trigger_event,
        );
    }
}

fn is_soulbond_pair_trigger(trigger_ability: &TriggeredAbility) -> bool {
    trigger_ability
        .effects
        .all_effects()
        .into_iter()
        .any(|effect| {
            effect
                .downcast_ref::<crate::effects::SoulbondPairEffect>()
                .is_some()
        })
}

fn soulbond_trigger_had_eligible_pair(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> bool {
    let Some(source_obj) = game.object(source) else {
        return false;
    };
    if source_obj.zone != Zone::Battlefield
        || game.controller_of(source_obj) != controller
        || !game.current_is_creature(source)
        || game.is_soulbond_paired(source)
    {
        return false;
    }

    game.battlefield.iter().copied().any(|candidate| {
        candidate != source
            && !game.is_soulbond_paired(candidate)
            && game.object(candidate).is_some_and(|object| {
                object.zone == Zone::Battlefield
                    && game.controller_of(object) == controller
                    && game.current_is_creature(candidate)
            })
    })
}

/// Typed first-draw receipts are executable evidence, not public claim data.
/// Reject a partial recovery before absence of a trigger could be interpreted
/// as a complete negative result. Complete mismatching identities still simply
/// fail their matcher.
fn validate_first_draw_reveal_evidence(event: &TriggerEvent) -> Result<(), crate::effects::ExecutionError> {
    let Some(reveal) = event.downcast::<crate::events::CardRevealedEvent>() else { return Ok(()); };
    let Some(occurrence) = reveal.first_draw.as_ref() else { return Ok(()); };
    let Some(owner) = occurrence.owner.as_ref() else { return Ok(()); };
    let incomplete = || crate::effects::ExecutionError::IncompleteEvidence(
        "first-draw reveal receipt lacks complete card/source acquisition evidence; native recovery or replay required".into(),
    );
    match reveal.source {
        None => return Err(incomplete()),
        Some(source) if source != owner.host => return Ok(()),
        Some(_) => {}
    }
    let source = event.lookback_source_snapshots().iter()
        .find(|source| source.object_id == owner.host).ok_or_else(incomplete)?;
    let origins = source.ability_origins.as_ref().ok_or_else(incomplete)?;
    if origins.len() != source.abilities.len() { return Err(incomplete()); }
    for (slot, ability) in source.abilities.iter().enumerate() {
        let AbilityKind::Triggered(ability) = &ability.kind else { continue; };
        if ability.trigger.downcast_ref::<crate::triggers::PlayerRevealsCardTrigger>()
            .is_some_and(|trigger| trigger.first_draw_pair == Some(owner.pair))
            && crate::linked_exile::LinkedExileOwner::capture(owner.host, Some(owner.pair), origins.get(slot)).is_none()
        { return Err(incomplete()); }
    }
    let card = reveal.snapshot.as_ref().ok_or_else(incomplete)?;
    if card.object_id != occurrence.drawn_card || card.stable_id != occurrence.drawn_stable_id
        || reveal.card != occurrence.drawn_card || reveal.player != occurrence.player
        || card.zone != Zone::Hand || card.owner != occurrence.player
    { return Err(incomplete()); }
    Ok(())
}

/// Fallible trigger discovery for callers without an enclosing execution meter.
pub fn check_triggers_checked(
    game: &GameState,
    trigger_event: &TriggerEvent,
) -> Result<Vec<TriggeredAbilityEntry>, crate::effects::ExecutionError> {
    validate_first_draw_reveal_evidence(trigger_event)?;
    // This read-only API owns a local failure scope when no execution root is
    // active. Numeric matching/capture failures must not become Ok(empty).
    let mut observed = game.clone();
    observed.try_all_continuous_effects_arc()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    let (root, meter) = observed.begin_token_resource_scope();
    let entries = check_triggers(&observed, trigger_event);
    let result = match observed.token_resource_failure() {
        Some(error) => Err(error),
        None => Ok(entries),
    };
    observed.end_token_resource_scope(root, &meter);
    result
}

/// Check all permanents for triggered abilities that match the given event.
///
/// Returns a list of triggered abilities that should go on the stack.
pub fn check_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
) -> Vec<TriggeredAbilityEntry> {
    if game.action_observations_suppressed() {
        return Vec::new();
    }
    if let Err(error) = validate_first_draw_reveal_evidence(trigger_event) {
        game.record_token_resource_failure(&error);
        return Vec::new();
    }
    // LKI payloads are common on zone-change events even when none of the
    // sources represented by those payloads can trigger for this event kind.
    // Inspect the captured ability lists before constructing a layered view;
    // otherwise an unrelated LKI snapshot forces a full battlefield trigger
    // registry rebuild after every simultaneous zone change.
    let lki_may_subscribe = trigger_event
        .lookback_source_snapshots()
        .iter()
        .any(|snapshot| snapshot_may_subscribe_to_event(snapshot, trigger_event.kind()));
    let direct_snapshot_may_subscribe = matches!(
        trigger_event.kind(),
        crate::events::traits::EventKind::Sacrifice
            | crate::events::traits::EventKind::CardDiscarded
    ) && trigger_event.snapshot().is_some_and(|snapshot| {
        snapshot_may_subscribe_to_event(snapshot, trigger_event.kind())
    });

    if !trigger_event_can_have_synthetic_triggers(trigger_event)
        && !game.may_have_triggered_abilities_for_event_kind(trigger_event.kind())
        && !lki_may_subscribe
        && !direct_snapshot_may_subscribe
        && !named_participant_may_subscribe(trigger_event)
    {
        return Vec::new();
    }

    let view = crate::derived_view::DerivedGameView::new(game);

    let mut triggered = check_triggers_with_view(game, trigger_event, &view);
    suppress_lookback_triggers_of_batch_departures(
        game,
        std::slice::from_ref(trigger_event),
        &view,
        std::slice::from_mut(&mut triggered),
    );
    triggered
}

/// Check a group of events that all observe the same stable game state.
///
/// The derived view and battlefield trigger registry are shared across the
/// group. Results retain event order and per-event trigger ordering.
pub(crate) fn check_triggers_batch(
    game: &GameState,
    trigger_events: &[TriggerEvent],
) -> Vec<Vec<TriggeredAbilityEntry>> {
    if game.action_observations_suppressed() {
        return trigger_events.iter().map(|_| Vec::new()).collect();
    }
    if trigger_events.is_empty() {
        return Vec::new();
    }

    for event in trigger_events {
        if let Err(error) = validate_first_draw_reveal_evidence(event) {
            game.record_token_resource_failure(&error);
            return vec![Vec::new(); trigger_events.len()];
        }
    }

    let mut kind_may_subscribe = FxMap::default();
    let should_check = trigger_events
        .iter()
        .map(|trigger_event| {
            let lki_may_subscribe =
                trigger_event
                    .lookback_source_snapshots()
                    .iter()
                    .any(|snapshot| {
                        snapshot_may_subscribe_to_event(snapshot, trigger_event.kind())
                    });
            let direct_snapshot_may_subscribe = matches!(
                trigger_event.kind(),
                crate::events::traits::EventKind::Sacrifice
                    | crate::events::traits::EventKind::CardDiscarded
            ) && trigger_event.snapshot().is_some_and(
                |snapshot| snapshot_may_subscribe_to_event(snapshot, trigger_event.kind()),
            );
            let current_state_may_subscribe =
                trigger_event_can_have_synthetic_triggers(trigger_event)
                    || *kind_may_subscribe
                        .entry(trigger_event.kind())
                        .or_insert_with(|| {
                            game.may_have_triggered_abilities_for_event_kind(
                                trigger_event.kind(),
                            )
                        });

            current_state_may_subscribe || lki_may_subscribe || direct_snapshot_may_subscribe || named_participant_may_subscribe(trigger_event)
        })
        .collect::<Vec<_>>();

    if !should_check.iter().any(|should_check| *should_check) {
        return vec![Vec::new(); trigger_events.len()];
    }

    let view = crate::derived_view::DerivedGameView::new(game);
    let registry = battlefield_trigger_registry(game, &view);
    let mut batches = trigger_events
        .iter()
        .zip(should_check)
        .map(|(trigger_event, should_check)| {
            if should_check {
                check_triggers_with_view_and_registry(game, trigger_event, &view, &registry)
            } else {
                Vec::new()
            }
        })
        .collect::<Vec<_>>();
    suppress_lookback_triggers_of_batch_departures(game, trigger_events, &view, &mut batches);
    // CR 603.6a. Pending events can span several sequential instructions.
    // An observer entering in a later instruction cannot see an earlier
    // entry. Keep simultaneous entrants, including separate event envelopes.
    let mut later_entries = std::collections::HashMap::new();
    for (event, triggers) in trigger_events.iter().zip(&mut batches).rev() {
        if let Some(change) = event.downcast::<crate::events::ZoneChangeEvent>()
            && change.is_etb()
        {
            triggers.retain(|trigger| {
                later_entries.get(&trigger.source).is_none_or(|batch|
                    change.destination_objects().contains(&trigger.source)
                    || (event.simultaneous_batch().is_some() && *batch == event.simultaneous_batch()))
            });
            for &id in change.destination_objects() {
                later_entries.insert(id, event.simultaneous_batch());
            }
        }
    }

    // CR 805.4d does not turn an ordinary "each upkeep" trigger into one
    // trigger per teammate. Multiple events produce multiple triggers only
    // when the condition, intervening-if clause, choices, or effect refers
    // back to that particular player. Keep every authored copy from the first
    // (primary-player fallback) event while suppressing copies caused solely
    // by the additional active-player event envelopes.
    if game.shared_team_turns_enabled()
        && trigger_events.iter().all(|event| {
            matches!(
                event.kind(),
                EventKind::BeginningOfUpkeep
                    | EventKind::BeginningOfDrawStep
                    | EventKind::BeginningOfPrecombatMainPhase
                    | EventKind::BeginningOfCombat
                    | EventKind::BeginningOfDeclareAttackersStep
                    | EventKind::BeginningOfPostcombatMainPhase
                    | EventKind::BeginningOfEndStep
                    | EventKind::BeginningOfCleanupStep
            )
        })
    {
        let mut seen_in_prior_events = HashSet::new();
        for batch in &mut batches {
            let prior = seen_in_prior_events.clone();
            let mut present_in_this_event = HashSet::new();
            batch.retain(|entry| {
                if triggered_ability_refers_to_trigger_player(&entry.ability) {
                    return true;
                }
                let key = (entry.source_stable_id, entry.trigger_identity);
                present_in_this_event.insert(key);
                !prior.contains(&key)
            });
            seen_in_prior_events.extend(present_in_this_event);
        }
    }

    batches
}

pub(crate) fn triggered_ability_refers_to_trigger_player(ability: &TriggeredAbility) -> bool {
    use ironsmith_core::tag::TagKeyWalk;
    let needles = [PlayerFilter::IteratedPlayer, PlayerFilter::TaggedPlayer("__it__".into())];
    if needles.iter().any(|needle| {
        ability.effects.all_effects().iter().any(|effect| effect.references_player(needle))
            || ability.choices.iter().any(|choice| choice.mentions_player_filter(needle))
    }) {
        return true;
    }
    ability.intervening_if.as_ref().is_some_and(|condition| {
        needles.iter().any(|needle| condition.contains_player_reference(needle))
    })
}

fn snapshot_may_subscribe_to_event(snapshot: &ObjectSnapshot, event_kind: EventKind) -> bool {
    snapshot.abilities.iter().any(|ability| {
        let AbilityKind::Triggered(triggered) = &ability.kind else {
            return false;
        };
        ability.functions_in(&snapshot.zone)
            && triggered
                .trigger
                .subscribed_kinds()
                .is_none_or(|kinds| kinds.contains(&event_kind))
    })
}

fn trigger_event_can_have_synthetic_triggers(trigger_event: &TriggerEvent) -> bool {
    matches!(
        trigger_event.kind(),
        crate::events::traits::EventKind::SpellCast
            | crate::events::traits::EventKind::LifeLoss
            | crate::events::traits::EventKind::Damage
            | crate::events::traits::EventKind::BeginningOfEndStep
            | crate::events::traits::EventKind::BeginningOfCleanupStep
            | crate::events::traits::EventKind::BeginningOfUpkeep
            | crate::events::traits::EventKind::CreatureAttacked
            | crate::events::traits::EventKind::CreatureBlocked
            | crate::events::traits::EventKind::MarkersChanged
            | crate::events::traits::EventKind::BecomesTargeted
    ) || trigger_event
        .downcast::<crate::events::CardsDrawnEvent>()
        .and_then(|draw| draw.miracle.as_ref())
        .is_some_and(|decision| !decision.revealed_instances().is_empty())
        || trigger_event.downcast::<crate::events::EnterBattlefieldEvent>()
            .and_then(|entry| entry.completed_snapshot.as_ref())
            .is_some_and(source_has_entry_dies_projection)
        || trigger_event
        .downcast::<crate::events::KeywordActionEvent>()
        .is_some_and(|action| action.action == crate::events::KeywordActionKind::TakeInitiative)
}

fn add_flanking_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let Some(blocked) = trigger_event.downcast::<crate::events::combat::CreatureBlockedEvent>()
    else {
        return;
    };

    let blocker_has_flanking = blocked.blocker_snapshot.as_ref().map_or_else(
        || {
            view.static_abilities_rc(blocked.blocker)
                .is_some_and(|abilities| {
                    abilities
                        .iter()
                        .any(|ability| ability.id() == StaticAbilityId::Flanking)
                })
        },
        |snapshot| {
            snapshot.abilities.iter().any(|ability| {
                matches!(
                    &ability.kind,
                    AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::Flanking
                )
            })
        },
    );
    if blocker_has_flanking {
        return;
    }

    let flanking_instances = blocked.attacker_snapshot.as_ref().map_or_else(
        || {
            view.static_abilities_rc(blocked.attacker)
                .map(|abilities| {
                    abilities
                        .iter()
                        .filter(|ability| ability.id() == StaticAbilityId::Flanking)
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        },
        |snapshot| {
            snapshot
                .abilities
                .iter()
                .filter_map(|ability| match &ability.kind {
                    AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::Flanking =>
                    {
                        Some(static_ability.clone())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        },
    );
    if flanking_instances.is_empty() {
        return;
    }

    let source_snapshot = blocked.attacker_snapshot.clone().or_else(|| {
        game.object(blocked.attacker)
            .and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
    });
    let Some((controller, source_stable_id, source_name)) = source_snapshot
        .as_ref()
        .map(|snapshot| {
            (
                snapshot.controller,
                snapshot.stable_id,
                snapshot.name.to_string(),
            )
        })
        .or_else(|| {
            game.object(blocked.attacker).map(|object| {
                (
                    game.controller_of(object),
                    object.stable_id,
                    object.name.to_string(),
                )
            })
        })
    else {
        return;
    };

    let blocker_filter = ObjectFilter::creature().without_static_ability(StaticAbilityId::Flanking);
    let ability = TriggeredAbility {
        trigger: Trigger::this_becomes_blocked_by_object(blocker_filter),
        effects: ResolutionProgram::from_effects(vec![Effect::pump(
            -1,
            -1,
            ChooseSpec::SpecificObject(blocked.blocker),
            crate::effect::Until::EndOfTurn,
        )]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };
    let structural_identity = compute_trigger_identity(&ability);

    for flanking in flanking_instances {
        let mut hasher = DefaultHasher::new();
        structural_identity.hash(&mut hasher);
        flanking.instance_id().hash(&mut hasher);
        triggered.push(TriggeredAbilityEntry {
            linked_exile_owner: None,
            source_number_owner: None,
            source: blocked.attacker,
            controller,
            x_value: None,
            event_value_amount: None,
            ability: ability.clone(),
            triggering_event: trigger_event.clone(),
            source_stable_id,
            source_name: source_name.clone(),
            source_snapshot: source_snapshot.clone(),
            tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
            source_kind: TriggeredAbilitySourceKind::Object,
            trigger_identity: TriggerIdentity(hasher.finish()),
        });
    }
}

/// Ward (CR 702.21a): "Whenever this permanent becomes the target of a spell
/// or ability an opponent controls, counter that spell or ability unless that
/// player pays [cost]." Each ward instance is a separate triggered ability,
/// and it looks only at the permanent as it became the target.
fn add_ward_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let Some(targeted) = trigger_event.downcast::<crate::events::spells::BecomesTargetedEvent>()
    else {
        return;
    };
    let crate::game_state::Target::Object(target) = targeted.target else {
        return;
    };
    // Only a spell or ability that still targets the permanent triggers ward.
    // A copy whose new targets were chosen as it was created reports its
    // original targets too; those it no longer has never became targeted.
    let Some(targeting_entry) = game.stack.iter().rev().find(|entry| {
        entry.is_ability == targeted.by_ability
            && (if targeted.by_ability {
                targeted
                    .stack_ability
                    .is_some_and(|id| entry.target_id() == id)
            } else {
                entry.object_id == targeted.source
            })
            && entry.targets.contains(&targeted.target)
    }) else {
        return;
    };
    let targeting_stack_id = targeting_entry
        .is_ability
        .then(|| targeting_entry.target_id());
    let wards = crate::targeting::get_ward_costs(game, target, targeted.source_controller);
    if wards.is_empty() {
        return;
    }
    let Some(object) = game.object(target) else {
        return;
    };
    let Some(source_snapshot) = ObjectSnapshot::capture_for_execution(object, game) else {
        return;
    };
    for (instance, ward) in wards.into_iter().enumerate() {
        let ability = TriggeredAbility {
            trigger: Trigger::custom(
                crate::targeting::WARD_TRIGGER_ID,
                "Whenever this permanent becomes the target of a spell or ability an opponent controls".to_string(),
            ),
            effects: ResolutionProgram::from_effects(vec![Effect::new(
                crate::targeting::WardCounterEffect {
                    targeting_source: targeted.source,
                    targeting_ability_id: targeting_stack_id,
                    by_ability: targeted.by_ability,
                    ward_target: target,
                    cost: ward.cost.clone(),
                },
            )]),
            choices: Vec::new(),
            intervening_if: None,
            presentation_label: None,
        };
        let mut hasher = DefaultHasher::new();
        crate::targeting::WARD_TRIGGER_ID.hash(&mut hasher);
        instance.hash(&mut hasher);
        crate::trigger_identity::hash_cost(&mut hasher, &ward.cost);
        triggered.push(TriggeredAbilityEntry {
            linked_exile_owner: None,
            source_number_owner: None,
            source: target,
            controller: ward.ward_controller,
            x_value: None,
            event_value_amount: None,
            ability,
            triggering_event: trigger_event.clone(),
            source_stable_id: object.stable_id,
            source_name: object.name.to_string(),
            source_snapshot: Some(source_snapshot.clone()),
            tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
            source_kind: TriggeredAbilitySourceKind::Object,
            trigger_identity: TriggerIdentity(hasher.finish()),
        });
    }
}

fn add_intrinsic_siege_defeat_trigger(
    game: &GameState,
    trigger_event: &TriggerEvent,
    _view: &crate::derived_view::DerivedGameView<'_>,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let Some(markers) = trigger_event.downcast::<crate::events::MarkersChangedEvent>() else {
        return;
    };
    if markers.change_type != crate::events::MarkerChangeType::Removed
        || markers.marker.as_counter() != Some(crate::CounterType::Defense)
        || markers.amount == 0
    {
        return;
    }
    let Some(source) = markers.location.as_object() else {
        return;
    };
    let source_snapshot = trigger_event
        .lookback_source_snapshots()
        .iter()
        .find(|snapshot| snapshot.object_id == source)
        .cloned()
        .or_else(|| {
            game.object(source).and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
        });
    let Some(source_snapshot) = source_snapshot else {
        return;
    };
    let last_defense_counter_was_removed = markers
        .count_after
        .map(|count| count == 0)
        .unwrap_or_else(|| game.counter_count(source, crate::CounterType::Defense) == 0);
    if source_snapshot.zone != Zone::Battlefield
        || !source_snapshot.card_types.contains(&CardType::Battle)
        || !source_snapshot.subtypes.contains(&Subtype::Siege)
        || !last_defense_counter_was_removed
    {
        return;
    }

    let ability = TriggeredAbility {
        trigger: Trigger::custom(
            SIEGE_DEFEAT_TRIGGER_ID,
            "When the last defense counter is removed from this battle".to_string(),
        ),
        effects: ResolutionProgram::from_effects(vec![
            Effect::new(crate::effects::MoveToZoneEffect::to_exile(
                ChooseSpec::Source,
            )),
            Effect::may_single(Effect::new(
                crate::effects::CastSourceEffect::new()
                    .without_paying_mana_cost()
                    .require_exile()
                    .other_face(),
            )),
        ]),
        choices: vec![],
        intervening_if: None,
        presentation_label: None,
    };
    let controller = source_snapshot.controller;
    let trigger_identity = compute_trigger_identity(&ability);
    triggered.push(TriggeredAbilityEntry {
        linked_exile_owner: None,
        source_number_owner: None,
        source,
        controller,
        x_value: None,
        event_value_amount: None,
        ability,
        triggering_event: trigger_event.clone(),
        source_stable_id: source_snapshot.stable_id,
        source_name: source_snapshot.name.to_string(),
        source_snapshot: Some(source_snapshot),
        tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
        source_kind: TriggeredAbilitySourceKind::Object,
        trigger_identity,
    });
}

fn for_each_public_nonbattlefield_trigger_object_id(
    game: &GameState,
    mut visit: impl FnMut(ObjectId),
) {
    for player in &game.players {
        for &obj_id in &player.graveyard {
            visit(obj_id);
        }
    }
    for &obj_id in &game.exile {
        visit(obj_id);
    }
    for &obj_id in &game.command_zone {
        visit(obj_id);
    }
    for &obj_id in &game.ante {
        visit(obj_id);
    }
    for entry in &game.stack {
        if game
            .object(entry.object_id)
            .is_some_and(|obj| obj.zone == Zone::Stack)
        {
            visit(entry.object_id);
        }
    }
}

/// Visit objects in hidden zones whose explicitly eligible triggers may be checked.
///
/// In a hidden-information (mental-poker) match each peer runs its own engine:
/// the owner holds the real card while every other peer holds an ability-less
/// "Hidden Card" placeholder for the same object. Checking the abilities of a
/// hidden-tracked hand card would therefore create a trigger (Miracle, "when
/// you draw this", ...) on the owner's engine only, desyncing the stack, the
/// prompts that follow and the public checkpoint. Whether a cryptographic slot
/// backs a hand object (`hidden_card_info`) is the same on every peer, so it is
/// the symmetric gate: such objects never trigger from the hand while their
/// identity is private. They trigger again once every peer learned the card
/// through an owner-answered public reveal (`is_publicly_revealed_hidden_card`,
/// recorded while the owner's answer is replayed on every peer, after the peer
/// front end opened the chosen card publicly). Miracle uses exactly that: a
/// hidden card drawn by an eligible player opens a draw reveal window
/// (`note_hidden_draw_for_reveal_window`), and revealing re-checks the draw.
fn for_each_hidden_trigger_object_id(game: &GameState, mut visit: impl FnMut(ObjectId)) {
    for player in &game.players {
        for &obj_id in player.hand.iter().chain(player.library.iter()).chain(player.sideboard.iter()) {
            if game.hidden_card_info(obj_id).is_some()
                && !game.is_publicly_revealed_hidden_card(obj_id)
            {
                continue;
            }
            visit(obj_id);
        }
    }
}

fn trigger_requires_other_attacker_tag(trigger: &Trigger) -> bool {
    if let Some(with_others) =
        trigger.downcast_ref::<crate::triggers::ThisAttacksWithNOthersTrigger>()
    {
        return with_others.exact && with_others.other_count == 1;
    }
    trigger
        .downcast_ref::<crate::triggers::OrTrigger>()
        .is_some_and(|or_trigger| {
            or_trigger
                .triggers
                .iter()
                .any(trigger_requires_other_attacker_tag)
        })
}

fn tagged_objects_for_matched_trigger(
    game: &GameState,
    trigger_event: &TriggerEvent,
    trigger: &Trigger,
    ctx: &TriggerContext<'_>,
) -> HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>> {
    tagged_objects_for_matched_trigger_with_view(game, trigger_event, trigger, ctx, None)
}

fn tagged_objects_for_matched_trigger_with_view(
    game: &GameState,
    trigger_event: &TriggerEvent,
    trigger: &Trigger,
    ctx: &TriggerContext<'_>,
    view: Option<&crate::derived_view::DerivedGameView<'_>>,
) -> HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>> {
    let mut tagged = tagged_objects_for_trigger_event_impl(
        game,
        trigger_event,
        trigger_requires_other_attacker_tag(trigger),
    );
    // A participant observer binds only the exact affected snapshots admitted
    // by its typed predicate; the immutable operation receipt remains complete.
    if let Some(ironsmith_core::trigger_model::TriggerKind::NamedActionParticipant { participant_filter, .. }) = trigger.compiled_model().map(|model| &model.kind)
        && let Some(action) = trigger_event.downcast::<crate::events::NamedActionEvent>()
    {
        let participants = action.objects.iter().filter(|object| {
            (!participant_filter.source || object.object_id == ctx.source_id)
                && participant_filter.matches_snapshot(object, &ctx.filter_ctx, game)
        }).cloned().collect::<Vec<_>>();
        tagged.insert("__it__".into(), participants.clone());
        tagged.insert(crate::tag::NAMED_ACTION_PARTICIPANTS_TAG.into(), participants);
    }
    // Freeze entry-program action receipts with the triggered ability so its
    // source or the exiled card may leave before the ability resolves.
    for (tag,snapshots) in &ctx.filter_ctx.tagged_objects {
        if tag.as_str().starts_with("__entry_action_"){tagged.insert(tag.clone(),snapshots.clone());}
    }
    let own_entry = trigger_event.downcast::<crate::events::EnterBattlefieldEvent>()
        .is_some_and(|entry|entry.object==ctx.source_id&&entry.from==Some(crate::zone::Zone::Stack))
        || trigger_event.downcast::<crate::events::ZoneChangeEvent>()
            .is_some_and(|entry|entry.from==crate::zone::Zone::Stack&&entry.to==crate::zone::Zone::Battlefield&&entry.destination_objects().contains(&ctx.source_id));
    if own_entry {
        if let Some(snapshot)=ctx.filter_ctx.source_snapshot.as_ref() {
            for (tag,objects) in &snapshot.paid_optional_cost_objects {tagged.insert(tag.clone(),objects.clone());}
        } else if let Some(source)=game.object(ctx.source_id) {
            for (tag,objects) in &source.cast_tagged_objects {
                if tag.as_str().starts_with("__additional_cost_tap:"){tagged.insert(tag.clone(),objects.clone());}
            }
        }
    }
    // Only this entrant's own ETB ability imports its cast payment receipt.
    // The completed event froze the pre-cost LKI, so departure or a new
    // incarnation before stacking/resolution cannot change the amount.
    if let Some(entry) = trigger_event.downcast::<crate::events::EnterBattlefieldEvent>()
        && entry.object == ctx.source_id
        && entry.from == Some(crate::zone::Zone::Stack)
        && let Some(sacrificed) = &entry.emerge_sacrifice
    {
        tagged.insert(crate::tag::SOURCE_EMERGE_SACRIFICE_TAG.into(), sacrificed.clone());
    }
    // Ordinary ETB matchers observe the normalized ZoneChangeEvent. Its
    // completed destination receipt is frozen by the same entry batch owner.
    if let Some(zone) = trigger_event.downcast::<crate::events::ZoneChangeEvent>()
        && zone.from == crate::zone::Zone::Stack
        && zone.to == crate::zone::Zone::Battlefield
        && zone.destination_objects().contains(&ctx.source_id)
        && let Some(sacrificed) = zone.destination_emerge_sacrifices.get(&ctx.source_id)
    {
        tagged.insert(crate::tag::SOURCE_EMERGE_SACRIFICE_TAG.into(), sacrificed.clone());
    }
    let blocking = if let Some(event) =
        trigger_event.downcast::<crate::events::combat::CreatureBlockedEvent>()
    {
        event
            .blocker_snapshot
            .clone()
            .or_else(|| {
                game.object(event.blocker).and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
            })
            .into_iter()
            .collect::<Vec<_>>()
    } else if let Some(event) =
        trigger_event.downcast::<crate::events::combat::CreatureBecameBlockedEvent>()
    {
        if !event.blocker_snapshots.is_empty() {
            event.blocker_snapshots.clone()
        } else {
            event
                .blockers
                .iter()
                .filter_map(|id| {
                    game.object(*id).and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
                })
                .collect()
        }
    } else {
        Vec::new()
    };
    if !blocking.is_empty() {
        tagged.insert(crate::tag::TagKey::from("blocking"), blocking);
    }
    if matches!(
        trigger.simultaneous_trigger_key(trigger_event),
        Some(crate::triggers::matcher_trait::SimultaneousTriggerKey::PhasingBatch { .. })
    ) && let Some(snapshot) = trigger_event.snapshot()
    {
        tagged.insert(
            crate::tag::TagKey::from(ironsmith_core::tag::PHASING_GROUP_TAG),
            vec![snapshot.clone()],
        );
    }
    if let Some(attachment_trigger) =
        trigger.downcast_ref::<crate::triggers::AttachmentChangedTrigger>()
        && let Some((attachment, recipient)) = attachment_trigger.participants(trigger_event)
    {
        tagged.insert(
            crate::tag::TagKey::from(ironsmith_core::tag::TRIGGER_ATTACHMENT_TAG),
            vec![attachment.clone()],
        );
        tagged.insert(
            crate::tag::TagKey::from(ironsmith_core::tag::TRIGGER_ATTACHMENT_RECIPIENT_TAG),
            vec![recipient.clone()],
        );
    }
    if let Some(attachment_trigger) = trigger.downcast_ref::<crate::triggers::AttachmentChangedToPlayerTrigger>()
        && let Some((attachment, _)) = attachment_trigger.participants(trigger_event)
    {
        tagged.insert(crate::tag::TagKey::from(ironsmith_core::tag::TRIGGER_ATTACHMENT_TAG), vec![attachment.clone()]);
    }
    if let Some(attacks) = trigger.downcast_ref::<crate::triggers::AttacksTrigger>()
        && attacks.one_or_more
        && let Some(attacked) =
            trigger_event.downcast::<crate::events::combat::CreatureAttackedEvent>()
    {
        // CR 508.1: the group is the declared attackers, not creatures put
        // onto the battlefield attacking (CR 508.4).
        let attackers = attacked
            .declared_attackers
            .as_deref()
            .or_else(|| {
                game.combat
                    .as_ref()
                    .map(|combat| combat.attackers.as_slice())
            })
            .into_iter()
            .flatten()
            .filter(|attacker| attacks.matches_attacker_info(attacker, ctx))
            .filter_map(|attacker| {
                game.object(attacker.creature).and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
            })
            .collect::<Vec<_>>();
        if !attackers.is_empty() {
            tagged.insert(
                crate::tag::TagKey::from(ironsmith_core::ATTACKING_GROUP_TAG),
                attackers,
            );
        }
    }
    if matches!(
        trigger.simultaneous_trigger_key(trigger_event),
        Some(
            crate::triggers::matcher_trait::SimultaneousTriggerKey::TapStateBatch { .. }
                | crate::triggers::matcher_trait::SimultaneousTriggerKey::PlayerTapStateBatch { .. }
        )
    ) && let Some(snapshot) = trigger_event.snapshot().cloned().or_else(|| {
        trigger_event
            .object_id()
            .and_then(|id| game.object(id))
            .and_then(|object| crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
    }) {
        tagged.insert(
            crate::tag::TagKey::from(ironsmith_core::TAP_STATE_GROUP_TAG),
            vec![snapshot],
        );
    }
    if let Some(zone_change) =
        trigger.downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && let Some(event) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>()
    {
        let snapshots = zone_change.matching_batch_snapshots(event, ctx);
        if !snapshots.is_empty() {
            tagged.insert(
                crate::tag::TagKey::from(ironsmith_core::ZONE_CHANGE_GROUP_TAG),
                snapshots,
            );
        }
    }
    if let Some(graveyard_leave) =
        trigger.downcast_ref::<crate::triggers::zone_changes::CardsLeaveYourGraveyardTrigger>()
        && let Some(event) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>()
    {
        let snapshots = graveyard_leave.matching_batch_snapshots(event, ctx);
        if !snapshots.is_empty() {
            tagged.insert(
                crate::tag::TagKey::from(ironsmith_core::ZONE_CHANGE_GROUP_TAG),
                snapshots,
            );
        }
    }
    if let Some(discard) = trigger.downcast_ref::<crate::triggers::YouDiscardCardTrigger>()
        && let Some(event) = trigger_event.downcast::<crate::events::other::CardDiscardedEvent>()
    {
        // "Whenever you discard one or more cards, exile them": the group is
        // every matching card of the simultaneous discard (CR 603.2c).
        let snapshots = discard.matching_batch_snapshots(event, ctx);
        if !snapshots.is_empty() {
            tagged.insert(
                crate::tag::TagKey::from(ironsmith_core::ZONE_CHANGE_GROUP_TAG),
                snapshots,
            );
        }
    }
    if let Some(damage) =
        trigger.downcast_ref::<crate::triggers::DealsCombatDamageToPlayerTrigger>()
        && damage.one_or_more
        && let Some(event) = trigger_event
            .downcast::<crate::events::DamageEvent>()
            .filter(|event| event.is_combat)
    {
        // "Those creatures": the matching sources of this event, including
        // this assignment's, limited to the damaged player when the ability
        // triggers for each player.
        let current_player = match event.target {
            crate::events::DamageTarget::Player(player) => Some(player),
            _ => None,
        };
        let mut seen = std::collections::HashSet::new();
        let sources = if damage.per_source_controller {
            // Simultaneous grouping merges the snapshots within this exact
            // damage-time controller's group. Never collect another actor's
            // sources from the global live hit list.
            trigger_event.source_snapshot().filter(|snapshot| snapshot.object_id == event.source)
                .cloned().into_iter().collect::<Vec<_>>()
        } else { game
            .combat_damage_player_batch_hits()
            .iter()
            .copied()
            .chain(current_player.map(|player| (event.source, player)))
            .filter(|(_, player)| {
                if damage.each_damaged_player {
                    Some(*player) == current_player
                } else {
                    damage.player.matches_player(*player, &ctx.filter_ctx)
                }
            })
            .filter_map(|(source, _)| game.object(source))
            .filter(|source| damage.filter.matches(source, &ctx.filter_ctx, game))
            .filter(|source| seen.insert(source.stable_id))
            .filter_map(|source| ObjectSnapshot::capture_for_execution(source, game))
            .collect::<Vec<_>>() };
        if !sources.is_empty() {
            tagged.insert(
                crate::tag::TagKey::from(ironsmith_core::COMBAT_DAMAGE_GROUP_TAG),
                sources,
            );
        }
    }
    // "Equipped creature has 'Whenever this creature deals combat damage to a
    // player, you may sacrifice Trickster's Talisman ...'": the granted
    // trigger names the Equipment that granted it.
    if let Some(ability_index) = ctx.ability_index {
        if let Some(view) = view {
            // The registry already evaluated the source's ability origins in
            // this state. Reuse them instead of starting another layer pass.
            let granting = view
                .calculated_characteristics_arc(ctx.source_id)
                .and_then(|chars| {
                    chars
                        .abilities
                        .origin(ability_index)
                        .and_then(|origin| origin.granting_source())
                });
            if let Some(granting) = granting.filter(|id| *id != ctx.source_id)
                && let Some(object) = game.object(granting)
            {
                let chars = view.calculated_characteristics_arc(granting);
                match ObjectSnapshot::try_from_object_with_known_characteristics(object, game, chars.as_deref()) {
                    Ok(snapshot) => {
                        tagged.insert(crate::tag::TagKey::from(crate::tag::GRANTING_SOURCE_TAG), vec![snapshot]);
                    }
                    Err(error) => game.record_token_resource_failure(&error),
                }
            }
        } else {
            game.insert_granting_source_tag(ctx.source_id, ability_index, &mut tagged);
        }
    }
    tagged
}

fn tagged_objects_for_trigger_event(
    game: &GameState,
    trigger_event: &TriggerEvent,
) -> HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>> {
    tagged_objects_for_trigger_event_impl(game, trigger_event, true)
}

fn tagged_objects_for_trigger_event_impl(
    game: &GameState,
    trigger_event: &TriggerEvent,
    include_other_attackers: bool,
) -> HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>> {
    let mut tagged = HashMap::new();
    if let Some(source) = trigger_event.source_snapshot().cloned().or_else(|| {
        trigger_event.inner().source_object().and_then(|id| {
            game.object(id)
                .map(|object| ObjectSnapshot::from_object(object, game))
        })
    }) {
        tagged.insert(crate::tag::TagKey::from("triggering_source"), vec![source]);
    }
    if let Some(revealed) = trigger_event.downcast::<crate::events::CardRevealedEvent>()
        && let Some(snapshot) = revealed.snapshot.clone()
    {
        tagged.insert(
            crate::tag::TagKey::from(crate::effects::PUBLIC_REVEALED_TAG),
            vec![snapshot],
        );
    }
    if let Some(cast) = trigger_event.downcast::<crate::events::SpellCastEvent>()
        && let Some(spell) = game.object(cast.spell)
    {
        tagged.insert(
            crate::tag::TagKey::from("triggering"),
            vec![ObjectSnapshot::from_object(spell, game)],
        );
        for (tag, snapshots) in &spell.cast_tagged_objects {
            // A spell cast while an ability resolves carries that ability's
            // references. They don't replace this event's own (CR 608.2k).
            if !snapshots.is_empty() {
                tagged
                    .entry(tag.clone())
                    .or_insert_with(|| snapshots.clone());
            }
        }
    }
    if include_other_attackers
        && let Some(attacked) =
            trigger_event.downcast::<crate::events::combat::CreatureAttackedEvent>()
        && attacked.total_attackers >= 2
    {
        let other_attackers: Vec<_> = attacked
            .declared_attackers
            .as_deref()
            .or_else(|| {
                game.combat
                    .as_ref()
                    .map(|combat| combat.attackers.as_slice())
            })
            .into_iter()
            .flatten()
            .filter(|info| info.creature != attacked.attacker)
            .filter_map(|info| {
                game.object(info.creature)
                    .map(|obj| ObjectSnapshot::from_object(obj, game))
            })
            .collect();
        if !other_attackers.is_empty() {
            tagged.insert(crate::tag::TagKey::from("other_attacker"), other_attackers);
        }
    }
    if let Some(action) = trigger_event.downcast::<crate::events::NamedActionEvent>() {
        // Immutable producer snapshots bind references even after later moves.
        tagged.insert(crate::tag::NAMED_ACTION_PARTICIPANTS_TAG.into(), action.objects.clone());
        tagged.insert(crate::tag::NAMED_ACTION_PERFORMER_TAG.into(), if action.player_only_performer { Vec::new() } else { vec![action.snapshot.clone()] });
        tagged.insert("__it__".into(),if action.objects.is_empty() && !action.player_only_performer {vec![action.snapshot.clone()]}else{action.objects.clone()});
    }
    if let Some(action_event) = trigger_event.downcast::<crate::events::KeywordActionEvent>() {
        for (tag, snapshots) in &action_event.object_tags {
            tagged
                .entry(tag.clone())
                .or_default()
                .extend(snapshots.clone());
        }
    }
    if let Some(zone_change_event) = trigger_event.downcast::<crate::events::ZoneChangeEvent>() {
        for (tag, snapshots) in &zone_change_event.object_tags {
            tagged
                .entry(tag.clone())
                .or_default()
                .extend(snapshots.clone());
        }
    }
    tagged
}

fn trigger_registry_key(game: &GameState) -> TriggerRegistryKey {
    TriggerRegistryKey {
        effects_revision: game.effect_store.continuous_effects.revision(),
        mutation_revision: game.mutation_revision(),
        zone_revision: game.zone_revisions().all,
        continuous_context_revision: game.continuous_context_revision(),
        turn_number: game.turn.turn_number,
        active_player: game.turn.active_player,
        phase: game.turn.phase,
        step: game.turn.step,
        combat_phases_started_this_turn: game.turn_store.combat_phases_started_this_turn,
    }
}

fn build_trigger_registry(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
    key: TriggerRegistryKey,
) -> TriggerRegistry {
    let mut by_kind: FxMap<EventKind, Vec<TriggerSubscriber>> = FxMap::default();
    let mut source_local_by_kind: FxMap<EventKind, FxMap<ObjectId, Vec<TriggerSubscriber>>> =
        FxMap::default();
    let mut wildcard = Vec::new();
    let mut ordinal = 0u32;

    // A registry rebuild needs every permanent's current abilities. Prime the
    // shared batch evaluator once so a dirty continuous state does not fall
    // back to one full layer/dependency pass per battlefield object.

    view.prewarm_characteristics(&game.battlefield);

    for &obj_id in &game.battlefield {
        if game.is_phased_out(obj_id) {
            continue;
        }
        let Some(obj) = game.object(obj_id) else {
            continue;
        };

        let calculated_abilities = view
            .abilities_rc(obj_id)
            .unwrap_or_else(|| obj.abilities.clone());

        for (ability_index, ability) in calculated_abilities.iter().enumerate() {
            let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
                continue;
            };
            if !ability.functions_in(&obj.zone) {
                continue;
            }
            if !presentation_labeled_trigger_is_active(game, obj, trigger_ability) {
                continue;
            }

            let subscriber = TriggerSubscriber {
                ordinal,
                source: obj_id,
                ability_index,
            };
            ordinal = ordinal.saturating_add(1);

            if let Some(kinds) = trigger_ability.trigger.subscribed_kinds() {
                for kind in kinds {
                    if trigger_ability.trigger.source_must_match_event_object(kind) {
                        source_local_by_kind
                            .entry(kind)
                            .or_default()
                            .entry(obj_id)
                            .or_default()
                            .push(subscriber);
                    } else {
                        by_kind.entry(kind).or_default().push(subscriber);
                    }
                }
            } else {
                wildcard.push(subscriber);
            }
        }
    }

    TriggerRegistry {
        key,
        by_kind,
        source_local_by_kind,
        wildcard,
    }
}

fn battlefield_trigger_registry(
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> std::sync::Arc<TriggerRegistry> {
    let key = trigger_registry_key(game);
    game.cached_trigger_registry(key, || build_trigger_registry(game, view, key))
}

fn check_battlefield_trigger_subscriber(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    subscriber: TriggerSubscriber,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let obj_id = subscriber.source;
    let Some(obj) = game.object(obj_id) else {
        return;
    };

    let calculated_abilities = view
        .abilities_rc(obj_id)
        .unwrap_or_else(|| obj.abilities.clone());
    let Some(ability) = calculated_abilities.get(subscriber.ability_index) else {
        return;
    };
    let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
        return;
    };
    // A completed entry fixes the entering objects' types. Reject a
    // mandatory singleton type mismatch before building per-source context
    // (e.g. hundreds of landfall listeners observing a creature token).
    if let Some(event) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>()
        && let Some(change) = trigger_ability.trigger
            .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && change.excludes_completed_entry_types(event)
    {
        return;
    }
    let Some(trigger_identity) =
        shared_trigger_identity(&calculated_abilities, subscriber.ability_index)
    else {
        return;
    };
    let Some(chars) = view.calculated_characteristics_arc(obj_id) else {
        return;
    };
    let controller = chars.controller;
    let ctx = TriggerContext::for_source(obj_id, controller, game)
        .with_trigger_identity(trigger_identity)
        .with_ability_index_and_characteristics(subscriber.ability_index, &chars);

    if !ability.functions_in(&obj.zone) {
        return;
    }
    if !presentation_labeled_trigger_is_active(game, obj, trigger_ability) {
        return;
    }
    if skip_post_event_source_discovery(trigger_event, trigger_ability, obj.stable_id) {
        return;
    }
    // CR 603.10a (Recover): a graveyard-only ability of a card that was on
    // the battlefield when the event happened did not exist then.
    if look_back_source_moved_without_functioning_ability(
        trigger_event, trigger_ability, ability, obj.stable_id,
    ) {
        return;
    }
    if !trigger_event_is_in_range_for(&trigger_ability.trigger, game, trigger_event, controller, obj_id, None)
        || !trigger_ability.trigger.matches(trigger_event, &ctx)
    {
        return;
    }

    // Only a match needs to retain this source for the queued ability.
    let source_snapshot = match ObjectSnapshot::try_from_object_with_known_characteristics(
        obj, game, Some(&chars),
    ) {
        Ok(snapshot) => snapshot,
        Err(error) => { game.record_token_resource_failure(&error); return; }
    };

    for instance in trigger_instance_events(game, &trigger_ability.trigger, trigger_event, &ctx) {
        let trigger_event = &instance;
        let trigger_count = trigger_ability
            .trigger
            .trigger_count_with_context(trigger_event, &ctx);
        if trigger_count == 0 {
            continue;
        }
        if is_soulbond_pair_trigger(trigger_ability)
            && !soulbond_trigger_had_eligible_pair(game, obj_id, controller)
        {
            continue;
        }
        let event_value_amount = trigger_ability
            .trigger
            .event_value_amount(trigger_event, &ctx);
        if !first_time_this_turn_event(game, trigger_ability, trigger_event, &ctx) {
            continue;
        }
        if let Some(ref condition) = trigger_ability.intervening_if
            && !verify_intervening_if(
                game,
                condition,
                controller,
                trigger_event,
                obj_id,
                Some(trigger_identity),
                None,
            )
        {
            continue;
        }

        let entry = TriggeredAbilityEntry {
            linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                obj_id, trigger_ability.effects.linked_exile_pair,
                view.calculated_characteristics_arc(obj_id).as_ref()
                    .and_then(|chars| chars.abilities.origin(subscriber.ability_index))),
            source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                obj_id, trigger_ability.effects.source_number_pair,
                view.calculated_characteristics_arc(obj_id).as_ref()
                    .and_then(|chars| chars.abilities.origin(subscriber.ability_index))),
            source: obj_id,
            controller,
            x_value: trigger_entry_x_value(trigger_event, source_entry_x(trigger_event, obj.id, obj.zone, obj.x_value)),
            event_value_amount,
            ability: TriggeredAbility {
                trigger: trigger_ability.trigger.clone(),
                effects: trigger_ability.effects.clone(),
                choices: trigger_ability.choices.clone(),
                intervening_if: trigger_ability.intervening_if.clone(),
                presentation_label: trigger_ability.presentation_label.clone(),
            },
            triggering_event: trigger_event.clone(),
            source_stable_id: obj.stable_id,
            source_name: obj.name.to_string(),
            source_snapshot: Some(source_snapshot.clone().for_queued_ability(subscriber.ability_index)),
            tagged_objects: tagged_objects_for_matched_trigger_with_view(
                game,
                trigger_event,
                &trigger_ability.trigger,
                &ctx,
                Some(view),
            ),
            source_kind: TriggeredAbilitySourceKind::Object,
            trigger_identity,
        };

        for _ in 0..trigger_count {
            triggered.push(entry.clone());
        }
    }
}

/// The events one matched trigger fans out over.
///
/// CR 603.2c / 603.10a: a trigger that counts objects ("whenever a creature
/// dies", "when this dies") sees a zone change that moved several objects at
/// once as one event per object, so each instance refers to its own object
/// ("return it", "its power"). A "one or more" trigger keeps the whole event.
fn is_named_participant_trigger(trigger: &Trigger) -> bool {
    matches!(trigger.compiled_model().map(|model| &model.kind), Some(ironsmith_core::trigger_model::TriggerKind::NamedActionParticipant { .. }))
}
fn named_participant_may_subscribe(event: &TriggerEvent) -> bool {
    event.downcast::<crate::events::NamedActionEvent>().is_some_and(|action| {
        action.participant_source_lookback.as_deref().unwrap_or(&[]).iter().chain(action.objects.iter()).any(|snapshot| {
            snapshot.abilities.iter().any(|ability| matches!(&ability.kind, AbilityKind::Triggered(triggered) if is_named_participant_trigger(&triggered.trigger) && ability.functions_in(&snapshot.zone)))
        })
    })
}

fn trigger_instance_events(
    game: &GameState,
    trigger: &Trigger,
    trigger_event: &TriggerEvent,
    ctx: &TriggerContext<'_>,
) -> Vec<TriggerEvent> {
    if let Some(qualified) = trigger.downcast_ref::<crate::triggers::ConditionQualifiedTrigger>()
        && let Some(draws) = qualified.matching_draws(trigger_event, ctx)
    {
        return draws;
    }
    if let Some(mana) = trigger_event.downcast::<crate::events::ManaAddedEvent>()
        && mana.controller != mana.player
        && let Some(player) = trigger.mana_trigger_player(trigger_event, ctx)
    {
        return vec![trigger_event.clone().with_trigger_player(player)];
    }
    if is_named_participant_trigger(trigger) && trigger.simultaneous_trigger_key(trigger_event).is_none()
        && let Some(action) = trigger_event.downcast::<crate::events::NamedActionEvent>() {
        return action.objects.iter().filter_map(|participant| {
            let mut single = action.clone(); single.objects = vec![participant.clone()]; single.amount = 1;
            let event = trigger_event.with_inner_event(single);
            trigger.matches(&event, ctx).then_some(event)
        }).collect();
    }
    let per_object = trigger_event
        .downcast::<crate::events::zones::ZoneChangeEvent>()
        .filter(|_| trigger.simultaneous_trigger_key(trigger_event).is_none())
        .and_then(|zone_change| zone_change.per_object_events(game));
    let Some(per_object) = per_object else {
        return vec![trigger_event.clone()];
    };
    per_object
        .into_iter()
        .map(|event| trigger_event.with_inner_event(event))
        .filter(|instance| trigger.matches(instance, ctx))
        .collect()
}

#[cfg(feature = "shadow-continuous")]
fn battlefield_trigger_subscriber_matches_event(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    subscriber: TriggerSubscriber,
) -> bool {
    let obj_id = subscriber.source;
    let Some(obj) = game.object(obj_id) else {
        return false;
    };

    let controller = view
        .calculated_characteristics(obj_id)
        .map(|chars| chars.controller)
        .unwrap_or_else(|| game.controller_of(obj));
    let calculated_abilities = view
        .abilities_rc(obj_id)
        .unwrap_or_else(|| obj.abilities.clone());
    let Some(ability) = calculated_abilities.get(subscriber.ability_index) else {
        return false;
    };
    let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
        return false;
    };
    let trigger_identity = compute_trigger_identity(trigger_ability);
    let Some(chars) = view.calculated_characteristics_arc(obj_id) else {
        return false;
    };
    let ctx = TriggerContext::for_source(obj_id, controller, game)
        .with_trigger_identity(trigger_identity)
        .with_ability_index_and_characteristics(subscriber.ability_index, &chars);

    if !ability.functions_in(&obj.zone) {
        return false;
    }
    if !presentation_labeled_trigger_is_active(game, obj, trigger_ability) {
        return false;
    }
    if skip_post_event_source_discovery(trigger_event, trigger_ability, obj.stable_id) {
        return false;
    }
    if look_back_source_moved_without_functioning_ability(
        trigger_event, trigger_ability, ability, obj.stable_id,
    ) {
        return false;
    }
    if !trigger_event_is_in_range_for(&trigger_ability.trigger, game, trigger_event, controller, obj_id, None)
        || !trigger_ability.trigger.matches(trigger_event, &ctx)
    {
        return false;
    }

    trigger_ability
        .trigger
        .trigger_count_with_context(trigger_event, &ctx)
        != 0
}

#[cfg(feature = "shadow-continuous")]
fn legacy_battlefield_matching_trigger_subscribers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<TriggerSubscriber> {
    let mut subscribers = Vec::new();
    let mut ordinal = 0u32;

    for &obj_id in &game.battlefield {
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        let calculated_abilities = view
            .abilities_rc(obj_id)
            .unwrap_or_else(|| obj.abilities.clone());

        for (ability_index, ability) in calculated_abilities.iter().enumerate() {
            let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
                continue;
            };
            if !ability.functions_in(&obj.zone) {
                continue;
            }
            if !presentation_labeled_trigger_is_active(game, obj, trigger_ability) {
                continue;
            }

            let subscriber = TriggerSubscriber {
                ordinal,
                source: obj_id,
                ability_index,
            };
            ordinal = ordinal.saturating_add(1);

            if battlefield_trigger_subscriber_matches_event(game, trigger_event, view, subscriber) {
                subscribers.push(subscriber);
            }
        }
    }

    subscribers
}

#[cfg(feature = "shadow-continuous")]
fn assert_trigger_registry_matches_legacy_scan(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    registry: &TriggerRegistry,
) {
    let indexed: Vec<_> = registry
        .subscribers_for(trigger_event.kind(), trigger_event.object_id())
        .into_iter()
        .filter(|&subscriber| {
            battlefield_trigger_subscriber_matches_event(game, trigger_event, view, subscriber)
        })
        .collect();
    let legacy = legacy_battlefield_matching_trigger_subscribers(game, trigger_event, view);

    assert_eq!(
        indexed,
        legacy,
        "trigger registry diverged from legacy battlefield scan for {:?}; registry key {:?}",
        trigger_event.kind(),
        registry.key
    );
}

fn presentation_labeled_snapshot_trigger_is_active(
    game: &GameState,
    source: &ObjectSnapshot,
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    let Some(label) = triggered.presentation_label.as_ref() else {
        return true;
    };
    match label {
        // CR 603.10a: leaves-the-battlefield abilities look back in time, so
        // the solved designation is the one the source had before it left.
        PresentationLabel::CaseSolved => {
            return source.case_solved || game.is_case_solved(source.object_id);
        }
        PresentationLabel::CaseToSolve => {
            return !(source.case_solved || game.is_case_solved(source.object_id));
        }
        _ => {}
    }
    let Some(level) = (match label {
        PresentationLabel::AbilityWord(label) => label
            .strip_prefix("__ironsmith_class_level:")
            .and_then(|level| level.parse::<u32>().ok()),
        _ => None,
    }) else {
        return true;
    };

    // CR 716.2: class levels are a designation, not level counters.
    source.class_level.max(game.class_level(source.object_id)) >= level
}

/// CR 603.10a: a look-back zone-change trigger is checked against the game
/// state immediately before the event. When the source itself moved in that
/// event (Recover's card dying alongside another creature), the object that
/// exists afterward is new, so its ability triggers only if the source's
/// pre-event form had it functioning in the zone it left.
/// CR 603.10a (Recover): "if another creature is put into your graveyard from
/// the battlefield at the same time that a card with recover is put there, it
/// won't cause that recover ability to trigger." A look-back trigger is checked
/// against the game as it was before the simultaneous action, when the card
/// was a permanent and its graveyard-only ability did not exist. A
/// simultaneous action may report each moved object in its own event, so the
/// check spans every event of the action, not only the source's own one.
fn suppress_lookback_triggers_of_batch_departures(
    game: &GameState,
    trigger_events: &[TriggerEvent],
    view: &crate::derived_view::DerivedGameView<'_>,
    batches: &mut [Vec<TriggeredAbilityEntry>],
) {
    let mut departed_stable_ids = HashSet::new();
    let mut departed_arrivals = HashSet::new();
    for event in trigger_events {
        let Some(zc) = event.downcast::<crate::events::zones::ZoneChangeEvent>() else {
            continue;
        };
        if zc.from != Zone::Battlefield || zc.to == Zone::Battlefield {
            continue;
        }
        departed_stable_ids.extend(
            zc.snapshots()
                .iter()
                .filter(|snapshot| snapshot.zone == Zone::Battlefield)
                .map(|snapshot| snapshot.stable_id),
        );
        departed_arrivals.extend(zc.destination_objects().iter().copied());
    }
    if departed_stable_ids.is_empty() && departed_arrivals.is_empty() {
        return;
    }
    for entries in batches.iter_mut() {
        entries.retain(|entry| {
            if entry.source_kind != TriggeredAbilitySourceKind::Object {
                return true;
            }
            let Some(object) = game.object(entry.source) else {
                return true;
            };
            if object.zone == Zone::Battlefield
                || !(departed_arrivals.contains(&entry.source)
                    || departed_stable_ids.contains(&object.stable_id))
                || !entry.ability.trigger.looks_back_for_source(&entry.triggering_event)
            {
                return true;
            }
            let abilities = view
                .abilities_rc(entry.source)
                .unwrap_or_else(|| object.abilities.clone());
            let index = (0..abilities.len())
                .find(|&index| {
                    shared_trigger_identity(&abilities, index) == Some(entry.trigger_identity)
                })
                .or_else(|| {
                    abilities.iter().position(|ability| {
                        matches!(&ability.kind, AbilityKind::Triggered(triggered)
                            if compute_trigger_identity(triggered) == entry.trigger_identity)
                    })
                });
            index.is_none_or(|index| abilities[index].functions_in(&Zone::Battlefield))
        });
    }
}

fn look_back_source_moved_without_functioning_ability(
    trigger_event: &TriggerEvent,
    trigger_ability: &TriggeredAbility,
    ability: &crate::ability::Ability,
    source_stable_id: StableId,
) -> bool {
    let Some(zc) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>() else {
        return false;
    };
    if !trigger_ability.trigger.looks_back_for_source(trigger_event) {
        return false;
    }
    zc.snapshots().iter().any(|snapshot| {
        snapshot.stable_id == source_stable_id
            && snapshot.zone == zc.from
            && !ability.functions_in(&snapshot.zone)
    })
}

fn skip_post_event_source_discovery(
    trigger_event: &TriggerEvent,
    trigger_ability: &TriggeredAbility,
    source_stable_id: StableId,
) -> bool {
    if trigger_event
        .downcast::<crate::events::KeywordActionEvent>()
        .is_some_and(|event| event.action == crate::events::KeywordActionKind::Planeswalk)
    {
        // Planeswalking can trigger abilities on both the plane left behind
        // (from LKI) and the newly face-up plane (from the current state).
        return false;
    }
    if is_named_participant_trigger(&trigger_ability.trigger)
        && trigger_event.downcast::<crate::events::NamedActionEvent>().is_some_and(|action| {
            action.participant_source_lookback.is_some()
                || action.objects.iter().any(|object| object.stable_id == source_stable_id)
        }) { return true; }
    // The completed operation retained all event-time observers. Later
    // additions, losses or zone changes must not rewrite that trigger set.
    if trigger_event.downcast::<crate::events::NamedActionEvent>()
        .is_some_and(|action| action.complete_source_lookback)
        && trigger_ability.trigger.looks_back_for_source(trigger_event) {
        return true;
    }
    if (trigger_event.downcast::<crate::events::TransformedEvent>().is_some_and(|event| event.complete_source_lookback)
        || trigger_event.downcast::<crate::events::ConvertedEvent>().is_some_and(|event| event.complete_source_lookback))
        && trigger_ability.trigger.looks_back_for_source(trigger_event)
    { return true; }
    // During a simultaneous in/out exchange, an observer that only phased
    // in did not exist before the phase-out event (CR 603.10). A complete
    // producer snapshot already enumerated every eligible old source.
    if trigger_event
        .downcast::<crate::events::PermanentPhasedOutEvent>()
        .is_some_and(|event| event.complete_source_lookback)
        && trigger_ability.trigger.looks_back_for_source(trigger_event)
    {
        return true;
    }
    if trigger_event
        .downcast::<crate::events::ControlChangedEvent>()
        .is_some_and(|event| event.complete_source_lookback)
        && trigger_ability.trigger.looks_back_for_source(trigger_event)
    {
        return true;
    }
    if trigger_event
        .downcast::<crate::events::DestroyEvent>()
        .is_some_and(|event| event.complete_source_lookback)
        && trigger_ability.trigger.looks_back_for_source(trigger_event)
    {
        return true;
    }
    if trigger_event
        .downcast::<crate::events::SpellCounteredEvent>()
        .is_some_and(|event| event.complete_source_lookback)
        && trigger_ability.trigger.looks_back_for_source(trigger_event)
    {
        return true;
    }
    // A look-back matcher describes which abilities can function from an
    // object's LKI; it does not mean every still-present permanent with that
    // matcher must be skipped. Only suppress the current-state copy when this
    // exact source is among the event's look-back source snapshots. Otherwise
    // an observer such as "Whenever one or more creatures die" would be
    // incorrectly skipped merely because some *other* permanent left.
    trigger_ability.trigger.looks_back_for_source(trigger_event)
        && trigger_event
            .lookback_source_snapshots()
            .iter()
            .any(|snapshot| snapshot.stable_id == source_stable_id)
}

fn collect_lookback_source_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    let action = trigger_event.downcast::<crate::events::NamedActionEvent>();
    let mut sources = trigger_event.lookback_source_snapshots().iter().map(|snapshot| (snapshot, false)).collect::<Vec<_>>();
    if let Some(action) = action {
        let mut seen = HashSet::new();
        for snapshot in action.participant_source_lookback.as_deref().unwrap_or(&[]).iter().chain(action.objects.iter()) {
            if seen.insert(snapshot.object_id) { sources.push((snapshot, true)); }
        }
    }
    if std::env::var_os("IRONSMITH_TRACE_NAMED_PARTICIPANTS").is_some() && let Some(action)=action {
        eprintln!("named-participant discovery label={} sources={:?}",action.label,sources.iter().take(12).map(|(s,p)|(s.object_id,s.zone,s.abilities.len(),*p)).collect::<Vec<_>>());
    }
    for (source_snapshot, participant_only) in sources {
        for (ability_index, ability) in source_snapshot.abilities.iter().enumerate() {
            let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
                continue;
            };
            let participant = is_named_participant_trigger(&trigger_ability.trigger);
            if participant_only && !participant { continue; }
            if !participant_only && participant && action.is_some_and(|action| action.participant_source_lookback.is_some()
                || action.objects.iter().any(|object| object.object_id == source_snapshot.object_id)) { continue; }
            if participant && std::env::var_os("IRONSMITH_TRACE_NAMED_PARTICIPANTS").is_some() {
                eprintln!("named-participant candidate source={:?} zone={:?} slot={} functions={} lookback={}", source_snapshot.object_id,source_snapshot.zone,ability_index,ability.functions_in(&source_snapshot.zone),trigger_ability.trigger.looks_back_for_source(trigger_event));
            }
            if !ability.functions_in(&source_snapshot.zone) {
                continue;
            }
            if !trigger_ability.trigger.looks_back_for_source(trigger_event) {
                continue;
            }
            if !presentation_labeled_snapshot_trigger_is_active(
                game,
                source_snapshot,
                trigger_ability,
            ) {
                continue;
            }

            let filter_ctx = lookback_source_filter_context(game, trigger_event, source_snapshot);
            let trigger_identity = compute_trigger_identity(trigger_ability);
            let ctx = TriggerContext::new(
                source_snapshot.object_id,
                source_snapshot.controller,
                filter_ctx,
                game,
            )
            .with_trigger_identity(trigger_identity)
            .with_ability_index(ability_index);
            if !trigger_event_is_in_range_for(
                &trigger_ability.trigger,
                game,
                trigger_event,
                source_snapshot.controller,
                source_snapshot.object_id,
                Some(source_snapshot),
            ) || !trigger_ability.trigger.matches(trigger_event, &ctx)
            {
                continue;
            }

            for instance in
                trigger_instance_events(game, &trigger_ability.trigger, trigger_event, &ctx)
            {
                let trigger_event = &instance;
                let trigger_count = trigger_ability
                    .trigger
                    .trigger_count_with_context(trigger_event, &ctx);
                if trigger_count == 0 {
                    continue;
                }
                let event_value_amount = trigger_ability
                    .trigger
                    .event_value_amount(trigger_event, &ctx);
                if !first_time_this_turn_event(game, trigger_ability, trigger_event, &ctx) {
                    continue;
                }
                if let Some(ref condition) = trigger_ability.intervening_if
                    && !verify_intervening_if(
                        game,
                        condition,
                        source_snapshot.controller,
                        trigger_event,
                        source_snapshot.object_id,
                        Some(trigger_identity),
                        crate::condition_eval::projected_trigger_source_snapshot(trigger_event, source_snapshot.object_id)
                            .map(|snapshot| &snapshot.optional_costs_paid),
                    )
                {
                    continue;
                }

                let dynamic_soulshift_x = captured_dynamic_soulshift_x_value(
                    game,
                    trigger_event,
                    source_snapshot.controller,
                    source_snapshot.object_id,
                    trigger_ability,
                );
                let entry = TriggeredAbilityEntry {
                    linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                        source_snapshot.object_id, trigger_ability.effects.linked_exile_pair,
                        source_snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                        source_snapshot.object_id, trigger_ability.effects.source_number_pair,
                        source_snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source: source_snapshot.object_id,
                    controller: source_snapshot.controller,
                    x_value: dynamic_soulshift_x
                        .or_else(|| trigger_entry_x_value(trigger_event, source_entry_x(trigger_event, source_snapshot.object_id, source_snapshot.zone, source_snapshot.x_value))),
                    event_value_amount,
                    ability: queued_triggered_ability(trigger_ability, dynamic_soulshift_x),
                    triggering_event: trigger_event.clone(),
                    source_stable_id: source_snapshot.stable_id,
                    source_name: source_snapshot.name.to_string(),
                    source_snapshot: Some(source_snapshot.clone().for_queued_ability(ability_index)),
                    tagged_objects: tagged_objects_for_matched_trigger(
                        game,
                        trigger_event,
                        &trigger_ability.trigger,
                        &ctx,
                    ),
                    source_kind: TriggeredAbilitySourceKind::Object,
                    trigger_identity,
                };
                for _ in 0..trigger_count {
                    triggered.push(entry.clone());
                }
            }
        }
    }
}

fn lookback_source_filter_context(
    game: &GameState,
    trigger_event: &TriggerEvent,
    source_snapshot: &ObjectSnapshot,
) -> crate::target::FilterContext {
    let mut filter_ctx =
        game.filter_context_for(source_snapshot.controller, Some(source_snapshot.object_id))
            .with_source_snapshot(Some(source_snapshot.clone()));
    let Some(zone_change) = trigger_event.downcast::<crate::events::zones::ZoneChangeEvent>()
    else {
        return filter_ctx;
    };
    let Some(attached_sources) = zone_change.object_tags.get(ATTACHED_SOURCE_TAG) else {
        return filter_ctx;
    };
    if !attached_sources
        .iter()
        .any(|snapshot| snapshot.stable_id == source_snapshot.stable_id)
    {
        return filter_ctx;
    }

    let leaving_snapshots = zone_change.snapshots();
    // Membership in attached_sources proves the source/host relation. Both
    // authored host aliases must survive copy/type changes and detachment.
    for tag in ["enchanted", "equipped"] {
        filter_ctx.tagged_objects.insert(
            crate::tag::TagKey::from(tag),
            leaving_snapshots.to_vec(),
        );
    }
    filter_ctx
}

pub(crate) fn check_triggers_with_view(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<TriggeredAbilityEntry> {
    let registry = battlefield_trigger_registry(game, view);
    check_triggers_with_view_and_registry(game, trigger_event, view, &registry)
}

fn check_triggers_with_view_and_registry(
    game: &GameState,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    registry: &TriggerRegistry,
) -> Vec<TriggeredAbilityEntry> {
    if game.action_observations_suppressed() {
        return Vec::new();
    }
    if let Err(error) = validate_first_draw_reveal_evidence(trigger_event) {
        game.record_token_resource_failure(&error);
        return Vec::new();
    }
    if trigger_event.triggers_captured() {
        return Vec::new();
    }
    if let Some(entries) = trigger_event.downcast::<crate::events::PlayerLosesGameEvent>()
        .and_then(|loss| loss.pre_loss_triggers.as_deref())
    {
        return entries.iter().cloned().map(|mut entry| {
            entry.triggering_event = trigger_event.clone();
            entry
        }).collect();
    }
    if suppresses_creature_etb_triggers_with_effects(game, trigger_event, Some(view.effects()))
    {
        return Vec::new();
    }

    let mut triggered = Vec::new();
    collect_lookback_source_triggers(game, trigger_event, &mut triggered);

    #[cfg(feature = "shadow-continuous")]
    game.with_shadow_characteristic_evaluation(|| {
        assert_trigger_registry_matches_legacy_scan(game, trigger_event, view, registry)
    });

    for subscriber in registry.subscribers_for(trigger_event.kind(), trigger_event.object_id())
    {
        check_battlefield_trigger_subscriber(
            game,
            trigger_event,
            view,
            subscriber,
            &mut triggered,
        );
    }

    // A permanent can see itself being sacrificed. The sacrifice event carries
    // the pre-move snapshot, so use the same battlefield-LKI rules as LTB
    // triggers for abilities like "Whenever you sacrifice a green creature".
    if trigger_event.kind() == crate::events::traits::EventKind::Sacrifice
        && let Some(sacrifice) =
            trigger_event.downcast::<crate::events::permanents::SacrificeEvent>()
        && let Some(snapshot) = sacrifice.snapshot.as_ref()
        && !game.battlefield.contains(&snapshot.object_id)
    {
        let self_in_batch_lookback = trigger_event
            .lookback_source_snapshots()
            .iter()
            .any(|lookback| lookback.stable_id == snapshot.stable_id);
        for (ability_index, ability) in snapshot.abilities.iter().enumerate() {
            let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
                continue;
            };

            if !ability.functions_in(&Zone::Battlefield) {
                continue;
            }
            // Already found through the batch look-back above.
            if self_in_batch_lookback
                && trigger_ability.trigger.looks_back_for_source(trigger_event)
            {
                continue;
            }

            let trigger_identity = compute_trigger_identity(trigger_ability);
            let ctx = TriggerContext::for_source(snapshot.object_id, snapshot.controller, game)
                .with_trigger_identity(trigger_identity);
            if trigger_event_is_in_range(
                game,
                trigger_event,
                snapshot.controller,
                snapshot.object_id,
                Some(snapshot),
            ) && trigger_ability.trigger.matches(trigger_event, &ctx)
            {
                let trigger_count = trigger_ability
                    .trigger
                    .trigger_count_with_context(trigger_event, &ctx);
                if trigger_count == 0 {
                    continue;
                }
                let event_value_amount = trigger_ability
                    .trigger
                    .event_value_amount(trigger_event, &ctx);
                if !first_time_this_turn_event(game, trigger_ability, trigger_event, &ctx) {
                    continue;
                }
                if let Some(ref condition) = trigger_ability.intervening_if
                    && !verify_intervening_if(
                        game,
                        condition,
                        snapshot.controller,
                        trigger_event,
                        snapshot.object_id,
                        Some(trigger_identity),
                        None,
                    )
                {
                    continue;
                }

                let dynamic_soulshift_x = captured_dynamic_soulshift_x_value(
                    game,
                    trigger_event,
                    snapshot.controller,
                    snapshot.object_id,
                    trigger_ability,
                );
                let entry = TriggeredAbilityEntry {
                    linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                        snapshot.object_id, trigger_ability.effects.linked_exile_pair,
                        snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                        snapshot.object_id, trigger_ability.effects.source_number_pair,
                        snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source: snapshot.object_id,
                    controller: snapshot.controller,
                    x_value: dynamic_soulshift_x
                        .or_else(|| trigger_entry_x_value(trigger_event, source_entry_x(trigger_event, snapshot.object_id, snapshot.zone, snapshot.x_value))),
                    event_value_amount,
                    ability: queued_triggered_ability(trigger_ability, dynamic_soulshift_x),
                    triggering_event: trigger_event.clone(),
                    source_stable_id: snapshot.stable_id,
                    source_name: snapshot.name.to_string(),
                    source_snapshot: Some(snapshot.clone().for_queued_ability(ability_index)),
                    tagged_objects: tagged_objects_for_matched_trigger(
                        game,
                        trigger_event,
                        &trigger_ability.trigger,
                        &ctx,
                    ),
                    source_kind: TriggeredAbilitySourceKind::Object,
                    trigger_identity,
                };
                for _ in 0..trigger_count {
                    triggered.push(entry.clone());
                }
            }
        }
    }

    // Some discard triggers function from hand and must be checked using the
    // card's last-known information from immediately before it was discarded.
    if trigger_event.kind() == crate::events::traits::EventKind::CardDiscarded
        && let Some(snapshot) = trigger_event.snapshot()
    {
        for (ability_index, ability) in snapshot.abilities.iter().enumerate() {
            let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
                continue;
            };
            if !ability.functions_in(&Zone::Hand) {
                continue;
            }

            let trigger_identity = compute_trigger_identity(trigger_ability);
            // Discarding into a public zone checks the ability after
            // the move. Ability removal in the graveyard can suppress
            // the printed self-discard trigger (CR 603.10).
            if trigger_ability.trigger.downcast_ref::<crate::triggers::YouDiscardCardTrigger>()
                .and_then(|trigger| trigger.filter.as_ref())
                .is_some_and(|filter| filter.source)
                && let Some(discard) = trigger_event.downcast::<crate::events::other::CardDiscardedEvent>()
                && let Some(arrival) = discard.destinations.iter()
                    .find(|dst| dst.card == discard.card && dst.zone.is_public())
                    .and_then(|dst| dst.object)
                // A hand-only trigger need not be functional in the
                // destination. Suppress it only on positive evidence
                // of layer-six ability removal there.
                && game.calculated_characteristics_arc(arrival)
                    .is_some_and(|chars| chars.abilities.casting_ability_loss.is_some())
            {
                continue;
            }
            let ctx = TriggerContext::for_source(snapshot.object_id, snapshot.controller, game)
                .with_trigger_identity(trigger_identity);
            if trigger_event_is_in_range(
                game,
                trigger_event,
                snapshot.controller,
                snapshot.object_id,
                Some(snapshot),
            ) && trigger_ability.trigger.matches(trigger_event, &ctx)
            {
                let trigger_count = trigger_ability
                    .trigger
                    .trigger_count_with_context(trigger_event, &ctx);
                if trigger_count == 0 {
                    continue;
                }
                let event_value_amount = trigger_ability
                    .trigger
                    .event_value_amount(trigger_event, &ctx);
                if !first_time_this_turn_event(game, trigger_ability, trigger_event, &ctx) {
                    continue;
                }
                if let Some(ref condition) = trigger_ability.intervening_if
                    && !verify_intervening_if(
                        game,
                        condition,
                        snapshot.controller,
                        trigger_event,
                        snapshot.object_id,
                        Some(trigger_identity),
                        None,
                    )
                {
                    continue;
                }

                let entry = TriggeredAbilityEntry {
                    linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                        snapshot.object_id, trigger_ability.effects.linked_exile_pair,
                        snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                        snapshot.object_id, trigger_ability.effects.source_number_pair,
                        snapshot.ability_origins.as_ref().and_then(|origins| origins.get(ability_index))),
                    source: snapshot.object_id,
                    controller: snapshot.controller,
                    x_value: trigger_entry_x_value(trigger_event, source_entry_x(trigger_event, snapshot.object_id, snapshot.zone, snapshot.x_value)),
                    event_value_amount,
                    ability: TriggeredAbility {
                        trigger: trigger_ability.trigger.clone(),
                        effects: trigger_ability.effects.clone(),
                        choices: trigger_ability.choices.clone(),
                        intervening_if: trigger_ability.intervening_if.clone(),
                        presentation_label: trigger_ability.presentation_label.clone(),
                    },
                    triggering_event: trigger_event.clone(),
                    source_stable_id: snapshot.stable_id,
                    source_name: snapshot.name.to_string(),
                    source_snapshot: Some(snapshot.clone().for_queued_ability(ability_index)),
                    tagged_objects: tagged_objects_for_matched_trigger(
                        game,
                        trigger_event,
                        &trigger_ability.trigger,
                        &ctx,
                    ),
                    source_kind: TriggeredAbilitySourceKind::Object,
                    trigger_identity,
                };
                for _ in 0..trigger_count {
                    triggered.push(entry.clone());
                }
            }
        }
    }

    // Battlefield subscribers and lookback snapshots above are independent
    // of ordinary off-board subscriptions. Projected occurrences below can
    // ignore functional zones and must always get their own pass.
    let scan = game.effect_free_gate_open().then(|| view.ability_scan_summary()).flatten();
    let no_off_board = scan.as_ref().is_some_and(|summary| !summary.off_board_trigger);
    if !no_off_board || cfg!(feature = "paranoid-invariants") {
        #[cfg(feature = "paranoid-invariants")]
        let before = triggered.len();
        // Check objects in all public non-battlefield zones.
        for_each_public_nonbattlefield_trigger_object_id(game, |obj_id| {
            check_triggers_in_zone(game, obj_id, trigger_event, view, &mut triggered);
        });

        #[cfg(feature = "paranoid-invariants")]
        if no_off_board {
            assert_eq!(before, triggered.len(), "missed off-board trigger");
        }
    }

    // A public listener (e.g. a graveyard landfall ability) should not
    // force a walk of every library on every event.
    let no_hidden = scan.is_some_and(|summary| !summary.hidden_zone_trigger);
    if !no_hidden || cfg!(feature = "paranoid-invariants") {
        #[cfg(feature = "paranoid-invariants")]
        let before = triggered.len();
        // Explicit functional zones can include hand, library or outside the game.
        // Hand mechanics such as Miracle are the common case.
        // Cards backed by a cryptographic hidden slot are skipped on every peer so
        // the owner (real card) and other peers (placeholder) emit the same list.
        for_each_hidden_trigger_object_id(game, |obj_id| {
            check_triggers_in_zone(game, obj_id, trigger_event, view, &mut triggered);
        });
        #[cfg(feature = "paranoid-invariants")]
        if no_hidden {
            assert_eq!(before, triggered.len(), "missed hidden-zone trigger");
        }
    }

    // The original draw/reveal owner pins each accepted linked instance before
    // additions can remove its granter or the drawn source itself.
    if let Some(drawn) = trigger_event.downcast::<crate::events::CardsDrawnEvent>()
        && let Some(decision) = &drawn.miracle
    {
        let mut accepted = std::collections::HashSet::new();
        for proof in decision.revealed_instances() {
        if !drawn.is_miracle_eligible(proof.card) || drawn.player != proof.player
            || proof.drawn_snapshot.object_id != proof.card
            || proof.drawn_snapshot.stable_id != proof.stable_id
            || proof.drawn_snapshot.owner != proof.player || proof.drawn_snapshot.zone != Zone::Hand
            || !accepted.insert(proof.instance.identity.clone())
        {
            game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                "Miracle reveal receipt does not identify the exact first drawn hand arrival".into()));
        } else {
            let ability = TriggeredAbility {
                trigger: Trigger::miracle(),
                effects: ResolutionProgram::from_effects(vec![Effect::may_cast_for_miracle_cost()]),
                choices: vec![], intervening_if: None, presentation_label: None,
            };
            let mut identity = DefaultHasher::new();
            compute_trigger_identity(&ability).hash(&mut identity);
            proof.instance.identity.hash(&mut identity);
            // Each trigger owns only its linked reveal. Resolving or copying
            // it cannot choose another accepted instance's retained price.
            let mut linked_draw = drawn.clone();
            linked_draw.miracle = Some(crate::events::other::MiracleDrawDecision::Revealed(proof.clone()));
            let linked_event = TriggerEvent::new_with_provenance(linked_draw, trigger_event.provenance());
            triggered.push(TriggeredAbilityEntry {
                linked_exile_owner: None,
                source_number_owner: None,
                source: proof.card, controller: proof.player, x_value: None, event_value_amount: None,
                ability, triggering_event: linked_event, source_stable_id: proof.stable_id,
                source_name: proof.drawn_snapshot.name.clone(), source_snapshot: Some(proof.drawn_snapshot.clone()),
                tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
                source_kind: TriggeredAbilitySourceKind::Object, trigger_identity: TriggerIdentity(identity.finish()),
            });
        }
        }
    }

    // Note: Undying/Persist/Miracle triggers are handled through the normal trigger system.
    // They function from the graveyard/hand (where the object is after the event) and use
    // the triggering_event to get stable_id and other context at execution time.

    // Flanking is printed as a static keyword but creates one triggered ability per
    // keyword instance and per attacker-blocker relationship (CR 702.25, 509.3d).
    add_flanking_triggers(game, trigger_event, view, &mut triggered);

    // Cascade: When a spell with cascade is cast, it triggers once for each cascade instance.
    // We model this as a synthetic trigger on SpellCast so it goes on the stack normally.
    if trigger_event.kind() == crate::events::traits::EventKind::SpellCast
        && let Some(cast) = trigger_event.downcast::<crate::events::spells::SpellCastEvent>()
        && let Some(entry) = game.stack.iter().find(|e| e.object_id == cast.spell)
        && let Some(obj) = game.object(cast.spell)
    {
        let view = crate::derived_view::DerivedGameView::from_refreshed_state(game);
        let native_cascade_count = view
            .static_abilities_rc(cast.spell)
            .map(|abilities| {
                abilities
                    .iter()
                    .filter(|static_ability| {
                        if static_ability.id()
                            == crate::static_abilities::StaticAbilityId::Cascade
                        {
                            return true;
                        }
                        if let Some(spec) = static_ability.conditional_spell_keyword_spec()
                            && spec.keyword
                                == crate::static_abilities::ConditionalSpellKeywordKind::Cascade
                        {
                            return crate::static_abilities::conditional_spell_keyword_active(
                                spec,
                                game,
                                cast.caster,
                            );
                        }
                        false
                    })
                    .count()
            })
            .unwrap_or(0);
        let cascade_count = native_cascade_count;
        if cascade_count > 0 {
            let ability = TriggeredAbility {
                trigger: Trigger::you_cast_this_spell(),
                effects: ResolutionProgram::from_effects(vec![Effect::new(
                    crate::effects::CascadeEffect::new(),
                )]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            };
            let trigger_identity = compute_trigger_identity(&ability);

            for _ in 0..cascade_count {
                triggered.push(TriggeredAbilityEntry {
                    linked_exile_owner: None,
                    source_number_owner: None,
                    source: cast.spell,
                    controller: cast.caster,
                    x_value: entry.x_value,
                    event_value_amount: None,
                    ability: ability.clone(),
                    triggering_event: trigger_event.clone(),
                    source_stable_id: obj.stable_id,
                    source_name: obj.name.to_string(),
                    source_snapshot: None,
                    tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
                    source_kind: TriggeredAbilitySourceKind::Object,
                    trigger_identity,
                });
            }
        }
    }

    // Every Replicate or granted Conspire instance has its own trigger. Repeated
    // payment of one Replicate cost increases that trigger's copy count, not
    // the number of triggers (CR 702.56a-b, 702.78a-b).
    if trigger_event.kind() == crate::events::traits::EventKind::SpellCast
        && let Some(cast) = trigger_event.downcast::<crate::events::spells::SpellCastEvent>()
        && let Some(entry) = game.stack.iter().find(|e| e.object_id == cast.spell)
        && let Some(obj) = game.object(cast.spell)
    {
        for (cost_index, (reference, times)) in
            entry.optional_costs_paid.costs.iter().enumerate()
        {
            if *times == 0
                || !matches!(
                    reference.kind,
                    crate::cost::OptionalCostKind::Replicate
                        | crate::cost::OptionalCostKind::GrantedConspire
                )
            {
                continue;
            }
            if matches!(reference.kind, crate::cost::OptionalCostKind::GrantedConspire)
                && !crate::granted_spell_keywords::conspire_grant_still_applies(
                    game, cast.spell, cast.caster, reference,
                )
            {
                continue;
            }
            let copy_effect_id = crate::effect::EffectId(0);
            let ability = TriggeredAbility {
                trigger: Trigger::you_cast_this_spell(),
                effects: ResolutionProgram::from_effects(vec![
                    Effect::with_id(
                        copy_effect_id.0,
                        Effect::copy_spell_n(crate::target::ChooseSpec::Source, *times as i32),
                    ),
                    Effect::may_choose_new_targets(copy_effect_id),
                ]),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            };
            let mut identity = DefaultHasher::new();
            compute_trigger_identity(&ability).hash(&mut identity);
            cost_index.hash(&mut identity);
            reference.hash(&mut identity);
            let trigger_identity = TriggerIdentity(identity.finish());
            triggered.push(TriggeredAbilityEntry {
                linked_exile_owner: None,
                source_number_owner: None,
                source: cast.spell,
                controller: cast.caster,
                x_value: entry.x_value,
                event_value_amount: None,
                ability,
                triggering_event: trigger_event.clone(),
                source_stable_id: obj.stable_id,
                source_name: obj.name.to_string(),
                source_snapshot: None,
                tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
                source_kind: TriggeredAbilitySourceKind::Object,
                trigger_identity,
            });
        }
    }

    // CR 702.144a-b: each demonstrate instance granted to a spell by a typed
    // `GrantSpellKeyword` static triggers separately when the spell is cast.
    if trigger_event.kind() == crate::events::traits::EventKind::SpellCast
        && let Some(cast) = trigger_event.downcast::<crate::events::spells::SpellCastEvent>()
        && let Some(entry) = game.stack.iter().find(|e| e.object_id == cast.spell)
        && let Some(obj) = game.object(cast.spell)
    {
        for instance in crate::granted_spell_keywords::granted_spell_keywords(
            game,
            cast.spell,
            cast.caster,
            false,
        ) {
            if instance.keyword.kind != ironsmith_core::GrantedSpellKeywordKind::Demonstrate {
                continue;
            }
            let ability = crate::granted_spell_keywords::demonstrate_triggered_ability();
            let mut identity = DefaultHasher::new();
            compute_trigger_identity(&ability).hash(&mut identity);
            instance.identity.hash(&mut identity);
            triggered.push(TriggeredAbilityEntry {
                linked_exile_owner: None,
                source_number_owner: None,
                source: cast.spell,
                controller: cast.caster,
                x_value: entry.x_value,
                event_value_amount: None,
                ability,
                triggering_event: trigger_event.clone(),
                source_stable_id: obj.stable_id,
                source_name: obj.name.to_string(),
                source_snapshot: None,
                tagged_objects: tagged_objects_for_trigger_event(game, trigger_event),
                source_kind: TriggeredAbilitySourceKind::Object,
                trigger_identity: TriggerIdentity(identity.finish()),
            });
        }
    }

    add_intrinsic_siege_defeat_trigger(game, trigger_event, view, &mut triggered);
    add_ward_triggers(game, trigger_event, &mut triggered);
    add_monarch_designation_triggers(game, trigger_event, &mut triggered);
    add_initiative_designation_triggers(game, trigger_event, &mut triggered);
    add_ring_designation_triggers(game, trigger_event, &mut triggered);
    add_speed_increase_triggers(game, trigger_event, &mut triggered);

    append_projected_trigger_occurrences(game,trigger_event,view,&mut triggered);
    remove_suppressed_triggers(game, view, &mut triggered);
    cap_granted_casualty_triggers(game, &mut triggered);
    // A queued ability retains the players chosen as its source entered,
    // even if state-based actions remove that source before announcement.
    // Scope the binding to this trigger, leaving the shared event intact.
    for entry in &mut triggered {
        // "A player puts" refers to the actor of the move. A replacement
        // can change the entrant's controller without changing that actor.
        if let Some(ironsmith_core::trigger_model::TriggerKind::ZoneChange(change)) =
            entry.ability.trigger.compiled_model().map(|model| &model.kind)
            && change.filter.as_ref().is_some_and(|filter| filter.has_player_puts_onto_battlefield_surface())
            && let Some(movement) = entry.triggering_event.downcast::<crate::events::ZoneChangeEvent>()
            && movement.to == Zone::Battlefield
            && let Some(actor) = movement.cause.source_controller
        {
            let mut tags = entry.triggering_event.player_tags().clone();
            tags.insert(crate::tag::ENTRY_ACTOR_TAG.into(), vec![actor]);
            entry.triggering_event = entry.triggering_event.clone().with_player_tags(tags);
        }
        let players = game.chosen_players(entry.source);
        if !players.is_empty() {
            let mut tags = entry.triggering_event.player_tags().clone();
            tags.insert(ironsmith_core::tag::SOURCE_CHOSEN_PLAYERS_TAG.into(), players);
            entry.triggering_event = entry.triggering_event.clone().with_player_tags(tags);
        }
    }
    append_additional_trigger_copies(game, view, &mut triggered);

    triggered
}

/// Match projected occurrences in the original batch. No projected event is
/// queued as a game action, and no object becomes an attacker.
fn append_projected_trigger_occurrences(game:&GameState,event:&TriggerEvent,view:&crate::derived_view::DerivedGameView<'_>,entries:&mut Vec<TriggeredAbilityEntry>) {
    use crate::filter::ObjectFilterExt as _;
    use ironsmith_core::static_ability_model::TriggerProjectionEvent;
    append_entry_dies_projection(game, event, entries);
    let Some(attack)=event.downcast::<crate::events::combat::CreatureAttackedEvent>() else {return};
    for source_id in game.battlefield.iter().copied() {
        let Some(source)=game.object(source_id) else {continue};
        let Some(abilities)=view.static_abilities_rc(source_id) else {continue};
        let context=crate::target::FilterContext::new(game.controller_of(source)).with_source(source_id).with_active_player(game.turn.active_player);
        for ability in abilities.iter() {
            let Some(ironsmith_core::StaticAbilityPayload::TriggerEventProjection{observed:TriggerProjectionEvent::Attacks,sources,subjects,projected:TriggerProjectionEvent::Attacks})=ability.compiled_model().map(|model|&model.payload) else {continue};
            if !game.object(attack.attacker).is_some_and(|object|sources.matches(object,&context,game)){continue}
            for object in game.objects_in_deterministic_order() {
                if !subjects.matches(object,&context,game){continue}
                let mut projected_attack=attack.clone();
                projected_attack.attacker=object.id;
                // Preserve real combat timing/defender and attacker quantity;
                // never publish a fabricated declaration or attack-history row.
                projected_attack.declared_attackers=None;
                let projected=TriggerEvent::new_with_provenance(projected_attack,event.provenance());
                collect_object_trigger_occurrences(game,object.id,&projected,view,entries,true);
            }
        }
    }
}

/// Entry projection is source-local and uses the committed entry snapshot,
/// including its calculated grants and exact selected-price receipt. It never
/// publishes a death event or contributes to death/zone history.
fn source_has_entry_dies_projection(snapshot: &crate::snapshot::ObjectSnapshot) -> bool {
    use ironsmith_core::static_ability_model::TriggerProjectionEvent as P;
    snapshot.abilities.iter().any(|ability| {
        let crate::ability::AbilityKind::Static(ability) = &ability.kind else { return false; };
        matches!(ability.compiled_model().map(|model| &model.payload),
            Some(ironsmith_core::StaticAbilityPayload::TriggerEventProjection {
                observed: P::Enters, sources, subjects, projected: P::Dies
            }) if sources == &crate::target::ObjectFilter::source() && subjects == &crate::target::ObjectFilter::source())
    })
}

fn append_entry_dies_projection(game: &GameState, event: &TriggerEvent, entries: &mut Vec<TriggeredAbilityEntry>) {
    let Some(entry) = event.downcast::<crate::events::EnterBattlefieldEvent>() else { return; };
    let Some(snapshot) = entry.completed_snapshot.as_ref() else { return; };
    if !source_has_entry_dies_projection(snapshot) { return; }
    let mut projected = crate::events::ZoneChangeEvent::with_cause(
        snapshot.object_id, crate::zone::Zone::Battlefield, crate::zone::Zone::Graveyard,
        crate::events::EventCause::effect(), Some(snapshot.clone()));
    projected.object_tags.insert(crate::condition_eval::PROJECTED_SOURCE_FACTS_TAG.into(), vec![snapshot.clone()]);
    let projected = TriggerEvent::new_with_provenance(projected, event.provenance())
        .with_lookback_source_snapshots(vec![snapshot.clone()]);
    collect_lookback_source_triggers(game, &projected, entries);
}

/// CR 702.153b: each instance of casualty is paid separately and triggers
/// only for its own payment. Granted instances with the same N share one
/// "Granted Casualty N" label, so a spell's copy triggers for that label fire
/// at most as many times as that label was paid.
fn cap_granted_casualty_triggers(game: &GameState, triggered: &mut Vec<TriggeredAbilityEntry>) {
    let mut fired: Vec<(ObjectId, crate::cost::OptionalCostRef)> = Vec::new();
    triggered.retain(|entry| {
        let Some(crate::ConditionExpr::ThisSpellPaidLabel(label)) = &entry.ability.intervening_if
        else {
            return true;
        };
        if label.kind != crate::cost::OptionalCostKind::GrantedCasualty {
            return true;
        }
        let Some(spell) = game.object(entry.source) else {
            return true;
        };
        let paid = spell.optional_costs_paid.times_paid_label(label.clone()) as usize;
        let key = (entry.source, label.clone());
        if fired.iter().filter(|fired_key| **fired_key == key).count() >= paid {
            return false;
        }
        fired.push(key);
        true
    });
}

fn presentation_labeled_trigger_is_active(
    game: &GameState,
    source: &crate::object::Object,
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    let Some(label) = triggered.presentation_label.as_ref() else {
        return true;
    };
    match label {
        PresentationLabel::CaseSolved => return game.is_case_solved(source.id),
        PresentationLabel::CaseToSolve => return !game.is_case_solved(source.id),
        _ => {}
    }
    let Some(level) = (match label {
        PresentationLabel::AbilityWord(label) => label
            .strip_prefix("__ironsmith_class_level:")
            .and_then(|level| level.parse::<u32>().ok()),
        _ => None,
    }) else {
        return true;
    };

    // CR 716.2: class levels are a designation, not level counters.
    game.class_level(source.id) >= level
}

fn add_speed_increase_triggers(
    game: &GameState,
    trigger_event: &TriggerEvent,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    if trigger_event.kind() != crate::events::traits::EventKind::LifeLoss {
        return;
    }
    let Some(loss) = trigger_event.downcast::<crate::events::LifeLossEvent>() else {
        return;
    };
    if loss.amount == 0 {
        return;
    }

    for controller in game.active_players() {
        if !game.are_opponents(controller, loss.player)
            || game.speed_increase_triggered_this_turn(controller)
            || !matches!(game.player_speed(controller), Some(1..=3))
        {
            continue;
        }

        let ability = TriggeredAbility {
            trigger: Trigger::custom(
                "speed-inherent",
                "Whenever one or more opponents lose life during your turn".to_string(),
            ),
            effects: ResolutionProgram::from_effects(vec![Effect::increase_speed(
                crate::effect::Value::Fixed(1),
                PlayerFilter::You,
            )]),
            choices: vec![],
            intervening_if: None,
            presentation_label: None,
        };
        let trigger_identity = compute_trigger_identity(&ability);
        let source = speed_rule_source_id();

        triggered.push(TriggeredAbilityEntry {
            linked_exile_owner: None,
            source_number_owner: None,
            source,
            controller,
            x_value: None,
            event_value_amount: None,
            ability,
            triggering_event: trigger_event.clone(),
            source_stable_id: StableId::from_raw(0),
            source_name: SPEED_RULE_SOURCE_NAME.to_string(),
            source_snapshot: None,
            tagged_objects: HashMap::new(),
            source_kind: TriggeredAbilitySourceKind::Object,
            trigger_identity,
        });
    }
}

fn state_trigger_event(source: ObjectId) -> TriggerEvent {
    TriggerEvent::new_with_provenance(
        crate::events::StateTriggerEvent::new(source),
        crate::provenance::ProvNodeId::default(),
    )
}

fn collect_state_triggers_for_object(
    game: &GameState,
    obj: &crate::object::Object,
    view: &crate::derived_view::DerivedGameView<'_>,
    abilities: &[crate::ability::Ability],
    triggered: &mut Vec<TriggeredAbilityEntry>,
    active: &mut HashSet<ActiveStateTriggerKey>,
    pending: &[TriggeredAbilityEntry],
) {
    for (ability_index, ability) in abilities.iter().enumerate() {
        let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
            continue;
        };
        if !ability.functions_in(&obj.zone) {
            continue;
        }
        let Some(state) = trigger_ability.trigger.downcast_ref::<crate::triggers::StateTrigger>() else {
            continue;
        };
        // Only an active state trigger needs its controller. Ordinary
        // spells, lands and unrelated triggers dominate the zone scans.
        let controller = if obj.zone == crate::zone::Zone::Battlefield {
            view.calculated_characteristics_arc(obj.id)
                .map(|chars| chars.controller)
                .unwrap_or_else(|| game.controller_of(obj))
        } else {
            game.controller_of(obj)
        };
        if !game.player(controller).is_some_and(|player| player.is_in_game()) {
            return;
        }
        let candidates: Vec<Option<ObjectId>> = if let Some(filter) = &state.objects {
            let filter_ctx = game.filter_context_for(controller, Some(obj.id));
            game.battlefield.iter().copied().filter(|id|
                game.object(*id).is_some_and(|candidate| filter.matches(candidate, &filter_ctx, game)))
                .map(Some).collect()
        } else { vec![None] };
        let trigger_identity = compute_trigger_identity(trigger_ability);
        for watched_object in candidates {
        let key = ActiveStateTriggerKey {
            source_stable_id: obj.stable_id,
            trigger_identity,
            watched_object,
        };
        let mut event = crate::events::StateTriggerEvent::new(obj.id);
        event.watched_object = watched_object;
        event.snapshot = watched_object.and_then(|id| game.object(id))
            .map(|candidate| game.cached_object_snapshot_with_calculated_characteristics(candidate));
        let trigger_event = TriggerEvent::new_with_provenance(event, Default::default());
        if state.objects.is_none() {
            let Some(condition) = trigger_ability.intervening_if.as_ref() else { continue; };
            if !verify_intervening_if(game, condition, controller, &trigger_event,
                obj.id, Some(trigger_identity), None) { continue; }
        }

        active.insert(key);
        // CR 603.8: a state trigger doesn't trigger again until the ability
        // has resolved, been countered, or otherwise left the stack; then, if
        // the condition still holds, it triggers again. So suppress it only
        // while an instance is waiting to be stacked or is on the stack.
        if state_trigger_instance_pending(game, pending, key, obj.id) {
            continue;
        }

        let tagged_objects = tagged_objects_for_trigger_event(game, &trigger_event);
        triggered.push(TriggeredAbilityEntry {
            linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                obj.id, trigger_ability.effects.linked_exile_pair,
                game.calculated_characteristics_arc(obj.id).as_ref()
                    .and_then(|chars| chars.abilities.origin(ability_index))),
            source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                obj.id, trigger_ability.effects.source_number_pair,
                game.calculated_characteristics_arc(obj.id).as_ref()
                    .and_then(|chars| chars.abilities.origin(ability_index))),
            source: obj.id,
            controller,
            x_value: trigger_entry_x_value(&trigger_event, source_entry_x(&trigger_event, obj.id, obj.zone, obj.x_value)),
            event_value_amount: None,
            ability: TriggeredAbility {
                trigger: trigger_ability.trigger.clone(),
                effects: trigger_ability.effects.clone(),
                choices: trigger_ability.choices.clone(),
                intervening_if: trigger_ability.intervening_if.clone(),
                presentation_label: trigger_ability.presentation_label.clone(),
            },
            triggering_event: trigger_event,
            source_stable_id: obj.stable_id,
            source_name: obj.name.to_string(),
            source_snapshot: None,
            tagged_objects,
            source_kind: TriggeredAbilitySourceKind::Object,
            trigger_identity,
        });
        }
    }
}

fn state_trigger_instance_pending(
    game: &GameState,
    pending: &[TriggeredAbilityEntry],
    key: ActiveStateTriggerKey,
    source: ObjectId,
) -> bool {
    // CR 400.7/603.8: only an instance from this same object suppresses it; a
    // new incarnation of the card has an independent state trigger.
    let matches = |source_id: ObjectId, stable_id: StableId, identity: TriggerIdentity,
        event: Option<&TriggerEvent>| {
        source_id == source && stable_id == key.source_stable_id && identity == key.trigger_identity
            && event.and_then(|event| event.downcast::<crate::events::StateTriggerEvent>())
                .and_then(|event| event.watched_object) == key.watched_object
    };
    pending.iter().chain(game.effect_store.pending_trigger_entries.iter())
        .any(|entry| matches(entry.source, entry.source_stable_id, entry.trigger_identity,
            Some(&entry.triggering_event)))
        || game.stack.iter().any(|entry| entry.is_ability
            && entry.source_stable_id.zip(entry.trigger_identity)
                .is_some_and(|(stable_id, identity)| matches(entry.object_id, stable_id, identity,
                    entry.triggering_event.as_ref())))
}

/// CR 603.8: a state trigger triggers as soon as the game state matches its
/// condition, even in the middle of another object's resolution. Called at
/// each instruction boundary of a resolution program: newly-true state
/// triggers wait in the pending-entry queue (which also suppresses duplicates)
/// until a player would next receive priority. Cheap no-op unless some
/// battlefield permanent prints a state trigger.
pub(crate) fn defer_state_triggers_at_instruction_boundary(game: &mut GameState) {
    if game.action_observations_suppressed() {
        return;
    }
    let has_state_trigger = game.battlefield.iter().any(|id| {
        game.object(*id).is_some_and(|obj| {
            obj.abilities_slice().iter().any(|ability| {
                matches!(&ability.kind, AbilityKind::Triggered(triggered)
                    if triggered.trigger.downcast_ref::<crate::triggers::StateTrigger>().is_some())
            })
        })
    });
    if !has_state_trigger {
        return;
    }
    let (entries, _) = check_state_triggers(game, &[]);
    if !entries.is_empty() {
        game.defer_trigger_entries(entries);
    }
}

/// Check all current state-triggered abilities and return newly-triggered entries plus
/// the set of state-trigger conditions that are currently true.
///
/// `pending` holds triggered abilities waiting to be put on the stack.
pub fn check_state_triggers(
    game: &GameState,
    pending: &[TriggeredAbilityEntry],
) -> (Vec<TriggeredAbilityEntry>, HashSet<ActiveStateTriggerKey>) {
    if game.action_observations_suppressed() {
        return (
            Vec::new(),
            (*game.effect_store.active_state_trigger_conditions).clone(),
        );
    }
    let view = crate::derived_view::DerivedGameView::new(game);
    // Retire stale active keys even when the last trigger has gone away.
    let no_state_triggers = view.ability_scan_summary().is_some_and(|summary| !summary.state_trigger);
    if no_state_triggers && !cfg!(feature = "paranoid-invariants") {
        return (Vec::new(), HashSet::new());
    }
    let mut triggered = Vec::new();
    let mut active = HashSet::new();

    for &obj_id in &game.battlefield {
        let Some(obj) = game.object(obj_id) else {
            continue;
        };
        let calculated_abilities = view
            .abilities_rc(obj_id)
            .unwrap_or_else(|| obj.abilities.clone());
        collect_state_triggers_for_object(
            game,
            obj,
            &view,
            calculated_abilities.as_ref(),
            &mut triggered,
            &mut active,
            pending,
        );
    }

    for_each_public_nonbattlefield_trigger_object_id(game, |obj_id| {
        if let Some(obj) = game.object(obj_id)
            && let Some(abilities) = view.abilities_rc(obj_id)
        {
            collect_state_triggers_for_object(
                game,
                obj,
                &view,
                &abilities,
                &mut triggered,
                &mut active,
                pending,
            );
        }
    });

    for_each_hidden_trigger_object_id(game, |obj_id| {
        if let Some(obj) = game.object(obj_id)
            && let Some(abilities) = view.abilities_rc(obj_id)
        {
            collect_state_triggers_for_object(
                game,
                obj,
                &view,
                &abilities,
                &mut triggered,
                &mut active,
                pending,
            );
        }
    });

    #[cfg(feature = "paranoid-invariants")]
    if no_state_triggers {
        assert!(triggered.is_empty() && active.is_empty(), "state trigger missing from object summary");
    }
    (triggered, active)
}

/// Consume delayed instructions timed to the turn-based permanent-untap
/// action. Unlike triggered abilities, these are returned to the turn runner
/// for immediate execution without using the stack.
pub(crate) fn take_delayed_untap_step_actions(
    game: &mut GameState,
    trigger_event: &TriggerEvent,
) -> Vec<DelayedTrigger> {
    if trigger_event.kind() != crate::events::EventKind::PermanentsUntapStep
        || game.effect_store.delayed_triggers.is_empty()
    {
        return Vec::new();
    }

    let delayed_snapshot = game.effect_store.delayed_triggers.clone();
    let mut actions = Vec::new();
    let mut to_remove = Vec::new();

    for (idx, delayed) in delayed_snapshot.iter().enumerate() {
        let Some(untap) = delayed
            .trigger
            .downcast_ref::<crate::triggers::AsPermanentsUntapTrigger>()
        else {
            continue;
        };
        if delayed
            .expires_at_turn
            .is_some_and(|max_turn| game.turn.turn_number > max_turn)
            || delayed
                .expires_before_controller_turn_after
                .is_some_and(|anchor| {
                    game.turn.turn_number > anchor && game.is_active_player(delayed.duration_owner())
                })
        {
            to_remove.push(idx);
            continue;
        }
        if let Some(scope) = &delayed.source_collection_scope
            && delayed.ability_source.is_none_or(|source|game.source_collection_objects(source,&scope.name).is_empty()) {
            to_remove.push(idx); continue;
        }
        if let Some((tag, zone)) = &delayed.while_any_tagged_object_in_zone
            && !crate::effects::delayed::trigger_queue::tagged_collection_has_object_in_zone(
                game,
                &delayed.tagged_objects,
                tag,
                *zone,
            )
        {
            to_remove.push(idx);
            continue;
        }
        if delayed
            .while_source_tapped
            .is_some_and(|source| !delayed_source_remains_tapped(game, source))
        {
            to_remove.push(idx);
            continue;
        }
        if delayed
            .not_before_turn
            .is_some_and(|min_turn| game.turn.turn_number < min_turn)
            || delayed.bound_extra_turn_index.is_some()
        {
            continue;
        }

        // CR 603.7c follows this permanent only. A later incarnation of the
        // same physical card is not the source of this untap instruction.
        let source = delayed
            .ability_source
            .or_else(|| delayed.target_objects.first().copied())
            .unwrap_or_else(|| ObjectId::from_raw(0));
        let mut ctx = TriggerContext::for_delayed_source(
            source,
            delayed.controller,
            game,
            &delayed.tagged_objects,
        );
        ctx.filter_ctx.tagged_players = delayed.tagged_players.clone();
        ctx.filter_ctx.target_players = delayed
            .tagged_players
            .get(crate::tag::DELAYED_TARGET_PLAYERS_TAG)
            .cloned()
            .unwrap_or_default();
        if !untap.timing_matches(trigger_event, &ctx) {
            continue;
        }

        // "Next untap step" has now occurred even if the source is no longer
        // one of that player's permanents. Consume the registration either
        // way, but execute only when the complete matcher still applies.
        if delayed.one_shot {
            to_remove.push(idx);
        }
        if delayed.trigger.matches(trigger_event, &ctx) {
            actions.push(delayed.clone());
        }
    }

    if !to_remove.is_empty() {
        to_remove.sort_unstable();
        to_remove.dedup();
        let mut remove_iter = to_remove.into_iter().peekable();
        let mut idx = 0usize;
        game.effect_store.delayed_triggers.retain(|_| {
            let remove = remove_iter.peek().is_some_and(|next| *next == idx);
            if remove {
                remove_iter.next();
            }
            idx += 1;
            !remove
        });
    }

    actions
}

/// Check delayed triggers against an event and return triggered entries.
pub fn check_delayed_triggers(
    game: &mut GameState,
    trigger_event: &TriggerEvent,
) -> Vec<TriggeredAbilityEntry> {
    check_delayed_triggers_for_simultaneous_events(game, std::slice::from_ref(trigger_event))
}

/// Check delayed triggers against the events of one simultaneous action.
///
/// CR 603.7b: a delayed triggered ability without a stated duration triggers
/// only once. When its trigger event occurs more than once simultaneously,
/// its controller chooses which event causes it to trigger: the first match
/// is queued and the others are remembered as alternatives, offered to the
/// controller when the ability is put on the stack.
pub fn check_delayed_triggers_for_simultaneous_events(
    game: &mut GameState,
    trigger_events: &[TriggerEvent],
) -> Vec<TriggeredAbilityEntry> {
    if game.action_observations_suppressed() {
        return Vec::new();
    }
    if game.effect_store.delayed_triggers.is_empty() {
        return Vec::new();
    }
    // The turn runner consumes untap-step instructions directly before
    // untapping. They are not triggered abilities and must never be queued.
    let events = trigger_events
        .iter()
        .filter(|event| !event.triggers_captured())
        .filter(|event| event.kind() != crate::events::EventKind::PermanentsUntapStep)
        .filter(|event| !suppresses_creature_etb_triggers(game, event))
        .collect::<Vec<_>>();
    if events.is_empty() {
        return Vec::new();
    }

    let mut triggered = Vec::new();
    let mut to_remove = Vec::new();
    let mut alternatives = Vec::new();

    for (idx, delayed) in game.effect_store.delayed_triggers.iter().enumerate() {
        if delayed
            .expires_at_turn
            .is_some_and(|max_turn| game.turn.turn_number > max_turn)
        {
            to_remove.push(idx);
            continue;
        }
        if delayed
            .expires_before_controller_turn_after
            .is_some_and(|anchor| {
                game.turn.turn_number > anchor && game.is_active_player(delayed.duration_owner())
            })
        {
            to_remove.push(idx);
            continue;
        }
        if delayed.expires_at_end_of_combat
            && events
                .iter()
                .any(|event| event.kind() == crate::events::EventKind::EndOfCombat)
        {
            to_remove.push(idx);
            continue;
        }
        if let Some(scope) = &delayed.source_collection_scope
            && delayed.ability_source.is_none_or(|source|game.source_collection_objects(source,&scope.name).is_empty()) {
            to_remove.push(idx); continue;
        }
        if let Some((tag, zone)) = &delayed.while_any_tagged_object_in_zone
            && !crate::effects::delayed::trigger_queue::tagged_collection_has_object_in_zone(
                game,
                &delayed.tagged_objects,
                tag,
                *zone,
            )
        {
            to_remove.push(idx);
            continue;
        }
        if delayed
            .while_source_tapped
            .is_some_and(|source| !delayed_source_remains_tapped(game, source))
        {
            to_remove.push(idx);
            continue;
        }
        // A trigger still bound to a queued extra-turn slot waits for that
        // specific turn (CR 500.7, 603.7); a later-created extra turn taken
        // first must not fire it.
        if delayed
            .not_before_turn
            .is_some_and(|min_turn| game.turn.turn_number < min_turn)
            || delayed.bound_extra_turn_index.is_some()
        {
            continue;
        }
        // Unwatched delayed triggers still have an ability source. Preserve
        // that source in the matcher context so source-relative filters such
        // as "the chosen name" can resolve the choices captured on it.
        let fallback_source = delayed
            .ability_source_stable_id
            .and_then(|stable_id| game.find_object_by_stable_id(stable_id))
            .or(delayed.ability_source)
            .unwrap_or_else(|| ObjectId::from_raw(0));
        let candidate_sources: &[ObjectId] = if delayed.target_objects.is_empty() {
            std::slice::from_ref(&fallback_source)
        } else {
            delayed.target_objects.as_slice()
        };
        let trigger_identity = compute_delayed_trigger_identity(delayed);

        let mut fired = false;
        let mut matches: Vec<TriggeredAbilityEntry> = Vec::new();
        let mut counter_groups: std::collections::HashMap<_, usize> = std::collections::HashMap::new();
        let mut attack_groups = std::collections::HashSet::new();
        let mut damage_groups: std::collections::HashMap<_, usize> = std::collections::HashMap::new();
        for trigger_event in events.iter().copied() {
            // "When Merieke Ri Berit leaves the battlefield ..." (CR 603.10a):
            // the stable-id lookup above already finds the source's new
            // graveyard object, but its departure event names the permanent
            // that left. Match that departure against the recorded source.
            let departed_source = delayed
                .ability_source
                .filter(|source| delayed.target_objects.is_empty() && *source != fallback_source)
                .filter(|source| {
                    trigger_event
                        .downcast::<crate::events::ZoneChangeEvent>()
                        .is_some_and(|zc| {
                            zc.from == Zone::Battlefield
                                && (zc.objects.contains(source)
                                    || zc.snapshots().iter().any(|snapshot| snapshot.object_id == *source))
                        })
                });
            let event_sources: &[ObjectId] = match departed_source.as_ref() {
                Some(source) => std::slice::from_ref(source),
                None => candidate_sources,
            };
            for &source in event_sources {
                let controller = if delayed.source_collection_scope.is_some() {
                    trigger_event.source_snapshot().filter(|snapshot|snapshot.object_id==source).map(|snapshot|snapshot.controller).or_else(||trigger_event.lookback_source_snapshots().iter().find(|snapshot| snapshot.object_id == source).map(|snapshot| snapshot.controller)).or_else(||game.controller_of_id(source)).or_else(|| game.source_last_known_snapshot(source).map(|snapshot| snapshot.controller)).unwrap_or(delayed.controller)
                } else { delayed.controller };
                let mut ctx = TriggerContext::for_delayed_source(
                    source,
                    controller,
                    game,
                    &delayed.tagged_objects,
                )
                .with_trigger_identity(trigger_identity);
                // Matching and resolution read the same admitted acquisition,
                // even after its copy effect expires or its source departs.
                ctx.filter_ctx.source_number_owner = delayed.source_number_owner.clone();
                ctx.filter_ctx.source_snapshot = delayed.ability_source_snapshot.clone();
                ctx.filter_ctx.tagged_players = delayed.tagged_players.clone();
                ctx.filter_ctx.target_players = delayed
                    .tagged_players
                    .get(crate::tag::DELAYED_TARGET_PLAYERS_TAG)
                    .cloned()
                    .unwrap_or_default();
                // A delayed ability linked to a prevention shield ("prevented
                // this way") sees only that shield's prevention events.
                if let (Some(shield), Some(prevented)) = (
                    delayed.prevention_shield,
                    trigger_event.downcast::<crate::events::DamagePreventedEvent>(),
                ) && prevented.prevention_shield != Some(shield)
                {
                    continue;
                }
                // A "prevented this way" ability registered without a shield
                // identity (a next-time replacement, New Way Forward) sees only
                // the prevention events its own source's effect produced.
                if delayed.prevention_shield.is_none()
                    && delayed
                        .trigger
                        .downcast_ref::<crate::triggers::DamagePreventedThisWayTrigger>()
                        .is_some()
                    && let Some(prevented) =
                        trigger_event.downcast::<crate::events::DamagePreventedEvent>()
                    && Some(prevented.prevention_source) != delayed.ability_source
                {
                    continue;
                }
                let range_source = delayed.ability_source.unwrap_or(source);
                if !trigger_event_is_in_range(
                    game,
                    trigger_event,
                    controller,
                    range_source,
                    None,
                ) || !delayed.trigger.matches(trigger_event, &ctx)
                {
                    continue;
                }

                if let Some(condition) = &delayed.intervening_if {
                    let evaluation = crate::condition_eval::ExternalEvaluationContext {
                        controller: delayed.controller, source, triggering_event: Some(trigger_event), ..Default::default()
                    };
                    if !crate::condition_eval::evaluate_condition_external(game, condition, &evaluation) { continue; }
                }

                // Each object of a multi-object zone change is its own event for
                // a delayed trigger watching one object (CR 603.2c, 603.7c).
                for instance in
                    trigger_instance_events(game, &delayed.trigger, trigger_event, &ctx)
                {
                    let trigger_event = &instance;
                    fired = true;
                    let ability_source = delayed.ability_source.unwrap_or(source);
                    let source_stable_id = delayed
                        .ability_source_stable_id
                        .or_else(|| game.object(ability_source).map(|o| o.stable_id))
                        .or_else(|| {
                            delayed
                                .ability_source_stable_id
                                .and_then(|stable_id| game.find_object_by_stable_id(stable_id))
                                .and_then(|id| game.object(id))
                                .map(|o| o.stable_id)
                        })
                        .or_else(|| {
                            game.find_object_by_stable_id(StableId::from(ability_source))
                                .and_then(|id| game.object(id))
                                .map(|o| o.stable_id)
                        })
                        .or_else(|| {
                            if trigger_event.object_id() == Some(ability_source) {
                                trigger_event.snapshot().map(|snapshot| snapshot.stable_id)
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| StableId::from(ability_source));
                    let source_name = delayed
                        .ability_source_name
                        .clone()
                        .or_else(|| game.object(ability_source).map(|o| o.name.to_string()))
                        .or_else(|| {
                            game.find_object_by_stable_id(source_stable_id)
                                .and_then(|id| game.object(id))
                                .map(|o| o.name.to_string())
                        })
                        .or_else(|| {
                            if trigger_event.object_id() == Some(ability_source) {
                                trigger_event
                                    .snapshot()
                                    .map(|snapshot| snapshot.name.to_string())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| delayed.persistent_player_rule.clone().unwrap_or_else(|| "Delayed Trigger".to_string()));

                    // A shield-linked prevention event carries its own
                    // prevented amount; other delayed events read the total.
                    let per_event_prevented = trigger_event
                        .downcast::<crate::events::DamagePreventedEvent>()
                        .filter(|_| delayed.prevention_shield.is_some())
                        .map(|prevented| i32::try_from(prevented.amount).unwrap_or(i32::MAX));
                    let event_value_amount = per_event_prevented.or_else(|| delayed
                        .prevention_shield
                        .map(|shield_id| {
                            i32::try_from(game.effect_store.prevention_effects.prevented_by_shield(shield_id))
                                .unwrap_or(i32::MAX)
                        })
                        .or_else(|| delayed.trigger.event_value_amount(trigger_event, &ctx)));
                    let entry = TriggeredAbilityEntry {
                        linked_exile_owner: delayed.linked_exile_owner.clone(),
                        source_number_owner: delayed.source_number_owner.clone(),
                        source: ability_source,
                        controller,
                        x_value: delayed.x_value,
                        event_value_amount,
                        ability: TriggeredAbility {
                            trigger: delayed.trigger.clone(),
                            effects: delayed.effects.clone(),
                            choices: delayed.choices.clone(),
                            intervening_if: delayed.intervening_if.clone(),
                            presentation_label: None,
                        },
                        triggering_event: {
                            let event = trigger_event.clone().with_player_tags(delayed.tagged_players.clone());
                            delayed.defending_player_reference
                                .map(|reference| event.clone().with_defending_player_reference(reference)).unwrap_or(event)
                        },
                        source_stable_id,
                        source_name,
                        source_snapshot: delayed.ability_source_snapshot.clone(),
                        tagged_objects: {
                            let mut tagged = delayed.tagged_objects.clone();
                            // CR 603.7c / 400.7: an object that left the zone it was
                            // in when the delayed trigger was created and came back
                            // is a new object the delayed trigger won't affect. A
                            // trigger on that object's own zone change still finds
                            // it through the triggering event.
                            if trigger_event
                                .downcast::<crate::events::ZoneChangeEvent>()
                                .is_none()
                            {
                                let attachment_hosts =
                                    crate::effects::helpers::attachment_host_reference_tags(&delayed.effects);
                                let mut combat_history = Vec::new();
                                for (tag, snapshots) in &mut tagged {
                                    // Pre-move history is last-known information
                                    // (CR 608.2h), never an object the trigger
                                    // affects, so it survives the zone change.
                                    if tag.as_str().starts_with("__pre_move_history__") {
                                        continue;
                                    }
                                    // Keep departed combatants for historical predicates
                                    // only. They remain invalid for actions on the live tag.
                                    if snapshots.iter().any(|s| s.zone == Zone::Battlefield
                                        && !game.battlefield.contains(&s.object_id)
                                        && (game.creature_blocked_this_turn(s.object_id)
                                            || game.creature_was_blocked_this_turn(s.object_id)))
                                    {
                                        combat_history.push((crate::tag::TagKey::from(
                                            format!("__pre_move_history__{}", tag.as_str())
                                        ), snapshots.clone()));
                                    }
                                    snapshots.retain(|snapshot| {
                                        game.find_object_by_stable_id(snapshot.stable_id)
                                            == Some(snapshot.object_id)
                                            || (attachment_hosts.contains(tag)
                                                && snapshot.zone == Zone::Battlefield
                                                && game.source_departure_snapshot(snapshot.object_id)
                                                    .is_some_and(|last| last.zone == snapshot.zone
                                                        && last.stable_id == snapshot.stable_id))
                                    });
                                }
                                for (tag, history) in combat_history {
                                    tagged.entry(tag).or_insert(history);
                                }
                            }
                            for (tag, snapshots) in tagged_objects_for_matched_trigger(
                                game,
                                trigger_event,
                                &delayed.trigger,
                                &ctx,
                            ) {
                                tagged.entry(tag).or_default().extend(snapshots);
                            }
                            tagged
                        },
                        source_kind: if delayed.persistent_player_rule.is_some() { TriggeredAbilitySourceKind::GameRule } else { TriggeredAbilitySourceKind::Object },
                        trigger_identity,
                    };
                    if let Some(group @ crate::triggers::matcher_trait::SimultaneousTriggerKey::CounterRecipient { .. }) =
                        delayed.trigger.simultaneous_trigger_key(&entry.triggering_event)
                    {
                        // Each delayed registration owns its groups. Keep a
                        // watched source and every singular recipient distinct;
                        // one-shot alternatives are whole recipient groups.
                        let key = (source, group);
                        if let Some(&index) = counter_groups.get(&key) {
                            let previous: &mut TriggeredAbilityEntry = &mut matches[index];
                            if let Err(error) = previous.triggering_event.accumulate_counter_trigger_amount(
                                &entry.triggering_event,
                            ) {
                                game.record_token_resource_failure(&error);
                                // Nothing from any delayed registration has
                                // been published or consumed yet.
                                return Vec::new();
                            }
                            super::merge_trigger_group_tags(
                                &mut previous.tagged_objects,
                                &entry.tagged_objects,
                            );
                            continue;
                        }
                        counter_groups.insert(key, matches.len());
                    }
                    if let Some(group @ (
                        crate::triggers::matcher_trait::SimultaneousTriggerKey::PlayerAttackActor(_)
                        | crate::triggers::matcher_trait::SimultaneousTriggerKey::PlayerAttackDefender(_)
                    )) = delayed.trigger.simultaneous_trigger_key(&entry.triggering_event)
                        && !attack_groups.insert((source, group))
                    {
                        // The declaration receipt already carries every participant.
                        // Scope deduplication to this registration and this action:
                        // later combats and identical registrations remain distinct.
                        continue;
                    }
                    // CR 510.2 / 603.2c: every combat damage assignment of one
                    // step is one simultaneous event, so a grouped "one or more
                    // creatures deal combat damage to a player" registration
                    // (Jace, Cunning Castaway's +1) triggers once per group,
                    // exactly as the incremental combat-damage path merges it.
                    let mut entry = entry;
                    if let Some(group @ (
                        crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageBatch
                        | crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageSource(_)
                        | crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageTarget(_)
                        | crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageSourceTarget(_, _)
                        | crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageSourceController(_, _)
                    )) = delayed.trigger.simultaneous_trigger_key(&entry.triggering_event)
                    {
                        let batch = group == crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageBatch;
                        let key = (source, group);
                        if let Some(&index) = damage_groups.get(&key) {
                            let previous: &mut TriggeredAbilityEntry = &mut matches[index];
                            if let Some(amount) = entry.event_value_amount {
                                previous.event_value_amount = Some(if batch {
                                    previous.event_value_amount.map_or(amount, |prior| prior.max(amount))
                                } else {
                                    previous.event_value_amount.unwrap_or(0).saturating_add(amount)
                                });
                            }
                            super::merge_trigger_group_tags(
                                &mut previous.tagged_objects,
                                &entry.tagged_objects,
                            );
                            if batch {
                                super::record_damage_batch_player(previous, &entry.triggering_event);
                            }
                            continue;
                        }
                        if batch {
                            let event = entry.triggering_event.clone();
                            super::record_damage_batch_player(&mut entry, &event);
                        }
                        damage_groups.insert(key, matches.len());
                    }
                    matches.push(entry);
                }
            }
        }
        if delayed.one_shot {
            if let Some((first, others)) = matches.split_first() {
                if !others.is_empty() {
                    alternatives.push(matches.clone());
                }
                triggered.push(first.clone());
            }
        } else {
            triggered.extend(matches);
        }

        if fired && delayed.one_shot {
            to_remove.push(idx);
        }
    }

    if !to_remove.is_empty() {
        to_remove.sort_unstable();
        to_remove.dedup();
        let mut remove_iter = to_remove.into_iter().peekable();
        let mut idx = 0usize;
        game.effect_store.delayed_triggers.retain(|_| {
            let remove = remove_iter.peek().is_some_and(|next| *next == idx);
            if remove {
                remove_iter.next();
            }
            idx += 1;
            !remove
        });
    }

    for group in alternatives {
        game.record_delayed_trigger_alternatives(group);
    }

    let view = crate::derived_view::DerivedGameView::new(game);
    remove_suppressed_triggers(game, &view, &mut triggered);

    triggered
}

fn check_triggers_in_zone(
    game: &GameState,
    obj_id: ObjectId,
    trigger_event: &TriggerEvent,
    view: &crate::derived_view::DerivedGameView<'_>,
    triggered: &mut Vec<TriggeredAbilityEntry>,
) {
    collect_object_trigger_occurrences(game,obj_id,trigger_event,view,triggered,false);
}

/// An explicit projection may read an object's retained program outside its
/// normal functional zone. Everything else uses ordinary matching and entry capture.
fn collect_object_trigger_occurrences(
    game:&GameState,obj_id:ObjectId,trigger_event:&TriggerEvent,
    view:&crate::derived_view::DerivedGameView<'_>,triggered:&mut Vec<TriggeredAbilityEntry>,ignore_functional_zone:bool,
) {
    let Some(obj) = game.object(obj_id) else { return; };
    let calculated_abilities = view
        .abilities_rc(obj_id)
        .unwrap_or_else(|| obj.abilities.clone());

    for (ability_index, ability) in calculated_abilities.iter().enumerate() {
        let AbilityKind::Triggered(trigger_ability) = &ability.kind else {
            continue;
        };
        if !ignore_functional_zone && !ability.functions_in(&obj.zone) {
            continue;
        }

        if skip_post_event_source_discovery(trigger_event, trigger_ability, obj.stable_id) {
            continue;
        }
        if look_back_source_moved_without_functioning_ability(
            trigger_event,
            trigger_ability,
            ability,
            obj.stable_id,
        ) {
            continue;
        }

        let Some(trigger_identity) = shared_trigger_identity(&calculated_abilities, ability_index)
        else {
            continue;
        };
        let ctx = TriggerContext::for_source(obj_id, game.controller_of(obj), game)
            .with_trigger_identity(trigger_identity)
            .with_ability_index(ability_index);

        if trigger_event_is_in_range_for(
            &trigger_ability.trigger,
            game,
            trigger_event,
            game.controller_of(obj),
            obj_id,
            None,
        ) && trigger_ability.trigger.matches(trigger_event, &ctx)
        {
            for instance in
                trigger_instance_events(game, &trigger_ability.trigger, trigger_event, &ctx)
            {
                let trigger_event = &instance;
                let trigger_count = trigger_ability
                    .trigger
                    .trigger_count_with_context(trigger_event, &ctx);
                if trigger_count == 0 {
                    continue;
                }
                let event_value_amount = trigger_ability
                    .trigger
                    .event_value_amount(trigger_event, &ctx);
                if !first_time_this_turn_event(game, trigger_ability, trigger_event, &ctx) {
                    continue;
                }
                if let Some(ref condition) = trigger_ability.intervening_if
                    && !verify_intervening_if(
                        game,
                        condition,
                        game.controller_of(obj),
                        trigger_event,
                        obj_id,
                        Some(trigger_identity),
                        None,
                    )
                {
                    continue;
                }

                let entry = TriggeredAbilityEntry {
                    linked_exile_owner: crate::linked_exile::LinkedExileOwner::capture(
                        obj_id, trigger_ability.effects.linked_exile_pair,
                        game.calculated_characteristics_arc(obj_id).as_ref()
                            .and_then(|chars| chars.abilities.origin(ability_index))),
                    source_number_owner: crate::linked_exile::LinkedExileOwner::capture(
                        obj_id, trigger_ability.effects.source_number_pair,
                        game.calculated_characteristics_arc(obj_id).as_ref()
                            .and_then(|chars| chars.abilities.origin(ability_index))),
                    source: obj_id,
                    controller: game.controller_of(obj),
                    x_value: trigger_entry_x_value(trigger_event, source_entry_x(trigger_event, obj.id, obj.zone, obj.x_value)),
                    event_value_amount,
                    ability: TriggeredAbility {
                        trigger: trigger_ability.trigger.clone(),
                        effects: trigger_ability.effects.clone(),
                        choices: trigger_ability.choices.clone(),
                        intervening_if: trigger_ability.intervening_if.clone(),
                        presentation_label: trigger_ability.presentation_label.clone(),
                    },
                    triggering_event: trigger_event.clone(),
                    source_stable_id: obj.stable_id,
                    source_name: obj.name.to_string(),
                    source_snapshot: ignore_functional_zone.then(|| ObjectSnapshot::from_object_with_calculated_characteristics(obj, game).for_queued_ability(ability_index)),
                    tagged_objects: tagged_objects_for_matched_trigger(
                        game,
                        trigger_event,
                        &trigger_ability.trigger,
                        &ctx,
                    ),
                    source_kind: TriggeredAbilitySourceKind::Object,
                    trigger_identity,
                };
                for _ in 0..trigger_count {
                    triggered.push(entry.clone());
                }
            }
        }
    }
}

/// Check if a PlayerFilter matches a specific player, with optional combat context.
pub fn player_filter_matches_with_context(
    spec: &PlayerFilter,
    player: PlayerId,
    controller: PlayerId,
    game: &GameState,
    defending_player: Option<PlayerId>,
) -> bool {
    match spec {
        PlayerFilter::Any => true,
        PlayerFilter::You => player == controller,
        PlayerFilter::NotYou => player != controller,
        PlayerFilter::Opponent => game.are_opponents(controller, player),
        PlayerFilter::PlayerToYourLeft => {
            game.closest_in_game_player_to_left_matching(controller, |_| true) == Some(player)
        }
        PlayerFilter::OpponentToYourLeft => {
            game.closest_in_game_player_to_left_matching(controller, |candidate| {
                game.are_opponents(controller, candidate)
            }) == Some(player)
        }
        PlayerFilter::Monarch => game.is_monarch(player),
        PlayerFilter::PlayerToYourRight => {
            game.closest_in_game_player_to_right_matching(controller, |_| true) == Some(player)
        }
        PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_) => true,
        PlayerFilter::Specific(id) => player == *id,
        PlayerFilter::MostLifeTied
        | PlayerFilter::LowestLifeTied
        | PlayerFilter::MostCardsInHand
        | PlayerFilter::CastCardTypeThisTurn(_) => {
            player_filter_matches_game(spec, player, game, &game.filter_context_for(controller, None))
        }
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, count } => {
            player_filter_matches_with_context(base, player, controller, game, defending_player)
                && game.player(player).is_some_and(|candidate| {
                    let your_hand = game.player(controller).map(|p| p.hand.len()).unwrap_or(0);
                    candidate.hand.len() >= your_hand.saturating_add(*count as usize)
                })
        }
        PlayerFilter::HasMoreLifeThanYou { base } => {
            player_filter_matches_with_context(base, player, controller, game, defending_player)
                && game
                    .player(player)
                    .zip(game.player(controller))
                    .is_some_and(|(candidate, you)| candidate.life_for_rules() > you.life_for_rules())
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { .. }
        | PlayerFilter::ControlsMost { .. }
        | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
            let mut filter_ctx = game.filter_context_for(controller, None);
            filter_ctx.defending_player = defending_player;
            player_filter_matches_game(spec, player, game, &filter_ctx)
        }
        PlayerFilter::MaxSpeed {
            base,
            has_max_speed,
        } => {
            player_filter_matches_with_context(base, player, controller, game, defending_player)
                && game.has_max_speed(player) == *has_max_speed
        }
        PlayerFilter::OpponentOf(base) => game.players.iter().any(|other| {
            other.is_in_game()
                && game.are_opponents(other.id, player)
                && player_filter_matches_with_context(
                    base,
                    other.id,
                    controller,
                    game,
                    defending_player,
                )
        }),
        PlayerFilter::PlayerToLeftOf(base) => game.players.iter().any(|other| {
            other.is_in_game()
                && player_filter_matches_with_context(
                    base,
                    other.id,
                    controller,
                    game,
                    defending_player,
                )
                && game.closest_in_game_player_to_left_matching(other.id, |_| true)
                    == Some(player)
        }),
        PlayerFilter::TurnHistory(history) => {
            crate::filter::player_turn_history_matches(game, player, *history)
        }
        // This helper has no source object. Source-relative player history is
        // resolved by effect execution's game-aware filter context instead.
        PlayerFilter::AttackedBySourceThisTurn
        | PlayerFilter::WasDealtDamageBySourceThisGame { .. }
        | PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => false,
        PlayerFilter::LostLifeThisTurn { .. } => {
            let filter_ctx = game.filter_context_for(controller, None);
            crate::filter::player_filter_matches_game(spec, player, game, &filter_ctx)
        }
        PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => {
            let mut filter_ctx = game.filter_context_for(controller, None);
            filter_ctx.defending_player = defending_player;
            player_filter_matches_game(spec, player, game, &filter_ctx)
        }
        PlayerFilter::ChosenPlayer => false,
        PlayerFilter::TaggedPlayer(_) => false,
        PlayerFilter::Teammate => game.are_teammates(controller, player),
        PlayerFilter::Attacking => false,
        PlayerFilter::DamagedPlayer => false,
        PlayerFilter::EffectController => player == controller,
        PlayerFilter::ControllerOf(obj_ref) => match obj_ref {
            ObjectRef::Specific(object_id) => game
                .object(*object_id)
                .is_some_and(|obj| player == game.controller_of(obj)),
            ObjectRef::Target | ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => false, // Can't resolve at trigger-check time
        },
        PlayerFilter::OwnerOf(obj_ref) => match obj_ref {
            ObjectRef::Specific(object_id) => game
                .object(*object_id)
                .is_some_and(|obj| player == obj.owner),
            ObjectRef::Target | ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => false, // Can't resolve at trigger-check time
        },
        PlayerFilter::AliasedControllerOf(obj_ref) => match obj_ref {
            ObjectRef::Specific(object_id) => game
                .object(*object_id)
                .is_some_and(|obj| player == game.controller_of(obj)),
            ObjectRef::Target | ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => false,
        },
        PlayerFilter::AliasedOwnerOf(obj_ref) => match obj_ref {
            ObjectRef::Specific(object_id) => game
                .object(*object_id)
                .is_some_and(|obj| player == obj.owner),
            ObjectRef::Target | ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => false,
        },
        PlayerFilter::Active => game.is_active_player(player),
        PlayerFilter::Defending => defending_player == Some(player),
        PlayerFilter::IteratedPlayer => false,
        PlayerFilter::TargetPlayerOrControllerOfTarget
        | PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_) => false,
        PlayerFilter::Excluding { base, excluded } => {
            player_filter_matches_with_context(base, player, controller, game, defending_player)
                && !player_filter_matches_with_context(
                    excluded,
                    player,
                    controller,
                    game,
                    defending_player,
                )
        }
    }
}

/// Generate phase/step trigger events based on current game state.
pub fn generate_step_trigger_events(game: &GameState) -> Option<TriggerEvent> {
    generate_step_trigger_events_for_active_players(game)
        .into_iter()
        .next()
}

/// Generate one player-attributed event for every active team member. Events
/// without an active-player parameter (currently end of combat) remain single.
pub fn generate_step_trigger_events_for_active_players(game: &GameState) -> Vec<TriggerEvent> {
    use crate::events::phase::{
        BeginningOfCleanupStepEvent, BeginningOfCombatEvent, BeginningOfDeclareAttackersStepEvent,
        BeginningOfDrawStepEvent, BeginningOfEndStepEvent, BeginningOfPostcombatMainPhaseEvent,
        BeginningOfPrecombatMainPhaseEvent, BeginningOfUpkeepEvent, EndOfCombatEvent,
    };

    fn active_player_events(
        game: &GameState,
        make: impl Fn(PlayerId) -> TriggerEvent,
    ) -> Vec<TriggerEvent> {
        let mut players = game.turn_players();
        // CR 800.4j: a turn whose active player left continues to its
        // completion without an active player; its step and phase still
        // begin, so "each end step" style abilities still trigger.
        if players.is_empty() && game.player(game.turn.active_player).is_some() {
            players.push(game.turn.active_player);
        }
        if let Some(primary) = game.singular_active_player(None)
            && let Some(index) = players.iter().position(|player| *player == primary)
        {
            players.rotate_left(index);
        }
        players.into_iter().map(make).collect::<Vec<_>>()
    }
    let events = |make: fn(PlayerId) -> TriggerEvent| active_player_events(game, make);
    match (game.turn.phase, game.turn.step) {
        (_, Some(Step::Upkeep)) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfUpkeepEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (_, Some(Step::Draw)) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfDrawStepEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (Phase::FirstMain, None) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfPrecombatMainPhaseEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (_, Some(Step::BeginCombat)) => active_player_events(game, |active| {
            let added_combat_order = game.turn_store.added_combat_order
                .filter(|_| game.turn_store.active_added_step.is_none());
            TriggerEvent::new_with_provenance(
                BeginningOfCombatEvent::new(active).with_added_combat_order(added_combat_order),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (_, Some(Step::DeclareAttackers)) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfDeclareAttackersStepEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (_, Some(Step::EndCombat)) => vec![TriggerEvent::new_with_provenance(
            EndOfCombatEvent::new(),
            crate::provenance::ProvNodeId::default(),
        )],
        (Phase::NextMain, None) => {
            // CR 505.1b: carry which main phase of the turn this is.
            let ordinal = game.turn_store.main_phases_started_this_turn;
            active_player_events(game, |active| {
                TriggerEvent::new_with_provenance(
                    BeginningOfPostcombatMainPhaseEvent::new(active)
                        .with_main_phase_ordinal(ordinal),
                    crate::provenance::ProvNodeId::default(),
                )
            })
        }
        (_, Some(Step::End)) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfEndStepEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        (_, Some(Step::Cleanup)) => events(|active| {
            TriggerEvent::new_with_provenance(
                BeginningOfCleanupStepEvent::new(active),
                crate::provenance::ProvNodeId::default(),
            )
        }),
        _ => Vec::new(),
    }
}

/// Verify if an intervening-if condition is met.
/// CR 603.2 / 603.2d: "... for the first time each turn" is part of the
/// trigger event, defined by the turn's history. The ability triggers only if
/// no earlier event this turn matched its trigger event, whether or not this
/// object was on the battlefield then or the ability triggered (an intervening
/// "if" that was false, or a flickered watcher, doesn't reset it). Several
/// instances of one trigger from the same event (CR 603.2d doublers) all count
/// as the first time.
pub(crate) fn first_time_this_turn_event(
    game: &GameState,
    trigger_ability: &TriggeredAbility,
    trigger_event: &TriggerEvent,
    ctx: &TriggerContext,
) -> bool {
    fn requires_first_time(condition: &crate::ConditionExpr) -> bool {
        match condition {
            crate::ConditionExpr::FirstTimeThisTurn => true,
            crate::ConditionExpr::And(left, right) => {
                requires_first_time(left) || requires_first_time(right)
            }
            _ => false,
        }
    }
    if !trigger_ability
        .intervening_if
        .as_ref()
        .is_some_and(requires_first_time)
    {
        return true;
    }
    // A completed checkpoint can retain this exact unqualified event fact
    // without inventing a prior spell/ability or any historical characteristics.
    // Filtered source/target triggers still require their full event history.
    if trigger_ability
        .trigger
        .downcast_ref::<crate::triggers::BecomesTargetedTrigger>()
        .is_some()
        && trigger_event
            .downcast::<crate::events::BecomesTargetedEvent>()
            .and_then(|event| event.target_object())
            == Some(ctx.source_id)
        && game
            .turn_store
            .turn_history
            .object_was_targeted_before_checkpoint(ctx.source_id)
    {
        return false;
    }
    // Only events recorded before this one count; events of the same
    // simultaneous action recorded after it are not "earlier".
    let records = &game.turn_store.turn_history.event_records;
    let provenance = trigger_event.provenance();
    let end = records
        .iter()
        .position(|record| record.event.ptr_eq(trigger_event))
        .or_else(|| {
            // A re-built copy of the same event: locate it by provenance.
            (provenance != crate::provenance::ProvNodeId::default())
                .then(|| {
                    records.iter().position(|record| {
                        record.event.provenance() == provenance
                            && record.event.kind() == trigger_event.kind()
                    })
                })
                .flatten()
        })
        .unwrap_or(records.len());
    // CR 603.2c / 510.2: earlier records of the same simultaneous action (the
    // other assignments of one combat damage step) are this event, not an
    // earlier one; their amounts merge into this trigger ("that much").
    // Each lifelink source produces a separate life-gain event (CR 119.9).
    // A "first time" guard must see preceding gains even in the same batch.
    let end = if trigger_event.kind() == crate::events::EventKind::LifeGain {
        end
    } else {
        game.turn_store.turn_history.simultaneous_batch_start
            .map_or(end, |start| end.min(start))
    };
    // "Deals combat damage to a player for the first time" tracks the
    // source/player pair. A later combat can hit a different player.
    let recipient = trigger_ability.trigger
        .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
        .and_then(|_| trigger_event.downcast::<crate::events::DamageEvent>())
        .map(|damage| damage.target);
    !records.iter().take(end).any(|record| {
        recipient.is_none_or(|target| {
            record.event.downcast::<crate::events::DamageEvent>()
                .is_some_and(|damage| damage.target == target)
        }) && trigger_ability.trigger.matches(&record.event, ctx)
    })
}

pub fn verify_intervening_if(
    game: &GameState,
    condition: &crate::ConditionExpr,
    controller: PlayerId,
    event: &TriggerEvent,
    source_object_id: ObjectId,
    trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> bool {
    verify_intervening_if_impl(
        game,
        condition,
        controller,
        event,
        source_object_id,
        trigger_identity,
        optional_costs_paid,
        false,
    )
}

pub(crate) fn verify_intervening_if_at_resolution(
    game: &GameState,
    condition: &crate::ConditionExpr,
    controller: PlayerId,
    event: &TriggerEvent,
    source_object_id: ObjectId,
    trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> bool {
    verify_intervening_if_impl(
        game,
        condition,
        controller,
        event,
        source_object_id,
        trigger_identity,
        optional_costs_paid,
        true,
    )
}

fn verify_intervening_if_impl(
    game: &GameState,
    condition: &crate::ConditionExpr,
    controller: PlayerId,
    event: &TriggerEvent,
    source_object_id: ObjectId,
    trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
    triggering_object_current: bool,
) -> bool {
    match verify_intervening_if_checked_impl(game, condition, controller, event, source_object_id,
        trigger_identity, optional_costs_paid, triggering_object_current, None) {
        Ok(value) => value,
        Err(error) => { game.record_token_resource_failure(&error); false }
    }
}

pub fn verify_intervening_if_checked(
    game: &GameState, condition: &crate::ConditionExpr, controller: PlayerId,
    event: &TriggerEvent, source_object_id: ObjectId, trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> Result<bool, crate::effects::ExecutionError> {
    verify_intervening_if_checked_impl(game, condition, controller, event, source_object_id,
        trigger_identity, optional_costs_paid, false, None)
}

pub fn verify_intervening_if_at_resolution_checked(
    game: &GameState, condition: &crate::ConditionExpr, controller: PlayerId,
    event: &TriggerEvent, source_object_id: ObjectId, trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> Result<bool, crate::effects::ExecutionError> {
    verify_intervening_if_checked_impl(game, condition, controller, event, source_object_id,
        trigger_identity, optional_costs_paid, true, None)
}

pub(crate) fn verify_intervening_if_at_resolution_with_context_checked(
    game:&GameState,condition:&crate::ConditionExpr,controller:PlayerId,event:&TriggerEvent,
    source:ObjectId,identity:Option<TriggerIdentity>,paid:Option<&crate::cost::OptionalCostsPaid>,
    resolution: &crate::effects::ExecutionContext,
)->Result<bool,crate::effects::ExecutionError>{
    verify_intervening_if_checked_impl(game,condition,controller,event,source,identity,paid,true,Some(resolution))
}

fn verify_intervening_if_checked_impl(
    game: &GameState,
    condition: &crate::ConditionExpr,
    controller: PlayerId,
    event: &TriggerEvent,
    source_object_id: ObjectId,
    trigger_identity: Option<TriggerIdentity>,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
    triggering_object_current: bool,
    resolution: Option<&crate::effects::ExecutionContext>,
) -> Result<bool, crate::effects::ExecutionError> {
    let defending_player = if event.kind() == crate::events::traits::EventKind::CreatureAttacked {
        event
            .downcast::<crate::events::combat::CreatureAttackedEvent>()
            .and_then(|attacked| {
                crate::combat_state::defending_player_for_attack_event(
                    game,
                    attacked.target,
                    attacked.attacker,
                )
            })
    } else if event.kind() == crate::events::traits::EventKind::CreatureAttackedAndUnblocked {
        event
            .downcast::<crate::events::combat::CreatureAttackedAndUnblockedEvent>()
            .and_then(|attacked| {
                crate::combat_state::defending_player_for_attack_event(
                    game,
                    attacked.target,
                    attacked.attacker,
                )
            })
    } else if event.kind() == crate::events::traits::EventKind::CreatureBecameBlocked {
        event
            .downcast::<crate::events::combat::CreatureBecameBlockedEvent>()
            .and_then(|blocked| {
                crate::combat_state::defending_player_for_attack_event(
                    game,
                    blocked.attack_target?,
                    blocked.attacker,
                )
            })
    } else {
        None
    };
    // "Whenever a land enters under an opponent's control, if that player
    // ...": the intervening condition's "that player" is the triggering
    // event's player (the entering object's controller for an entry).
    let event_player = event.player().or_else(|| {
        let entered = event
            .downcast::<crate::events::zones::ZoneChangeEvent>()
            .filter(|zone_change| zone_change.to == crate::zone::Zone::Battlefield)
            .and_then(|zone_change| {
                zone_change
                    .result_objects
                    .first()
                    .or_else(|| zone_change.objects.first())
                    .copied()
            })
            .or_else(|| {
                event
                    .downcast::<crate::events::zones::EnterBattlefieldEvent>()
                    .map(|entered| entered.object)
            })?;
        game.object(entered)
            .map(|object| game.controller_of(object))
    });
    let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
        controller,
        source: source_object_id,
        defending_player,
        attacking_player: None,
        // Legacy intervening-if checks intentionally did not provide a filter-context source.
        filter_source: None,
        iterated_player: event_player,
        triggering_event: Some(event),
        trigger_identity,
        ability_index: None,
        options: crate::condition_eval::ExternalEvaluationOptions {
            triggering_object_current,
            ignore_trigger_limits: triggering_object_current,
            ..Default::default()
        },
    };
    crate::condition_eval::evaluate_condition_external_with_resolution_checked(game, condition, &eval_ctx, optional_costs_paid, resolution)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::card::PowerToughness;
    use crate::cards::CardDefinitionBuilder;
    use crate::combat_state::AttackTarget;
    use crate::events::DamageEvent;
    use crate::events::DamageTarget;
    use crate::events::cause::EventCause;
    use crate::events::combat::{AttackEventTarget, CreatureAttackedEvent, CreatureBlockedEvent};
    #[cfg(ironsmith_runtime_parser_tests)]
    use crate::events::other::BecameMonstrousEvent;
    use crate::events::other::{ControlChangedEvent, PlayerLosesGameEvent};
    use crate::events::spells::{AbilityActivatedEvent, BecomesTargetedEvent, SpellCastEvent};
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::static_abilities::StaticAbility;
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    #[cfg(ironsmith_runtime_parser_tests)]
    use crate::types::Subtype;
    use crate::zone::Zone;

    #[test]
    fn phase_rules_graveyard_listener_does_not_force_library_scans() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mut listener = crate::Ability::triggered(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(2)],
        );
        listener.functional_zones = vec![Zone::Graveyard];
        let definition = CardDefinitionBuilder::new(CardId::new(), "Zone observer")
            .card_types(vec![CardType::Creature])
            .with_ability(listener)
            .build();
        let grave = game.create_object_from_definition(&definition, alice, Zone::Graveyard);
        let library = game.create_object_from_definition(&definition, alice, Zone::Library);
        let spell = game.create_object_from_definition(&definition, alice, Zone::Hand);
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell, alice, Zone::Hand),
            Default::default(),
        );
        assert!(!game.board_static_summary().hidden_zone_trigger);
        let hits = check_triggers(&game, &event);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].source, grave);
        game.object_mut(library).unwrap().abilities_mut()[0].functional_zones = vec![Zone::Library];
        assert!(game.board_static_summary().hidden_zone_trigger);
        let hits = check_triggers(&game, &event);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|hit| hit.source == library));
    }

    #[test]
    fn zone_trigger_identity_preserves_zone_eligibility_and_branch_mutations() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mut active = crate::Ability::triggered(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(2)],
        );
        active.functional_zones = vec![Zone::Graveyard];
        let inactive = crate::Ability::triggered(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(3)],
        );
        let definition = CardDefinitionBuilder::new(CardId::new(), "Zone observer")
            .card_types(vec![CardType::Creature])
            .with_ability(active)
            .with_ability(inactive)
            .build();
        let source = game.create_object_from_definition(&definition, alice, Zone::Graveyard);
        let spell = game.create_object_from_definition(&definition, alice, Zone::Hand);
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell, alice, Zone::Hand),
            Default::default(),
        );
        let identities = |game: &GameState| {
            check_triggers(game, &event)
                .into_iter()
                .filter(|entry| entry.source == source)
                .map(|entry| entry.trigger_identity)
                .collect::<Vec<_>>()
        };
        let expected = |game: &GameState| {
            let AbilityKind::Triggered(triggered) = &game.object(source).unwrap().abilities[0].kind
            else {
                unreachable!()
            };
            compute_trigger_identity(triggered)
        };
        let baseline = expected(&game);
        assert!(game.board_static_summary().off_board_trigger);
        assert_eq!(identities(&game), vec![baseline]);
        assert_eq!(identities(&game), vec![baseline]);
        let mut branch = game.clone();
        let AbilityKind::Triggered(triggered) =
            &mut branch.object_mut(source).unwrap().abilities_mut()[0].kind
        else {
            unreachable!()
        };
        triggered.effects = vec![Effect::gain_life(5)].into();
        assert_ne!(expected(&branch), baseline);
        assert_eq!(identities(&branch), vec![expected(&branch)]);
        assert_eq!(identities(&game), vec![baseline]);
        branch.object_mut(source).unwrap().abilities_mut()[0].functional_zones = vec![Zone::Hand];
        assert!(!branch.board_static_summary().off_board_trigger);
        assert!(identities(&branch).is_empty());
        assert_eq!(identities(&game), vec![baseline]);
        branch.object_mut(spell).unwrap().abilities_mut()[0].functional_zones = vec![Zone::Hand];
        assert!(branch.board_static_summary().off_board_trigger);
        assert!(check_triggers(&branch, &event).iter().any(|entry| entry.source == spell));
    }

    #[test]
    fn shared_trigger_identity_preserves_structural_hash_across_mutation_and_branches() {
        use std::sync::Arc;
        let mut abilities = Arc::new(vec![
            crate::Ability::triggered(Trigger::this_dies(), vec![Effect::gain_life(2)]),
            crate::Ability::triggered(Trigger::this_dies(), vec![Effect::gain_life(3)]),
        ]);
        let expected = |abilities: &Arc<Vec<crate::Ability>>, index: usize| {
            let AbilityKind::Triggered(triggered) = &abilities[index].kind else {
                unreachable!()
            };
            let actual = shared_trigger_identity(abilities, index).unwrap();
            assert_eq!(actual, compute_trigger_identity(triggered));
            actual
        };
        let original = expected(&abilities, 0);
        assert_ne!(original, expected(&abilities, 1));
        assert_eq!(original, expected(&abilities, 0));
        let weak = Arc::downgrade(&abilities);
        let AbilityKind::Triggered(triggered) = &mut Arc::make_mut(&mut abilities)[0].kind else {
            unreachable!()
        };
        triggered.effects = vec![Effect::gain_life(4)].into();
        assert!(weak.upgrade().is_none());
        assert_ne!(original, expected(&abilities, 0));
        let rollback = abilities.clone();
        let baseline = expected(&rollback, 0);
        let mut sibling = abilities.clone();
        let AbilityKind::Triggered(triggered) = &mut Arc::make_mut(&mut sibling)[0].kind else {
            unreachable!()
        };
        triggered.trigger = Trigger::this_attacks();
        assert_ne!(baseline, expected(&sibling, 0));
        assert_eq!(baseline, expected(&abilities, 0));
        abilities = rollback;
        assert_eq!(baseline, expected(&abilities, 0));
        let weak = Arc::downgrade(&abilities);
        drop(abilities);
        assert!(
            weak.upgrade().is_none(),
            "cache must not retain ability collections"
        );
    }

    fn make_battlefield_creature(
        game: &mut GameState,
        owner: PlayerId,
        name: &str,
    ) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    fn add_battlefield_trigger(
        game: &mut GameState,
        source: crate::ids::ObjectId,
        trigger: Trigger,
    ) {
        game.object_mut(source)
            .expect("source should exist")
            .abilities_mut()
            .push(crate::ability::Ability {
                kind: AbilityKind::Triggered(TriggeredAbility {
                    trigger,
                    effects: vec![Effect::gain_life(2)].into(),
                    choices: Vec::new(),
                    intervening_if: None,
                    presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });
    }

    fn add_conditional_battlefield_trigger_grant(
        game: &mut GameState,
        source: crate::ids::ObjectId,
        controller: PlayerId,
        condition: crate::ConditionExpr,
    ) {
        let granted_trigger = crate::ability::Ability {
            kind: AbilityKind::Triggered(TriggeredAbility {
                trigger: Trigger::this_attacks(),
                effects: vec![Effect::gain_life(2)].into(),
                choices: Vec::new(),
                intervening_if: None,
                presentation_label: None,
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        };
        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                source,
                controller,
                crate::continuous::EffectTarget::Source,
                crate::continuous::Modification::AddAbilityGeneric(granted_trigger),
            )
            .with_condition(condition),
        );
    }

    fn creature_blocked_event_with_current_snapshots(
        game: &GameState,
        blocker: crate::ids::ObjectId,
        attacker: crate::ids::ObjectId,
    ) -> TriggerEvent {
        let blocker_snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
            game.object(blocker).expect("blocker should exist"),
            game,
        );
        let attacker_snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
            game.object(attacker).expect("attacker should exist"),
            game,
        );
        TriggerEvent::new_with_provenance(
            CreatureBlockedEvent::with_snapshots(
                blocker,
                attacker,
                blocker_snapshot,
                attacker_snapshot,
            ),
            crate::provenance::ProvNodeId::default(),
        )
    }

    #[test]
    fn each_flanking_instance_queues_a_non_targeting_trigger_locked_to_the_blocker() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = make_battlefield_creature(&mut game, alice, "Double Flanker");
        let blocker = make_battlefield_creature(&mut game, bob, "Ordinary Blocker");
        for _ in 0..2 {
            game.object_mut(attacker)
                .expect("attacker should exist")
                .abilities_mut()
                .push(crate::ability::Ability::static_ability(
                    StaticAbility::flanking(),
                ));
        }
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let triggered = check_triggers(
            &game,
            &creature_blocked_event_with_current_snapshots(&game, blocker, attacker),
        );

        assert_eq!(triggered.len(), 2, "each Flanking instance triggers");
        assert_ne!(
            triggered[0].trigger_identity, triggered[1].trigger_identity,
            "distinct static-ability instances retain independent trigger identities"
        );
        for entry in triggered {
            assert!(entry.ability.choices.is_empty(), "Flanking does not target");
            let effects = entry.ability.effects.all_effects();
            let shrink = effects
                .iter()
                .find_map(|effect| {
                    effect.downcast_ref::<crate::effects::ModifyPowerToughnessEffect>()
                })
                .expect("Flanking should shrink the blocking creature");
            assert_eq!(shrink.target, ChooseSpec::SpecificObject(blocker));
            assert_eq!(shrink.power, Value::Fixed(-1));
            assert_eq!(shrink.toughness, Value::Fixed(-1));
            assert_eq!(shrink.duration, crate::effect::Until::EndOfTurn);
        }
    }

    #[test]
    fn flanking_uses_the_blockers_declaration_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = make_battlefield_creature(&mut game, alice, "Flanker");
        let blocker = make_battlefield_creature(&mut game, bob, "Changing Blocker");
        game.object_mut(attacker)
            .expect("attacker should exist")
            .abilities_mut()
            .push(crate::ability::Ability::static_ability(
                StaticAbility::flanking(),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let event = creature_blocked_event_with_current_snapshots(&game, blocker, attacker);

        game.object_mut(blocker)
            .expect("blocker should exist")
            .abilities_mut()
            .push(crate::ability::Ability::static_ability(
                StaticAbility::flanking(),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        assert_eq!(
            check_triggers(&game, &event).len(),
            1,
            "gaining Flanking after declaration cannot undo the trigger"
        );

        let event_with_flanking =
            creature_blocked_event_with_current_snapshots(&game, blocker, attacker);
        game.object_mut(blocker)
            .expect("blocker should exist")
            .abilities_mut()
            .retain(|ability| {
                !matches!(
                    &ability.kind,
                    AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::Flanking
                )
            });
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        assert!(
            check_triggers(&game, &event_with_flanking).is_empty(),
            "losing Flanking after declaration cannot create a trigger"
        );
    }

    #[test]
    fn separate_flanking_triggers_resolve_independent_shrink_effects() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = make_battlefield_creature(&mut game, alice, "Double Flanker");
        let blocker = make_battlefield_creature(&mut game, bob, "Ordinary Blocker");
        for _ in 0..2 {
            game.object_mut(attacker)
                .expect("attacker should exist")
                .abilities_mut()
                .push(crate::ability::Ability::static_ability(
                    StaticAbility::flanking(),
                ));
        }
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let event = creature_blocked_event_with_current_snapshots(&game, blocker, attacker);
        let triggered = check_triggers(&game, &event);
        assert_eq!(triggered.len(), 2);

        for entry in triggered {
            let effects = entry
                .ability
                .effects
                .all_effects()
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
            let mut ctx =
                crate::effects::ExecutionContext::new_default(entry.source, entry.controller)
                    .with_triggering_event(entry.triggering_event.clone());
            if let Some(snapshot) = entry.source_snapshot {
                ctx = ctx.with_source_snapshot(snapshot);
            }
            for effect in effects {
                crate::effects::execute_effect(&mut game, &effect, &mut ctx)
                    .expect("Flanking shrink should resolve");
            }
        }

        let blocker_chars = game
            .calculated_characteristics(blocker)
            .expect("blocker should have calculated characteristics");
        assert_eq!(blocker_chars.power, Some(0));
        assert_eq!(blocker_chars.toughness, Some(0));
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn cavalry_master_preserves_printed_and_granted_flanking_instances() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let master = CardDefinitionBuilder::new(CardId::new(), "Cavalry Master")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .parse_text("Flanking\nOther creatures you control with flanking have flanking.")
            .expect("Cavalry Master should parse");
        let cavalry = CardDefinitionBuilder::new(CardId::new(), "Benalish Cavalry")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .parse_text("Flanking")
            .expect("printed Flanking should parse");
        game.create_object_from_definition(&master, alice, Zone::Battlefield);
        let attacker = game.create_object_from_definition(&cavalry, alice, Zone::Battlefield);
        let blocker = make_battlefield_creature(&mut game, bob, "Ordinary Blocker");
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let view = crate::derived_view::DerivedGameView::from_refreshed_state(&game);
        let flanking = view
            .static_abilities_rc(attacker)
            .expect("attacker should have calculated static abilities")
            .iter()
            .filter(|ability| ability.id() == StaticAbilityId::Flanking)
            .map(|ability| ability.instance_id())
            .collect::<Vec<_>>();
        assert_eq!(flanking.len(), 2, "printed and granted Flanking coexist");
        assert_ne!(flanking[0], flanking[1]);

        let triggered = check_triggers(
            &game,
            &creature_blocked_event_with_current_snapshots(&game, blocker, attacker),
        );
        assert_eq!(triggered.len(), 2, "both Flanking instances trigger");
    }

    #[test]
    fn empty_delayed_trigger_check_skips_creature_etb_suppression_scan() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let creatures = (0..96)
            .map(|index| {
                make_battlefield_creature(&mut game, alice, &format!("Layered Creature {index}"))
            })
            .collect::<Vec<_>>();
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                creatures[0],
                alice,
                crate::continuous::EffectTarget::AllCreatures,
                crate::continuous::Modification::AddAbility(StaticAbility::flying()),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(game.effect_store.delayed_triggers.is_empty());

        let event = TriggerEvent::new_with_provenance(
            crate::events::zones::ZoneChangeEvent::with_cause(
                creatures[1],
                Zone::Stack,
                Zone::Battlefield,
                EventCause::effect(),
                None,
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let before = game.work_counters();

        assert!(check_delayed_triggers(&mut game, &event).is_empty());

        let after = game.work_counters();
        assert_eq!(
            after.derived_view_rebuilds, before.derived_view_rebuilds,
            "an empty delayed-trigger store must return before building a suppression view"
        );
        assert_eq!(
            after.characteristics_full_recomputes, before.characteristics_full_recomputes,
            "an empty delayed-trigger store must not calculate battlefield characteristics"
        );
        assert_eq!(
            after.dependency_sorts, before.dependency_sorts,
            "an empty delayed-trigger store must not enter dependency sorting"
        );
    }

    fn make_battlefield_artifact(
        game: &mut GameState,
        owner: PlayerId,
        name: &str,
    ) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Artifact])
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    #[derive(Debug, Clone)]
    struct ControlChangedLookbackTrigger;

    impl crate::triggers::matcher_trait::TriggerMatcher for ControlChangedLookbackTrigger {
        fn matches(
            &self,
            event: &TriggerEvent,
            _ctx: &crate::triggers::matcher_trait::TriggerContext,
        ) -> bool {
            event
                .downcast::<ControlChangedEvent>()
                .is_some_and(|event| event.previous_controller != event.new_controller)
        }

        fn display(&self) -> String {
            "Whenever a player loses control of an object".to_string()
        }

        fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
            event.kind() == crate::events::traits::EventKind::ControlChanged
        }
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    fn dungeon_room_trigger_entry(
        controller: PlayerId,
        event: &TriggerEvent,
    ) -> TriggeredAbilityEntry {
        let source = crate::ids::ObjectId::from_raw(u64::MAX - 17);
        let ability = TriggeredAbility {
            trigger: Trigger::beginning_of_upkeep(PlayerFilter::You),
            effects: ResolutionProgram::default(),
            choices: Vec::new(),
            intervening_if: None,
            presentation_label: None,
        };
        let trigger_identity = compute_trigger_identity(&ability);
        TriggeredAbilityEntry {
            linked_exile_owner: None,
            source_number_owner: None,
            source,
            controller,
            x_value: None,
            event_value_amount: None,
            ability,
            triggering_event: event.clone(),
            source_stable_id: StableId::from(source),
            source_name: "Cave Entrance".to_string(),
            source_snapshot: None,
            tagged_objects: HashMap::new(),
            source_kind: TriggeredAbilitySourceKind::DungeonRoom,
            trigger_identity,
        }
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    fn dungeon_delver_game_with_commander() -> (GameState, PlayerId, crate::ids::ObjectId) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let commander = make_battlefield_creature(&mut game, alice, "Dungeon Delver Commander");
        game.set_as_commander(commander, alice);

        let dungeon_delver = CardDefinitionBuilder::new(CardId::new(), "Dungeon Delver")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Background])
            .parse_text(
                "Commander creatures you own have \"Room abilities of dungeons you own trigger an additional time.\"",
            )
            .expect("Dungeon Delver should parse");
        game.create_object_from_definition(&dungeon_delver, alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        (game, alice, commander)
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn dungeon_delver_commander_duplicates_owned_dungeon_room_trigger() {
        let (game, alice, commander) = dungeon_delver_game_with_commander();
        let view = crate::derived_view::DerivedGameView::new(&game);
        let commander_static_abilities = view
            .static_abilities_rc(commander)
            .expect("commander should have calculated static abilities");
        assert!(
            commander_static_abilities.iter().any(|ability| {
                ability.id() == StaticAbilityId::DungeonRoomTriggerDuplication
                    && ability.trigger_duplication_spec().is_some()
            }),
            "Dungeon Delver should grant a real dungeon-room trigger duplication spec"
        );

        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let mut triggered = vec![dungeon_room_trigger_entry(alice, &event)];

        append_additional_trigger_copies(&game, &view, &mut triggered);

        assert_eq!(
            triggered.len(),
            2,
            "Dungeon Delver should add one copy for an owned dungeon room trigger"
        );
        assert!(
            triggered
                .iter()
                .all(|entry| entry.source_kind == TriggeredAbilitySourceKind::DungeonRoom),
            "the copied trigger should preserve dungeon room source metadata"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn dungeon_delver_does_not_duplicate_unowned_or_non_room_triggers() {
        let (game, alice, _commander) = dungeon_delver_game_with_commander();
        let bob = PlayerId::from_index(1);
        let view = crate::derived_view::DerivedGameView::new(&game);
        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );

        let mut unowned_room = vec![dungeon_room_trigger_entry(bob, &event)];
        append_additional_trigger_copies(&game, &view, &mut unowned_room);
        assert_eq!(
            unowned_room.len(),
            1,
            "Dungeon Delver should not copy another player's dungeon room trigger"
        );

        let mut object_trigger = dungeon_room_trigger_entry(alice, &event);
        object_trigger.source_kind = TriggeredAbilitySourceKind::Object;
        let mut object_triggers = vec![object_trigger];
        append_additional_trigger_copies(&game, &view, &mut object_triggers);
        assert_eq!(
            object_triggers.len(),
            1,
            "Dungeon Delver should not copy ordinary object triggers"
        );
    }

    fn unbound_flourishing_like_definition() -> crate::cards::CardDefinition {
        let mut permanent_x_spell = ObjectFilter::permanent_card();
        permanent_x_spell.zone = Some(Zone::Stack);
        permanent_x_spell.has_x_in_cost = true;
        let mut instant_or_sorcery_x_spell = ObjectFilter::instant_or_sorcery();
        instant_or_sorcery_x_spell.has_x_in_cost = true;
        let mut activated_ability_with_x = ObjectFilter::default();
        activated_ability_with_x.has_x_in_cost = true;

        CardDefinitionBuilder::new(CardId::from_raw(88101), "Unbound Flourishing")
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::spell_cast(Some(permanent_x_spell), PlayerFilter::You),
                Vec::new(),
            )
            .with_trigger(
                Trigger::either(
                    Trigger::spell_cast(Some(instant_or_sorcery_x_spell), PlayerFilter::You),
                    Trigger::ability_activated_qualified(
                        PlayerFilter::You,
                        activated_ability_with_x,
                        false,
                        false,
                    ),
                ),
                Vec::new(),
            )
            .build()
    }

    fn stack_spell(
        game: &mut GameState,
        controller: PlayerId,
        name: &str,
        card_type: CardType,
        has_x_cost: bool,
        x_value: Option<u32>,
    ) -> crate::ids::ObjectId {
        let mana_cost = if has_x_cost {
            ManaCost::from_pips(vec![vec![ManaSymbol::X]])
        } else {
            ManaCost::from_pips(vec![vec![ManaSymbol::Green]])
        };
        let card = CardBuilder::new(CardId::new(), name)
            .mana_cost(mana_cost)
            .card_types(vec![card_type])
            .build();
        let spell = game.create_object_from_card(&card, controller, Zone::Stack);
        game.object_mut(spell).expect("spell object exists").x_value = x_value;
        let mut entry = crate::game_state::StackEntry::new(spell, controller);
        entry.x_value = x_value;
        game.push_to_stack(entry);
        spell
    }

    #[test]
    fn unbound_flourishing_permanent_spell_trigger_requires_x_and_captures_value() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let unbound = unbound_flourishing_like_definition();
        game.create_object_from_definition(&unbound, alice, Zone::Battlefield);
        let hydra = stack_spell(
            &mut game,
            alice,
            "Hydra Spell",
            CardType::Creature,
            true,
            Some(3),
        );

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                SpellCastEvent::new(hydra, alice, Zone::Hand),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1, "expected permanent X spell trigger");
        assert_eq!(triggered[0].source_name, "Unbound Flourishing");
    }

    #[test]
    fn unbound_flourishing_copy_trigger_matches_x_spell_and_x_ability_only() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let unbound = unbound_flourishing_like_definition();
        let source = game.create_object_from_definition(&unbound, alice, Zone::Battlefield);
        let x_sorcery = stack_spell(
            &mut game,
            alice,
            "X Sorcery",
            CardType::Sorcery,
            true,
            Some(4),
        );
        let plain_sorcery = stack_spell(
            &mut game,
            alice,
            "Plain Sorcery",
            CardType::Sorcery,
            false,
            None,
        );

        let x_spell_triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                SpellCastEvent::new(x_sorcery, alice, Zone::Hand),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert_eq!(x_spell_triggered.len(), 1, "expected X sorcery trigger");

        let plain_spell_triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                SpellCastEvent::new(plain_sorcery, alice, Zone::Hand),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert!(
            plain_spell_triggered.is_empty(),
            "plain sorcery should not satisfy X-cost trigger"
        );

        let x_ability_triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                AbilityActivatedEvent::new(source, alice, false)
                    .with_activation_cost_has_x(true)
                    .with_x_value(Some(2)),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert_eq!(x_ability_triggered.len(), 1, "expected X ability trigger");
        assert_eq!(x_ability_triggered[0].x_value, Some(2));

        let plain_ability_triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                AbilityActivatedEvent::new(source, alice, false),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert!(
            plain_ability_triggered.is_empty(),
            "ability without X value should not satisfy X-cost trigger"
        );

        let x_value_without_x_cost_triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                AbilityActivatedEvent::new(source, alice, false).with_x_value(Some(2)),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert!(
            x_value_without_x_cost_triggered.is_empty(),
            "an X value alone should not satisfy activation-cost X trigger"
        );
    }

    #[test]
    fn sacrifice_event_uses_source_lki_for_self_sacrifice_triggers() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_creature(&mut game, alice, "Self-Sacrifice Watcher");
        if let Some(object) = game.object_mut(source) {
            object.abilities_mut().push(crate::ability::Ability {
                kind: AbilityKind::Triggered(TriggeredAbility {
                    trigger: Trigger::player_sacrifices(
                        PlayerFilter::You,
                        ObjectFilter::creature(),
                    ),
                    effects: vec![Effect::gain_life(2)].into(),
                    choices: Vec::new(),
                    intervening_if: None,
                    presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });
        }

        let snapshot = game
            .object(source)
            .map(|object| ObjectSnapshot::from_object(object, &game))
            .expect("source should exist before sacrifice");
        game.move_object_by_effect(source, Zone::Graveyard);
        let event = TriggerEvent::new_with_provenance(
            crate::events::permanents::SacrificeEvent::new(source, None)
                .with_snapshot(Some(snapshot), Some(alice)),
            crate::provenance::ProvNodeId::default(),
        );

        let triggered = check_triggers(&game, &event);

        assert_eq!(triggered.len(), 1, "expected self-sacrifice LKI trigger");
        assert_eq!(triggered[0].source_name, "Self-Sacrifice Watcher");
        assert!(triggered[0].source_snapshot.is_some());
    }

    #[test]
    fn graveyard_leave_trigger_does_not_see_source_return_from_graveyard() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::new(), "Returning Graveyard Watcher")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Graveyard);
        game.object_mut(source)
            .expect("source should exist")
            .abilities_mut()
            .push(crate::ability::Ability {
                kind: AbilityKind::Triggered(TriggeredAbility {
                    trigger: Trigger::cards_leave_your_graveyard(
                        ObjectFilter::creature(),
                        true,
                        false,
                    ),
                    effects: vec![Effect::gain_life(2)].into(),
                    choices: Vec::new(),
                    intervening_if: None,
                    presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });

        let returned_source = game
            .move_object_by_effect(source, Zone::Battlefield)
            .expect("source should return from the graveyard");
        let events = game.take_pending_trigger_events();
        let graveyard_leave_event = events
            .iter()
            .find(|event| {
                event
                    .downcast::<crate::events::zones::ZoneChangeEvent>()
                    .is_some_and(|zone_change| {
                        zone_change.from == Zone::Graveyard
                            && zone_change.to == Zone::Battlefield
                            && zone_change.destination_objects().contains(&returned_source)
                    })
            })
            .expect("expected graveyard-to-battlefield event");

        let triggered = check_triggers(&game, graveyard_leave_event);

        assert!(
            triggered.is_empty(),
            "a battlefield-only graveyard-leave trigger must use pre-event source existence"
        );
    }

    #[test]
    fn ltb_trigger_uses_pre_event_source_snapshot_when_source_leaves() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Departing Watcher");
        add_battlefield_trigger(&mut game, source, Trigger::dies(ObjectFilter::creature()));
        let victim = make_battlefield_creature(&mut game, alice, "Departing Bear");

        let source_snapshot =
            ObjectSnapshot::from_object(game.object(source).expect("source exists"), &game);
        let victim_snapshot =
            ObjectSnapshot::from_object(game.object(victim).expect("victim exists"), &game);
        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("source should move");
        game.move_object_by_effect(victim, Zone::Graveyard)
            .expect("victim should move");
        game.take_pending_trigger_events();

        let event = TriggerEvent::new_with_provenance(
            crate::events::zones::ZoneChangeEvent::batch_with_snapshots(
                vec![source, victim],
                Zone::Battlefield,
                Zone::Graveyard,
                EventCause::effect(),
                vec![source_snapshot.clone(), victim_snapshot],
            ),
            crate::provenance::ProvNodeId::default(),
        )
        .with_lookback_source_snapshots(vec![source_snapshot.clone()]);

        let triggered = check_triggers(&game, &event);

        assert_eq!(triggered.len(), 1, "source should see the creature die");
        assert_eq!(triggered[0].source_stable_id, source_snapshot.stable_id);
        assert!(
            triggered[0].source_snapshot.is_some(),
            "look-back source discovery should queue from source LKI"
        );
    }

    #[test]
    fn departed_ltb_trigger_without_lookback_payload_is_not_reconstructed() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Current Watcher");
        add_battlefield_trigger(&mut game, source, Trigger::dies(ObjectFilter::creature()));
        let victim = make_battlefield_creature(&mut game, alice, "Manual Bear");
        let victim_snapshot =
            ObjectSnapshot::from_object(game.object(victim).expect("victim exists"), &game);
        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("trigger source should leave");
        game.take_pending_trigger_events();

        let event = TriggerEvent::new_with_provenance(
            crate::events::zones::ZoneChangeEvent::with_cause(
                victim,
                Zone::Battlefield,
                Zone::Graveyard,
                EventCause::effect(),
                Some(victim_snapshot),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        let triggered = check_triggers(&game, &event);

        assert!(
            triggered.is_empty(),
            "a departed 603.10 trigger source must come from the pre-event look-back payload"
        );
    }

    #[test]
    fn unrelated_zone_change_lki_skips_layered_trigger_registry_rebuild() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        // Model a large board whose only triggers subscribe to combat events.
        // A zone-change LKI snapshot must not make those sources relevant.
        for index in 0..128 {
            let source =
                make_battlefield_creature(&mut game, alice, &format!("Attack Watcher {index}"));
            add_battlefield_trigger(&mut game, source, Trigger::this_attacks());
        }
        let victim = make_battlefield_creature(&mut game, alice, "Departing Creature");
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let victim_snapshot =
            ObjectSnapshot::from_object(game.object(victim).expect("victim exists"), &game);
        let event = TriggerEvent::new_with_provenance(
            crate::events::zones::ZoneChangeEvent::with_cause(
                victim,
                Zone::Battlefield,
                Zone::Graveyard,
                EventCause::from_legend_rule(alice),
                Some(victim_snapshot),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let before = game.work_counters();

        let triggered = check_triggers(&game, &event);

        let after = game.work_counters();
        assert!(triggered.is_empty());
        assert_eq!(
            after.derived_view_rebuilds, before.derived_view_rebuilds,
            "an unrelated LKI payload should not build a layered trigger view"
        );
        assert_eq!(
            after.characteristics_full_recomputes, before.characteristics_full_recomputes,
            "an unrelated LKI payload should not calculate battlefield characteristics"
        );
    }

    #[test]
    fn public_zone_to_hand_trigger_uses_pre_event_source_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Public Hand Watcher");
        add_battlefield_trigger(&mut game, source, Trigger::card_put_into_hand());
        let source_stable_id = game.object(source).expect("source exists").stable_id;

        let card = CardBuilder::new(CardId::new(), "Known Graveyard Card")
            .card_types(vec![CardType::Creature])
            .build();
        let graveyard_card = game.create_object_from_card(&card, alice, Zone::Graveyard);
        game.move_object_by_effect(graveyard_card, Zone::Hand)
            .expect("card should move to hand");
        let events = game.take_pending_trigger_events();
        let event = events
            .iter()
            .find(|event| {
                event
                    .downcast::<crate::events::zones::ZoneChangeEvent>()
                    .is_some_and(|zone_change| {
                        zone_change.from == Zone::Graveyard && zone_change.to == Zone::Hand
                    })
            })
            .expect("expected graveyard-to-hand event");

        let triggered = check_triggers(&game, event);

        assert_eq!(
            triggered.len(),
            1,
            "public object put into hand should trigger"
        );
        assert_eq!(triggered[0].source_stable_id, source_stable_id);
        assert!(
            triggered[0].source_snapshot.is_some(),
            "source should be discovered from the pre-event look-back payload"
        );
    }

    #[test]
    fn player_loses_game_trigger_uses_pre_event_source_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_artifact(&mut game, alice, "Loss Watcher");
        add_battlefield_trigger(
            &mut game,
            source,
            Trigger::player_loses_game(PlayerFilter::Opponent),
        );
        let source_stable_id = game.object(source).expect("source exists").stable_id;

        assert!(
            game.mark_player_lost(bob)
                .expect("checked designation/departure fixture")
        );
        let events = game.take_pending_trigger_events();
        let event = events
            .iter()
            .find(|event| event.downcast::<PlayerLosesGameEvent>().is_some())
            .expect("expected player-loses-game event");

        let triggered = check_triggers(&game, event);

        assert_eq!(triggered.len(), 1, "opponent losing should trigger");
        assert_eq!(triggered[0].controller, alice);
        assert_eq!(triggered[0].source_stable_id, source_stable_id);
        assert!(
            triggered[0].source_snapshot.is_some(),
            "player-loss triggers are CR 603.10 look-back triggers"
        );
    }

    #[test]
    fn control_change_lookback_trigger_uses_previous_controller_source() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_artifact(&mut game, alice, "Control Watcher");
        add_battlefield_trigger(
            &mut game,
            source,
            Trigger::new(ControlChangedLookbackTrigger),
        );

        let event = TriggerEvent::new_with_provenance(
            ControlChangedEvent::new(source, alice, bob),
            crate::provenance::ProvNodeId::default(),
        )
        .with_lookback_source_snapshots(game.trigger_source_lookback_snapshots());

        let triggered = check_triggers(&game, &event);

        assert_eq!(triggered.len(), 1, "control-change source should look back");
        assert_eq!(
            triggered[0].controller, alice,
            "controller should come from the pre-event source snapshot"
        );
        assert!(
            triggered[0].source_snapshot.is_some(),
            "control-change look-back trigger should queue from source LKI"
        );
    }

    #[test]
    fn permanent_phased_out_event_kind_trigger_uses_pre_event_source_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Phase Watcher");
        add_battlefield_trigger(
            &mut game,
            source,
            Trigger::new(crate::triggers::EventKindTrigger::new(
                crate::events::traits::EventKind::PermanentPhasedOut,
                "Whenever a permanent phases out",
            )),
        );

        game.phase_out(source);
        let events = game.take_pending_trigger_events();
        let event = events
            .iter()
            .find(|event| event.kind() == crate::events::traits::EventKind::PermanentPhasedOut)
            .expect("expected phase-out event");

        let triggered = check_triggers(&game, event);

        assert_eq!(triggered.len(), 1, "phase-out source should look back");
        assert!(triggered[0].source_snapshot.is_some());
    }

    #[test]
    fn became_unattached_event_kind_trigger_uses_pre_event_source_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Unattach Watcher");
        add_battlefield_trigger(
            &mut game,
            source,
            Trigger::new(crate::triggers::EventKindTrigger::new(
                crate::events::traits::EventKind::ObjectBecameUnattached,
                "Whenever an object becomes unattached",
            )),
        );
        let equipment = make_battlefield_artifact(&mut game, alice, "Loose Equipment");
        let creature = make_battlefield_creature(&mut game, alice, "Equipped Creature");
        assert!(
            game.attach_object_to_target(
                equipment,
                crate::object::AttachmentTarget::Object(creature),
            )
        );
        game.take_pending_trigger_events();

        assert!(game.detach_object_from_current_target(equipment));
        let events = game.take_pending_trigger_events();
        let event = events
            .iter()
            .find(|event| event.kind() == crate::events::traits::EventKind::ObjectBecameUnattached)
            .expect("expected unattached event");

        let triggered = check_triggers(&game, event);

        assert_eq!(triggered.len(), 1, "unattached source should look back");
        assert!(triggered[0].source_snapshot.is_some());
    }

    #[test]
    fn spell_countered_event_kind_trigger_uses_pre_event_source_snapshot() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = make_battlefield_artifact(&mut game, alice, "Counter Watcher");
        add_battlefield_trigger(
            &mut game,
            source,
            Trigger::new(crate::triggers::EventKindTrigger::new(
                crate::events::traits::EventKind::SpellCountered,
                "Whenever a spell is countered",
            )),
        );
        let spell = stack_spell(
            &mut game,
            alice,
            "Countered Spell",
            CardType::Instant,
            false,
            None,
        );
        let spell_snapshot =
            ObjectSnapshot::from_object(game.object(spell).expect("spell exists"), &game);
        let event = TriggerEvent::new_with_provenance(
            crate::events::SpellCounteredEvent::new(spell, alice, Some(spell_snapshot)),
            crate::provenance::ProvNodeId::default(),
        )
        .with_lookback_source_snapshots(game.trigger_source_lookback_snapshots());

        let triggered = check_triggers(&game, &event);

        assert_eq!(
            triggered.len(),
            1,
            "spell-countered source should look back"
        );
        assert!(triggered[0].source_snapshot.is_some());
    }

    #[test]
    fn soulbond_does_not_trigger_without_another_unpaired_creature_at_trigger_time() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        make_battlefield_artifact(&mut game, alice, "Angel's Tomb");

        let soulbond = CardDefinitionBuilder::new(CardId::new(), "Trusted Forcemage")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .soulbond()
            .build();
        let source = game.create_object_from_definition(&soulbond, alice, Zone::Battlefield);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                crate::events::zones::ZoneChangeEvent::with_cause(
                    source,
                    Zone::Hand,
                    Zone::Battlefield,
                    EventCause::from_game_rule(),
                    None,
                ),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert!(
            triggered.is_empty(),
            "soulbond should not trigger if no other unpaired creature existed at trigger time"
        );
    }

    #[test]
    fn soulbond_triggers_when_another_unpaired_creature_exists_at_trigger_time() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        make_battlefield_creature(&mut game, alice, "Elite Vanguard");

        let soulbond = CardDefinitionBuilder::new(CardId::new(), "Trusted Forcemage")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .soulbond()
            .build();
        let source = game.create_object_from_definition(&soulbond, alice, Zone::Battlefield);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                crate::events::zones::ZoneChangeEvent::with_cause(
                    source,
                    Zone::Hand,
                    Zone::Battlefield,
                    EventCause::from_game_rule(),
                    None,
                ),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1, "expected one soulbond trigger");
    }

    #[test]
    fn or_spell_cast_trigger_uses_current_controller() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = alice;

        let voice_like = CardDefinitionBuilder::new(CardId::new(), "Voice-Like")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::or(vec![
                    Trigger::new(crate::triggers::SpellCastTrigger::qualified(
                        None,
                        PlayerFilter::Opponent,
                        None,
                        Some(PlayerFilter::You),
                        None,
                        None,
                        false,
                    )),
                    Trigger::this_dies(),
                ]),
                Vec::new(),
            )
            .build();
        let source = game.create_object_from_definition(&voice_like, bob, Zone::Battlefield);
        let aura = make_battlefield_artifact(&mut game, alice, "Control Aura");
        assert!(
            game.attach_object_to_target(aura, crate::object::AttachmentTarget::Object(source),)
        );
        game.effect_store
            .continuous_effects
            .add_effect(crate::continuous::ContinuousEffect::new(
                aura,
                alice,
                crate::continuous::EffectTarget::AttachedTo(aura),
                crate::continuous::Modification::ChangeController(alice),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let spell = CardBuilder::new(CardId::new(), "Lightning Bolt")
            .card_types(vec![CardType::Instant])
            .build();
        let spell_id = game.create_object_from_card(&spell, bob, Zone::Stack);
        game.push_to_stack(crate::game_state::StackEntry::new(spell_id, bob));

        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell_id, bob, Zone::Hand),
            crate::provenance::ProvNodeId::default(),
        );
        let triggered = check_triggers(&game, &event);

        assert_eq!(triggered.len(), 1, "expected opponent-cast trigger");
        assert_eq!(triggered[0].controller, alice);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn attached_aura_lki_trigger_sees_enchanted_creature_die() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let creature = make_battlefield_creature(&mut game, alice, "Silvercoat Lion");
        let aura_def = CardDefinitionBuilder::new(CardId::new(), "Return Aura")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .parse_text("Enchant creature\nWhen enchanted creature dies, return this card to its owner's hand.")
            .expect("aura death trigger should parse");
        let aura = game.create_object_from_definition(&aura_def, alice, Zone::Battlefield);
        assert!(
            game.attach_object_to_target(aura, crate::object::AttachmentTarget::Object(creature),)
        );

        game.move_object_by_effect(creature, Zone::Graveyard);
        let events = game.take_pending_trigger_events();
        let dies_event = events
            .iter()
            .find(|event| {
                event
                    .downcast::<crate::events::zones::ZoneChangeEvent>()
                    .is_some_and(|zone_change| zone_change.is_dies())
            })
            .expect("expected creature dies event");

        let triggered = check_triggers(&game, dies_event);
        assert_eq!(triggered.len(), 1, "expected attached Aura LKI trigger");
        assert_eq!(triggered[0].source_name, "Return Aura");
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn attached_aura_lki_trigger_matches_enchanted_land_subtype() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let mountain = CardBuilder::new(CardId::new(), "Mountain")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Mountain])
            .build();
        let mountain_id = game.create_object_from_card(&mountain, alice, Zone::Battlefield);
        let aura_def = CardDefinitionBuilder::new(CardId::new(), "Genju Probe")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .parse_text(
                "Enchant Mountain\nWhen enchanted Mountain is put into a graveyard, you may return this card from your graveyard to your hand.",
            )
            .expect("attached land graveyard trigger should parse");
        let aura = game.create_object_from_definition(&aura_def, alice, Zone::Battlefield);
        assert!(
            game.attach_object_to_target(
                aura,
                crate::object::AttachmentTarget::Object(mountain_id),
            )
        );

        game.move_object_by_effect(mountain_id, Zone::Graveyard);
        let events = game.take_pending_trigger_events();
        let land_graveyard_event = events
            .iter()
            .find(|event| {
                event
                    .downcast::<crate::events::zones::ZoneChangeEvent>()
                    .is_some_and(|zone_change| zone_change.is_ltb())
            })
            .expect("expected land graveyard event");

        let triggered = check_triggers(&game, land_graveyard_event);
        assert_eq!(
            triggered.len(),
            1,
            "expected attached Aura LKI trigger for enchanted Mountain"
        );
        assert_eq!(triggered[0].source_name, "Genju Probe");
    }

    #[cfg(all(ironsmith_runtime_parser_tests, feature = "generated-registry"))]
    #[test]
    fn voice_of_resurgence_spell_cast_trigger_works_under_control_aura() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = alice;

        let voice = crate::cards::CardRegistry::try_compile_card("Voice of Resurgence")
            .expect("Voice of Resurgence should compile");
        let treachery = crate::cards::CardRegistry::try_compile_card("Treachery")
            .expect("Treachery should compile");
        let bolt = crate::cards::CardRegistry::try_compile_card("Lightning Bolt")
            .expect("Lightning Bolt should compile");

        let voice_id = game.create_object_from_definition(&voice, bob, Zone::Battlefield);
        let treachery_id = game.create_object_from_definition(&treachery, alice, Zone::Battlefield);
        assert!(game.attach_object_to_target(
            treachery_id,
            crate::object::AttachmentTarget::Object(voice_id),
        ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert_eq!(game.controller_of_id(voice_id), Some(alice));

        let spell_id = game.create_object_from_definition(&bolt, bob, Zone::Stack);
        game.push_to_stack(crate::game_state::StackEntry::new(spell_id, bob));

        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::new(spell_id, bob, Zone::Hand),
            crate::provenance::ProvNodeId::default(),
        );
        let triggered = check_triggers(&game, &event);

        assert_eq!(triggered.len(), 1, "expected Voice spell-cast trigger");
        assert_eq!(triggered[0].controller, alice);
    }

    #[test]
    fn temporary_next_spell_cascade_grant_triggers_once() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let spell = CardBuilder::new(CardId::from_raw(9001), "Test Sorcery")
            .card_types(vec![CardType::Sorcery])
            .build();
        let spell_id = game.create_object_from_card(&spell, alice, Zone::Stack);
        game.push_to_stack(crate::game_state::StackEntry::new(spell_id, alice));

        game.add_temporary_spell_ability_grant(
            alice,
            spell_id,
            crate::target::ObjectFilter::noncreature_spell().cast_by(crate::PlayerFilter::You),
            StaticAbility::cascade().into(),
            1,
        );

        game.apply_temporary_spell_ability_grants_for_cast_proposal(spell_id, alice);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                SpellCastEvent::new(spell_id, alice, Zone::Hand),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert_eq!(triggered.len(), 1, "expected one cascade trigger");

        assert!(
            game.temporary_granted_spell_abilities(spell_id, alice)
                .is_empty(),
            "grant should be consumed after the cast event resolves"
        );
    }

    #[test]
    fn temporary_next_spell_static_grant_stays_on_stack_object_after_consumption() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let spell = CardBuilder::new(CardId::from_raw(9003), "Test Instant")
            .card_types(vec![CardType::Instant])
            .build();
        let spell_id = game.create_object_from_card(&spell, alice, Zone::Stack);
        game.push_to_stack(crate::game_state::StackEntry::new(spell_id, alice));

        game.add_temporary_spell_ability_grant(
            alice,
            spell_id,
            crate::target::ObjectFilter::instant_or_sorcery().cast_by(crate::PlayerFilter::You),
            StaticAbility::cant_be_countered_ability().into(),
            1,
        );

        game.apply_temporary_spell_ability_grants_for_cast_proposal(spell_id, alice);

        let spell = game
            .object(spell_id)
            .expect("spell should still exist on the stack");
        assert!(
            spell.abilities.iter().any(|ability| matches!(
                &ability.kind,
                crate::ability::AbilityKind::Static(static_ability)
                    if static_ability.id() == crate::static_abilities::StaticAbilityId::CantBeCountered
            )),
            "consumed next-spell static grant should attach to the spell object"
        );
    }

    #[test]
    fn conspire_paid_spell_cast_creates_one_trigger_per_paid_instance() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let def = CardDefinitionBuilder::new(CardId::from_raw(9002), "Conspire Test Spell")
            .card_types(vec![CardType::Sorcery])
            .conspire()
            .conspire()
            .with_spell_effect(vec![crate::effect::Effect::draw(1)])
            .build();
        let spell_id = game.create_object_from_definition(&def, alice, Zone::Stack);
        let mut entry = crate::game_state::StackEntry::new(spell_id, alice);
        entry.optional_costs_paid = crate::cost::OptionalCostsPaid::from_costs(&def.optional_costs);
        entry.optional_costs_paid.pay(0);
        entry.optional_costs_paid.pay(1);
        let paid = entry.optional_costs_paid.clone();
        game.push_to_stack(entry);
        game.object_mut(spell_id)
            .expect("spell object should exist")
            .optional_costs_paid = paid;

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                SpellCastEvent::new(spell_id, alice, Zone::Hand),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(
            triggered.len(),
            2,
            "expected two separate conspire triggers"
        );
        assert_ne!(
            triggered[0].trigger_identity, triggered[1].trigger_identity,
            "printed instances retain distinct trigger identities"
        );
        for trigger in &triggered {
            let debug = format!("{:?}", trigger.ability.effects);
            assert!(
                debug.contains("CopySpellEffect"),
                "expected each conspire trigger to copy the spell, got {debug}"
            );
        }
    }

    #[test]
    fn ring_designation_attack_trigger_draws_then_discards() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bearer = make_battlefield_creature(&mut game, alice, "Bearer");

        game.increment_ring_temptations(alice);
        game.increment_ring_temptations(alice);
        game.set_ring_bearer(alice, bearer);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                CreatureAttackedEvent::new(bearer, AttackEventTarget::Player(bob)),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].source_name, "The Ring");
        let effects = triggered[0].ability.effects.all_effects();
        assert!(effects.iter().any(|effect| {
            effect
                .downcast_ref::<crate::effects::DrawCardsEffect>()
                .is_some()
        }));
        assert!(effects.iter().any(|effect| {
            effect
                .downcast_ref::<crate::effects::DiscardEffect>()
                .is_some()
        }));
    }

    #[test]
    fn creature_attacked_event_captures_other_attackers_tag() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_creature(&mut game, alice, "Creepy Puppeteer");
        let partner = make_battlefield_creature(&mut game, alice, "Backup Attacker");

        let combat = game.combat.get_or_insert_with(Default::default);
        combat.attackers.push(crate::combat_state::AttackerInfo {
            creature: source,
            target: AttackTarget::Player(bob),
        });
        combat.attackers.push(crate::combat_state::AttackerInfo {
            creature: partner,
            target: AttackTarget::Player(bob),
        });

        let trigger_event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::with_total_attackers(source, AttackEventTarget::Player(bob), 2),
            crate::provenance::ProvNodeId::default(),
        );
        let ctx = TriggerContext::for_source(source, alice, &game);
        let tagged = tagged_objects_for_matched_trigger(
            &game,
            &trigger_event,
            &Trigger::this_attacks_with_exact_n_others(1),
            &ctx,
        );
        let other_attackers = tagged
            .get(&crate::tag::TagKey::from("other_attacker"))
            .expect("expected other_attacker tag for exact partner attack event");

        assert_eq!(other_attackers.len(), 1);
        assert_eq!(other_attackers[0].object_id, partner);
    }

    #[test]
    fn one_or_more_attack_trigger_captures_the_complete_matching_group() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = make_battlefield_creature(&mut game, alice, "First Attacker");
        let second = make_battlefield_creature(&mut game, alice, "Second Attacker");
        let opponent = make_battlefield_creature(&mut game, bob, "Opponent Creature");
        game.combat = Some(crate::combat_state::CombatState {
            attackers: vec![
                crate::combat_state::AttackerInfo {
                    creature: first,
                    target: AttackTarget::Player(bob),
                },
                crate::combat_state::AttackerInfo {
                    creature: second,
                    target: AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        });
        let event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::with_total_attackers(first, AttackEventTarget::Player(bob), 2),
            crate::provenance::ProvNodeId::default(),
        );
        let ctx = TriggerContext::for_source(first, alice, &game);
        let tagged = tagged_objects_for_matched_trigger(
            &game,
            &event,
            &Trigger::attacks_one_or_more(ObjectFilter::creature().you_control()),
            &ctx,
        );
        let group = tagged
            .get(&crate::tag::TagKey::from(
                ironsmith_core::ATTACKING_GROUP_TAG,
            ))
            .expect("one-or-more attack trigger should snapshot its matching group");
        let ids = group
            .iter()
            .map(|snapshot| snapshot.object_id)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids, std::collections::HashSet::from([first, second]));
        assert!(!ids.contains(&opponent));
    }

    #[test]
    fn plain_attack_trigger_does_not_materialize_other_attackers_tag() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_creature(&mut game, alice, "Source");
        let partner = make_battlefield_creature(&mut game, alice, "Partner");
        game.combat = Some(crate::combat_state::CombatState {
            attackers: vec![
                crate::combat_state::AttackerInfo {
                    creature: source,
                    target: AttackTarget::Player(bob),
                },
                crate::combat_state::AttackerInfo {
                    creature: partner,
                    target: AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        });
        let event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::with_total_attackers(source, AttackEventTarget::Player(bob), 2),
            crate::provenance::ProvNodeId::default(),
        );

        let ctx = TriggerContext::for_source(source, alice, &game);
        let tagged =
            tagged_objects_for_matched_trigger(&game, &event, &Trigger::this_attacks(), &ctx);

        assert!(!tagged.contains_key(&crate::tag::TagKey::from("other_attacker")));
    }

    #[test]
    fn attack_event_batch_reuses_view_and_source_local_subscribers() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut attackers = Vec::new();
        for index in 0..32 {
            let source =
                make_battlefield_creature(&mut game, alice, &format!("Self Attack Source {index}"));
            add_battlefield_trigger(&mut game, source, Trigger::this_attacks());
            attackers.push(source);
        }
        game.combat = Some(crate::combat_state::CombatState {
            attackers: attackers
                .iter()
                .map(|source| crate::combat_state::AttackerInfo {
                    creature: *source,
                    target: AttackTarget::Player(bob),
                })
                .collect(),
            ..Default::default()
        });
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let events = attackers
            .iter()
            .map(|source| {
                TriggerEvent::new_with_provenance(
                    CreatureAttackedEvent::with_total_attackers(
                        *source,
                        AttackEventTarget::Player(bob),
                        attackers.len(),
                    ),
                    crate::provenance::ProvNodeId::default(),
                )
            })
            .collect::<Vec<_>>();

        let before = game.work_counters();
        let trigger_groups = check_triggers_batch(&game, &events);
        let after = game.work_counters();

        assert_eq!(
            after.derived_view_rebuilds - before.derived_view_rebuilds,
            1
        );
        assert_eq!(trigger_groups.len(), attackers.len());
        for (expected_source, triggers) in attackers.iter().zip(trigger_groups) {
            assert_eq!(triggers.len(), 1);
            assert_eq!(triggers[0].source, *expected_source);
            assert!(
                !triggers[0]
                    .tagged_objects
                    .contains_key(&crate::tag::TagKey::from("other_attacker"))
            );
        }
    }

    #[test]
    fn dirty_registry_rebuild_batches_battlefield_characteristics() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut sources = Vec::new();
        for index in 0..32 {
            let source = make_battlefield_creature(
                &mut game,
                alice,
                &format!("Layered Attack Source {index}"),
            );
            add_battlefield_trigger(&mut game, source, Trigger::this_attacks());
            sources.push(source);
        }

        let effect_source = sources[0];
        // Keep this fixture on the dependency-sort path. An unconditional
        // add/remove pair is timestamp-only and is intentionally optimized to
        // skip baseline dependency analysis altogether, and so is a condition
        // that no layer 6 effect can change; a condition that reads flying
        // keeps the group on the baseline sort.
        let mut flyers = crate::target::ObjectFilter::creature();
        flyers
            .static_abilities
            .push(crate::static_abilities::StaticAbilityId::Flying);
        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                effect_source,
                alice,
                crate::continuous::EffectTarget::AllPermanents,
                crate::continuous::Modification::AddAbility(StaticAbility::flying()),
            )
            .with_condition(crate::ConditionExpr::YouControl(flyers)),
        );
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                effect_source,
                alice,
                crate::continuous::EffectTarget::AllPermanents,
                crate::continuous::Modification::RemoveAbility(StaticAbility::flying()),
            ));
        game.refresh_continuous_state()
            .expect("finite registry setup refresh succeeds");

        // Mana payment and similar action plumbing can invalidate continuous
        // state without changing the effect list. Registry construction must
        // still use the layer batch rather than one full pass per permanent.
        game.mark_continuous_state_dirty();
        let event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::with_total_attackers(
                effect_source,
                AttackEventTarget::Player(bob),
                1,
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let before = game.work_counters();

        let triggered = check_triggers(&game, &event);

        let after = game.work_counters();
        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].source, effect_source);
        assert!(
            !triggered[0]
                .tagged_objects
                .contains_key(crate::tag::GRANTING_SOURCE_TAG)
        );
        let total_sorts = after.dependency_sorts - before.dependency_sorts;
        let reference_sorts = after.shadow_dependency_sorts - before.shadow_dependency_sorts;
        assert!(
            reference_sorts <= total_sorts,
            "reference work remains included in total work"
        );
        assert_eq!(
            total_sorts - reference_sorts,
            1,
            "a dirty registry rebuild should sort the production layer batch once"
        );
        #[cfg(feature = "shadow-continuous")]
        assert!(
            reference_sorts > 0,
            "the reference calculations remain executed and observable"
        );
        #[cfg(not(feature = "shadow-continuous"))]
        assert_eq!(
            reference_sorts, 0,
            "the production control has no reference work"
        );
    }

    #[test]
    fn dirty_registry_preserves_granted_trigger_origin_and_controller() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let receiver = make_battlefield_creature(&mut game, alice, "Trigger receiver");
        let grantor = make_battlefield_creature(&mut game, bob, "Trigger grantor");
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                grantor,
                bob,
                crate::continuous::EffectTarget::Specific(receiver),
                crate::continuous::Modification::AddAbilityGeneric(
                    crate::ability::Ability::triggered(
                        Trigger::this_attacks(),
                        vec![Effect::gain_life(2)],
                    ),
                ),
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        game.mark_continuous_state_dirty();
        let event = TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::with_total_attackers(
                receiver,
                AttackEventTarget::Player(bob),
                1,
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let triggered = check_triggers(&game, &event);
        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].source, receiver);
        assert_eq!(triggered[0].controller, alice);
        let tagged = &triggered[0].tagged_objects[crate::tag::GRANTING_SOURCE_TAG];
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].object_id, grantor);
        assert_eq!(tagged[0].stable_id, game.object(grantor).unwrap().stable_id);
        assert_eq!(tagged[0].controller, bob);
        assert_eq!(tagged[0].power, Some(2));
        assert_eq!(tagged[0].zone, Zone::Battlefield);
    }

    #[test]
    fn trigger_registry_rebuilds_when_combat_activates_granted_trigger() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_creature(&mut game, alice, "Conditional Attack Source");
        add_conditional_battlefield_trigger_grant(
            &mut game,
            source,
            alice,
            crate::ConditionExpr::SourceIsAttacking,
        );
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let event = || {
            TriggerEvent::new_with_provenance(
                CreatureAttackedEvent::with_total_attackers(
                    source,
                    AttackEventTarget::Player(bob),
                    1,
                ),
                crate::provenance::ProvNodeId::default(),
            )
        };

        assert!(
            check_triggers(&game, &event()).is_empty(),
            "the conditional trigger should not be registered before its source attacks"
        );

        game.combat = Some(crate::combat_state::CombatState {
            attackers: vec![crate::combat_state::AttackerInfo {
                creature: source,
                target: AttackTarget::Player(bob),
            }],
            ..Default::default()
        });
        game.mark_continuous_state_dirty();
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let triggered = check_triggers(&game, &event());
        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].source, source);
    }

    #[test]
    fn trigger_registry_rebuilds_when_turn_context_activates_granted_trigger() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = make_battlefield_creature(&mut game, alice, "Your Turn Attack Source");
        add_conditional_battlefield_trigger_grant(
            &mut game,
            source,
            alice,
            crate::ConditionExpr::YourTurn,
        );
        game.turn.active_player = bob;
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let event = || {
            TriggerEvent::new_with_provenance(
                CreatureAttackedEvent::with_total_attackers(
                    source,
                    AttackEventTarget::Player(bob),
                    1,
                ),
                crate::provenance::ProvNodeId::default(),
            )
        };

        assert!(
            check_triggers(&game, &event()).is_empty(),
            "the conditional trigger should not be registered during another player's turn"
        );

        // Turn progression changes these fields directly. It does not need an
        // object or effect-list mutation to change a conditional grant.
        game.turn.active_player = alice;

        let triggered = check_triggers(&game, &event());
        assert_eq!(triggered.len(), 1);
        assert_eq!(triggered[0].source, source);
    }

    #[test]
    fn becomes_targeted_event_captures_targeting_stack_object_tag() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let target = make_battlefield_creature(&mut game, alice, "Protected Creature");
        let source = make_battlefield_creature(&mut game, alice, "Targeting Ability Source");

        let trigger_event = TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::new(target, source, alice, true),
            crate::provenance::ProvNodeId::default(),
        );
        let tagged = tagged_objects_for_trigger_event(&game, &trigger_event);
        let source_tag = tagged
            .get(&crate::tag::TagKey::from("triggering_source"))
            .expect("becomes-targeted events should expose the targeting source");

        assert_eq!(source_tag.len(), 1);
        assert_eq!(source_tag[0].object_id, source);
    }

    #[test]
    fn ring_designation_block_trigger_schedules_end_of_combat_sacrifice() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bearer = make_battlefield_creature(&mut game, alice, "Bearer");
        let blocker = make_battlefield_creature(&mut game, bob, "Blocker");

        for _ in 0..3 {
            game.increment_ring_temptations(alice);
        }
        game.set_ring_bearer(alice, bearer);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                CreatureBlockedEvent::new(blocker, bearer),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1);
        let schedule = triggered[0]
            .ability
            .effects
            .all_effects()
            .iter()
            .find_map(|effect| {
                effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
            })
            .expect("expected delayed end-of-combat sacrifice");
        assert!(schedule.trigger.display().contains("end of combat"));
        let sacrifice = schedule
            .effects
            .all_effects()
            .iter()
            .find_map(|effect| effect.downcast_ref::<crate::effects::SacrificeTargetEffect>())
            .expect("expected sacrifice effect");
        assert_eq!(sacrifice.target, ChooseSpec::SpecificObject(blocker));
    }

    #[test]
    fn ring_designation_combat_damage_trigger_hits_each_opponent() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bearer = make_battlefield_creature(&mut game, alice, "Bearer");

        for _ in 0..4 {
            game.increment_ring_temptations(alice);
        }
        game.set_ring_bearer(alice, bearer);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    bearer,
                    DamageTarget::Player(bob),
                    2,
                    true,
                    EventCause::combat_damage(bearer),
                ),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1);
        assert!(
            triggered[0]
                .ability
                .effects
                .all_effects()
                .iter()
                .any(|effect| effect
                    .downcast_ref::<crate::effects::ForPlayersEffect>()
                    .is_some())
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn became_monstrous_trigger_uses_event_n_as_x_value() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let def = CardDefinitionBuilder::new(CardId::new(), "Vitality Hunter")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 4))
            .parse_text(
                "Lifelink\n{X}{W}{W}: Monstrosity X. (If this creature isn't monstrous, put X +1/+1 counters on it and it becomes monstrous.)\nWhen this creature becomes monstrous, put a lifelink counter on each of up to X target creatures.",
            )
            .expect("parse Vitality Hunter text");
        let hunter_id = game.create_object_from_definition(&def, alice, Zone::Battlefield);

        let triggered = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                BecameMonstrousEvent::new(hunter_id, alice, 4),
                crate::provenance::ProvNodeId::default(),
            ),
        );

        assert_eq!(triggered.len(), 1, "expected one becomes-monstrous trigger");
        assert_eq!(
            triggered[0].x_value,
            Some(4),
            "trigger should remember the monstrosity value as X"
        );
        assert!(
            matches!(
                triggered[0].ability.choices.first(),
                Some(ChooseSpec::WithCount(_, count)) if count.is_up_to_dynamic_x()
            ),
            "expected up-to-X target choice on Vitality Hunter trigger, got {:?}",
            triggered[0].ability.choices
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn living_artifact_player_damage_trigger_matches_only_controller_damage() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let def = CardDefinitionBuilder::new(CardId::new(), "Living Artifact Variant")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .parse_text(
                "Whenever you're dealt damage, put that many vitality counters on this Aura.",
            )
            .expect("Living Artifact style trigger should parse");
        let source = game.create_object_from_definition(&def, alice, Zone::Battlefield);

        let to_controller = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(alice),
                    3,
                    false,
                    EventCause::from_game_rule(),
                ),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert_eq!(
            to_controller.len(),
            1,
            "expected trigger on controller damage"
        );

        let to_opponent = check_triggers(
            &game,
            &TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(bob),
                    3,
                    false,
                    EventCause::from_game_rule(),
                ),
                crate::provenance::ProvNodeId::default(),
            ),
        );
        assert!(
            to_opponent.is_empty(),
            "trigger should not fire when a different player is dealt damage"
        );
    }

    #[test]
    fn shared_upkeep_events_duplicate_only_triggers_that_refer_to_that_player() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Bob".into(),
                "Charlie".into(),
                "Diana".into(),
            ],
            20,
        );
        let [alice, bob, charlie, diana] = [
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
            PlayerId::from_index(3),
        ];
        game.set_teams(vec![vec![alice, bob], vec![charlie, diana]])
            .expect("teams");
        game.enable_shared_team_turns().expect("shared turns");
        game.turn.phase = Phase::Beginning;
        game.turn.step = Some(Step::Upkeep);
        let source = make_battlefield_creature(&mut game, charlie, "Upkeep Probe");
        let abilities = game.object_mut(source).expect("source").abilities_mut();
        abilities.push(crate::ability::Ability::triggered(
            Trigger::beginning_of_upkeep(PlayerFilter::Any),
            vec![Effect::gain_life(1)],
        ));
        abilities.push(crate::ability::Ability::triggered(
            Trigger::beginning_of_upkeep(PlayerFilter::Any),
            vec![Effect::gain_life_player(
                1,
                ChooseSpec::Player(PlayerFilter::IteratedPlayer),
            )],
        ));

        let events = generate_step_trigger_events_for_active_players(&game);
        let batches = check_triggers_batch(&game, &events);
        assert_eq!(events[0].player(), Some(bob), "primary fallback is first");
        assert_eq!(batches.iter().map(Vec::len).sum::<usize>(), 3);
        assert_eq!(batches[0].len(), 2);
        assert_eq!(batches[1].len(), 1);
    }
}

#[cfg(test)]
mod native_conspire_payment_identity_contract_tests {
    use super::*;
    #[test]
    fn only_the_paid_printed_instance_triggers() {
        for paid_index in [None, Some(0), Some(1)] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0);
            let definition = crate::cards::CardDefinitionBuilder::new(
                crate::ids::CardId::new(),
                "Two printed optional costs",
            )
            .card_types(vec![crate::types::CardType::Sorcery])
            .conspire()
            .conspire()
            .build();
            let object = game.create_object_from_definition(&definition, alice, Zone::Stack);
            let mut entry = crate::game_state::StackEntry::new(object, alice);
            entry.optional_costs_paid =
                crate::cost::OptionalCostsPaid::from_costs(&definition.optional_costs);
            if let Some(index) = paid_index {
                entry.optional_costs_paid.pay(index);
            }
            let paid = entry.optional_costs_paid.clone();
            game.push_to_stack(entry);
            game.object_mut(object).unwrap().optional_costs_paid = paid;
            let event = crate::triggers::TriggerEvent::new_with_provenance(
                crate::events::SpellCastEvent::new(object, alice, Zone::Hand),
                Default::default(),
            );
            let triggers = check_triggers(&game, &event);
            assert_eq!(triggers.len(), usize::from(paid_index.is_some()));
            if let Some(index) = paid_index {
                assert_eq!(
                    triggers[0].ability.intervening_if,
                    Some(crate::ConditionExpr::ThisSpellPaidLabel(
                        definition.optional_costs[index].cost_ref()
                    ))
                );
            }
        }
    }
}

#[cfg(test)]
mod projected_entry_condition_tests {
    use super::*;
    #[test]
    fn projected_dies_uses_entry_source_facts_then_rechecks_current_intervening_if() {
        use ironsmith_core::static_ability_model::TriggerProjectionEvent as P;
        let owner = PlayerId::from_index(0);
        for (condition, expected) in [
            (crate::ConditionExpr::SourcePowerAtLeast(3, Default::default()), true),
            (crate::ConditionExpr::SourceHasNoCounter(crate::CounterType::Charge), true),
            (crate::ConditionExpr::SourceHasCountersAtLeast(1), false),
        ] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let card = crate::card::CardBuilder::new(crate::CardId::new(), "Entry projection witness")
                .card_types(vec![crate::CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(3, 3)).build();
            let source = game.create_object_from_card(&card, owner, crate::Zone::Battlefield);
            let projection = crate::static_abilities::StaticAbility::from_model(
                crate::static_abilities::CompiledStaticAbility::trigger_event_projection(P::Enters,
                    crate::target::ObjectFilter::source(), crate::target::ObjectFilter::source(), P::Dies));
            let mut death = crate::Ability::triggered(crate::triggers::Trigger::this_dies(), vec![crate::effect::Effect::gain_life(1)]);
            let crate::ability::AbilityKind::Triggered(trigger) = &mut death.kind else { unreachable!() };
            trigger.intervening_if = Some(condition.clone());
            game.object_mut(source).unwrap().abilities_mut().extend([crate::Ability::static_ability(projection), death]);
            let snapshot = crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(game.object(source).unwrap(), &game);
            let mut entered = crate::events::EnterBattlefieldEvent::new(source, crate::Zone::Stack);
            entered.completed_snapshot = Some(snapshot.clone());
            let entered = TriggerEvent::new_with_provenance(entered, Default::default());
            let counter = if matches!(condition, crate::ConditionExpr::SourcePowerAtLeast(..)) {
                crate::CounterType::MinusOneMinusOne
            } else { crate::CounterType::Charge };
            game.object_mut(source).unwrap().counters.insert(counter, 1);
            // An otherwise identical unmarked look-back event retains the
            // established ordinary condition behavior; projection policy must
            // never become a global intervening-if rewrite.
            let ordinary = TriggerEvent::new_with_provenance(crate::events::ZoneChangeEvent::with_cause(
                source, crate::Zone::Battlefield, crate::Zone::Graveyard,
                crate::events::EventCause::effect(), Some(snapshot.clone())), Default::default())
                .with_lookback_source_snapshots(vec![snapshot]);
            assert_eq!(verify_intervening_if(&game, &condition, owner, &ordinary, source, None, None), !expected);
            let mut entries = Vec::new();
            append_entry_dies_projection(&game, &entered, &mut entries);
            assert_eq!(entries.len(), usize::from(expected));
            if let Some(entry) = entries.first() {
                assert!(entry.source_snapshot.is_some());
                assert!(!verify_intervening_if_at_resolution(&game, &condition, owner,
                    &entry.triggering_event, source, Some(entry.trigger_identity), None));
            }
            assert!(game.battlefield.contains(&source), "projection cannot move the object");
            assert!(!game.turn_store.turn_history.projected_records().any(|record|
                record.event.downcast::<crate::events::ZoneChangeEvent>().is_some_and(|change|
                    change.from == crate::Zone::Battlefield && change.to == crate::Zone::Graveyard)),
                "projection cannot publish death history");
        }
    }
}


#[cfg(test)]
mod projected_numeric_source_condition_tests {
    use super::*;
    #[test]
    fn projected_source_numbers_compose_and_recheck_without_changing_ordinary_predicates() {
        use crate::effect::{Value, ValueComparisonOperator as Op};
        use ironsmith_core::static_ability_model::TriggerProjectionEvent as P;
        let owner = PlayerId::from_index(0);
        let conditions = [
            crate::ConditionExpr::ValueComparison { left: Value::SourcePower, operator: Op::GreaterThanOrEqual, right: Value::Fixed(5) },
            crate::ConditionExpr::ValueComparison { left: Value::SourceToughness, operator: Op::GreaterThanOrEqual, right: Value::Fixed(7) },
            crate::ConditionExpr::ValueComparison {
                left: Value::Add(Box::new(Value::Scaled(Box::new(Value::SourceToughness), 2)), Box::new(Value::Fixed(1))),
                operator: Op::GreaterThanOrEqual, right: Value::Fixed(15),
            },
            crate::ConditionExpr::ValueComparison {
                left: Value::Add(Box::new(Value::SourcePower), Box::new(Value::LifeTotal(crate::target::PlayerFilter::You))),
                operator: Op::GreaterThanOrEqual, right: Value::Fixed(30),
            },
            crate::ConditionExpr::ValueComparison {left:Value::CountersOnSource(crate::CounterType::Charge),operator:Op::GreaterThanOrEqual,right:Value::Fixed(3)},
            crate::ConditionExpr::ValueComparison {left:Value::CountersOn(Box::new(crate::target::ChooseSpec::Source),Some(crate::CounterType::Charge)),operator:Op::GreaterThanOrEqual,right:Value::Fixed(3)},
            crate::ConditionExpr::ValueComparison {left:Value::CountersOn(Box::new(crate::target::ChooseSpec::Source),None),operator:Op::GreaterThanOrEqual,right:Value::Fixed(3)},
            crate::ConditionExpr::ValueIsPrime(Value::CountersOnSource(crate::CounterType::Charge)),
            crate::ConditionExpr::ValueIsPrime(Value::SourcePower),
            crate::ConditionExpr::ValueIsPrime(Value::Add(Box::new(Value::SourcePower), Box::new(Value::Fixed(2)))),
        ];
        for condition in conditions {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let card = crate::card::CardBuilder::new(crate::CardId::new(), "Numeric entry projection")
                .card_types(vec![crate::CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(5, 7)).build();
            let source = game.create_object_from_card(&card, owner, crate::Zone::Battlefield);
            let projection = crate::static_abilities::StaticAbility::from_model(
                crate::static_abilities::CompiledStaticAbility::trigger_event_projection(P::Enters,
                    crate::target::ObjectFilter::source(), crate::target::ObjectFilter::source(), P::Dies));
            let mut death = crate::Ability::triggered(crate::triggers::Trigger::this_dies(), vec![crate::effect::Effect::gain_life(1)]);
            let crate::ability::AbilityKind::Triggered(trigger) = &mut death.kind else { unreachable!() };
            trigger.intervening_if = Some(condition.clone());
            game.object_mut(source).unwrap().abilities_mut().extend([crate::Ability::static_ability(projection), death]);
            game.object_mut(source).unwrap().counters.insert(crate::CounterType::Charge,3);
            let snapshot = crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(game.object(source).unwrap(), &game);
            let mut entered = crate::events::EnterBattlefieldEvent::new(source, crate::Zone::Stack);
            entered.completed_snapshot = Some(snapshot.clone());
            let entered = TriggerEvent::new_with_provenance(entered, Default::default());
            game.object_mut(source).unwrap().counters.insert(crate::CounterType::MinusOneMinusOne, 1);
            game.object_mut(source).unwrap().counters.insert(crate::CounterType::Charge,1);
            // Only source facts are frozen: this non-source world fact stays live.
            game.player_mut(owner).unwrap().life = 25;
            let ordinary = TriggerEvent::new_with_provenance(crate::events::ZoneChangeEvent::with_cause(
                source, crate::Zone::Battlefield, crate::Zone::Graveyard,
                crate::events::EventCause::effect(), Some(snapshot)), Default::default());
            assert!(!verify_intervening_if(&game, &condition, owner, &ordinary, source, None, None),
                "an unmarked event still reads the current source");
            let mut entries = Vec::new();
            append_entry_dies_projection(&game, &entered, &mut entries);
            assert_eq!(entries.len(), 1, "capture reads immutable entry power/toughness through arithmetic and prime tests");
            let entry = &entries[0];
            assert!(!verify_intervening_if_at_resolution(&game, &condition, owner,
                &entry.triggering_event, source, Some(entry.trigger_identity), None),
                "resolution reads current 4/6, not frozen entry 5/7");
            assert!(game.battlefield.contains(&source));
            assert!(game.stack.is_empty());
            game.move_object_by_effect(source, crate::Zone::Exile).unwrap();
            assert!(!verify_intervening_if_at_resolution(&game, &condition, owner,
                &entry.triggering_event, source, Some(entry.trigger_identity), None),
                "a departed exact source rechecks its latest 4/6 LKI, not entry facts");
        }
    }
}
