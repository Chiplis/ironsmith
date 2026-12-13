//! Gain control effect implementation.
#[cfg(test)]
use crate::events::ControlChangedEvent;

use crate::continuous::{EffectTarget, Modification};
use crate::effect::{Effect, EffectOutcome, Until};
use crate::effects::{ApplyContinuousEffect, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError, execute_effect};
use crate::effects::helpers::resolve_single_object_for_effect;
use crate::game_state::GameState;
use crate::target::ChooseSpec;

/// Effect that gains control of a target permanent.
///
/// Creates a continuous effect that changes the controller of the target.
///
/// # Fields
///
/// * `target` - The permanent to gain control of
/// * `duration` - How long the control change lasts
///
/// # Example
///
/// ```ignore
/// // Gain control of target creature until end of turn
/// let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
///
/// // Gain control of target permanent permanently
/// let effect = GainControlEffect::permanent(ChooseSpec::permanent());
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct GainControlEffect {
    /// The permanent to gain control of.
    pub target: ChooseSpec,
    /// How long the control change lasts.
    pub duration: Until,
}

impl GainControlEffect {
    /// Create a new gain control effect.
    pub fn new(target: ChooseSpec, duration: Until) -> Self {
        Self { target, duration }
    }

    /// Gain control until end of turn.
    pub fn until_end_of_turn(target: ChooseSpec) -> Self {
        Self::new(target, Until::EndOfTurn)
    }

    /// Gain control permanently.
    pub fn permanent(target: ChooseSpec) -> Self {
        Self::new(target, Until::Forever)
    }

    /// Gain control until source leaves the battlefield.
    pub fn while_source_remains(target: ChooseSpec) -> Self {
        Self::new(target, Until::ThisLeavesTheBattlefield)
    }
}

crate::effect_defaults!(GainControlEffect => GainControlEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for GainControlEffect {
    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool { self.target == *spec }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }

    fn target_description(&self) -> &'static str {
        "permanent to gain control of"
    }
}

impl EffectExecutor for GainControlEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if ctx.target_assignments.iter().any(|assignment| {
            assignment.spec.base() == self.target.base() && assignment.range.len() > 1
        }) {

        if !game
            .player(ctx.controller)
            .is_some_and(|player| player.is_in_game())
        {
            return Ok(EffectOutcome::resolved());
        }
        game.establish_control_transition_boundary().map_err(ExecutionError::ContinuousDiscovery)?;
        let pending_start = game.effect_store.pending_trigger_events.len();

        let mut apply = ApplyContinuousEffect::new(
            EffectTarget::AllPermanents,
            Modification::ChangeController(ctx.controller),
            self.duration.clone(),
        );

        apply.target_spec = Some(self.target.clone());
        let mut outcome = execute_effect(game, &Effect::new(apply), ctx)?;
        // The shared derived-state owner only publishes actual transitions,
        // including those induced on other permanents by this control change.
        // Return those same receipts rather than manufacturing a second event.
        outcome.events.extend(game.remove_pending_trigger_events_matching_from(pending_start,
            |event| event.kind() == crate::events::EventKind::ControlChanged));
        return Ok(outcome);
        }

        if !game
            .player(ctx.controller)
            .is_some_and(|player| player.is_in_game())
        {
            return Ok(EffectOutcome::resolved());
        }
        let target_id = resolve_single_object_for_effect(game, ctx, &self.target)?;

        // Verify target is on the battlefield
        let _obj = game
            .object(target_id)
            .ok_or(ExecutionError::ObjectNotFound(target_id))?;
        game.establish_control_transition_boundary().map_err(ExecutionError::ContinuousDiscovery)?;
        let pending_start = game.effect_store.pending_trigger_events.len();

        let apply = ApplyContinuousEffect::new(
            EffectTarget::Specific(target_id),
            Modification::ChangeController(ctx.controller),
            self.duration.clone(),
        );

        let mut outcome = execute_effect(game, &Effect::new(apply), ctx)?;
        // The shared derived-state owner only publishes actual transitions,
        // including those induced on other permanents by this control change.
        // Return those same receipts rather than manufacturing a second event.
        outcome.events.extend(game.remove_pending_trigger_events_matching_from(pending_start,
            |event| event.kind() == crate::events::EventKind::ControlChanged));
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effects::ResolvedTarget;

    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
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

    #[test]
    fn test_gain_control_until_end_of_turn() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature = create_creature(&mut game, "Opponent's Creature", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            1
        );
    }

    #[test]
    fn gain_control_breaks_soulbond_pair() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let paired_a = create_creature(&mut game, "Soulbond A", alice);
        let paired_b = create_creature(&mut game, "Soulbond B", alice);
        game.set_soulbond_pair(paired_a, paired_b);
        assert_eq!(game.soulbond_partner(paired_a), Some(paired_b));

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, bob)
            .with_targets(vec![ResolvedTarget::Object(paired_a)]);

        let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.soulbond_partner(paired_a), None);
        assert_eq!(game.soulbond_partner(paired_b), None);
    }

    #[test]
    fn test_gain_control_permanent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature = create_creature(&mut game, "Stolen Creature", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect = GainControlEffect::permanent(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_gain_control_while_source_remains() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature = create_creature(&mut game, "Target Creature", bob);
        let source = create_creature(&mut game, "Control Source", alice);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect = GainControlEffect::while_source_remains(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_gain_control_target_not_found() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let fake_id = ObjectId(9999);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(fake_id)]);

        let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx);

        assert!(result.is_err());
    }

    #[test]
    fn test_gain_control_clone_box() {
        let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("GainControlEffect"));
    }

    #[test]
    fn test_gain_control_get_target_spec() {
        let effect = GainControlEffect::until_end_of_turn(ChooseSpec::creature());
        assert!(effect.get_target_spec().is_some());
    }
}

#[cfg(test)]
mod false_duration_receipt_tests {
    use super::*;
    #[test]
    fn false_initial_control_duration_emits_no_control_change_and_does_not_break_soulbond() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let a = crate::ids::PlayerId::from_index(0);
        let b = crate::ids::PlayerId::from_index(1);
        let definition =
            crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Control witness")
                .card_types(vec![crate::types::CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .build();
        let source =
            game.create_object_from_definition(&definition, a, crate::zone::Zone::Battlefield);
        let target =
            game.create_object_from_definition(&definition, b, crate::zone::Zone::Battlefield);
        let partner =
            game.create_object_from_definition(&definition, b, crate::zone::Zone::Battlefield);
        game.set_soulbond_pair(target, partner);
        let effect = GainControlEffect::new(
            ChooseSpec::SpecificObject(target),
            Until::ForAsLongAs(ironsmith_core::ContinuousDurationPredicate::ObjectTapped(
                ironsmith_core::ContinuousDurationObject::Source,
            )),
        );
        let outcome = effect
            .execute(&mut game, &mut ExecutionContext::new_default(source, a))
            .unwrap();
        assert_eq!(game.current_controller(target), Some(b));
        assert_eq!(game.soulbond_partner(target), Some(partner));
        assert!(
            !outcome
                .events
                .iter()
                .any(|event| event.downcast::<ControlChangedEvent>().is_some())
        );
    }
}
