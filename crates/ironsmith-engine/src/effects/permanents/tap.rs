//! Tap effect implementation.

use crate::effect::{EffectOutcome, ObjectSnapshot};
use crate::effects::helpers::ObjectApplyResultPolicy;
use crate::effects::{CostExecutableEffect, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::PermanentTappedEvent;
use crate::game_state::GameState;
use crate::target::ChooseSpec;
use crate::triggers::TriggerEvent;
pub use ironsmith_core::TapEffect;

/// Frozen observation frame shared by effect taps and tap-based costs.
/// Selection/payment constraints belong to the caller; mutation and receipts
/// belong here, including one before-state world for the complete batch.
pub(crate) struct TapAction {
    cost_kind: Option<ironsmith_core::OptionalCostKind>,
    before: std::collections::HashMap<crate::ids::ObjectId, ObjectSnapshot>,
    events: Vec<TriggerEvent>,
    objects: Vec<crate::ids::ObjectId>,
    memory: Vec<ObjectSnapshot>,
    actor: crate::ids::PlayerId,
    provenance: crate::provenance::ProvNodeId,
    attack_declaration: bool,
    /// The ability source whose cost these taps pay.
    cost_source: Option<crate::ids::ObjectId>,
}

impl TapAction {
    /// Attack declarations and payment allocations fix the set of possible
    /// tap recipients up front. Check the whole battlefield in order, but
    /// retain only those recipients' pre-instruction frames.
    pub(crate) fn for_batch(
        game: &GameState,
        actor: crate::ids::PlayerId,
        provenance: crate::provenance::ProvNodeId,
        recipients: impl IntoIterator<Item = crate::ids::ObjectId>,
    ) -> Result<Self, ExecutionError> {
        let recipients: std::collections::HashSet<_> = recipients.into_iter().collect();
        let mut before = std::collections::HashMap::with_capacity(recipients.len());
        for &id in &game.battlefield {
            let Some(object) = game.object(id) else { continue };
            if recipients.contains(&id) {
                before.insert(id, ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game)?);
            } else {
                let effects = game.try_all_continuous_effects_arc()
                    .map_err(ExecutionError::ContinuousDiscovery)?;
                ObjectSnapshot::check_unretained_capture(object, game, &effects)?;
            }
        }
        Ok(Self {
            cost_kind: None,
            before,
            events: Vec::new(),
            objects: Vec::new(),
            memory: Vec::new(),
            actor,
            provenance,
            attack_declaration: false,
            cost_source: None,
        })
    }

    /// A batch that taps only permanents among `objects` needs the before
    /// state of those alone. These instructions check only those recipients.
    pub(crate) fn new_for(
        game: &GameState,
        actor: crate::ids::PlayerId,
        provenance: crate::provenance::ProvNodeId,
        objects: &[crate::ids::ObjectId],
    ) -> Result<Self, ExecutionError> {
        let mut before = std::collections::HashMap::new();
        for &id in objects {
            if before.contains_key(&id) || !game.battlefield.contains(&id) {
                continue;
            }
            if let Some(object) = game.object(id) {
                before.insert(
                    id,
                    ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game)?,
                );
            }
        }
        Ok(Self {
            cost_kind: None,
            before,
            events: Vec::new(),
            objects: Vec::new(),
            memory: Vec::new(),
            actor,
            provenance,
            attack_declaration: false,
            cost_source: None,
        })
    }

    /// Record the ability source whose cost this batch pays.
    pub(crate) fn paying_cost_of(mut self, source: Option<crate::ids::ObjectId>) -> Self {
        self.cost_source = source;
        self
    }

    /// Mark every tap in this batch as an attack-declaration tap (CR 508.1f).
    pub(crate) fn as_attack_declaration(mut self) -> Self {
        self.attack_declaration = true;
        self
    }

    fn with_cost_kind(mut self, cost_kind: Option<ironsmith_core::OptionalCostKind>) -> Self {
        self.cost_kind = cost_kind;
        self
    }

    pub(crate) fn tap(&mut self, game: &mut GameState, id: crate::ids::ObjectId) -> Result<bool, ExecutionError> {
        self.tap_with_event_provenance(game, id, self.provenance)
    }

    /// Payment adapters may retain distinct causal rows for each contribution
    /// while the owner still freezes the complete instruction as one batch.
    pub(crate) fn tap_with_event_provenance(
        &mut self,
        game: &mut GameState,
        id: crate::ids::ObjectId,
        event_provenance: crate::provenance::ProvNodeId,
    ) -> Result<bool, ExecutionError> {
        if game.object(id).is_none() || game.is_tapped(id) {
            return Ok(false);
        }
        let memory = match self.before.get(&id) {
            Some(snapshot) => Some(snapshot.clone()),
            None => ObjectSnapshot::try_from_object_id(game, id)?,
        };
        game.tap(id);
        if !game.is_tapped(id) {
            return Ok(false);
        }
        self.objects.push(id);
        self.memory.extend(memory);
        let mut event = PermanentTappedEvent::new(id);
        event.actor = Some(self.actor);
        event.snapshot = ObjectSnapshot::try_from_object_id(game, id)?;
        event.cost_kind = self.cost_kind.clone();
        event.attack_declaration = self.attack_declaration;
        event.cost_source = self.cost_source;
        self.events.push(TriggerEvent::new_with_provenance(
            event,
            event_provenance,
        ));
        Ok(true)
    }

    pub(crate) fn finish(self, game: &mut GameState) -> Result<EffectOutcome, ExecutionError> {
        Ok(self.finish_with_outputs(game)?.outcome)
    }

    pub(crate) fn finish_with_outputs(
        mut self,
        game: &mut GameState,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        crate::events::other::bind_before_tap_state_snapshots(&mut self.events, &self.before);
        crate::events::other::group_tap_state_events(game, &mut self.events, self.provenance)?;
        let mut sources=game.try_trigger_source_lookback_snapshots()?;
        let mut seen=sources.iter().map(|snapshot|snapshot.object_id).collect::<std::collections::HashSet<_>>();
        // The completed battlefield, through the shared snapshot cache so the
        // control-transition publication that follows reads the same frames.
        let effects = game.try_all_continuous_effects_arc()
            .map_err(ExecutionError::ContinuousDiscovery)?;
        for &id in &game.battlefield {
            if seen.contains(&id) { continue; }
            let Some(object) = game.object(id) else { continue; };
            if self.events.is_empty() {
                ObjectSnapshot::check_unretained_capture(object, game, &effects)?;
                continue;
            }
            let snapshot = game.try_shared_object_snapshot_with_calculated_characteristics_and_effects(object, &effects)?;
            seen.insert(id);
            sources.push(snapshot.as_ref().clone());
        }
        for event in &mut self.events {*event=event.clone().with_lookback_source_snapshots(sources.clone());}
        Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(self.objects.len() as i32)
                .with_events(self.events)
                .with_action_objects(
                    crate::effect::PriorEffectAction::Tapped,
                    Some(self.actor),
                    self.memory.clone(),
                )
                .with_affected_objects(self.objects)
                .with_affected_object_memory(self.memory),
        ))
    }
}

