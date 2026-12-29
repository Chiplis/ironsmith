use crate::filter::ObjectFilterExt as _;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;

use crate::FxMap;
use std::rc::Rc;
use std::sync::Arc;

use crate::ability::{Ability, AbilityKind, ActivatedAbilityRuntimeExt as _};
use crate::continuous::{
    CalculatedCharacteristics, ContinuousEffect, EffectTarget, Layer, Modification,
};
use crate::game_state::GameState;
use crate::grant::{DerivedAlternativeCast, Grantable};
use crate::grant_registry::{Grant, GrantedAlternativeCast, GrantedPlayFrom};
use crate::ids::{ObjectId, PlayerId};
use crate::mana::ManaCost;
use crate::mana::ManaSymbol;
use crate::object_query::candidate_ids_for_zone;
use crate::player::ManaPool;
use crate::target::ObjectFilter;
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

/// Read-only, pass-local cache for derived game state.
///
/// This is intentionally ephemeral. It avoids repeated continuous-effect
/// collection, characteristic calculation, candidate zone scans, and potential
/// mana computation inside one legality/trigger/SBA pass without introducing
/// global invalidation concerns on `GameState`.
pub(crate) struct DerivedGameView<'a> {
    game: &'a GameState,
    target_reference_bindings: crate::cost::prospective_references::CostReferenceBindings,
    counter_removal_declaration: Option<crate::cost::CounterRemovalDeclaration>,
    memo_characteristic_context: Cell<Option<u64>>,
    all_effects: Arc<Vec<ContinuousEffect>>,
    battlefield_characteristic_scope: OnceCell<BattlefieldCharacteristicScope>,
    use_game_characteristics_cache: bool,
    /// Built over a dirty game from that game's own regenerated effects.
    shares_game_effects: bool,
    characteristics: RefCell<FxMap<ObjectId, Option<Arc<CalculatedCharacteristics>>>>,
    /// Battlefield misses so far on a view without the game cache; the second
    /// one derives the rest of the battlefield in one layer pass.
    battlefield_misses: Cell<u8>,
    abilities_cache: RefCell<FxMap<ObjectId, Arc<Vec<Ability>>>>,
    ability_index_summary_cache: RefCell<FxMap<ObjectId, Rc<AbilityIndexSummary>>>,
    zone_activation_permission_sources: Cell<Option<bool>>,
    static_abilities_cache:
        RefCell<FxMap<ObjectId, Arc<Vec<crate::static_abilities::StaticAbility>>>>,
    zone_candidates: RefCell<FxMap<Option<Zone>, Vec<ObjectId>>>,
    battlefield_creatures: RefCell<Option<Vec<ObjectId>>>,
    battlefield_noncreatures: RefCell<Option<Vec<ObjectId>>>,
    battlefield_controlled: RefCell<FxMap<PlayerId, Vec<ObjectId>>>,
    battlefield_controlled_creatures: RefCell<FxMap<PlayerId, Vec<ObjectId>>>,
    battlefield_opponents: RefCell<FxMap<PlayerId, Vec<ObjectId>>>,
    battlefield_opponent_creatures: RefCell<FxMap<PlayerId, Vec<ObjectId>>>,
    potential_mana: RefCell<FxMap<PlayerId, ManaPool>>,
    potential_mana_compute_ms: RefCell<f64>,
    mana_life_payments: RefCell<FxMap<PlayerId, crate::mana::ManaLifePayments>>,
    pay_life_cast_or_activate_restriction: RefCell<FxMap<PlayerId, bool>>,
    granted_alternative_casts:
        RefCell<FxMap<(ObjectId, Zone, PlayerId), Vec<GrantedAlternativeCast>>>,
    granted_play_from: RefCell<FxMap<(ObjectId, Zone, PlayerId), Vec<GrantedPlayFrom>>>,
    granted_static_ability_presence: RefCell<
        FxMap<
            (
                ObjectId,
                Zone,
                PlayerId,
                crate::static_abilities::StaticAbilityId,
            ),
            bool,
        >,
    >,
    active_grants: RefCell<Option<Rc<Vec<Grant>>>>,
    active_grant_zone_presence: RefCell<FxMap<(PlayerId, Zone), bool>>,
    battlefield_spell_cost_modifier_sources: RefCell<Option<Vec<ObjectId>>>,
    activated_ability_cost_modifier_sources: RefCell<Option<Vec<ObjectId>>>,
    has_battlefield_spell_cost_modifiers: RefCell<Option<bool>>,
    has_activated_ability_cost_modifiers: RefCell<Option<bool>>,
    available_payment_sources:
        RefCell<FxMap<PlayerId, Rc<Vec<crate::decision::AvailableManaSource>>>>,
    simple_battlefield_mana_analysis: RefCell<FxMap<PlayerId, Arc<SimpleBattlefieldManaAnalysis>>>,
    spell_target_legality: RefCell<FxMap<SpellTargetLegalityKey, bool>>,
    /// The card whose castability is being checked before it is put on the
    /// stack (CR 601.2c). A targeting source that is this card is a spell, not
    /// an ability, even though it isn't on the stack yet.
    casting_spell_source: std::cell::Cell<Option<ObjectId>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SpellTargetLegalityKey {
    caster: PlayerId,
    source_id: Option<ObjectId>,
    effects_ptr: usize,
    effects_len: usize,
    chosen_modes: Vec<usize>,
    as_spell_cast: bool,
}

/// Most sources have zero or one ability of each kind. Keep the
/// single index inline, preserving slot order for multi-ability cards.
#[derive(Debug, Clone, Default, PartialEq)]
enum AbilityIndices {
    #[default]
    Empty,
    One(usize),
    Many(Vec<usize>),
}

impl AbilityIndices {
    fn push(&mut self, index: usize) {
        match self {
            Self::Empty => *self = Self::One(index),
            Self::One(first) => *self = Self::Many(vec![*first, index]),
            Self::Many(indices) => indices.push(index),
        }
    }

    fn as_slice(&self) -> &[usize] {
        match self {
            Self::Empty => &[],
            Self::One(index) => std::slice::from_ref(index),
            Self::Many(indices) => indices,
        }
    }

    fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
}

impl FromIterator<usize> for AbilityIndices {
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        let mut indices = Self::Empty;
        for index in iter {
            indices.push(index);
        }
        indices
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SimpleBattlefieldManaAnalysis {
    relevant_source_ids: Vec<ObjectId>,
    mana_source_ids: Vec<ObjectId>,
    by_source: FxMap<ObjectId, SourceAbilities>,
    /// Whether any listed mana index requires more than unrestricted
    /// tap costs. This includes relevant but currently unavailable indexes.
    pub(crate) stateful_cost: bool,
}

// An ability can be legal for a player, yet require a full payment check.
// Keep those indices separate from the projected activations. The ordered
// source lists above still determine which actions are offered first.
#[derive(Debug, Clone, Default, PartialEq)]
struct SourceAbilities {
    activatable: AbilityIndices,
    mana: AbilityIndices,
    activated: AbilityIndices,
    first_output: Option<Arc<[ManaSymbol]>>,
}

/// A single fixed-output source tap has just two possible simple menus.
/// Share those results across priority windows and branches. Keep no game
/// references: a weak handle pins the identity of the exact ability list
/// and any layer edit detaches the list. The dynamic prerequisites are
/// read on every lookup, including on a sibling with the same numeric IDs.
struct TapMenus {
    definitions: std::sync::Weak<Vec<Ability>>,
    ready: SourceAbilities,
    unavailable: SourceAbilities,
    restricted: bool,
}

thread_local! {
    static TAP_MENUS: RefCell<FxMap<usize, Rc<TapMenus>>> = RefCell::new(FxMap::default());
}

impl TapMenus {
    fn for_definitions(
        game: &GameState,
        player: PlayerId,
        id: ObjectId,
        definitions: &Arc<Vec<Ability>>,
    ) -> Option<Rc<Self>> {
        let [ability] = definitions.as_slice() else {
            return None;
        };
        let AbilityKind::Activated(active) = &ability.kind else {
            return None;
        };
        let key = Arc::as_ptr(definitions) as usize;
        if let Some(hit) = TAP_MENUS.with(|cache| cache.borrow().get(&key).cloned()) {
            debug_assert_eq!(hit.definitions.as_ptr(), Arc::as_ptr(definitions));
            return Some(hit);
        }
        let output = active.mana_output.as_deref()?;
        let [cost] = active.mana_cost.as_all()? else {
            return None;
        };
        let tap = cost
            .effect_ref()?
            .downcast_ref::<crate::effects::TapEffect>()?;
        if !ability.functions_in(&crate::zone::Zone::Battlefield)
            || active.activation_condition.is_some()
            || output.is_empty()
            || !cost.requires_tap()
            || !matches!(tap.target, crate::target::ChooseSpec::Source)
            || !active.is_runtime_mana_ability(game, id, player)
        {
            return None;
        }
        let unavailable = SourceAbilities {
            mana: AbilityIndices::One(0),
            ..Default::default()
        };
        let menus = Rc::new(Self {
            definitions: Arc::downgrade(definitions),
            restricted: !active.mana_usage_restrictions.is_empty(),
            ready: SourceAbilities {
                activatable: AbilityIndices::One(0),
                first_output: Some(output.into()),
                ..unavailable.clone()
            },
            unavailable,
        });
        TAP_MENUS.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() >= 1024 {
                cache.clear();
            }
            cache.insert(key, Rc::clone(&menus));
        });
        Some(menus)
    }

    /// Caller has already checked control, battlefield membership and the
    /// source prohibition. A grant can replace the tap, so leave it to the
    /// ordinary check. An unavailable simple projection still permits the
    /// existing full activation check to find another price.
    fn lookup(
        game: &GameState,
        player: PlayerId,
        id: ObjectId,
        abilities: &Arc<Vec<Ability>>,
    ) -> Option<(SourceAbilities, bool)> {
        let menus = Self::for_definitions(game, player, id, abilities)?;
        if game
            .effect_store
            .activation_cost_alternatives
            .iter()
            .any(|grant| grant.source == id)
        {
            return None;
        }
        let ready = game.can_activate_abilities(player)
            && game.can_activate_tap_abilities_of(id)
            && game.player(player).is_some_and(|p| p.is_in_game())
            && crate::effects::permanents::tap_source_is_payable(game, id).is_ok();
        #[cfg(feature = "paranoid-invariants")]
        {
            let reference = crate::decision::simple_battlefield_mana_ability_output(
                game,
                player,
                id,
                0,
                &abilities[0],
                &DerivedGameView::new(game),
            );
            assert_eq!(
                reference.as_deref(),
                ready
                    .then_some(menus.ready.first_output.as_deref())
                    .flatten()
            );
        }
        let source = if ready { menus.ready.clone() } else { menus.unavailable.clone() };
        Some((source, menus.restricted))
    }
}

/// The color-only solver can merge units from a source only when every
/// component just taps it. Alternative prices are checked by the caller.
fn mana_index_requires_state(ability: &Ability) -> bool {
    let AbilityKind::Activated(active) = &ability.kind else {
        return false;
    };
    !active.mana_usage_restrictions.is_empty()
        || active
            .mana_cost
            .as_all()
            .is_none_or(|costs| costs.is_empty() || costs.iter().any(|cost| !cost.requires_tap()))
}

impl SimpleBattlefieldManaAnalysis {
    pub(crate) fn relevant_source_ids(&self) -> &[ObjectId] {
        &self.relevant_source_ids
    }

    pub(crate) fn mana_source_ids(&self) -> &[ObjectId] {
        &self.mana_source_ids
    }