/// CR 614.1/118.11: apply a replacement of "would become tapped" to one tap.
/// Returns true when the tap was replaced (the replacement payload ran and the
/// permanent stays untapped); a modified cost is still a paid cost.
pub(crate) fn replace_tap_event(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    id: crate::ids::ObjectId,
) -> Result<bool, ExecutionError> {
    if game.object(id).is_none() || game.is_tapped(id) {
        return Ok(false);
    }
    let has_tap_replacement = game
        .effect_store
        .replacement_effects
        .effects()
        .iter()
        .any(|effect| {
            effect
                .matcher
                .as_ref()
                .is_some_and(|matcher| matcher.replaces_becoming_tapped())
        });
    if !has_tap_replacement {
        return Ok(false);
    }
    let event = crate::events::Event::new_with_provenance(
        crate::events::TapEvent::new(id),
        ctx.provenance,
    );
    match crate::events::processing::process_trait_event(game, event)? {
        crate::events::processing::TraitEventResult::Replaced {
            context,
            effects,
            source,
            controller,
            ..
        } => {
            crate::effects::replacement::execute_replacement_payload(
                game, ctx, &effects, source, controller, &context, None,
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Retain the same recorded tap payment under the same rollback boundary.
pub(crate) fn tap_cost_objects_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    objects: &[crate::ids::ObjectId],
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    tap_cost_objects_for_kind_with_outputs(game, ctx, objects, None)
}

pub(crate) fn tap_cost_objects_for_kind_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    objects: &[crate::ids::ObjectId],
    cost_kind: Option<ironsmith_core::OptionalCostKind>,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    crate::effects::composition::execute_transaction(
        game,
        ctx,
        || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        |game, ctx| TapCostObjects(objects.to_vec(), cost_kind).execute_child_with_outputs(game, ctx),
    )
}

/// Validated cost sets use the same recorded child boundary as ordinary taps.
/// The complete payment's observations must be staged before any caller builds
/// its Crew, Saddle or Conspire completion from post-payment characteristics.
#[derive(Debug, Clone)]
struct TapCostObjects(Vec<crate::ids::ObjectId>, Option<ironsmith_core::OptionalCostKind>);

crate::effect_defaults!(TapCostObjects => TapCostObjects;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for TapCostObjects {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        commit_tap_cost_objects_for_kind(game, ctx, &self.0, self.1.clone())
    }
}

fn commit_tap_cost_objects_for_kind(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    objects: &[crate::ids::ObjectId],
    cost_kind: Option<ironsmith_core::OptionalCostKind>,
) -> Result<EffectOutcome, ExecutionError> {
    let mut seen = std::collections::HashSet::new();
    if objects
        .iter()
        .any(|id| !seen.insert(*id) || game.object(*id).is_none() || game.is_tapped(*id))
    {
        return Err(ExecutionError::Impossible(
            "Tap cost set is no longer payable".into(),
        ));
    }
    crate::effects::composition::execute_transaction(game, ctx, || EffectOutcome::count(0), |game, ctx| {
        for id in objects {
            if !game.prepare_turn_face_up_before_action(*id, &mut *ctx.decision_maker)? {
                return Ok(EffectOutcome::count(0));
            }
        }
        let mut action = TapAction::new_for(game, ctx.controller, ctx.provenance, objects)?
            .with_cost_kind(cost_kind)
            .paying_cost_of(Some(ctx.source));
        for id in objects {
            if replace_tap_event(game, ctx, *id)? {
                continue;
            }
            if !action.tap(game, *id)? {
                return Err(ExecutionError::Impossible(
                    "Tap cost was not completed".into(),
                ));
            }
        }
        action.finish(game)
    })
}

crate::effect_defaults!(TapEffect => TapEffect;
    EffectStructure, PreparedActionCapability, ManaProductionCapability
);

/// Effect that taps permanents.
///
/// Supports both targeted and non-targeted (all) selection modes.
///
/// # Examples
///
/// ```ignore
/// // Tap target creature (targeted - can fizzle)
/// let effect = TapEffect::target(ChooseSpec::creature());
///
/// // Tap all creatures (non-targeted - cannot fizzle)
/// let effect = TapEffect::all(ObjectFilter::creature());
/// ```
impl crate::effects::TargetingCapability for TapEffect {
    fn supports_additional_target_role(&self,spec:&ChooseSpec)->bool {self.target==*spec}

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.target.is_target() {
            Some(&self.target)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        if self.target.is_target() {
            Some(self.target.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "permanent to tap"
    }
}

impl crate::effects::CostCapability for TapEffect {
    fn cost_choice_bindings(&self) -> crate::effects::CostChoiceBindings {
        crate::effects::CostChoiceBindings::from_spec(&self.target)
    }
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
    fn is_tap_source_cost(&self) -> bool {
        matches!(self.target, ChooseSpec::Source)
    }

    fn cost_description(&self) -> Option<String> {
        if matches!(self.target, ChooseSpec::Source) {
            Some("{T}".to_string())
        } else {
            None
        }
    }
}

impl crate::effects::EffectForecast for TapEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Tapped)
    }
    fn result_action_object_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }
}

impl EffectExecutor for TapEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // "You may have this land enter tapped" (Mariposa Military Base): an
        // entry program tapping its own entering source modifies how that
        // object enters (CR 614.1c, 614.12) rather than tapping an object
        // that is not yet on the battlefield.
        if matches!(self.target, ChooseSpec::Source)
            && ctx.replacement.entry_counter_source == Some(ctx.source)
        {
            ctx.replacement.entry_tapped = true;
            return Ok(EffectOutcome::count(1));
        }
        crate::effects::composition::execute_transaction(game, ctx, || EffectOutcome::count(0), |game, ctx| {
            let actor = self.actor.as_ref()
                .map(|actor| crate::effects::helpers::resolve_player_filter(game, actor, ctx))
                .transpose()?.unwrap_or(ctx.controller);
            let selected = crate::effects::helpers::resolve_objects_for_effect(game, ctx, &self.target);
            // An already identified permanent can leave before "tap it"
            // resolves. Complete the impossible non-targeted instruction
            // with zero taps so its enclosing reference tag can retain
            // the departed subject for later instructions (CR 608.2h).
            if matches!(&selected, Err(ExecutionError::InvalidTarget))
                && !self.target.is_target()
                && ctx.cause.cause_type != crate::events::cause::CauseType::Cost
                && let ChooseSpec::Object(filter) = self.target.base()
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::SameObjectId
                && let Some([subject]) = ctx.get_tagged_all(&constraint.tag).map(Vec::as_slice)
                && game.object(subject.object_id).is_none()
            {
                return Ok(EffectOutcome::count(0));
            }
            let selected = selected?;
            if let Some(name) = &self.named_payment {
                if ctx.cause.cause_type != crate::events::cause::CauseType::Cost
                    || selected.iter().any(|id| !crate::filter::admits_named_tap_payment(game, *id, name)) {
                    return Err(ExecutionError::Impossible("Named tap payment contributor is not eligible".into()));
                }
            }
            for object in &selected {
                if !game.is_tapped(*object)
                    && !game.prepare_turn_face_up_before_action(*object, &mut *ctx.decision_maker)?
                {
                    return Ok(EffectOutcome::count(0));
                }
            }
            if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
            // The original tap batch begins after its mandatory face-up actions.
            let cost_source = (ctx.cause.cause_type == crate::events::cause::CauseType::Cost)
                .then_some(ctx.source);
            let mut action = TapAction::new_for(game, actor, ctx.provenance, &selected)?.paying_cost_of(cost_source);
            let result_policy = if self.target.is_target() && self.target.is_single() && !crate::effects::target_packets::multiple(ctx,&self.target) {
                ObjectApplyResultPolicy::SingleTargetResolvedOrInvalid
            } else { ObjectApplyResultPolicy::CountApplied };
            let apply_result = crate::effects::helpers::apply_to_selected_objects_with_prepared(
                game, ctx, &self.target, result_policy, None, Some(selected.clone()),
                |game, ctx, object| {
                    if self.named_payment.as_deref().is_some_and(|name| !crate::filter::admits_named_tap_payment(game, object, name)) {
                        return Err(ExecutionError::Impossible("Named tap payment contributor changed eligibility".into()));
                    }
                    if replace_tap_event(game, ctx, object)? {
                        return Ok(true);
                    }
                    action.tap(game, object)
                },
            )?;
            if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
            let taps = action.finish(game)?;
            // Completing "tap any number" with zero objects still
            // satisfies "when you do", and the amount remains zero.
            let outcome = if selected.is_empty()
                && matches!(self.target.unhinted(), ChooseSpec::WithCount(spec, count)
                    if matches!(spec.unhinted(), ChooseSpec::Object(_))
                        && count.min == 0 && count.max.is_none() && !count.dynamic_x)
            {
                apply_result.outcome.with_execution_fact(crate::effect::ExecutionFact::Accepted)
            } else {
                apply_result.outcome
            };
            Ok(EffectOutcome::aggregate_with_primary_result(outcome, [taps])
                .with_result_objects(selected))
        })
    }
}