    pub(crate) fn activatable_indices_for(&self, object_id: ObjectId) -> &[usize] {
        self.by_source
            .get(&object_id)
            .map(|source| source.activatable.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn mana_ability_indices_for(&self, object_id: ObjectId) -> &[usize] {
        self.by_source
            .get(&object_id)
            .map(|source| source.mana.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn activated_ability_indices_for(&self, object_id: ObjectId) -> &[usize] {
        self.by_source
            .get(&object_id)
            .map(|source| source.activated.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn first_output_for(&self, object_id: ObjectId) -> Option<&[ManaSymbol]> {
        self.by_source.get(&object_id)?.first_output.as_deref()
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AbilityIndexSummary {
    mana_ability_indices: AbilityIndices,
    activated_ability_indices: AbilityIndices,
}

impl AbilityIndexSummary {
    pub(crate) fn mana_ability_indices(&self) -> &[usize] {
        self.mana_ability_indices.as_slice()
    }

    pub(crate) fn activated_ability_indices(&self) -> &[usize] {
        self.activated_ability_indices.as_slice()
    }

    pub(crate) fn has_any_relevant_abilities(&self) -> bool {
        !self.mana_ability_indices.is_empty() || !self.activated_ability_indices.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BattlefieldCharacteristicScope {
    None,
    Specific(Vec<ObjectId>),
    AllBattlefield,
}

impl BattlefieldCharacteristicScope {
    fn includes(&self, object_id: ObjectId) -> bool {
        match self {
            Self::None => false,
            Self::Specific(ids) => ids.contains(&object_id),
            Self::AllBattlefield => true,
        }
    }
}

fn battlefield_characteristic_scope(
    game: &GameState,
    effects: &[ContinuousEffect],
) -> BattlefieldCharacteristicScope {
    let mut specific_ids = Vec::new();

    for effect in effects {
        if !matches!(
            effect.modification.layer(),
            Layer::Copy
                | Layer::Control
                | Layer::Text
                | Layer::Type
                | Layer::Color
                | Layer::Ability
        ) {
            continue;
        }

        if let crate::continuous::EffectSourceType::Resolution { locked_targets } =
            &effect.source_type
            && !locked_targets.is_empty()
        {
            for &id in locked_targets {
                if !specific_ids.contains(&id) {
                    specific_ids.push(id);
                }
            }
            continue;
        }

        match &effect.applies_to {
            EffectTarget::Specific(id) => {
                if !specific_ids.contains(id) {
                    specific_ids.push(*id);
                }
            }
            EffectTarget::AttachedTo(id) => {
                if !specific_ids.contains(id) {
                    specific_ids.push(*id);
                }
                if let Some(attached_to) = game
                    .object(*id)
                    .and_then(|object| object.attached_to)
                    .and_then(|target| target.object_id())
                    && !specific_ids.contains(&attached_to)
                {
                    specific_ids.push(attached_to);
                }
            }
            EffectTarget::Source => {
                if !specific_ids.contains(&effect.source) {
                    specific_ids.push(effect.source);
                }
            }
            EffectTarget::Filter(_) | EffectTarget::AllPermanents | EffectTarget::AllCreatures => {
                return BattlefieldCharacteristicScope::AllBattlefield;
            }
        }
    }

    if specific_ids.is_empty() {
        BattlefieldCharacteristicScope::None
    } else {
        BattlefieldCharacteristicScope::Specific(specific_ids)
    }
}

fn continuous_effect_can_change_spell_cost_modifier_presence(effect: &ContinuousEffect) -> bool {
    modification_can_change_spell_cost_modifier_presence(&effect.modification)
}

fn continuous_effect_can_change_activated_ability_cost_modifier_presence(
    effect: &ContinuousEffect,
) -> bool {
    modification_can_change_activated_ability_cost_modifier_presence(&effect.modification)
}

fn continuous_effect_can_change_minimum_total_spell_mana_presence(
    effect: &ContinuousEffect,
) -> bool {
    modification_can_change_minimum_total_spell_mana_presence(&effect.modification)
}

fn modification_can_change_spell_cost_modifier_presence(modification: &Modification) -> bool {
    match modification {
        Modification::CopyOf { .. }
        | Modification::ChangeText { .. }
        | Modification::RewriteText(_)
        | Modification::SetTextBox(_)
        | Modification::SetAbilities(_)
        | Modification::RemoveAllAbilities
        | Modification::RemoveLandRulesTextAbilities
        | Modification::RemoveAllAbilitiesExceptMana
        | Modification::RemoveStaticAbilityFamily(_) => true,
        Modification::AddAbility(static_ability) | Modification::RemoveAbility(static_ability) => {
            static_ability_has_spell_cost_modifier(static_ability)
        }
        Modification::AddAbilityGeneric(ability)
        | Modification::RemoveAbilityGeneric { ability, .. } => {
            ability_has_spell_cost_modifier(ability)
        }
        _ => false,
    }
}

fn modification_can_change_activated_ability_cost_modifier_presence(
    modification: &Modification,
) -> bool {
    match modification {
        Modification::CopyOf { .. }
        | Modification::ChangeText { .. }
        | Modification::RewriteText(_)
        | Modification::SetTextBox(_)
        | Modification::SetAbilities(_)
        | Modification::RemoveAllAbilities
        | Modification::RemoveLandRulesTextAbilities
        | Modification::RemoveAllAbilitiesExceptMana
        | Modification::RemoveStaticAbilityFamily(_) => true,
        Modification::AddAbility(static_ability) | Modification::RemoveAbility(static_ability) => {
            static_ability_has_activated_ability_cost_modifier(static_ability)
        }
        Modification::AddAbilityGeneric(ability)
        | Modification::RemoveAbilityGeneric { ability, .. } => {
            ability_has_activated_ability_cost_modifier(ability)
        }
        _ => false,
    }
}

fn modification_can_change_minimum_total_spell_mana_presence(modification: &Modification) -> bool {
    match modification {
        Modification::CopyOf { .. }
        | Modification::ChangeText { .. }
        | Modification::RewriteText(_)
        | Modification::SetTextBox(_)
        | Modification::SetAbilities(_)
        | Modification::RemoveAllAbilities
        | Modification::RemoveLandRulesTextAbilities
        | Modification::RemoveAllAbilitiesExceptMana
        | Modification::RemoveStaticAbilityFamily(_) => true,
        Modification::AddAbility(static_ability) | Modification::RemoveAbility(static_ability) => {
            static_ability_has_minimum_total_spell_mana(static_ability)
        }
        Modification::AddAbilityGeneric(ability)
        | Modification::RemoveAbilityGeneric { ability, .. } => {
            ability_has_minimum_total_spell_mana(ability)
        }
        _ => false,
    }
}

fn ability_has_spell_cost_modifier(ability: &Ability) -> bool {
    matches!(&ability.kind, AbilityKind::Static(static_ability)
        if static_ability_has_spell_cost_modifier(static_ability))
}

fn ability_has_activated_ability_cost_modifier(ability: &Ability) -> bool {
    matches!(&ability.kind, AbilityKind::Static(static_ability)
        if static_ability_has_activated_ability_cost_modifier(static_ability))
}

fn ability_has_minimum_total_spell_mana(ability: &Ability) -> bool {
    matches!(&ability.kind, AbilityKind::Static(static_ability)
        if static_ability_has_minimum_total_spell_mana(static_ability))
}

fn static_ability_has_spell_cost_modifier(
    static_ability: &crate::static_abilities::StaticAbility,
) -> bool {
    static_ability.cost_reduction().is_some()
        || static_ability.cost_increase().is_some()
        || static_ability.cost_increase_life().is_some()
        || static_ability.cost_reduction_mana_cost().is_some()
        || static_ability.cost_increase_mana_cost().is_some()
        || static_ability.buyback_cost_reduction_amount().is_some()
}

fn static_ability_has_activated_ability_cost_modifier(
    static_ability: &crate::static_abilities::StaticAbility,
) -> bool {
    fn source_tap_payment(model:&crate::static_abilities::CompiledStaticAbility)->bool{
        match &model.payload{
            ironsmith_core::StaticAbilityPayload::GenericManaTapPayment{activated_abilities:true,..}=>true,
            ironsmith_core::StaticAbilityPayload::Conditional{ability,..}=>source_tap_payment(ability),
            _=>false,
        }
    }
    static_ability.activated_ability_cost_reduction().is_some()
        || static_ability.activated_ability_cost_increase().is_some()
        || static_ability.compiled_model().is_some_and(source_tap_payment)
}

fn static_ability_has_minimum_total_spell_mana(
    static_ability: &crate::static_abilities::StaticAbility,
) -> bool {
    static_ability.minimum_total_spell_mana().is_some()
}

pub(crate) fn may_modify_payment(ability: &Ability) -> bool {
    matches!(&ability.kind, AbilityKind::Static(rule)
        if !rule.activity_is_constant()
            || static_ability_has_spell_cost_modifier(rule)
            || static_ability_has_activated_ability_cost_modifier(rule)
            || static_ability_has_minimum_total_spell_mana(rule)
            || rule.mana_life_payment().is_some())
}

/// These flags only prove absence. A positive flag always sends the caller
/// through the corresponding full scan. Do not use them for targeting,
/// combat or characteristic queries, which read the actual layer result.
#[derive(Clone, Copy)]
pub(crate) struct AbilityScanSummary {
    pub(crate) mana_trigger: bool,
    pub(crate) state_trigger: bool,
    pub(crate) off_board_trigger: bool,
    pub(crate) hidden_zone_trigger: bool,
    pub(crate) off_board_activation: bool,
    pub(crate) optional_cost_provider: bool,
    pub(crate) filtered_ability_grant: bool,
    pub(crate) battlefield_special_action: bool,
    pub(crate) intrinsic_action: bool,
    pub(crate) payment_modifier: bool,
    pub(crate) restricted_mana: bool,
}

fn preserves_ability_scans(effect: &ContinuousEffect) -> bool {
    use crate::continuous::Layer;
    use crate::static_abilities::StaticAbilityId as Id;
    use ironsmith_core::StaticAbilityPayload as Payload;
    if matches!(
        effect.modification.layer(),
        Layer::PowerToughness | Layer::Control | Layer::Color
    ) {
        return true;
    }
    match &effect.modification {
        // Granted activated and triggered abilities can invalidate the
        // off-board, hidden-zone and mana trigger absence proofs too.
        Modification::AddAbilityGeneric(_) => false,
        Modification::ModifyPowerToughness { .. }
        | Modification::AddAllSubtypesOfFamily(_)
        | Modification::RemoveAllSubtypesOfFamily(_)
        | Modification::RemoveAllCreatureTypes => true,
        Modification::AddAbility(rule) if rule.activity_is_constant() => {
            // Only leaf keywords whose entire compiled payload is known.
            // A conditional, text rewrite, nested grant or arbitrary ability
            // sharing a display name must still use the derived abilities.
            let native;
            let model = if let Some(compiled) = rule.compiled_model() {
                Some(compiled)
            } else if rule.id() == Id::Protection {
                native = rule.canonical_model();
                native.as_ref()
            } else {
                None
            };
            model.is_some_and(|model| {
                matches!(
                    (model.id, &model.payload),
                    (Some(Id::Protection), Payload::Protection(_))
                        | (
                            Some(
                                Id::Flying
                                    | Id::Haste
                                    | Id::Vigilance
                                    | Id::Trample
                                    | Id::Reach
                                    | Id::FirstStrike
                                    | Id::DoubleStrike
                                    | Id::Lifelink
                                    | Id::Deathtouch
                            ),
                            Payload::None
                        )
                )
            })
        }
        _ => false,
    }
}

impl<'a> DerivedGameView<'a> {
    /// The game this view derives from.
    pub(crate) fn game_state(&self) -> &'a GameState {
        self.game
    }

    pub(crate) fn rule_maximum_blockers(&self, attacker: ObjectId) -> Option<usize> {
        self.game.effect_store.cant_effects.maximum_blockers.get(&attacker).copied()
    }

    /// A fresh activation-local target view. Its memo table must never reuse
    /// answers computed for another announced cost identity.
    pub(crate) fn with_target_reference_bindings(
        mut self,
        references: crate::cost::prospective_references::CostReferenceBindings,
    ) -> Self {
        self.target_reference_bindings = references;
        self.spell_target_legality.get_mut().clear();
        self
    }

    pub(crate) fn with_counter_removal_declaration(mut self, declaration: Option<crate::cost::CounterRemovalDeclaration>) -> Self {
        self.counter_removal_declaration = declaration;
        self.spell_target_legality.get_mut().clear();
        self
    }
    pub(crate) fn counter_removal_declaration(&self) -> Option<crate::cost::CounterRemovalDeclaration> { self.counter_removal_declaration }

    pub(crate) fn target_reference_bindings(
        &self,
    ) -> Option<&crate::cost::prospective_references::CostReferenceBindings> {
        (!self.target_reference_bindings.is_empty()).then_some(&self.target_reference_bindings)
    }

    pub(crate) fn new(game: &'a GameState) -> Self {
        crate::perf::work(crate::perf::Work::DerivedViewCreated);
        if game.continuous_state_is_clean() {
            Self::from_refreshed_state(game)
        } else {
            // The dirty state's own regenerated effects, shared rather than
            // copied: characteristic reads then go through the game's
            // dirty-state memo, so the several views one payment query builds
            // over the same hypothetical game share one board pass.
            let mut view = Self::from_shared_effects(game, game.all_continuous_effects_arc());
            view.shares_game_effects = true;
            view
        }
    }

    /// Build a derived view from the state populated by `refresh_continuous_state`.
    ///
    /// Callers should only use this when they know the cached static-ability
    /// effects on `GameState` are current for the state they are about to read.
    pub(crate) fn from_refreshed_state(game: &'a GameState) -> Self {
        let all_effects = game.cached_continuous_effects_snapshot_arc();
        game.count_derived_view_rebuild();
        Self {
            game,
            target_reference_bindings: Default::default(),
            counter_removal_declaration: None,
            memo_characteristic_context: Cell::new(crate::continuous::characteristic_memo_context(
                game,
            )),
            battlefield_characteristic_scope: OnceCell::new(),
            all_effects,
            use_game_characteristics_cache: true,
            shares_game_effects: false,
            characteristics: RefCell::new(FxMap::default()),
            battlefield_misses: Cell::new(0),
            abilities_cache: RefCell::new(FxMap::default()),
            ability_index_summary_cache: RefCell::new(FxMap::default()),
            zone_activation_permission_sources: Cell::new(None),
            static_abilities_cache: RefCell::new(FxMap::default()),
            zone_candidates: RefCell::new(FxMap::default()),
            battlefield_creatures: RefCell::new(None),
            battlefield_noncreatures: RefCell::new(None),
            battlefield_controlled: RefCell::new(FxMap::default()),
            battlefield_controlled_creatures: RefCell::new(FxMap::default()),
            battlefield_opponents: RefCell::new(FxMap::default()),
            battlefield_opponent_creatures: RefCell::new(FxMap::default()),
            potential_mana: RefCell::new(FxMap::default()),
            potential_mana_compute_ms: RefCell::new(0.0),
            mana_life_payments: RefCell::new(FxMap::default()),
            pay_life_cast_or_activate_restriction: RefCell::new(FxMap::default()),
            granted_alternative_casts: RefCell::new(FxMap::default()),
            granted_play_from: RefCell::new(FxMap::default()),
            granted_static_ability_presence: RefCell::new(FxMap::default()),
            active_grants: RefCell::new(None),
            active_grant_zone_presence: RefCell::new(FxMap::default()),
            battlefield_spell_cost_modifier_sources: RefCell::new(None),
            activated_ability_cost_modifier_sources: RefCell::new(None),
            has_battlefield_spell_cost_modifiers: RefCell::new(None),
            has_activated_ability_cost_modifiers: RefCell::new(None),
            available_payment_sources: RefCell::new(FxMap::default()),
            simple_battlefield_mana_analysis: RefCell::new(FxMap::default()),
            spell_target_legality: RefCell::new(FxMap::default()),
            casting_spell_source: std::cell::Cell::new(None),
        }
    }

    pub(crate) fn from_effects(game: &'a GameState, all_effects: Vec<ContinuousEffect>) -> Self {
        Self::from_shared_effects(game, Arc::new(all_effects))
    }

    fn from_shared_effects(game: &'a GameState, all_effects: Arc<Vec<ContinuousEffect>>) -> Self {
        game.count_derived_view_rebuild();
        Self {
            game,
            target_reference_bindings: Default::default(),
            counter_removal_declaration: None,
            memo_characteristic_context: Cell::new(crate::continuous::characteristic_memo_context(
                game,
            )),
            battlefield_characteristic_scope: OnceCell::new(),
            all_effects,
            use_game_characteristics_cache: false,
            shares_game_effects: false,
            characteristics: RefCell::new(FxMap::default()),
            battlefield_misses: Cell::new(0),
            abilities_cache: RefCell::new(FxMap::default()),
            ability_index_summary_cache: RefCell::new(FxMap::default()),
            zone_activation_permission_sources: Cell::new(None),
            static_abilities_cache: RefCell::new(FxMap::default()),
            zone_candidates: RefCell::new(FxMap::default()),
            battlefield_creatures: RefCell::new(None),
            battlefield_noncreatures: RefCell::new(None),
            battlefield_controlled: RefCell::new(FxMap::default()),
            battlefield_controlled_creatures: RefCell::new(FxMap::default()),
            battlefield_opponents: RefCell::new(FxMap::default()),
            battlefield_opponent_creatures: RefCell::new(FxMap::default()),
            potential_mana: RefCell::new(FxMap::default()),
            potential_mana_compute_ms: RefCell::new(0.0),
            mana_life_payments: RefCell::new(FxMap::default()),
            pay_life_cast_or_activate_restriction: RefCell::new(FxMap::default()),
            granted_alternative_casts: RefCell::new(FxMap::default()),
            granted_play_from: RefCell::new(FxMap::default()),
            granted_static_ability_presence: RefCell::new(FxMap::default()),
            active_grants: RefCell::new(None),
            active_grant_zone_presence: RefCell::new(FxMap::default()),
            battlefield_spell_cost_modifier_sources: RefCell::new(None),
            activated_ability_cost_modifier_sources: RefCell::new(None),
            has_battlefield_spell_cost_modifiers: RefCell::new(None),
            has_activated_ability_cost_modifiers: RefCell::new(None),
            available_payment_sources: RefCell::new(FxMap::default()),
            simple_battlefield_mana_analysis: RefCell::new(FxMap::default()),
            spell_target_legality: RefCell::new(FxMap::default()),
            casting_spell_source: std::cell::Cell::new(None),
        }
    }

    /// All memoized projections belong to one layer context. An enclosing
    /// calculation may legitimately expose partial characteristics, but those
    /// results and any lists derived from them cannot survive a frame update
    /// or become the quiescent game's final values.
    fn ensure_memo_context(&self) {
        let current = crate::continuous::characteristic_memo_context(self.game);
        if self.memo_characteristic_context.get() == current {
            return;
        }
        self.characteristics.borrow_mut().clear();
        self.battlefield_misses.set(0);
        self.abilities_cache.borrow_mut().clear();
        self.ability_index_summary_cache.borrow_mut().clear();
        self.zone_activation_permission_sources.set(None);
        self.static_abilities_cache.borrow_mut().clear();
        self.zone_candidates.borrow_mut().clear();
        self.battlefield_controlled.borrow_mut().clear();
        self.battlefield_controlled_creatures.borrow_mut().clear();
        self.battlefield_opponents.borrow_mut().clear();
        self.battlefield_opponent_creatures.borrow_mut().clear();
        self.potential_mana.borrow_mut().clear();
        self.mana_life_payments.borrow_mut().clear();
        self.pay_life_cast_or_activate_restriction
            .borrow_mut()
            .clear();
        self.granted_alternative_casts.borrow_mut().clear();
        self.granted_play_from.borrow_mut().clear();
        self.granted_static_ability_presence.borrow_mut().clear();
        self.active_grant_zone_presence.borrow_mut().clear();
        self.available_payment_sources.borrow_mut().clear();
        self.simple_battlefield_mana_analysis.borrow_mut().clear();
        self.spell_target_legality.borrow_mut().clear();
        *self.battlefield_creatures.borrow_mut() = None;
        *self.battlefield_noncreatures.borrow_mut() = None;
        *self.active_grants.borrow_mut() = None;
        *self.battlefield_spell_cost_modifier_sources.borrow_mut() = None;
        *self.activated_ability_cost_modifier_sources.borrow_mut() = None;
        *self.has_battlefield_spell_cost_modifiers.borrow_mut() = None;
        *self.has_activated_ability_cost_modifiers.borrow_mut() = None;
        self.memo_characteristic_context.set(current);
    }

    pub(crate) fn cached_available_payment_sources(
        &self,
        player: PlayerId,
    ) -> Option<Rc<Vec<crate::decision::AvailableManaSource>>> {
        self.ensure_memo_context();
        self.available_payment_sources
            .borrow()
            .get(&player)
            .cloned()
    }

    pub(crate) fn cache_available_payment_sources(
        &self,
        player: PlayerId,
        sources: Rc<Vec<crate::decision::AvailableManaSource>>,
    ) {
        self.ensure_memo_context();
        self.available_payment_sources
            .borrow_mut()
            .insert(player, sources);
    }

    pub(crate) fn effects(&self) -> &[ContinuousEffect] {
        self.all_effects.as_slice()
    }

    pub(crate) fn effects_arc(&self) -> Arc<Vec<ContinuousEffect>> {
        Arc::clone(&self.all_effects)
    }

    pub(crate) fn calculated_characteristics_arc(
        &self,
        object_id: ObjectId,
    ) -> Option<Arc<CalculatedCharacteristics>> {
        self.ensure_memo_context();
        if let Some(cached) = self.characteristics.borrow().get(&object_id) {
            return cached.clone();
        }

        let calculated = if self.use_game_characteristics_cache
            || (self.shares_game_effects
                && crate::continuous::characteristic_memo_context(self.game).is_none())
        {
            self.game.calculated_characteristics_arc(object_id)
        } else {
            if self.derive_battlefield_batch_on_miss(object_id)
                && let Some(cached) = self.characteristics.borrow().get(&object_id)
            {
                return cached.clone();
            }
            self.game
                .calculated_characteristics_with_effects(object_id, self.all_effects.as_slice())
                .map(Arc::new)
        };
        self.characteristics
            .borrow_mut()
            .insert(object_id, calculated.clone());
        calculated
    }

    /// A view over a dirty state has no game cache, and any one permanent is
    /// derived by a pass over the whole board. Keep every permanent that pass
    /// produces: passes that walk the battlefield (state triggers, menus) would
    /// otherwise repeat it per permanent.
    fn derive_battlefield_batch_on_miss(&self, object_id: ObjectId) -> bool {
        let on_battlefield = |id: ObjectId| {
            self.game
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
                && !self.game.is_phased_out(id)
        };
        if !on_battlefield(object_id) {
            return false;
        }
        if self.battlefield_misses.get() == u8::MAX {
            return false;
        }
        self.battlefield_misses.set(u8::MAX);
        let missing: Vec<ObjectId> = {
            let known = self.characteristics.borrow();
            self.game
                .battlefield
                .iter()
                .copied()
                .filter(|&id| !known.contains_key(&id) && on_battlefield(id))
                .collect()
        };
        let batch = self
            .game
            .calculated_characteristics_batch_with_effects(&missing, self.all_effects.as_slice());
        let mut known = self.characteristics.borrow_mut();
        for (id, chars) in batch {
            known.insert(id, Some(Arc::new(chars)));
        }
        true
    }

    pub(crate) fn calculated_characteristics(
        &self,
        object_id: ObjectId,
    ) -> Option<CalculatedCharacteristics> {
        self.ensure_memo_context();
        self.calculated_characteristics_arc(object_id)
            .map(|chars| chars.as_ref().clone())
    }

    /// Return current characteristics for objects in any zone while retaining
    /// this view's pass-local cache. Nonbattlefield changeling expansion
    /// mirrors `GameState::current_characteristics`.
    pub(crate) fn current_characteristics_arc(
        &self,
        object_id: ObjectId,
    ) -> Option<Arc<CalculatedCharacteristics>> {
        self.ensure_memo_context();
        let object = self.game.object(object_id)?;
        let chars = self.calculated_characteristics_arc(object_id)?;
        if object.zone == Zone::Battlefield {
            return Some(chars);
        }

        let has_changeling = chars
            .static_abilities
            .iter()
            .any(|ability| ability.id() == crate::static_abilities::StaticAbilityId::Changeling);
        let can_have_creature_subtypes = chars
            .card_types
            .iter()
            .any(|card_type| matches!(card_type, CardType::Creature | CardType::Kindred));
        if !has_changeling || !can_have_creature_subtypes {
            return Some(chars);
        }

        let mut expanded = chars.as_ref().clone();
        let mut changed = false;
        for subtype in &self.game.subtypes_in_family(crate::types::SubtypeFamily::Creature) {
            if !expanded.subtypes.contains(subtype) {
                expanded.subtypes.push(*subtype);
                changed = true;
            }
        }
        if changed {
            Some(Arc::new(expanded))
        } else {
            Some(chars)
        }
    }

    pub(crate) fn prewarm_characteristics(&self, ids: &[ObjectId]) {
        self.ensure_memo_context();
        let missing: Vec<_> = {
            let cache = self.characteristics.borrow();
            ids.iter().copied()
                .filter(|id| !cache.contains_key(id)
                    && self.requires_battlefield_characteristic_calculation(*id))
                .collect()
        };
        self.prewarm_missing(missing);
    }

    /// Batch explicitly requested objects even when their printed
    /// characteristics would normally be enough for other DerivedGameView
    /// helpers. This is used when a caller truly needs current characteristics
    /// for a nonbattlefield object and wants to avoid a singleton full-board
    /// baseline calculation.
    pub(crate) fn prewarm_characteristics_forced(&self, ids: &[ObjectId]) {
        self.ensure_memo_context();
        let missing: Vec<_> = {
            let cache = self.characteristics.borrow();
            ids.iter()
                .copied()
                .filter(|id| !cache.contains_key(id))
                .collect()
        };
        self.prewarm_missing(missing);
    }

    fn prewarm_missing(&self, missing: Vec<ObjectId>) {
        if missing.is_empty() {
            return;
        }

        if self.use_game_characteristics_cache {
            self.game.prewarm_calculated_characteristics(&missing);
            let mut cache = self.characteristics.borrow_mut();
            cache.reserve(missing.len());
            // The prewarmed values share a single observed state until a
            // fallback calculation. A nested view must see in-progress layers.
            let revision = self.game.effect_store.continuous_effects.revision();
            let mut direct = crate::continuous::characteristic_memo_context(self.game).is_none()
                && self.game.continuous_state_is_clean();
            for id in missing {
                if direct && !self.game.is_phased_out(id)
                    && let Some(value) = self.game.clean_characteristics_hit(id, revision)
                {
                    cache.insert(id, value);
                } else {
                    direct = false;
                    cache.insert(id, self.game.calculated_characteristics_arc(id));
                }
            }
            return;
        }

        if self.shares_game_effects
            && crate::continuous::characteristic_memo_context(self.game).is_none()
        {
            // Same reads the single-object path makes: the game's dirty-state
            // memo answers the whole battlefield from one shared board pass.
            // Cards elsewhere still go through one batch below.
            let (board, elsewhere): (Vec<_>, Vec<_>) = missing.into_iter().partition(|id| {
                self.game
                    .object(*id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
            });
            {
                let mut cache = self.characteristics.borrow_mut();
                for id in board {
                    cache.insert(id, self.game.calculated_characteristics_arc(id));
                }
            }
            if elsewhere.is_empty() {
                return;
            }
            let mut calculated = self.game.calculated_characteristics_batch_with_effects(
                &elsewhere,
                self.all_effects.as_slice(),
            );
            let mut cache = self.characteristics.borrow_mut();
            for id in elsewhere {
                cache.entry(id).or_insert_with(|| calculated.remove(&id).map(Arc::new));
            }
            return;
        }

        let mut calculated = self
            .game
            .calculated_characteristics_batch_with_effects(&missing, self.all_effects.as_slice());
        let mut cache = self.characteristics.borrow_mut();
        for id in missing {
            cache.entry(id).or_insert_with(|| calculated.remove(&id).map(Arc::new));
        }
    }

    pub(crate) fn calculated_toughness(&self, object_id: ObjectId) -> Option<i32> {
        self.ensure_memo_context();
        self.calculated_characteristics_arc(object_id)
            .and_then(|chars| chars.toughness)
    }

    pub(crate) fn calculated_subtypes(&self, object_id: ObjectId) -> Vec<Subtype> {
        self.ensure_memo_context();
        self.calculated_characteristics_arc(object_id)
            .map(|chars| chars.subtypes.to_vec())
            .unwrap_or_default()
    }

    pub(crate) fn object_colors(&self, object_id: ObjectId) -> crate::color::ColorSet {
        self.ensure_memo_context();
        let Some(object) = self.game.object(object_id) else {
            return crate::color::ColorSet::default();
        };
        if !self.requires_battlefield_characteristic_calculation(object_id) {
            return object.colors();
        }

        self.calculated_characteristics_arc(object_id)
            .map(|chars| chars.colors)
            .unwrap_or_else(|| object.colors())
    }

    pub(crate) fn abilities_rc(
        &self,
        object_id: ObjectId,
    ) -> Option<Arc<Vec<crate::ability::Ability>>> {
        self.ensure_memo_context();
        if let Some(cached) = self.abilities_cache.borrow().get(&object_id) {
            return Some(Arc::clone(cached));
        }

        let object = self.game.object(object_id)?;
        let held = self.hidden_card_characteristics_held(object);
        let needs_calculated_abilities = if held {
            true
        } else if self.hidden_zone_card_keeps_printed_abilities(object) {
            #[cfg(feature = "paranoid-invariants")]
            {
                let printed = crate::continuous::unmodified_ability_occurrences(
                    object, self.game.turn.turn_number,
                ).shared();
                let calculated = self.calculated_characteristics_arc(object_id)
                    .map(|chars| chars.abilities.shared());
                assert!(
                    calculated.as_deref() == Some(&*printed),
                    "printed-ability fast path disagrees with the layer calculation for {object_id:?} ({}) in {:?}",
                    object.name, object.zone,
                );
            }
            false
        } else {
            self.requires_battlefield_characteristic_calculation(object_id)
                || (self.game.deploy_creatures_enabled() && object.zone == Zone::Battlefield)
        };
        let abilities = if !needs_calculated_abilities {
            // This fast path must produce the same list, in the same order, as
            // the calculated characteristics `GameState::current_ability`
            // dispatches against: legal actions advertise indexes into this
            // vector and priority dispatch resolves them against that one.
            // Inactive static rules remain in the ability list; only the
            // active-static cache filters them. Removing them here shifts
            // the indexes used to dispatch subsequent activated abilities.
            crate::continuous::shared_printed_abilities(
                object, self.game.turn.turn_number, self.game,
            )
        } else {
            // The calculated abilities already live behind an `Arc`; sharing it
            // avoids deep-cloning every `Ability` (each carrying filters and
            // choose specs) for every object on the battlefield. Any effect that
            // grants abilities puts every object on this path, so the clone is
            // paid board-wide rather than by the objects that were granted
            // something.
            self.calculated_characteristics_arc(object_id)?
                .abilities
                .shared()
        };
        self.abilities_cache
            .borrow_mut()
            .insert(object_id, Arc::clone(&abilities));
        Some(abilities)
    }

    /// False when no battlefield static can grant activation as though from
    /// another zone, so `activation_zone_permissions::permission` is `None`.
    pub(crate) fn may_have_zone_activation_permissions(&self) -> bool {
        self.ensure_memo_context();
        if let Some(known) = self.zone_activation_permission_sources.get() {
            return known;
        }
        let known = crate::activation_zone_permissions::any_permission_source(
            self,
            self.game,
        );
        self.zone_activation_permission_sources.set(Some(known));
        known
    }

    pub(crate) fn ability_index_summary(
        &self,
        object_id: ObjectId,
    ) -> Option<Rc<AbilityIndexSummary>> {
        self.ensure_memo_context();
        if let Some(cached) = self.ability_index_summary_cache.borrow().get(&object_id) {
            return Some(Rc::clone(cached));
        }

        let object = self.game.object(object_id)?;
        let cached_abilities = self.abilities_rc(object_id);
        let abilities = cached_abilities.as_deref().unwrap_or(&object.abilities);
        let mut summary = AbilityIndexSummary::default();
        let controller = std::cell::OnceCell::new();
        for (ability_index, ability) in abilities.iter().enumerate() {
            let AbilityKind::Activated(activated) = &ability.kind else { continue };
            if !ability.functions_in(&object.zone)
                && (!self.may_have_zone_activation_permissions()
                    || crate::activation_zone_permissions::permission_with_view(self.game, self, object_id, ability_index).is_none()) {
                continue;
            }
            let controller = *controller.get_or_init(|| self.current_controller(object_id)
                .unwrap_or_else(|| self.game.controller_of(object)));
            if activated.is_runtime_mana_ability(self.game, object_id, controller) {
                summary.mana_ability_indices.push(ability_index);
            } else {
                summary.activated_ability_indices.push(ability_index);
            }
        }

        let summary = Rc::new(summary);
        self.ability_index_summary_cache
            .borrow_mut()
            .insert(object_id, Rc::clone(&summary));
        Some(summary)
    }

    pub(crate) fn static_abilities_rc(
        &self,
        object_id: ObjectId,
    ) -> Option<Arc<Vec<crate::static_abilities::StaticAbility>>> {
        self.ensure_memo_context();
        if let Some(cached) = self.static_abilities_cache.borrow().get(&object_id) {
            return Some(Arc::clone(cached));
        }

        let object = self.game.object(object_id)?;
        let static_abilities = if !self.hidden_card_characteristics_held(object)
            && self.hidden_zone_card_keeps_printed_abilities(object)
        {
            // The ability list is the printed one (see `abilities_rc`); the
            // active statics are derived from it as the layer pass derives them.
            let printed = crate::continuous::shared_printed_abilities(
                object, self.game.turn.turn_number, self.game,
            );
            let active = if printed
                .iter()
                .any(|ability| matches!(ability.kind, AbilityKind::Static(_)))
            {
                crate::continuous::active_static_abilities(&printed, self.game, object_id)
            } else {
                Vec::new()
            };
            #[cfg(feature = "paranoid-invariants")]
            {
                let calculated = self.calculated_characteristics_arc(object_id)
                    .map(|chars| chars.static_abilities.shared());
                assert!(
                    calculated.as_deref() == Some(&active),
                    "printed static fast path disagrees with the layer calculation for {object_id:?} ({}) in {:?}",
                    object.name, object.zone,
                );
            }
            Arc::new(active)
        } else if !self.requires_battlefield_characteristic_calculation(object_id) {
            Arc::new(
                object
                    .abilities
                    .iter()
                    .filter_map(|ability| match &ability.kind {
                        AbilityKind::Static(static_ability)
                            if ability.functions_in(&object.zone) =>
                        {
                            Some(static_ability.clone())
                        }
                        _ => None,
                    })
                    .collect(),
            )
        } else {
            // Shared for the same reason as `abilities_rc`.
            self.calculated_characteristics_arc(object_id)?
                .static_abilities
                .shared()
        };
        self.static_abilities_cache
            .borrow_mut()
            .insert(object_id, Arc::clone(&static_abilities));
        Some(static_abilities)
    }

    pub(crate) fn object_has_card_type(&self, object_id: ObjectId, card_type: CardType) -> bool {
        self.ensure_memo_context();
        let Some(object) = self.game.object(object_id) else {
            return false;
        };
        if !self.requires_battlefield_characteristic_calculation(object_id) {
            return object.card_types.contains(&card_type);
        }

        self.calculated_characteristics_arc(object_id)
            .is_some_and(|chars| chars.card_types.contains(&card_type))
    }

    /// Haste for the {T}/{Q} activation restriction (CR 302.6): real haste,
    /// or an "activate abilities ... as though they had haste" permission.
    pub(crate) fn object_has_haste_for_activation(&self, object_id: ObjectId) -> bool {
        self.ensure_memo_context();
        self.object_has_static_ability_id(
            object_id,
            crate::static_abilities::StaticAbilityId::Haste,
        ) || self.game.activates_abilities_as_though_haste(object_id)
    }

    pub(crate) fn object_resists_destruction(&self, object: ObjectId) -> bool {
        self.object_has_static_ability_id(object, crate::static_abilities::StaticAbilityId::Indestructible)
            || self.object_has_keyword_marker_mechanic(object, ironsmith_core::KeywordMarkerMechanic::DestructionImmune)
    }

    pub(crate) fn object_has_keyword_marker_mechanic(
        &self,
        object_id: ObjectId,
        mechanic: ironsmith_core::KeywordMarkerMechanic,
    ) -> bool {
        self.static_abilities_rc(object_id).is_some_and(|abilities| {
            abilities.iter().any(|ability| {
                ability.keyword_marker_mechanic().as_ref() == Some(&mechanic)
                    && ability.is_active(self.game, object_id)
            })
        })
    }

    pub(crate) fn object_has_static_ability_id(
        &self,
        object_id: ObjectId,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        self.ensure_memo_context();
        let Some(object) = self.game.object(object_id) else {
            return false;
        };
        if !self.requires_battlefield_characteristic_calculation(object_id) {
            return object.abilities.iter().any(|ability| {
                matches!(&ability.kind, AbilityKind::Static(static_ability)
                    if ability.functions_in(&object.zone)
                        && static_ability.id() == ability_id
                        && static_ability.is_active(self.game, object_id))
            });
        }

        self.calculated_characteristics_arc(object_id)
            .is_some_and(|chars| {
                chars.static_abilities.iter().any(|ability| {
                    ability.id() == ability_id && ability.is_active(self.game, object_id)
                })
            })
    }

    pub(crate) fn candidate_ids_for_zone(&self, zone: Option<Zone>) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.zone_candidates.borrow().get(&zone) {
            return cached.clone();
        }

        let ids = candidate_ids_for_zone(self.game, zone);
        self.zone_candidates.borrow_mut().insert(zone, ids.clone());
        ids
    }

    pub(crate) fn candidate_ids_for_filter(&self, filter: &ObjectFilter) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
            && filter.zone.is_some_and(|zone| zone != Zone::Stack)
        {
            // A non-Stack zone on an explicitly typed stack spell is cast
            // origin provenance, not the candidate object's current zone.
            // Origin legality is checked by ObjectFilter::matches after this
            // intentionally broad Stack candidate pass.
            return self.candidate_ids_for_zone(Some(Zone::Stack));
        }
        if let Some(zone) = filter.zone {
            return self.candidate_ids_for_zone(Some(zone));
        }

        if filter.match_captured_public_destination {
            return crate::object_query::candidate_ids_for_filter(self.game, filter);
        }
        if filter.any_of.is_empty() {
            return self.candidate_ids_for_zone(None);
        }

        let mut ids = HashSet::new();
        for nested in &filter.any_of {
            for id in self.candidate_ids_for_zone(nested.zone) {
                ids.insert(id);
            }
        }

        if ids.is_empty() {
            self.candidate_ids_for_zone(None)
        } else {
            let mut ordered: Vec<_> = ids.into_iter().collect();
            ordered.sort();
            ordered
        }
    }

    pub(crate) fn candidate_ids_for_filter_with_context(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &crate::filter::FilterContext,
    ) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if !crate::object_query::require_captured_public_collections(self.game, filter, filter_ctx) {
            return Vec::new();
        }
        if let Some(ids) = self.narrow_battlefield_candidates(filter, filter_ctx) {
            return ids;
        }

        self.candidate_ids_for_filter(filter)
    }

    pub(crate) fn potential_mana(&self, player: PlayerId) -> ManaPool {
        self.ensure_memo_context();
        if let Some(cached) = self.potential_mana.borrow().get(&player) {
            return cached.clone();
        }

        let started_at = crate::perf::PerfTimer::start();
        let pool = crate::decision::compute_potential_mana_with_view(self.game, player, self);
        self.potential_mana
            .borrow_mut()
            .insert(player, pool.clone());
        *self.potential_mana_compute_ms.borrow_mut() += started_at.elapsed_ms();
        pool
    }

    pub(crate) fn potential_mana_compute_ms(&self) -> f64 {
        self.ensure_memo_context();
        *self.potential_mana_compute_ms.borrow()
    }

    pub(crate) fn can_potentially_pay_with_reason(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        cost: &ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
    ) -> bool {
        self.ensure_memo_context();
        let mana_spend_policy = self.game.mana_spend_policy_with_reason(player, source, reason);
        let life_payments = self.player_mana_life_payments_for_cost(player, reason, cost);
        crate::decision::can_pay_mana_cost_with_available_sources(
            self.game,
            player,
            source,
            cost,
            x_value,
            reason,
            &mana_spend_policy,
            life_payments,
            self,
        )
    }

    pub(crate) fn player_mana_life_payments_for_reason(
        &self,
        payer: PlayerId,
        reason: crate::costs::PaymentReason,
    ) -> crate::mana::ManaLifePayments {
        self.ensure_memo_context();
        let can_pay_life = !reason.is_cast_or_ability_payment()
            || !self.player_cant_pay_life_to_cast_or_activate(payer)
            || (reason.is_mana_ability()
                && !self.game.player_cant_pay_life_for_mana_abilities(payer));
        if !can_pay_life {
            return crate::mana::ManaLifePayments::NONE;
        }
        self.player_mana_life_payments(payer)
    }

    /// [`Self::player_mana_life_payments_for_reason`] limited to the symbols
    /// `cost` names; a cost without such a symbol skips the permission scan.
    pub(crate) fn player_mana_life_payments_for_cost(
        &self,
        payer: PlayerId,
        reason: crate::costs::PaymentReason,
        cost: &ManaCost,
    ) -> crate::mana::ManaLifePayments {
        if !crate::mana::ManaLifePayments::cost_may_use(cost) {
            return crate::mana::ManaLifePayments::NONE;
        }
        self.player_mana_life_payments_for_reason(payer, reason)
            .restricted_to(cost)
    }

    fn player_mana_life_payments(&self, payer: PlayerId) -> crate::mana::ManaLifePayments {
        self.ensure_memo_context();
        if let Some(cached) = self.mana_life_payments.borrow().get(&payer) {
            return *cached;
        }

        if self.payment_modifiers_absent() {
            return crate::mana::ManaLifePayments::NONE;
        }

        self.prewarm_characteristics(&self.game.battlefield);
        let mut result = crate::mana::ManaLifePayments::NONE;
        for perm_id in self.game.battlefield.iter().copied() {
            if self.current_controller(perm_id) != Some(payer) {
                continue;
            }
            let Some(abilities) = self.static_abilities_rc(perm_id) else {
                continue;
            };
            for ability in abilities.iter() {
                if let Some((symbol, life)) = ability.mana_life_payment()
                    && ability.is_active(self.game, perm_id)
                {
                    result.grant(symbol, life);
                }
            }
        }
        self.mana_life_payments.borrow_mut().insert(payer, result);
        result
    }

    pub(crate) fn simple_battlefield_mana_analysis(
        &self,
        player: PlayerId,
    ) -> Arc<SimpleBattlefieldManaAnalysis> {
        self.ensure_memo_context();
        if let Some(cached) = self.simple_battlefield_mana_analysis.borrow().get(&player) {
            return Arc::clone(cached);
        }

        // Nothing below reads this view's own parameters, so a view that
        // answers as its game alone shares the analysis with every other
        // such view of the same session root.
        let analysis = if self.answers_as_the_game_alone() {
            crate::decision::root_simple_mana_analysis(self.game, player, || {
                Arc::new(self.build_simple_battlefield_mana_analysis(player))
            })
        } else {
            Arc::new(self.build_simple_battlefield_mana_analysis(player))
        };
        self.simple_battlefield_mana_analysis
            .borrow_mut()
            .insert(player, Arc::clone(&analysis));
        analysis
    }

    /// Whether this view answers exactly as a fresh `DerivedGameView::new`
    /// of its game would: no target or counter bindings of its own, and
    /// characteristics read from the game's own derived state.
    pub(crate) fn answers_as_the_game_alone(&self) -> bool {
        self.target_reference_bindings.is_empty()
            && self.counter_removal_declaration.is_none()
            && ((self.use_game_characteristics_cache && self.game.continuous_state_is_clean())
                || (self.shares_game_effects
                    && crate::continuous::characteristic_memo_context(self.game).is_none()))
    }

    /// Reuse the object journal under layers that cannot introduce any
    /// of the queried abilities. Other layers and hypothetical views keep
    /// their usual derived scans.
    pub(crate) fn ability_scan_summary(&self) -> Option<AbilityScanSummary> {
        if !self.answers_as_the_game_alone() {
            return None;
        }
        Self::summarize_abilities(self.game, self.effects())
    }

    /// A cost query often needs only a negative answer. Check the same
    /// snapshot as from_refreshed_state without allocating a view's caches.
    pub(crate) fn settled_ability_scan_summary(game: &GameState) -> Option<AbilityScanSummary> {
        if !game.continuous_state_is_clean() || !game.effect_free_gate_open() {
            return None;
        }
        Self::summarize_abilities(game, &game.cached_continuous_effects_snapshot_arc())
    }

    fn summarize_abilities(
        game: &GameState,
        effects: &[ContinuousEffect],
    ) -> Option<AbilityScanSummary> {
        if game.has_merged_permanents()
            || crate::continuous::characteristic_memo_context(game).is_some()
            || (!effects.is_empty()
                && (!game.effect_free_gate_open() || !effects.iter().all(preserves_ability_scans)))
        {
            return None;
        }
        let s = game.board_static_summary();
        Some(AbilityScanSummary {
            mana_trigger: s.mana_trigger,
            state_trigger: s.state_trigger,
            off_board_trigger: s.off_board_trigger,
            hidden_zone_trigger: s.hidden_zone_trigger,
            off_board_activation: s.off_board_activation,
            optional_cost_provider: s.optional_cost_provider,
            filtered_ability_grant: s.filtered_ability_grant,
            battlefield_special_action: s.battlefield_special_action,
            intrinsic_action: s.intrinsic_action,
            payment_modifier: s.payment_modifier,
            restricted_mana: s.restricted_mana,
        })
    }

    fn payment_modifiers_absent(&self) -> bool {
        self.game.effect_free_gate_open()
            && self
                .ability_scan_summary()
                .is_some_and(|s| !s.payment_modifier)
    }

    pub(crate) fn may_activate_off_battlefield(&self) -> bool {
        !self.game.effect_free_gate_open()
            || self.ability_scan_summary().is_none_or(|s| s.off_board_activation)
    }

    fn build_simple_battlefield_mana_analysis(
        &self,
        player: PlayerId,
    ) -> SimpleBattlefieldManaAnalysis {
        let mut analysis = SimpleBattlefieldManaAnalysis::default();

        // This analysis may be requested immediately after a semantic mutation
        // (most notably after a spell is moved to the stack to begin payment).
        // In that state the view owns an explicit effect snapshot and individual
        // `abilities_rc` lookups would each run the full layer system.  Batch the
        // shared battlefield calculation once before classifying mana sources.
        self.prewarm_characteristics(&self.game.battlefield);
        let can_use_other_lands = self.game.has_uncontrolled_land_mana_permission(player);

        for &perm_id in &self.game.battlefield {
            let Some(perm) = self.game.object(perm_id) else {
                continue;
            };
            if !self.game.can_activate_abilities_of(perm_id) {
                continue;
            }

            let abilities = self
                .abilities_rc(perm_id)
                .unwrap_or_else(|| perm.abilities.clone());
            // Classification cannot yield an allowed index for another
            // player's permanent without an exception to control.
            let player_controls_source = self.current_controller(perm_id) == Some(player);
            if !player_controls_source && !can_use_other_lands
                && !abilities.iter().any(|ability| matches!(&ability.kind,
                    AbilityKind::Activated(active) if active.allows_any_player_to_activate()))
            {
                continue;
            }
            if player_controls_source && perm.zone == crate::zone::Zone::Battlefield
                && self.game.controller_of(perm) == player
                && let Some((source, restricted)) = TapMenus::lookup(self.game, player, perm_id, &abilities)
            {
                analysis.stateful_cost |= restricted;
                analysis.relevant_source_ids.push(perm_id);
                analysis.mana_source_ids.push(perm_id);
                analysis.by_source.insert(perm_id, source);
                continue;
            }
            let Some(ability_summary) = self.ability_index_summary(perm_id) else {
                continue;
            };
            if !ability_summary.has_any_relevant_abilities() {
                continue;
            }

            let player_may_activate = |ability_index: &usize| {
                player_controls_source
                    || abilities.get(*ability_index).is_some_and(|ability| {
                        matches!(
                            &ability.kind,
                            crate::ability::AbilityKind::Activated(activated)
                                if activated.allows_any_player_to_activate()
                        )
                    })
            };
            // "you may tap lands you don't control for mana" (Piracy).
            let via_uncontrolled_land_permission = |ability_index: &usize| {
                !player_controls_source
                    && abilities.get(*ability_index).is_some_and(|ability| {
                        matches!(
                            &ability.kind,
                            crate::ability::AbilityKind::Activated(activated)
                                if self.game.may_tap_uncontrolled_land_for_mana(player, perm_id, activated)
                        )
                    })
            };
            let mana_ability_indices = ability_summary
                .mana_ability_indices()
                .iter()
                .copied()
                .filter(|index| player_may_activate(index) || via_uncontrolled_land_permission(index))
                .collect::<AbilityIndices>();
            let activated_ability_indices = ability_summary
                .activated_ability_indices()
                .iter()
                .copied()
                .filter(player_may_activate)
                .collect::<AbilityIndices>();
            if mana_ability_indices.is_empty() && activated_ability_indices.is_empty() {
                continue;
            }

            analysis.relevant_source_ids.push(perm_id);
            let source = analysis.by_source.entry(perm_id).or_default();
            if !activated_ability_indices.is_empty() {
                source.activated = activated_ability_indices;
            }

            let mut activatable_indices = AbilityIndices::default();
            let mut first_output = None;

            for &ability_index in mana_ability_indices.as_slice() {
                let Some(ability) = abilities.get(ability_index) else {
                    continue;
                };
                analysis.stateful_cost |= mana_index_requires_state(ability);
                // Permission activations carry the permission's spending
                // restrictions; they always take the full activation check.
                if !player_may_activate(&ability_index) {
                    continue;
                }
                let Some(output) = crate::decision::simple_battlefield_mana_ability_output(
                    self.game,
                    player,
                    perm_id,
                    ability_index,
                    ability,
                    self,
                ) else {
                    continue;
                };
                activatable_indices.push(ability_index);
                if first_output.is_none() {
                    first_output = Some(output);
                }
            }

            if !mana_ability_indices.is_empty() {
                analysis.mana_source_ids.push(perm_id);
                source.mana = mana_ability_indices;
            }
            if !activatable_indices.is_empty() {
                source.activatable = activatable_indices;
            }
            if let Some(output) = first_output {
                source.first_output = Some(output.into());
            }
        }

        // CR 605.3a includes mana abilities that function in other zones.
        // Use the same source list, ownership and functional-zone checks as
        // priority activation. The planner still pays each activation cost.
        if self.may_activate_off_battlefield()
            && let Some(payer) = self.game.player(player)
        {
            for id in crate::decision::collect_non_battlefield_source_ids(
                self.game, player, &payer.hand, &payer.graveyard,
            ) {
                if !self.game.can_activate_abilities_of(id) {
                    continue;
                }
                let Some(summary) = self.ability_index_summary(id) else { continue };
                if summary.mana_ability_indices().is_empty() {
                    continue;
                }
                let controlled = self.game.controller_of_id(id) == Some(player);
                let indices = summary.mana_ability_indices().iter().copied().filter(|index| {
                    controlled || self.abilities_rc(id).and_then(|abilities| abilities.get(*index).cloned())
                        .is_some_and(|ability| matches!(ability.kind, AbilityKind::Activated(activated)
                            if activated.allows_any_player_to_activate()))
                }).collect::<AbilityIndices>();
                if !indices.is_empty() {
                    analysis.stateful_cost |= self.abilities_rc(id).is_some_and(|abilities| {
                        indices.as_slice().iter().any(|&i| {
                            abilities.get(i).is_some_and(mana_index_requires_state)
                        })
                    });
                    analysis.mana_source_ids.push(id);
                    analysis.by_source.entry(id).or_default().mana = indices;
                }
            }
        }

        analysis
    }

    pub(crate) fn granted_alternative_casts_for_card(
        &self,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedAlternativeCast> {
        self.ensure_memo_context();
        let key = (card_id, zone, player);
        if let Some(cached) = self.granted_alternative_casts.borrow().get(&key) {
            return cached.clone();
        }

        let Some(card) = self.game.object(card_id) else {
            return Vec::new();
        };
        let ctx = self.game.filter_context_for(player, None);
        let grants = self.active_grants();
        let mut grants: Vec<_> = grants
            .iter()
            .filter(|grant| {
                grant.player == player
                    && grant.zone == crate::grant_registry::alternative_cast_grant_zone(zone)
            })
            .filter(|grant| grant_applies_to_card(grant, card_id, card, &ctx, self.game))
            .filter_map(|grant| match &grant.grantable {
                Grantable::AlternativeCast(method) => Some(GrantedAlternativeCast {
                    permission_identity: grant.permission_identity.clone(),
                    method: method.clone(),
                    source_id: grant.source.source_id(),
                    zone: grant.zone,
                    usage_limit: grant.usage_limit,
                    shared_usage_id: grant.shared_usage_id,
                    constraints: grant.play_from_constraints.clone(),
                    cast_this_way_grants: grant.cast_this_way_grants.clone(),
                    permanent_this_way_grants: grant.permanent_this_way_grants.clone(),
                    on_use_effects: grant.on_use_effects.clone(),
                    cast_this_way_filter: grant.cast_this_way_filter.clone(),
                }),
                Grantable::DerivedAlternativeCast(spec) => {
                    materialize_derived_alternative_cast(card, spec, grant.source.source_id()).map(|method| {
                        GrantedAlternativeCast {
                            permission_identity: grant.permission_identity.clone(),
                            method,
                            source_id: grant.source.source_id(),
                            zone: grant.zone,
                            usage_limit: spec.usage_limit().or(grant.usage_limit),
                            shared_usage_id: grant.shared_usage_id,
                            constraints: grant.play_from_constraints.clone(),
                            cast_this_way_grants: grant.cast_this_way_grants.clone(),
                            permanent_this_way_grants: grant.permanent_this_way_grants.clone(),
                            on_use_effects: grant.on_use_effects.clone(),
                            cast_this_way_filter: grant.cast_this_way_filter.clone(),
                        }
                    })
                }
                Grantable::Ability(_)
                | Grantable::PlayFrom
                | Grantable::AlternativePrice { .. } => None,
            })
            .chain(self.game.plotted_cast_permission(card_id, zone, player))
            .chain(self.game.foretold_face_cast_permission(card, zone, player))
            .collect();
        crate::grant_registry::append_jump_start_prices(card, &mut grants);
        self.granted_alternative_casts
            .borrow_mut()
            .insert(key, grants.clone());
        grants
    }

    pub(crate) fn granted_play_from_for_card(
        &self,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedPlayFrom> {
        self.ensure_memo_context();
        let key = (card_id, zone, player);
        if let Some(cached) = self.granted_play_from.borrow().get(&key) {
            return cached.clone();
        }

        let Some(card) = self.game.object(card_id) else {
            return Vec::new();
        };
        let ctx = self.game.filter_context_for(player, None);
        let grants = self.active_grants();
        let grants: Vec<_> = grants
            .iter()
            .filter(|grant| grant.player == player && grant.zone == zone)
            .filter(|grant| grant_applies_to_card(grant, card_id, card, &ctx, self.game))
            .filter_map(|grant| match &grant.grantable {
                Grantable::PlayFrom => Some(GrantedPlayFrom {
                    permission_identity: grant.permission_identity.clone(),
                    source_id: grant.source.source_id(),
                    zone: grant.zone,
                    usage_limit: grant.usage_limit,
                    shared_usage_id: grant.shared_usage_id,
                    constraints: grant.play_from_constraints.clone(),
                }),
                Grantable::Ability(_)
                | Grantable::AlternativeCast(_)
                | Grantable::DerivedAlternativeCast(_)
                | Grantable::AlternativePrice { .. } => None,
            })
            .collect();
        self.granted_play_from
            .borrow_mut()
            .insert(key, grants.clone());
        grants
    }

    pub(crate) fn granted_alternative_casts_for_card_view(
        &self,
        card_id: ObjectId,
        card: &crate::object::Object,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedAlternativeCast> {
        self.ensure_memo_context();
        let ctx = self.game.filter_context_for(player, None);
        // CR 601.3e: continuous grants apply to the characteristics of the
        // proposed face when checking permission to cast it.
        let mut grants = self.active_grants()
            .iter()
            .filter(|grant| {
                grant.player == player
                    && grant.zone == crate::grant_registry::alternative_cast_grant_zone(zone)
            })
            .filter(|grant| {
                grant_applies_to_card_non_recursive(grant, card_id, card, &ctx, self.game)
            })
            .filter_map(|grant| match &grant.grantable {
                Grantable::AlternativeCast(method) => Some(GrantedAlternativeCast {
                    permission_identity: grant.permission_identity.clone(),
                    method: method.clone(),
                    source_id: grant.source.source_id(),
                    zone: grant.zone,
                    usage_limit: grant.usage_limit,
                    shared_usage_id: grant.shared_usage_id,
                    constraints: grant.play_from_constraints.clone(),
                    cast_this_way_grants: grant.cast_this_way_grants.clone(),
                    permanent_this_way_grants: grant.permanent_this_way_grants.clone(),
                    on_use_effects: grant.on_use_effects.clone(),
                    cast_this_way_filter: grant.cast_this_way_filter.clone(),
                }),
                Grantable::DerivedAlternativeCast(spec) => {
                    materialize_derived_alternative_cast(card, spec, grant.source.source_id()).map(|method| {
                        GrantedAlternativeCast {
                            permission_identity: grant.permission_identity.clone(),
                            method,
                            source_id: grant.source.source_id(),
                            zone: grant.zone,
                            usage_limit: spec.usage_limit().or(grant.usage_limit),
                            shared_usage_id: grant.shared_usage_id,
                            constraints: grant.play_from_constraints.clone(),
                            cast_this_way_grants: grant.cast_this_way_grants.clone(),
                            permanent_this_way_grants: grant.permanent_this_way_grants.clone(),
                            on_use_effects: grant.on_use_effects.clone(),
                            cast_this_way_filter: grant.cast_this_way_filter.clone(),
                        }
                    })
                }
                Grantable::Ability(_)
                | Grantable::PlayFrom
                | Grantable::AlternativePrice { .. } => None,
            })
            // CR 702.170d: the plot permission belongs to the physical card,
            // so it authorizes each of its spell faces (listed last, matching
            // `granted_alternative_casts_for_card`).
            .chain(self.game.plotted_cast_permission(card_id, zone, player))
            .chain(self.game.foretold_face_cast_permission(card, zone, player))
            .collect();
        crate::grant_registry::append_jump_start_prices(card, &mut grants);
        grants
    }

    pub(crate) fn granted_play_from_for_card_view(
        &self,
        card_id: ObjectId,
        card: &crate::object::Object,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedPlayFrom> {
        self.ensure_memo_context();
        let ctx = self.game.filter_context_for(player, None);
        self.active_grants()
            .iter()
            .filter(|grant| grant.player == player && grant.zone == zone)
            .filter(|grant| {
                grant_applies_to_card_non_recursive(grant, card_id, card, &ctx, self.game)
            })
            .filter_map(|grant| match &grant.grantable {
                Grantable::PlayFrom => Some(GrantedPlayFrom {
                    permission_identity: grant.permission_identity.clone(),
                    source_id: grant.source.source_id(),
                    zone: grant.zone,
                    usage_limit: grant.usage_limit,
                    shared_usage_id: grant.shared_usage_id,
                    constraints: grant.play_from_constraints.clone(),
                }),
                Grantable::Ability(_)
                | Grantable::AlternativeCast(_)
                | Grantable::DerivedAlternativeCast(_)
                | Grantable::AlternativePrice { .. } => None,
            })
            .collect()
    }

    pub(crate) fn card_has_granted_static_ability_id(
        &self,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        self.ensure_memo_context();
        let key = (card_id, zone, player, ability_id);
        if let Some(cached) = self.granted_static_ability_presence.borrow().get(&key) {
            return *cached;
        }

        let Some(card) = self.game.object(card_id) else {
            return false;
        };
        let ctx = self.game.filter_context_for(player, None);
        let grants = self.active_grants();
        let has_ability = grants.iter().any(|grant| {
            grant.player == player
                && grant.zone == zone
                && grant_applies_to_card(grant, card_id, card, &ctx, self.game)
                && matches!(
                    &grant.grantable,
                    Grantable::Ability(ability) if ability.id() == ability_id
                )
        });
        self.granted_static_ability_presence
            .borrow_mut()
            .insert(key, has_ability);
        has_ability
    }

    pub(crate) fn card_view_has_granted_static_ability_id(
        &self,
        card_id: ObjectId,
        card: &crate::object::Object,
        zone: Zone,
        player: PlayerId,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        self.ensure_memo_context();
        let ctx = self.game.filter_context_for(player, None);
        self.active_grants().iter().any(|grant| {
            grant.player == player
                && grant.zone == zone
                && grant_applies_to_card_non_recursive(grant, card_id, card, &ctx, self.game)
                && matches!(
                    &grant.grantable,
                    Grantable::Ability(ability) if ability.id() == ability_id
                )
        })
    }

    pub(crate) fn player_has_active_grants_for_zone(&self, player: PlayerId, zone: Zone) -> bool {
        self.ensure_memo_context();
        let key = (player, zone);
        if let Some(cached) = self.active_grant_zone_presence.borrow().get(&key) {
            return *cached;
        }

        let has_grants = self
            .active_grants()
            .iter()
            .any(|grant| grant.player == player && grant.zone == zone);
        self.active_grant_zone_presence
            .borrow_mut()
            .insert(key, has_grants);
        has_grants
    }

    pub(crate) fn card_may_have_active_grants_in_zone(
        &self,
        player: PlayerId,
        zone: Zone,
        card: &crate::object::Object,
    ) -> bool {
        self.ensure_memo_context();
        self.active_grants().iter().any(|grant| {
            grant.player == player
                && crate::grant_registry::grant_origin_matches(grant, zone)
                && grant.target_id.is_none_or(|target_id| {
                    target_id == card.id
                        || grant
                            .target_stable_id
                            .is_some_and(|sid| sid == card.stable_id)
                })
        })
    }

    pub(crate) fn battlefield_spell_cost_modifier_sources(&self) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self
            .battlefield_spell_cost_modifier_sources
            .borrow()
            .as_ref()
        {
            return cached.clone();
        }

        if self.payment_modifiers_absent() {
            *self.has_battlefield_spell_cost_modifiers.borrow_mut() = Some(false);
            *self.battlefield_spell_cost_modifier_sources.borrow_mut() = Some(Vec::new());
            return Vec::new();
        }

        let mut sources: Vec<_> = if self.can_scan_non_layered_spell_cost_modifiers() {
            self.game
                .battlefield
                .iter()
                .copied()
                .filter(|&perm_id| self.permanent_non_layered_has_spell_cost_modifiers(perm_id))
                .collect()
        } else {
            self.prewarm_characteristics(&self.game.battlefield);
            self.game
                .battlefield
                .iter()
                .copied()
                .filter(|&perm_id| self.permanent_has_spell_cost_modifiers(perm_id))
                .collect()
        };
        sources.extend(self.game.command_zone.iter().copied().filter(|id| {
            self.spell_cost_modifier_static_abilities_rc(*id).is_some_and(|abilities|
                abilities.iter().any(static_ability_has_spell_cost_modifier))
        }));
        *self.has_battlefield_spell_cost_modifiers.borrow_mut() = Some(!sources.is_empty());
        *self.battlefield_spell_cost_modifier_sources.borrow_mut() = Some(sources.clone());
        sources
    }

    pub(crate) fn has_battlefield_spell_cost_modifiers(&self) -> bool {
        self.ensure_memo_context();
        if let Some(cached) = *self.has_battlefield_spell_cost_modifiers.borrow() {
            return cached;
        }

        !self.battlefield_spell_cost_modifier_sources().is_empty()
    }

    /// Command sources use current abilities with each ability's explicit
    /// functional zones, never the flattened list of inactive printed siblings.
    pub(crate) fn spell_cost_modifier_static_abilities_rc(
        &self,
        object_id: ObjectId,
    ) -> Option<Arc<Vec<crate::static_abilities::StaticAbility>>> {
        let object = self.game.object(object_id)?;
        if object.zone != Zone::Command { return self.static_abilities_rc(object_id); }
        let current = self.current_characteristics_arc(object_id)?;
        Some(Arc::new(current.abilities.iter().filter_map(|ability| {
            if !ability.functions_in(&Zone::Command) { return None; }
            match &ability.kind {
                AbilityKind::Static(ability) => Some(ability.clone()),
                _ => None,
            }
        }).collect()))
    }

    /// Keep the acquisition alongside each static. Equal semantic abilities can
    /// belong to independent grants and must not share their noted information.
    pub(crate) fn spell_cost_modifier_static_abilities_with_origins(
        &self, object_id:ObjectId,
    )->Option<Vec<(crate::static_abilities::StaticAbility,Option<crate::continuous::AbilityOrigin>)>>{
        let object=self.game.object(object_id)?;
        if object.zone==Zone::Battlefield && !self.requires_battlefield_characteristic_calculation(object_id){
            return Some(object.abilities.iter().enumerate().filter_map(|(slot,ability)|{
                if !ability.functions_in(&object.zone){return None;}
                match &ability.kind{
                    AbilityKind::Static(ability)=>Some((ability.clone(),Some(crate::continuous::AbilityOrigin::Printed(slot)))),
                    _=>None,
                }
            }).collect());
        }
        let current=self.current_characteristics_arc(object_id)?;
        Some(current.abilities.iter().enumerate().filter_map(|(slot,ability)|{
            if !ability.functions_in(&object.zone){return None;}
            match &ability.kind{
                AbilityKind::Static(ability)=>Some((ability.clone(),current.abilities.origin(slot).cloned())),
                _=>None,
            }
        }).collect())
    }

    pub(crate) fn activated_ability_cost_modifier_sources(&self) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self
            .activated_ability_cost_modifier_sources
            .borrow()
            .as_ref()
        {
            return cached.clone();
        }

        if self.payment_modifiers_absent() {
            *self.has_activated_ability_cost_modifiers.borrow_mut() = Some(false);
            *self.activated_ability_cost_modifier_sources.borrow_mut() = Some(Vec::new());
            return Vec::new();
        }

        let sources: Vec<_> = if self.can_scan_non_layered_activated_ability_cost_modifiers() {
            self.game
                .battlefield
                .iter()
                .copied()
                .filter(|&perm_id| {
                    self.permanent_non_layered_has_activated_ability_cost_modifiers(perm_id)
                })
                .collect()
        } else {
            self.prewarm_characteristics(&self.game.battlefield);
            self.game
                .battlefield
                .iter()
                .copied()
                .filter(|&perm_id| self.permanent_has_activated_ability_cost_modifiers(perm_id))
                .collect()
        };
        *self.has_activated_ability_cost_modifiers.borrow_mut() = Some(!sources.is_empty());
        *self.activated_ability_cost_modifier_sources.borrow_mut() = Some(sources.clone());
        sources
    }

    pub(crate) fn has_activated_ability_cost_modifiers(&self) -> bool {
        self.ensure_memo_context();
        if let Some(cached) = *self.has_activated_ability_cost_modifiers.borrow() {
            return cached;
        }

        if self.payment_modifiers_absent() {
            *self.has_activated_ability_cost_modifiers.borrow_mut() = Some(false);
            return false;
        }

        let has_modifiers = if self.can_scan_non_layered_activated_ability_cost_modifiers() {
            self.game.battlefield.iter().copied().any(|perm_id| {
                self.permanent_non_layered_has_activated_ability_cost_modifiers(perm_id)
            })
        } else {
            self.prewarm_characteristics(&self.game.battlefield);
            self.game
                .battlefield
                .iter()
                .copied()
                .any(|perm_id| self.permanent_has_activated_ability_cost_modifiers(perm_id))
        };
        *self.has_activated_ability_cost_modifiers.borrow_mut() = Some(has_modifiers);
        has_modifiers
    }

    pub(crate) fn minimum_total_spell_mana_payment(&self) -> Option<u32> {
        self.minimum_spell_mana_for_payer(None)
    }

    pub(crate) fn minimum_spell_mana_for_payer(&self, payer: Option<PlayerId>) -> Option<u32> {
        self.ensure_memo_context();
        if self.payment_modifiers_absent() {
            return None;
        }
        let in_range = |source| {
            self.game.limited_range_of_influence().is_none() || payer.is_none_or(|payer| {
                self.current_controller(source).is_some_and(|controller|
                    self.game.player_is_within_source_range(controller, payer, Some(source)))
            })
        };
        let mut minimum = None;
        if self.can_scan_non_layered_minimum_total_spell_mana() {
            for &perm_id in &self.game.battlefield {
                if !in_range(perm_id) { continue; }
                self.for_each_active_non_layered_static_ability(perm_id, |static_ability| {
                    if let Some(candidate) = static_ability.minimum_total_spell_mana() {
                        minimum =
                            Some(minimum.map_or(candidate, |current: u32| current.max(candidate)));
                    }
                });
            }
            return minimum;
        }

        self.prewarm_characteristics(&self.game.battlefield);
        for &perm_id in &self.game.battlefield {
            if !in_range(perm_id) { continue; }
            let Some(static_abilities) = self.static_abilities_rc(perm_id) else {
                continue;
            };
            for static_ability in static_abilities.iter() {
                if !static_ability.is_active(self.game, perm_id) {
                    continue;
                }
                if let Some(candidate) = static_ability.minimum_total_spell_mana() {
                    minimum =
                        Some(minimum.map_or(candidate, |current: u32| current.max(candidate)));
                }
            }
        }
        minimum
    }

    pub(crate) fn player_cant_pay_life_to_cast_or_activate(&self, player: PlayerId) -> bool {
        self.ensure_memo_context();
        if self.game.player(player).is_none() {
            return false;
        }
        if let Some(cached) = self
            .pay_life_cast_or_activate_restriction
            .borrow()
            .get(&player)
        {
            return *cached;
        }
        let result = if self.use_game_characteristics_cache {
            self.game.player_cant_pay_life_to_cast_or_activate(player)
        } else {
            self.game
                .player_cant_pay_life_to_cast_or_activate_with_effects(
                    player,
                    self.all_effects.as_slice(),
                )
        };
        self.pay_life_cast_or_activate_restriction
            .borrow_mut()
            .insert(player, result);
        result
    }

    /// Run `f` with `spell_id` marked as a spell being cast, so targeting
    /// checks treat it as a spell rather than as one of its abilities.
    pub(crate) fn with_casting_spell<R>(&self, spell_id: ObjectId, f: impl FnOnce() -> R) -> R {
        self.ensure_memo_context();
        let previous = self.casting_spell_source.replace(Some(spell_id));
        let result = f();
        self.casting_spell_source.set(previous);
        result
    }

    /// Whether `source_id` is the spell whose castability is being checked.
    pub(crate) fn is_casting_spell(&self, source_id: ObjectId) -> bool {
        self.ensure_memo_context();
        self.casting_spell_source.get() == Some(source_id)
    }

    pub(crate) fn spell_has_legal_targets(
        &self,
        effects: &[crate::effect::Effect],
        caster: PlayerId,
        source_id: Option<ObjectId>,
        chosen_modes: Option<&[usize]>,
    ) -> bool {
        self.ensure_memo_context();
        let key = SpellTargetLegalityKey {
            caster,
            source_id,
            effects_ptr: effects.as_ptr() as usize,
            effects_len: effects.len(),
            chosen_modes: chosen_modes.map_or_else(Vec::new, |modes| modes.to_vec()),
            as_spell_cast: source_id.is_some() && self.casting_spell_source.get() == source_id,
        };
        if let Some(cached) = self.spell_target_legality.borrow().get(&key) {
            return *cached;
        }

        let result = crate::game_loop::spell_has_legal_targets_with_modes_and_view(
            self.game,
            effects,
            caster,
            source_id,
            chosen_modes,
            self,
        );
        self.spell_target_legality.borrow_mut().insert(key, result);
        result
    }

    fn active_grants(&self) -> Rc<Vec<Grant>> {
        self.ensure_memo_context();
        if let Some(cached) = self.active_grants.borrow().as_ref() {
            return Rc::clone(cached);
        }

        let grants = Rc::new(
            self.game
                .effect_store
                .grant_registry
                .active_grants(self.game),
        );
        *self.active_grants.borrow_mut() = Some(Rc::clone(&grants));
        grants
    }

    fn can_scan_non_layered_spell_cost_modifiers(&self) -> bool {
        self.ensure_memo_context();
        !self
            .all_effects
            .iter()
            .any(continuous_effect_can_change_spell_cost_modifier_presence)
    }

    fn can_scan_non_layered_activated_ability_cost_modifiers(&self) -> bool {
        self.ensure_memo_context();
        !self
            .all_effects
            .iter()
            .any(continuous_effect_can_change_activated_ability_cost_modifier_presence)
    }

    fn can_scan_non_layered_minimum_total_spell_mana(&self) -> bool {
        self.ensure_memo_context();
        !self
            .all_effects
            .iter()
            .any(continuous_effect_can_change_minimum_total_spell_mana_presence)
    }

    fn permanent_non_layered_has_spell_cost_modifiers(&self, permanent_id: ObjectId) -> bool {
        self.ensure_memo_context();
        if self.game.is_phased_out(permanent_id) {
            return false;
        }
        let mut has_modifier = false;
        self.for_each_active_non_layered_static_ability(permanent_id, |static_ability| {
            has_modifier |= static_ability_has_spell_cost_modifier(static_ability);
        });
        has_modifier
    }

    fn permanent_has_spell_cost_modifiers(&self, permanent_id: ObjectId) -> bool {
        self.ensure_memo_context();
        if self.game.is_phased_out(permanent_id) {
            return false;
        }
        self.static_abilities_rc(permanent_id)
            .unwrap_or_default()
            .iter()
            .any(static_ability_has_spell_cost_modifier)
    }

    fn permanent_non_layered_has_activated_ability_cost_modifiers(
        &self,
        permanent_id: ObjectId,
    ) -> bool {
        self.ensure_memo_context();
        if self.game.is_phased_out(permanent_id) {
            return false;
        }
        let mut has_modifier = false;
        self.for_each_active_non_layered_static_ability(permanent_id, |static_ability| {
            has_modifier |= static_ability_has_activated_ability_cost_modifier(static_ability);
        });
        has_modifier
    }

    pub(crate) fn source_has_activated_ability_cost_modifiers(&self, source: ObjectId) -> bool {
        self.game
            .object(source)
            .is_some_and(|object| object.zone != Zone::Battlefield)
            && self.permanent_has_activated_ability_cost_modifiers(source)
    }

    fn permanent_has_activated_ability_cost_modifiers(&self, permanent_id: ObjectId) -> bool {
        self.ensure_memo_context();
        if self.game.is_phased_out(permanent_id) {
            return false;
        }
        self.static_abilities_rc(permanent_id)
            .unwrap_or_default()
            .iter()
            .any(static_ability_has_activated_ability_cost_modifier)
    }

    fn for_each_active_non_layered_static_ability(
        &self,
        permanent_id: ObjectId,
        mut visit: impl FnMut(&crate::static_abilities::StaticAbility),
    ) {
        self.ensure_memo_context();
        let Some(permanent) = self.game.object(permanent_id) else {
            return;
        };

        let has_level_abilities = permanent.abilities.iter().any(|ability| {
            matches!(&ability.kind, AbilityKind::Static(static_ability)
                if static_ability.level_abilities().is_some())
        });
        let mut seen_abilities = has_level_abilities.then(Vec::new);

        for ability in permanent.abilities.iter() {
            let AbilityKind::Static(static_ability) = &ability.kind else {
                continue;
            };
            if let Some(seen) = seen_abilities.as_mut() {
                seen.push(static_ability.clone());
            }
            if ability.functions_in(&permanent.zone)
                && static_ability.is_active(self.game, permanent_id)
            {
                visit(static_ability);
            }
        }

        // Each registered temporary grant is an independent occurrence,
        // including a grant equal to an already printed or granted ability.
        // Level grants follow the temporary grants.
        for grant in &permanent.temporary_static_ability_grants {
            if grant.is_expired(self.game.turn.turn_number) {
                continue;
            }
            let Some(static_ability) = grant.materialize() else {
                continue;
            };
            if let Some(seen) = seen_abilities.as_mut() {
                seen.push(static_ability.clone());
            }
            if static_ability.is_active(self.game, permanent_id) {
                visit(&static_ability);
            }
        }

        // Level-granted abilities are appended later and use full ability
        // equality for deduplication, matching `push_static_ability_once`.
        if has_level_abilities {
            for static_ability in permanent.level_granted_abilities() {
                let seen = seen_abilities
                    .as_mut()
                    .expect("level grants should enable duplicate tracking");
                if seen.contains(&static_ability) {
                    continue;
                }
                seen.push(static_ability.clone());
                if static_ability.is_active(self.game, permanent_id) {
                    visit(&static_ability);
                }
            }
        }
    }

    fn narrow_battlefield_candidates(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &crate::filter::FilterContext,
    ) -> Option<Vec<ObjectId>> {
        self.ensure_memo_context();
        use crate::target::PlayerFilter;
        use crate::types::CardType;

        if filter.zone != Some(Zone::Battlefield) || !filter.any_of.is_empty() {
            return None;
        }

        if let Some(id) = filter.specific {
            return Some(vec![id]);
        }

        let uses_creature_subset = filter.all_card_types.contains(&CardType::Creature)
            || (!filter.type_or_subtype_union
                && filter.card_types.len() == 1
                && filter.card_types[0] == CardType::Creature);
        let uses_noncreature_subset =
            !uses_creature_subset && filter.excluded_card_types.contains(&CardType::Creature);

        let base = if uses_creature_subset {
            self.battlefield_creature_candidates()
        } else if uses_noncreature_subset {
            self.battlefield_noncreature_candidates()
        } else {
            self.candidate_ids_for_zone(Some(Zone::Battlefield))
        };

        match filter.controller.as_ref() {
            Some(PlayerFilter::You) => filter_ctx.you.map(|player| {
                if uses_creature_subset {
                    self.battlefield_controlled_creature_candidates(player)
                } else if !uses_noncreature_subset {
                    self.battlefield_controlled_candidates(player)
                } else {
                    self.filter_candidates_by_controller(base, &[player])
                }
            }),
            Some(PlayerFilter::Specific(player)) => Some(if uses_creature_subset {
                self.battlefield_controlled_creature_candidates(*player)
            } else if !uses_noncreature_subset {
                self.battlefield_controlled_candidates(*player)
            } else {
                self.filter_candidates_by_controller(base, &[*player])
            }),
            Some(PlayerFilter::Opponent) | Some(PlayerFilter::NotYou) => {
                filter_ctx.you.map(|player| {
                    if uses_creature_subset {
                        self.battlefield_opponent_creature_candidates(player)
                    } else {
                        self.battlefield_opponent_candidates(player)
                    }
                })
            }
            _ => Some(base),
        }
    }

    fn battlefield_creature_candidates(&self) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_creatures.borrow().as_ref() {
            return cached.clone();
        }

        let ids: Vec<_> = self
            .game
            .battlefield
            .iter()
            .copied()
            .filter(|&id| self.object_has_card_type(id, CardType::Creature))
            .collect();
        *self.battlefield_creatures.borrow_mut() = Some(ids.clone());
        ids
    }

    fn battlefield_noncreature_candidates(&self) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_noncreatures.borrow().as_ref() {
            return cached.clone();
        }

        let ids: Vec<_> = self
            .game
            .battlefield
            .iter()
            .copied()
            .filter(|&id| !self.object_has_card_type(id, CardType::Creature))
            .collect();
        *self.battlefield_noncreatures.borrow_mut() = Some(ids.clone());
        ids
    }

    fn battlefield_controlled_candidates(&self, player: PlayerId) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_controlled.borrow().get(&player) {
            return cached.clone();
        }

        let ids = self.filter_candidates_by_controller(
            self.candidate_ids_for_zone(Some(Zone::Battlefield)),
            &[player],
        );
        self.battlefield_controlled
            .borrow_mut()
            .insert(player, ids.clone());
        ids
    }

    fn battlefield_controlled_creature_candidates(&self, player: PlayerId) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_controlled_creatures.borrow().get(&player) {
            return cached.clone();
        }

        let ids =
            self.filter_candidates_by_controller(self.battlefield_creature_candidates(), &[player]);
        self.battlefield_controlled_creatures
            .borrow_mut()
            .insert(player, ids.clone());
        ids
    }

    fn battlefield_opponent_candidates(&self, player: PlayerId) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_opponents.borrow().get(&player) {
            return cached.clone();
        }

        let ids: Vec<_> = self
            .candidate_ids_for_zone(Some(Zone::Battlefield))
            .into_iter()
            .filter(|id| {
                self.current_controller(*id)
                    .is_some_and(|controller| controller != player)
            })
            .collect();
        self.battlefield_opponents
            .borrow_mut()
            .insert(player, ids.clone());
        ids
    }

    fn battlefield_opponent_creature_candidates(&self, player: PlayerId) -> Vec<ObjectId> {
        self.ensure_memo_context();
        if let Some(cached) = self.battlefield_opponent_creatures.borrow().get(&player) {
            return cached.clone();
        }

        let ids: Vec<_> = self
            .battlefield_creature_candidates()
            .into_iter()
            .filter(|id| {
                self.current_controller(*id)
                    .is_some_and(|controller| controller != player)
            })
            .collect();
        self.battlefield_opponent_creatures
            .borrow_mut()
            .insert(player, ids.clone());
        ids
    }

    fn filter_candidates_by_controller(
        &self,
        candidates: Vec<ObjectId>,
        controllers: &[PlayerId],
    ) -> Vec<ObjectId> {
        self.ensure_memo_context();
        candidates
            .into_iter()
            .filter(|id| {
                self.current_controller(*id)
                    .is_some_and(|controller| controllers.contains(&controller))
            })
            .collect()
    }

    pub(crate) fn current_controller(&self, object_id: ObjectId) -> Option<PlayerId> {
        self.ensure_memo_context();
        let object = self.game.object(object_id)?;
        if !self.requires_battlefield_characteristic_calculation(object_id) {
            // An authored entry controller is the base for layer two and can
            // differ from ownership even without a continuous control effect.
            return Some(object.initial_controller);
        }

        self.calculated_characteristics_arc(object_id)
            .map(|chars| chars.controller)
            .or(Some(object.owner))
    }

    /// A card in a library, hand or graveyard that no continuous effect can
    /// reach has exactly its printed ability list: the layer calculation
    /// applies nothing to it. `effect_target_definitely_excludes_object` is
    /// the layer system's own test, and no effect group can start for an
    /// object that no effect applies to. The remaining conditions are the
    /// ones the battlefield fast path already requires.
    /// A hidden-zone card whose characteristics this view or the game already
    /// holds: reading them is cheaper than rebuilding from the printed list.
    fn hidden_card_characteristics_held(&self, object: &crate::object::Object) -> bool {
        matches!(object.zone, Zone::Library | Zone::Hand | Zone::Graveyard)
            && (self.characteristics.borrow().contains_key(&object.id)
                || ((self.use_game_characteristics_cache
                    || (self.shares_game_effects
                        && crate::continuous::characteristic_memo_context(self.game).is_none()))
                    && self.game.calculated_characteristics_if_held(object.id).is_some()))
    }

    /// A hidden-zone card whose current abilities are its printed list (the
    /// `abilities_rc` fast path), none of which satisfies `wanted`. A caller
    /// scanning every object for one kind of ability skips such a card
    /// without deriving its characteristics.
    pub(crate) fn hidden_card_printed_abilities_lack(
        &self,
        object: &crate::object::Object,
        wanted: impl Fn(&crate::ability::Ability) -> bool,
    ) -> bool {
        if !matches!(object.zone, Zone::Library | Zone::Hand | Zone::Graveyard) {
            return false;
        }
        let lacks = !crate::continuous::shared_printed_abilities(
            object, self.game.turn.turn_number, self.game,
        )
        .iter()
        .any(&wanted)
            && self.hidden_zone_card_keeps_printed_abilities(object);
        #[cfg(feature = "paranoid-invariants")]
        if lacks {
            assert!(
                self.game
                    .current_characteristics(object.id)
                    .is_none_or(|chars| !chars.abilities.iter().any(&wanted)),
                "printed-ability scan disagrees with the layer calculation for {:?} ({}) in {:?}",
                object.id, object.name, object.zone,
            );
        }
        lacks
    }

    fn hidden_zone_card_keeps_printed_abilities(&self, object: &crate::object::Object) -> bool {
        crate::continuous::hidden_card_keeps_printed_abilities(self.game, object, &self.all_effects)
    }

    pub(crate) fn requires_battlefield_characteristic_calculation(
        &self,
        object_id: ObjectId,
    ) -> bool {
        let Some(object) = self.game.object(object_id) else {
            return true;
        };
        if object.zone != Zone::Battlefield {
            return true;
        }
        if self.game.is_face_down(object_id) {
            return true;
        }
        // Keyword counters participate in layer six without a registered
        // continuous instruction. The raw printed-ability fast path omits them.
        if object.counters.has_ability_occurrences()
        {
            return true;
        }
        // Abilities granted directly to this object (permission riders such
        // as "it gains haste", CR 702.10b) are added in layer six as well.
        let current_turn = self.game.turn.turn_number;
        if object
            .temporary_static_ability_grants
            .iter()
            .any(|grant| !grant.is_expired(current_turn))
        {
            return true;
        }
        self.battlefield_characteristic_scope
            .get_or_init(|| battlefield_characteristic_scope(self.game, &self.all_effects))
            .includes(object_id)
    }
}

fn grant_applies_to_card(
    grant: &Grant,
    card_id: ObjectId,
    card: &crate::object::Object,
    ctx: &crate::filter::FilterContext,
    game: &GameState,
) -> bool {
    if !crate::grant_registry::grant_card_conditions_match(game, grant, card_id) {
        return false;
    }

    if grant
        .required_face_name
        .as_ref()
        .is_some_and(|face| card.name.as_str() != face)
    {
        return false;
    }

    if let Some(target_id) = grant.target_id {
        let identity_matches = target_id == card_id
            || grant
                .target_stable_id
                .is_some_and(|target| target == card.stable_id);
        return identity_matches
            && grant.filter.as_ref().is_none_or(|filter| {
                filter.matches_non_recursive(card, &grant_filter_context(ctx, grant, game), game)
            });
    }

    grant
        .filter
        .as_ref()
        .is_some_and(|filter| {
            let frame = grant_filter_context(ctx, grant, game);
            filter.matches(card, &frame, game)
                || crate::grant_registry::top_spell_can_meet_minimum(game, grant, card, &frame)
        })
}

fn grant_applies_to_card_non_recursive(
    grant: &Grant,
    card_id: ObjectId,
    card: &crate::object::Object,
    ctx: &crate::filter::FilterContext,
    game: &GameState,
) -> bool {
    if !crate::grant_registry::grant_card_conditions_match(game, grant, card_id) {
        return false;
    }

    // A self-grant can require a particular face of this physical card.
    if grant
        .required_face_name
        .as_ref()
        .is_some_and(|face| card.name.as_str() != face)
    {
        return false;
    }

    if let Some(target_id) = grant.target_id {
        let identity_matches = target_id == card_id
            || grant
                .target_stable_id
                .is_some_and(|target| target == card.stable_id);
        return identity_matches
            && grant.filter.as_ref().is_none_or(|filter| {
                filter.matches_non_recursive(
                    card,
                    &grant_filter_context(ctx, grant, game),
                    game,
                )
            });
    }

    grant.filter.as_ref().is_some_and(|filter| {
        let frame = grant_filter_context(ctx, grant, game);
        filter.matches_non_recursive(card, &frame, game)
            || crate::grant_registry::top_spell_can_meet_minimum(game, grant, card, &frame)
    })
}

fn grant_filter_context(
    ctx: &crate::filter::FilterContext,
    grant: &Grant,
    game: &GameState,
) -> crate::filter::FilterContext {
    crate::grant_registry::grant_filter_context(ctx,grant,game)
}

fn materialize_derived_alternative_cast(
    card: &crate::object::Object,
    spec: &DerivedAlternativeCast,
    grant_source: ObjectId,
) -> Option<crate::alternative_cast::AlternativeCastingMethod> {
    use crate::grant::DerivedAlternativeCastRuntimeExt as _;
    spec.materialize_for_grant(card, grant_source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::continuous::{ContinuousEffect, Modification, TextBoxOverlay};
    #[cfg(ironsmith_runtime_parser_tests)]
    use crate::effect::Effect;
    use crate::effect::Until;
    use crate::ids::{CardId, ObjectId, PlayerId};
    #[cfg(ironsmith_runtime_parser_tests)]
    use crate::target::ChooseSpec;
    use crate::target::ObjectFilter;
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    #[test]
    fn mana_indices_keep_slot_order_when_another_ability_is_added() {
        let mut slots = AbilityIndices::default();
        assert!(slots.as_slice().is_empty());
        slots.push(2);
        let first = slots.clone();
        slots.push(4);
        slots.push(7);
        assert_eq!(first.as_slice(), &[2]);
        assert_eq!(slots.as_slice(), &[2, 4, 7]);
        let filtered: AbilityIndices = slots.as_slice().iter().copied().filter(|&i| i != 4).collect();
        assert_eq!(filtered.as_slice(), &[2, 7]);
    }

    #[test]
    fn inactive_static_rules_preserve_action_ability_indexes() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Conditional rule and mana")
            .card_types(vec![CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        let conditional = ironsmith_core::StaticAbility::haste()
            .with_condition(crate::ConditionExpr::SourceIsTapped);
        game.object_mut(source).unwrap().abilities_mut().extend([
            Ability::static_ability(crate::static_abilities::StaticAbility::from_model(conditional)),
            Ability::mana(crate::cost::TotalCost::from_cost(crate::costs::Cost::tap()),
                vec![crate::mana::ManaSymbol::Green]),
        ]);
        let view = DerivedGameView::new(&game);
        let summary = view.ability_index_summary(source).unwrap();
        assert_eq!(summary.mana_ability_indices(), &[1]);
        assert_eq!(view.abilities_rc(source).unwrap().len(),
            game.current_abilities(source).unwrap().len());
        assert!(matches!(game.current_ability(source, 1).unwrap().kind,
            AbilityKind::Activated(_)));
    }

    #[test]
    fn battlefield_characteristic_scope_uses_locked_targets_for_resolution_effects() {
        let game = crate::tests::test_helpers::setup_two_player_game();
        let effects = vec![
            ContinuousEffect::from_resolution(
                ObjectId::from_raw(10),
                PlayerId::from_index(0),
                vec![ObjectId::from_raw(2)],
                Modification::SetTextBox(TextBoxOverlay::new(String::new(), Vec::new())),
            )
            .until(Until::EndOfTurn),
        ];

        assert_eq!(
            battlefield_characteristic_scope(&game, &effects),
            BattlefieldCharacteristicScope::Specific(vec![ObjectId::from_raw(2)]),
        );
    }

    #[test]
    fn battlefield_characteristic_scope_falls_back_to_all_battlefield_for_filter_effects() {
        let game = crate::tests::test_helpers::setup_two_player_game();
        let effects = vec![ContinuousEffect::new(
            ObjectId::from_raw(10),
            PlayerId::from_index(0),
            EffectTarget::AllCreatures,
            Modification::AddAbilityGeneric(Ability::static_ability(
                crate::static_abilities::StaticAbility::flying(),
            )),
        )];

        assert_eq!(
            battlefield_characteristic_scope(&game, &effects),
            BattlefieldCharacteristicScope::AllBattlefield,
        );
    }

    #[test]
    fn explicit_effect_view_honors_unregistered_payment_restriction_grants() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let creature = CardBuilder::new(CardId::from_raw(20_001), "Restriction Target")
            .card_types(vec![CardType::Creature])
            .build();
        let target = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let effect = ContinuousEffect::new(
            target,
            alice,
            EffectTarget::Specific(target),
            Modification::AddAbility(
                crate::static_abilities::StaticAbility::cant_pay_life_or_sacrifice_nonland_for_cast_or_activate(),
            ),
        );
        let view = DerivedGameView::from_effects(&game, vec![effect]);

        assert!(view.player_cant_pay_life_to_cast_or_activate(alice));
        assert!(
            !game.player_cant_pay_life_to_cast_or_activate(alice),
            "an explicit view must not install its effects into the underlying game"
        );
    }

    #[test]
    fn explicit_effect_view_honors_payment_restriction_removal() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let creature = CardBuilder::new(CardId::from_raw(20_002), "Restriction Source")
            .card_types(vec![CardType::Creature])
            .build();
        let target = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        game.object_mut(target)
            .expect("restriction source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                crate::static_abilities::StaticAbility::cant_pay_life_or_sacrifice_nonland_for_cast_or_activate(),
            ));
        let effect = ContinuousEffect::new(
            target,
            alice,
            EffectTarget::Specific(target),
            Modification::RemoveAllAbilities,
        );
        let view = DerivedGameView::from_effects(&game, vec![effect]);

        assert!(!view.player_cant_pay_life_to_cast_or_activate(alice));
        assert!(game.player_cant_pay_life_to_cast_or_activate(alice));
    }

    #[test]
    fn cost_presence_set_abilities_removal_hides_printed_modifiers_and_minimum_mana() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::from_raw(20_003), "Cost Modifier Source")
            .card_types(vec![CardType::Enchantment])
            .build();

        let spell_modifier_source =
            game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(spell_modifier_source)
            .expect("spell modifier source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                crate::static_abilities::StaticAbility::new(
                    crate::static_abilities::CostReduction::new(
                        ObjectFilter::default(),
                        crate::effect::Value::Fixed(1),
                    ),
                ),
            ));