impl CostExecutableEffect for TapEffect {
    fn cost_choice_tap_state(&self) -> Option<bool> {
        Some(true)
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), crate::effects::CostValidationError> {
        let mut ctx = ExecutionContext::new_default(source, controller);
        self.can_execute_as_cost_with_context(game, &mut ctx, crate::costs::PaymentReason::Effect)
    }

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        _reason: crate::costs::PaymentReason,
    ) -> Result<(), crate::effects::CostValidationError> {
        if matches!(self.target, ChooseSpec::Source) {
            return tap_source_is_payable(game, ctx.source);
        }
        // Tapping a chosen permanent does not use its tap symbol.
        if let ChooseSpec::Object(filter) = self.target.base() {
            let required = self.target.count().min;
            let available = crate::effects::helpers::candidate_object_ids_for_filter(game, filter, ctx)
                .into_iter()
                .filter(|&id| !game.is_tapped(id) && !game.is_phased_out(id))
                .filter(|&id| self.named_payment.as_deref().is_none_or(|name| {
                    crate::filter::admits_named_tap_payment(game, id, name)
                }))
                .take(required)
                .count();
            if available < required {
                return Err(crate::effects::CostValidationError::NotEnoughObjects);
            }
        }
        Ok(())
    }
}

pub(crate) fn tap_source_is_payable(
    game: &GameState,
    source: crate::ids::ObjectId,
) -> Result<(), crate::effects::CostValidationError> {
    use crate::effects::CostValidationError;

    // Check if source is already tapped
    if game.is_tapped(source) {
        return Err(CostValidationError::AlreadyTapped);
    }

    // Check summoning sickness for creatures (check the cheap bool before characteristics).
    if game.is_summoning_sick(source)
        && game.object(source).is_some()
        && game.current_is_creature(source)
        && !game.current_has_static_ability_id(
            source,
            crate::static_abilities::StaticAbilityId::Haste,
        )
        && !game.activates_abilities_as_though_haste(source)
    {
        return Err(CostValidationError::SummoningSickness);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::{ChoiceCount, Value};
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::{CounterType, Object};
    use crate::target::{ChooseSpecSurfaceHint, SourceReferenceSurface};
    use crate::test_prelude::*;
    use crate::types::CardType;
    use crate::zone::Zone;

    #[test]
    fn tap_payment_receipts_keep_typed_cost_and_exact_contributor_before_publication() {
        for kind in [None, Some(ironsmith_core::OptionalCostKind::Teamwork), Some(ironsmith_core::OptionalCostKind::Conspire)] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let alice = PlayerId::from_index(0);
            let mut filter = crate::target::ObjectFilter::default(); filter.source = true;
            let ability = crate::ability::Ability::triggered(crate::triggers::Trigger::permanent_tapped_to_pay_cost(filter, ironsmith_core::OptionalCostKind::Teamwork), vec![crate::effect::Effect::gain_life(1)]);
            let definition = crate::CardDefinitionBuilder::new(CardId::new(), "Contributor")
                .card_types(vec![CardType::Creature]).power_toughness(PowerToughness::fixed(2, 2))
                .with_ability(ability).build();
            let first = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
            let second = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
            let mut ctx = ExecutionContext::new_default(second, alice);
            let result = crate::effects::with_per_event_trigger_matching(&mut game, true, |game| {
                let mut result = crate::effects::execute_effect(game, &crate::effect::Effect::new(TapCostObjects(vec![first], kind.clone())), &mut ctx)?;
                // Like CostEffect::pay_with_receipt, the payment owner publishes
                // its final instruction's reported events before the next cost.
                crate::effects::capture_triggers_before_added_program(game, &mut ctx, None, result.events.iter_mut())?;
                Ok::<_, ExecutionError>(result)
            }).unwrap();
            let event = result.events.iter().find(|event| event.downcast::<PermanentTappedEvent>().is_some()).unwrap();
            let receipt = event.downcast::<PermanentTappedEvent>().unwrap();
            assert_eq!(receipt.cost_kind, kind);
            assert_eq!(receipt.permanent, first);
            assert!(receipt.snapshot.is_some()); assert!(receipt.before_snapshot.is_some());
            let mut queue = crate::triggers::TriggerQueue::new();
            crate::game_loop::drain_pending_trigger_events(&mut game, &mut queue);
            assert_eq!(queue.entries.len(), usize::from(kind == Some(ironsmith_core::OptionalCostKind::Teamwork)), "cost identity must be present when the tap is matched");
        }
    }

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn tagged_tap_retains_already_tapped_members_of_a_mixed_selection() {
        let mut game = setup_game();
        let player = PlayerId(0);
        let first = create_creature(&mut game, "Already tapped", player);
        let second = create_creature(&mut game, "Untapped", player);
        game.tap(first);
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(first, player, &mut dm);
        let effect = crate::effect::Effect::new(TapEffect::all(ObjectFilter::creature()))
            .tag("selected");
        let outcome = effect.0.execute(&mut game, &mut ctx).unwrap();
        let mut selected = ctx.get_tagged_all("selected").unwrap().iter()
            .map(|snapshot| snapshot.object_id).collect::<Vec<_>>();
        selected.sort();
        assert_eq!(selected, vec![first, second]);
        assert_eq!(outcome.count_or_zero(), 1);
        assert_eq!(outcome.affected_objects(), Some([second].as_slice()));
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_permanent(
        game: &mut GameState,
        name: &str,
        controller: PlayerId,
        card_types: Vec<CardType>,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(card_types)
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn tangle_wire_dynamic_tap_effect() -> TapEffect {
        let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        filter.controller = Some(PlayerFilter::Active);
        filter.card_types = vec![CardType::Artifact, CardType::Creature, CardType::Land];
        filter.untapped = true;

        let source = ChooseSpec::Source.with_surface_hint(ChooseSpecSurfaceHint::SourceReference(
            SourceReferenceSurface::ThisPermanentType("this artifact".to_string()),
        ));
        TapEffect::with_spec(ChooseSpec::Object(filter).with_count_value(
            ChoiceCount::dynamic_x(),
            Value::CountersOn(Box::new(source), Some(CounterType::Fade)),
        ))
    }

    // === Targeted tap tests ===

    #[test]
    fn test_tap_untapped_creature() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Bear", alice);

        assert!(!game.is_tapped(creature_id));

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert!(game.is_tapped(creature_id));
        assert_eq!(result.affected_objects(), Some([creature_id].as_slice()));
        assert_eq!(
            result.affected_object_memory().map(|memory| memory.len()),
            Some(1)
        );
    }

    #[test]
    fn test_tap_already_tapped_creature() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Bear", alice);
        game.tap(creature_id);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Still resolves even if already tapped
        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert!(game.is_tapped(creature_id));
        assert_eq!(result.affected_objects(), None);
        assert_eq!(result.affected_object_memory(), None);
    }

    #[test]
    fn tap_captures_affected_memory_before_tapped_state_changes_characteristics() {
        use crate::continuous::{EffectTarget, Modification};
        use crate::effect::{Effect, Until};
        use crate::effects::{ApplyContinuousEffect, execute_effect};

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let permanent =
            create_permanent(&mut game, "Conditional Land", alice, vec![CardType::Land]);
        let mut ctx = ExecutionContext::new_default(permanent, alice);
        let conditional_animation = Effect::new(
            ApplyContinuousEffect::new(
                EffectTarget::Specific(permanent),
                Modification::AddCardTypes(vec![CardType::Creature]),
                Until::ThisLeavesTheBattlefield,
            )
            .with_condition(crate::ConditionExpr::SourceIsTapped),
        );
        execute_effect(&mut game, &conditional_animation, &mut ctx)
            .expect("register tapped-state animation");

        assert!(
            game.current_card_types(permanent)
                .is_some_and(|types| !types.contains(&CardType::Creature))
        );

        let result = TapEffect::source()
            .execute(&mut game, &mut ctx)
            .expect("tap source");

        assert!(game.is_tapped(permanent));
        assert!(
            game.current_card_types(permanent)
                .is_some_and(|types| types.contains(&CardType::Creature))
        );
        let memory = result
            .affected_object_memory()
            .and_then(|memory| memory.first())
            .expect("pre-tap affected-object memory");
        assert!(memory.card_types.contains(&CardType::Land));
        assert!(!memory.card_types.contains(&CardType::Creature));
    }

    #[test]
    fn test_tap_nonexistent_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let fake_id = game.new_object_id();

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(fake_id)])
            .with_target_assignments(vec![crate::game_state::TargetAssignment {
                spec: ChooseSpec::target(ChooseSpec::creature()),
                range: 0..1,
            }]);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // For single target, returns Resolved (target existed in ctx.targets)
        // The object just didn't exist in the game
        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_tap_no_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx);

        assert!(result.is_err());
    }

    #[test]
    fn test_tap_get_target_spec() {
        let effect = TapEffect::target(ChooseSpec::creature());
        assert!(effect.get_target_spec().is_some());
    }

    #[test]
    fn test_tap_clone_box() {
        let effect = TapEffect::target(ChooseSpec::creature());
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("TapEffect"));
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_tap_source_cost_allows_summoning_sick_earthbent_land_with_haste() {
        use crate::cards::definitions::basic_mountain;
        use crate::effect::Effect;
        use crate::effects::EarthbendEffect;
        use crate::effects::execute_effect;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let earthbend_source = create_creature(&mut game, "Kyoshi", alice);
        let land_id =
            game.create_object_from_definition(&basic_mountain(), alice, Zone::Battlefield);

        let effect = Effect::new(EarthbendEffect::new(ChooseSpec::SpecificObject(land_id), 8));
        let mut ctx = ExecutionContext::new_default(earthbend_source, alice);
        execute_effect(&mut game, &effect, &mut ctx).expect("earthbend should resolve");
        game.set_summoning_sick(land_id);

        let tap_cost = TapEffect::source();
        assert_eq!(
            CostExecutableEffect::can_execute_as_cost(&tap_cost, &game, land_id, alice),
            Ok(()),
            "earthbend grants haste, so a summoning-sick animated land should still tap for a source cost"
        );
    }

    // === TapAll tests (using TapEffect::all) ===

    #[test]
    fn test_tap_all_creatures() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature1 = create_creature(&mut game, "Bear", alice);
        let creature2 = create_creature(&mut game, "Wolf", alice);
        let creature3 = create_creature(&mut game, "Lion", bob);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::all(ObjectFilter::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(3));
        assert!(game.is_tapped(creature1));
        assert!(game.is_tapped(creature2));
        assert!(game.is_tapped(creature3));
    }

    #[test]
    fn test_tap_all_opponent_creatures() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let alice_creature = create_creature(&mut game, "Bear", alice);
        let bob_creature = create_creature(&mut game, "Wolf", bob);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::all(ObjectFilter::creature().opponent_controls());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert!(!game.is_tapped(alice_creature));
        assert!(game.is_tapped(bob_creature));
    }

    #[test]
    fn test_tap_all_skips_already_tapped() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature1 = create_creature(&mut game, "Bear", alice);
        let creature2 = create_creature(&mut game, "Wolf", alice);
        game.tap(creature1);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::all(ObjectFilter::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Only 1 was actually tapped (the untapped one)
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert!(game.is_tapped(creature1));
        assert!(game.is_tapped(creature2));
        assert_eq!(result.affected_objects(), Some([creature2].as_slice()));
    }

    #[test]
    fn test_tap_all_no_matching_creatures() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // No creatures exist
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::all(ObjectFilter::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
    }

    #[test]
    fn test_tap_all_no_target_spec() {
        let effect = TapEffect::all(ObjectFilter::creature());
        // All effects don't have a target spec
        assert!(effect.get_target_spec().is_none());
    }

    #[test]
    fn tangle_wire_taps_active_players_untapped_permanents_for_each_fade_counter() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = bob;

        let tangle_wire =
            create_permanent(&mut game, "Tangle Wire", alice, vec![CardType::Artifact]);
        game.add_counters(tangle_wire, CounterType::Fade, 2);
        let alice_artifact =
            create_permanent(&mut game, "Alice Relic", alice, vec![CardType::Artifact]);
        let bob_artifact = create_permanent(&mut game, "Bob Relic", bob, vec![CardType::Artifact]);
        let bob_creature = create_creature(&mut game, "Bob Bear", bob);
        let bob_land = create_permanent(&mut game, "Bob Land", bob, vec![CardType::Land]);

        let effect = tangle_wire_dynamic_tap_effect();
        let mut ctx = ExecutionContext::new_default(tangle_wire, alice);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        let bob_tapped = [bob_artifact, bob_creature, bob_land]
            .into_iter()
            .filter(|id| game.is_tapped(*id))
            .count();
        assert_eq!(bob_tapped, 2, "exactly two Bob permanents should be tapped");
        assert!(
            !game.is_tapped(alice_artifact),
            "Tangle Wire should not tap the non-active player's permanent"
        );
    }

    #[test]
    fn tangle_wire_taps_no_permanents_when_it_has_no_fade_counters() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = bob;

        let tangle_wire =
            create_permanent(&mut game, "Tangle Wire", alice, vec![CardType::Artifact]);
        let bob_artifact = create_permanent(&mut game, "Bob Relic", bob, vec![CardType::Artifact]);
        let bob_creature = create_creature(&mut game, "Bob Bear", bob);

        let effect = tangle_wire_dynamic_tap_effect();
        let mut ctx = ExecutionContext::new_default(tangle_wire, alice);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
        assert!(!game.is_tapped(bob_artifact));
        assert!(!game.is_tapped(bob_creature));
    }

    #[test]
    fn tangle_wire_with_no_fade_counters_allows_no_eligible_permanents() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = bob;

        let tangle_wire =
            create_permanent(&mut game, "Tangle Wire", alice, vec![CardType::Artifact]);

        let effect = tangle_wire_dynamic_tap_effect();
        let mut ctx = ExecutionContext::new_default(tangle_wire, alice);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
    }

    #[test]
    fn tangle_wire_taps_available_permanents_when_fade_counters_exceed_choices() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = bob;

        let tangle_wire =
            create_permanent(&mut game, "Tangle Wire", alice, vec![CardType::Artifact]);
        game.add_counters(tangle_wire, CounterType::Fade, 3);
        let alice_artifact =
            create_permanent(&mut game, "Alice Relic", alice, vec![CardType::Artifact]);
        let bob_artifact = create_permanent(&mut game, "Bob Relic", bob, vec![CardType::Artifact]);

        let effect = tangle_wire_dynamic_tap_effect();
        let mut ctx = ExecutionContext::new_default(tangle_wire, alice);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert!(game.is_tapped(bob_artifact));
        assert!(!game.is_tapped(alice_artifact));
    }

    #[test]
    fn test_tap_all_clone_box() {
        let effect = TapEffect::all(ObjectFilter::creature());
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("TapEffect"));
    }

    #[test]
    fn test_tap_returns_event() {
        use crate::events::EventKind;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Bear", alice);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.events.len(), 1);
        assert_eq!(result.events[0].kind(), EventKind::PermanentTapped);
    }

    #[test]
    fn test_tap_all_returns_multiple_events() {
        use crate::events::EventKind;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        create_creature(&mut game, "Bear", alice);
        create_creature(&mut game, "Wolf", alice);
        create_creature(&mut game, "Lion", alice);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = TapEffect::all(ObjectFilter::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.events.len(), 3);
        for event in &result.events {
            assert_eq!(event.kind(), EventKind::PermanentTapped);
        }
    }

    #[test]
    fn test_tap_already_tapped_no_event() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Bear", alice);
        game.tap(creature_id);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = TapEffect::target(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // No event when already tapped
        assert!(result.events.is_empty());
    }
}

#[cfg(test)]
mod checked_snapshot_transaction_tests {
    use super::*;

    #[test]
    fn tap_batch_checks_unselected_permanents_even_without_events() {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let actor = crate::ids::PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Tap batch")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let a = game.create_object_from_card(&card, actor, crate::zone::Zone::Battlefield);
        let b = game.create_object_from_card(&card, actor, crate::zone::Zone::Battlefield);
        let batch = TapAction::for_batch(&game, actor, Default::default(), [a, a]).unwrap();
        assert_eq!(batch.before.len(), 1);
        assert!(batch.before.contains_key(&a));
        let value = crate::effect::Value::SourceChosenNumber { if_unset: Some(0), pair: None };
        game.object_mut(b).unwrap().abilities_mut().push(
            crate::ability::Ability::static_ability(
                crate::static_abilities::StaticAbility::characteristic_defining_pt(value.clone(), value)));
        game.mark_continuous_state_dirty();
        let error = |e| matches!(e, ExecutionError::ContinuousDiscovery(
            crate::static_ability_processor::StaticEffectDiscoveryError::NumericChoiceEvidence { .. }));
        assert!(batch.finish(&mut game).is_err_and(error));
        assert!(TapAction::for_batch(&game, actor, Default::default(), [a]).is_err_and(error));
    }