        let activation_modifier_source =
            game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(activation_modifier_source)
            .expect("activation modifier source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                crate::static_abilities::StaticAbility::reduce_activated_ability_costs(
                    ObjectFilter::default(),
                    1,
                    None,
                ),
            ));

        let minimum_source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(minimum_source)
            .expect("minimum mana source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                crate::static_abilities::StaticAbility::minimum_spell_total_mana(3),
            ));

        let effects = [
            spell_modifier_source,
            activation_modifier_source,
            minimum_source,
        ]
        .into_iter()
        .map(|source| {
            ContinuousEffect::new(
                source,
                alice,
                EffectTarget::Specific(source),
                Modification::SetAbilities(Vec::new()),
            )
        })
        .collect();
        let view = DerivedGameView::from_effects(&game, effects);

        assert!(!view.has_battlefield_spell_cost_modifiers());
        assert!(!view.has_activated_ability_cost_modifiers());
        assert_eq!(view.minimum_total_spell_mana_payment(), None);
    }

    #[test]
    fn cost_presence_ability_removal_modifications_force_layered_scans() {
        use crate::static_abilities::StaticAbility;

        let spell_modifier = StaticAbility::new(crate::static_abilities::CostReduction::new(
            ObjectFilter::default(),
            crate::effect::Value::Fixed(1),
        ));
        let activation_modifier =
            StaticAbility::reduce_activated_ability_costs(ObjectFilter::default(), 1, None);
        let minimum_mana = StaticAbility::minimum_spell_total_mana(3);

        for modification in [
            Modification::SetAbilities(Vec::new()),
            Modification::RemoveAllAbilities,
            Modification::RemoveAllAbilitiesExceptMana,
        ] {
            assert!(modification_can_change_spell_cost_modifier_presence(
                &modification
            ));
            assert!(
                modification_can_change_activated_ability_cost_modifier_presence(&modification)
            );
            assert!(modification_can_change_minimum_total_spell_mana_presence(
                &modification
            ));
        }

        assert!(modification_can_change_spell_cost_modifier_presence(
            &Modification::RemoveAbility(spell_modifier.clone())
        ));
        assert!(
            modification_can_change_activated_ability_cost_modifier_presence(
                &Modification::RemoveAbilityGeneric {
                    ability: Ability::static_ability(activation_modifier),
                    mode: ironsmith_core::AbilityLossMode::Lose,
                }
            )
        );
        assert!(modification_can_change_minimum_total_spell_mana_presence(
            &Modification::RemoveAbility(minimum_mana)
        ));
    }

    #[test]
    fn cost_presence_non_layered_scan_includes_level_and_temporary_grants() {
        use crate::ability::LevelAbility;
        use crate::object::CounterType;
        use crate::static_abilities::{StaticAbility, StaticAbilityId};

        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::from_raw(20_004), "Granted Cost Source")
            .card_types(vec![CardType::Creature])
            .build();

        let level_source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let spell_modifier = StaticAbility::new(crate::static_abilities::CostReduction::new(
            ObjectFilter::default(),
            crate::effect::Value::Fixed(1),
        ));
        let activation_modifier =
            StaticAbility::reduce_activated_ability_costs(ObjectFilter::default(), 1, None);
        let level_tier = LevelAbility::new(1, None)
            .with_ability(spell_modifier)
            .with_ability(activation_modifier)
            .with_ability(StaticAbility::minimum_spell_total_mana(3));
        game.object_mut(level_source)
            .expect("level source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::with_level_abilities(vec![level_tier]),
            ));
        let _ = game.add_counters(level_source, CounterType::Level, 1);

        let duplicate_temporary_source =
            game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(duplicate_temporary_source)
            .expect("temporary source should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::minimum_spell_total_mana(3),
            ));
        game.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
            duplicate_temporary_source,
            StaticAbilityId::MinimumSpellTotalMana,
            Some(StaticAbility::minimum_spell_total_mana(5)),
        );

        let layered_duplicate_minimum = game
            .calculated_characteristics(duplicate_temporary_source)
            .expect("temporary source should have layered characteristics")
            .static_abilities
            .iter()
            .filter_map(StaticAbility::minimum_total_spell_mana)
            .max();
        assert_eq!(
            layered_duplicate_minimum,
            Some(5),
            "different minimum-mana payloads are independent abilities"
        );

        let view = DerivedGameView::new(&game);
        assert!(view.has_battlefield_spell_cost_modifiers());
        assert!(view.has_activated_ability_cost_modifiers());
        assert_eq!(
            view.minimum_total_spell_mana_payment(),
            Some(5),
            "the sparse scan must retain a distinct payload even when its ability family matches"
        );

        let unique_temporary_source =
            game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
            unique_temporary_source,
            StaticAbilityId::MinimumSpellTotalMana,
            Some(StaticAbility::minimum_spell_total_mana(5)),
        );
        let temporary_view = DerivedGameView::new(&game);
        assert_eq!(temporary_view.minimum_total_spell_mana_payment(), Some(5));

        game.turn.turn_number += 1;
        let expired_view = DerivedGameView::new(&game);
        assert_eq!(
            expired_view.minimum_total_spell_mana_payment(),
            Some(3),
            "expired temporary grants must not remain in the sparse cost scan"
        );
    }

    #[test]
    fn sparse_cost_scan_retains_independent_temporary_payloads() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::from_raw(20005), "Payload parity source")
            .card_types(vec![CardType::Creature])
            .build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let printed = crate::static_abilities::StaticAbility::minimum_spell_total_mana(3);
        game.object_mut(source)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(printed.clone()));
        for payload in [
            printed,
            crate::static_abilities::StaticAbility::minimum_spell_total_mana(5),
        ] {
            game.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
                source,
                crate::static_abilities::StaticAbilityId::MinimumSpellTotalMana,
                Some(payload),
            );
        }
        let layered = game.calculated_characteristics(source).unwrap();
        let mut layered_values = layered
            .static_abilities
            .iter()
            .filter_map(crate::static_abilities::StaticAbility::minimum_total_spell_mana)
            .collect::<Vec<_>>();
        layered_values.sort();
        assert_eq!(
            layered_values,
            vec![3, 3, 5],
            "a printed ability and a separately granted equal ability are independent occurrences"
        );
        let view = DerivedGameView::new(&game);
        let mut sparse_values = Vec::new();
        view.for_each_active_non_layered_static_ability(source, |ability| {
            if let Some(value) = ability.minimum_total_spell_mana() {
                sparse_values.push(value);
            }
        });
        sparse_values.sort();
        assert_eq!(sparse_values, layered_values);
        assert_eq!(view.minimum_total_spell_mana_payment(), Some(5));
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn battlefield_controlled_candidates_respect_continuous_control_changes() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let stolen_creature = game.create_object_from_definition(
            &crate::cards::definitions::grizzly_bears(),
            bob,
            Zone::Battlefield,
        );
        let _alice_creature = game.create_object_from_definition(
            &crate::cards::definitions::llanowar_elves(),
            alice,
            Zone::Battlefield,
        );

        let control_effect = ContinuousEffect::new(
            ObjectId::from_raw(9000),
            alice,
            EffectTarget::Specific(stolen_creature),
            Modification::ChangeController(alice),
        )
        .until(Until::EndOfTurn);
        let view = DerivedGameView::from_effects(&game, vec![control_effect]);
        let filter = ObjectFilter::creature()
            .you_control()
            .in_zone(Zone::Battlefield);
        let filter_ctx = game.filter_context_for(alice, None);

        let ids = view.candidate_ids_for_filter_with_context(&filter, &filter_ctx);
        assert!(
            ids.contains(&stolen_creature),
            "narrowed battlefield candidates should include continuously stolen creatures"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn battlefield_permanent_candidates_include_noncreatures() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature_id = game.create_object_from_definition(
            &crate::cards::definitions::grizzly_bears(),
            bob,
            Zone::Battlefield,
        );
        let enchantment = CardBuilder::new(CardId::from_raw(90_001), "Audit Enchantment")
            .card_types(vec![CardType::Enchantment])
            .build();
        let enchantment_id = game.create_object_from_card(&enchantment, bob, Zone::Battlefield);

        let view = DerivedGameView::new(&game);
        let filter = ObjectFilter::permanent();
        let filter_ctx = game.filter_context_for(alice, None);

        let ids = view.candidate_ids_for_filter_with_context(&filter, &filter_ctx);
        assert!(
            ids.contains(&creature_id) && ids.contains(&enchantment_id),
            "permanent candidate narrowing should keep both creature and enchantment permanents"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn battlefield_union_candidates_do_not_assume_creature_only() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature_id = game.create_object_from_definition(
            &crate::cards::definitions::grizzly_bears(),
            bob,
            Zone::Battlefield,
        );
        let aura = CardBuilder::new(CardId::from_raw(90_002), "Audit Aura")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .build();
        let aura_id = game.create_object_from_card(&aura, bob, Zone::Battlefield);
        let artifact = CardBuilder::new(CardId::from_raw(90_003), "Audit Relic")
            .card_types(vec![CardType::Artifact])
            .build();
        let artifact_id = game.create_object_from_card(&artifact, bob, Zone::Battlefield);

        let view = DerivedGameView::new(&game);
        let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Creature],
            subtypes: vec![Subtype::Aura],
            type_or_subtype_union: true,
            ..Default::default()
        });
        let filter_ctx = game.filter_context_for(alice, None);

        let ids = view.candidate_ids_for_filter_with_context(&filter, &filter_ctx);
        assert!(
            ids.contains(&creature_id) && ids.contains(&aura_id),
            "creature-or-Aura union should include both creature and Aura permanents"
        );
        assert!(
            ids.contains(&artifact_id),
            "candidate enumeration may stay broad, but it must not drop valid Aura matches"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn simple_mana_analysis_respects_continuous_control_changes() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.phase = crate::game_state::Phase::FirstMain;
        game.turn.step = None;

        let stolen_mountain = game.create_object_from_definition(
            &crate::cards::definitions::basic_mountain(),
            bob,
            Zone::Battlefield,
        );

        let control_effect = ContinuousEffect::new(
            ObjectId::from_raw(9001),
            alice,
            EffectTarget::Specific(stolen_mountain),
            Modification::ChangeController(alice),
        )
        .until(Until::EndOfTurn);
        let view = DerivedGameView::from_effects(&game, vec![control_effect]);
        let potential = crate::decision::compute_potential_mana_with_view(&game, alice, &view);

        assert_eq!(
            potential.red, 1,
            "stolen untapped Mountains should contribute to potential mana"
        );
    }

    #[test]
    fn mana_source_filter_preserves_permission_to_tap_opposing_lands() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let land = CardBuilder::new(CardId::new(), "Their Mountain")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Mountain])
            .build();
        let id = game.create_object_from_card(&land, bob, Zone::Battlefield);
        game.refresh_continuous_state().unwrap();
        let offered = |game: &GameState| {
            DerivedGameView::new(game).simple_battlefield_mana_analysis(alice)
                .mana_ability_indices_for(id).to_vec()
        };
        assert!(offered(&game).is_empty());
        let mut fork = game.clone();
        fork.grant_tap_uncontrolled_lands_for_mana_this_turn(alice, Vec::new());
        assert_eq!(offered(&fork), vec![0]);
        assert!(offered(&game).is_empty());
        fork.turn.turn_number += 1;
        assert!(offered(&fork).is_empty());
    }

    #[test]
    fn simple_mana_analysis_includes_unprinted_intrinsic_basic_land_abilities() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mountain = CardBuilder::new(CardId::from_raw(90_004), "Generated Mountain")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Mountain])
            .build();
        let mountain_id = game.create_object_from_card(&mountain, alice, Zone::Battlefield);
        assert!(
            game.object(mountain_id)
                .expect("generated Mountain")
                .abilities
                .is_empty(),
            "the generated artifact fixture should rely on the intrinsic land-type ability"
        );
        let view = DerivedGameView::new(&game);
        let abilities = view.abilities_rc(mountain_id).expect("derived abilities");
        assert_eq!(abilities.len(), 1);
        assert!(abilities[0].is_mana_ability());

        let potential = crate::decision::compute_potential_mana_with_view(&game, alice, &view);
        assert_eq!(
            potential.red, 1,
            "an unprinted intrinsic Mountain ability should contribute to potential mana"
        );
    }

    #[test]
    fn ability_scan_summary_reuses_only_unrelated_layers_and_tracks_payment_changes() {
        use crate::ability::ProtectionFrom;
        use crate::effect::Until;
        use crate::static_abilities::StaticAbility;
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Recipient")
            .card_types(vec![CardType::Creature])
            .build();
        let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::grant_ability(
                id,
                alice,
                id,
                StaticAbility::protection(ProtectionFrom::Creatures),
                Until::EndOfTurn,
            ));
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::pump(
                id,
                alice,
                id,
                2,
                1,
                Until::EndOfTurn,
            ));
        game.refresh_continuous_state().unwrap();
        let view = DerivedGameView::new(&game);
        assert!(view.payment_modifiers_absent());
        assert!(!view.ability_scan_summary().unwrap().mana_trigger);
        assert_eq!(view.minimum_total_spell_mana_payment(), None);

        let mut fork = game.clone();
        fork.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::grant_ability(
                id,
                alice,
                id,
                StaticAbility::minimum_spell_total_mana(4),
                Until::EndOfTurn,
            ));
        fork.refresh_continuous_state().unwrap();
        let changed = DerivedGameView::new(&fork);
        assert!(changed.ability_scan_summary().is_none());
        assert_eq!(changed.minimum_total_spell_mana_payment(), Some(4));

        let mut printed = game.clone();
        printed
            .object_mut(id)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::minimum_spell_total_mana(3),
            ));
        printed.refresh_continuous_state().unwrap();
        let updated = DerivedGameView::new(&printed);
        assert!(!updated.payment_modifiers_absent());
        assert_eq!(updated.minimum_total_spell_mana_payment(), Some(3));
        assert!(view.payment_modifiers_absent());
    }

    #[test]
    fn mana_inventory_tracks_restricted_taps_and_free_costs_on_forks() {
        use crate::ability::ManaUsageRestriction;
        use crate::cost::TotalCost;
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Mana source")
            .card_types(vec![CardType::Land])
            .build();
        let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let tap = Ability::mana(
            TotalCost::from_cost(crate::costs::Cost::tap()),
            vec![ManaSymbol::Green],
        );
        game.object_mut(id).unwrap().abilities_mut().push(tap);
        game.refresh_continuous_state().unwrap();
        let facts = |game: &GameState| {
            let view = DerivedGameView::new(game);
            let analysis = view.simple_battlefield_mana_analysis(alice);
            assert_eq!(analysis.mana_ability_indices_for(id), &[0]);
            (
                view.ability_scan_summary().unwrap().restricted_mana,
                analysis.stateful_cost,
            )
        };
        assert_eq!(facts(&game), (false, false));
        let mut fork = game.clone();
        let AbilityKind::Activated(active) =
            &mut fork.object_mut(id).unwrap().abilities_mut()[0].kind
        else {
            unreachable!()
        };
        active
            .mana_usage_restrictions
            .push(ManaUsageRestriction::CastSpellMatching {
                filter: ObjectFilter::default(),
                restrict_to_matching_spell: true,
                grant_uncounterable: false,
                enters_with_counters: vec![],
                granted_abilities: vec![],
            });
        fork.tap(id);
        fork.refresh_continuous_state().unwrap();
        assert_eq!(facts(&fork), (true, true));
        // Ability::mana automatically appends a tap. Set the actual price
        // on the existing ability so this case really has no tap component.
        let AbilityKind::Activated(active) =
            &mut fork.object_mut(id).unwrap().abilities_mut()[0].kind
        else {
            unreachable!()
        };
        active.mana_usage_restrictions.clear();
        active.mana_cost = TotalCost::free();
        fork.refresh_continuous_state().unwrap();
        assert_eq!(facts(&fork), (false, true));
        assert_eq!(facts(&game), (false, false));
    }

    #[test]
    fn simple_mana_analysis_rechecks_tap_menus_on_forks() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mountain = CardBuilder::new(CardId::from_raw(90_005), "Generated Mountain")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Mountain])
            .build();
        let id = game.create_object_from_card(&mountain, alice, Zone::Battlefield);
        let offered = |game: &GameState| {
            let view = DerivedGameView::new(game);
            let analysis = view.simple_battlefield_mana_analysis(alice);
            let output = analysis.first_output_for(id).map(|mana| mana.to_vec());
            let actions = crate::decision::compute_legal_actions(game, alice).unwrap();
            let offered = actions.iter().any(|action| matches!(action,
                crate::decision::LegalAction::ActivateManaAbility { source, ability_index: 0 } if *source == id
            ));
            (output, offered)
        };
        let ready = (Some(vec![ManaSymbol::Red]), true);
        assert_eq!(offered(&game), ready);
        let mut fork = game.clone();
        fork.tap(id);
        assert_eq!(offered(&fork), (None, false));
        assert_eq!(offered(&game), ready);
        fork.untap(id);
        assert_eq!(offered(&fork), ready);
        fork.set_current_controller(id, PlayerId::from_index(1)).unwrap();
        assert_eq!(offered(&fork), (None, false));
        assert_eq!(offered(&game), ready);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn spell_target_legality_cache_key_includes_caster() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.create_object_from_definition(
            &crate::cards::definitions::grizzly_bears(),
            alice,
            Zone::Battlefield,
        );

        let effects = vec![Effect::destroy(ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature()
                .you_control()
                .in_zone(Zone::Battlefield),
        )))];
        let view = DerivedGameView::new(&game);

        assert!(
            view.spell_has_legal_targets(&effects, alice, None, None),
            "Alice should have a legal 'you control' target"
        );
        assert!(
            !view.spell_has_legal_targets(&effects, bob, None, None),
            "Bob should not reuse Alice's cached targeting answer"
        );
    }
}