    #[test]
    fn final_tap_snapshot_failure_restores_native_instruction_without_publishing_events() {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let actor = crate::ids::PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Checked tap witness")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let permanent = game.create_object_from_card(&card, actor, crate::zone::Zone::Battlefield);
        let pending_before = game.effect_store.pending_trigger_events.len();
        let abilities_before = game.object(permanent).unwrap().abilities.len();
        let mut ctx = ExecutionContext::new_default(permanent, actor);
        let result = crate::effects::composition::execute_transaction(
            &mut game, &mut ctx, || EffectOutcome::count(0), |game, ctx| {
                let mut action = TapAction::for_batch(game, actor, ctx.provenance, [permanent])?;
                assert!(action.tap(game, permanent)?);
                // The before-state was complete; a later invalid world must
                // fail final observation capture without escaping the owner.
                // Quantities saturate, so inject missing numeric-choice evidence
                // (a CDA reading a chosen number with no linked pair) instead.
                let value = crate::effect::Value::SourceChosenNumber { if_unset: Some(0), pair: None };
                game.object_mut(permanent).unwrap().abilities_mut().push(
                    crate::ability::Ability::static_ability(
                        crate::static_abilities::StaticAbility::characteristic_defining_pt(
                            value.clone(), value)));
                game.mark_continuous_state_dirty();
                action.finish(game)
            },
        );
        assert!(matches!(result, Err(ExecutionError::ContinuousDiscovery(
            crate::static_ability_processor::StaticEffectDiscoveryError::NumericChoiceEvidence { .. }
        ))), "{result:?}");
        assert!(!game.is_tapped(permanent));
        assert_eq!(game.object(permanent).unwrap().abilities.len(), abilities_before,
            "the injected world is rolled back with the instruction");
        assert_eq!(game.effect_store.pending_trigger_events.len(), pending_before);
    }
}
