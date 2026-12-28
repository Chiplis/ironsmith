//! Modify power/toughness effect implementation.

use crate::continuous::EffectTarget;
use crate::effect::{Effect, EffectOutcome};
use crate::effects::EffectExecutor;
use crate::effects::continuous::ResolvedPowerToughness;
use crate::effects::{ExecutionContext, ExecutionError, execute_effect};
use crate::effects::helpers::resolve_single_object_for_effect;
use crate::game_state::GameState;
use crate::target::ChooseSpec;
use crate::types::CardType;

/// Effect that modifies a target creature's power and toughness.
///
/// Creates a continuous effect that lasts for the specified duration.
///
/// # Fields
///
/// * `target` - Which creature to modify
/// * `power` - Power modifier (can be negative)
/// * `toughness` - Toughness modifier (can be negative)
///
/// # Example
///
/// ```ignore
/// // Target creature gets +3/+3 until end of turn (Giant Growth)
/// let effect = ModifyPowerToughnessEffect::new(ChooseSpec::creature(), 3, 3, Until::EndOfTurn);
///
/// // Target creature gets -2/-2 until end of turn
/// let effect = ModifyPowerToughnessEffect::new(ChooseSpec::creature(), -2, -2, Until::EndOfTurn);
/// ```
pub type ModifyPowerToughnessEffect = ironsmith_core::ModifyPowerToughnessEffect;

crate::effect_defaults!(ModifyPowerToughnessEffect => ModifyPowerToughnessEffect;
    EffectStructure, CostCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for ModifyPowerToughnessEffect {
    fn scalar_target_resolution_specs(&self) -> Vec<ChooseSpec> {
        self.target.is_target().then(|| self.target.clone()).into_iter().collect()
    }

    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool { self.target == *spec }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }

    fn target_description(&self) -> &'static str {
        "creature"
    }
}

impl crate::effects::PreparedActionCapability for ModifyPowerToughnessEffect {
    fn supports_simultaneous_player_action(&self) -> bool { true }

    fn prepare_simultaneous_player_action(
        &self, game: &GameState, ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        // Freeze each scalar recipient's own contextual quantities before any
        // sibling continuous original can change those characteristics.
        let values = ResolvedPowerToughness::resolve_modifier(Some(&self.target), game, ctx, &self.power, &self.toughness)?;
        let mut apply = values.additive(EffectTarget::AllPermanents, self.duration.clone());
        apply.target_spec = Some(self.target.clone());
        apply.require_creature_target = true;
        apply.prepare_simultaneous_player_action(game, ctx)
    }
}

impl EffectExecutor for ModifyPowerToughnessEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if ctx.target_assignments.iter().any(|assignment| {
            assignment.spec.base() == self.target.base() && assignment.range.len() > 1
        }) {

        let values =
            ResolvedPowerToughness::resolve_modifier(Some(&self.target), game, ctx, &self.power, &self.toughness)?;

        let mut apply = values.additive(EffectTarget::AllPermanents, self.duration.clone());

        apply.target_spec = Some(self.target.clone());
        apply.require_creature_target = true;
        return execute_effect(game, &Effect::new(apply), ctx);
        }

        let values =
            ResolvedPowerToughness::resolve_modifier(Some(&self.target), game, ctx, &self.power, &self.toughness)?;

        let target_id = match resolve_single_object_for_effect(game, ctx, &self.target) {
            Ok(selected) => selected,
            Err(ExecutionError::InvalidTarget)
                if !self.target.is_target()
                    && matches!(self.target.base(), ChooseSpec::Object(_))
                    && ctx.targets.iter().any(|target| {
                        matches!(target, crate::effects::ResolvedTarget::Object(_))
                    }) =>
            {
                return Ok(EffectOutcome::target_invalid());
            }
            Err(error) => return Err(error),
        };

        // Verify the target exists and is a creature
        if game.object(target_id).is_none() {
            return Err(ExecutionError::ObjectNotFound(target_id));
        }

        if !game.current_has_card_type(target_id, CardType::Creature) {
            return Ok(EffectOutcome::target_invalid());
        }

        // Register the continuous effect via the shared primitive.
        let apply = values.additive(EffectTarget::Specific(target_id), self.duration.clone());

        execute_effect(game, &Effect::new(apply), ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::snapshot::ObjectSnapshot;
    use crate::test_prelude::*;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn make_creature_card(
        card_id: u32,
        name: &str,
        power: i32,
        toughness: i32,
    ) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness))
            .build()
    }

    fn create_creature(
        game: &mut GameState,
        name: &str,
        power: i32,
        toughness: i32,
        controller: PlayerId,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name, power, toughness);
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    #[test]
    fn test_pump_creature() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Bear", 2, 2, alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect =
            ModifyPowerToughnessEffect::new(ChooseSpec::creature(), 3, 3, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);

        // Should have added a continuous effect
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            1
        );
    }

    #[test]
    fn test_shrink_creature() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Bear", 2, 2, alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect =
            ModifyPowerToughnessEffect::shrink(ChooseSpec::creature(), 2, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            1
        );
    }

    #[test]
    fn test_pump_source() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Pumping Creature", 2, 2, alice);

        let mut ctx = ExecutionContext::new_default(creature, alice);

        let effect = ModifyPowerToughnessEffect::source(2, 2, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            1
        );
    }

    #[test]
    fn test_pump_variable_amount() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Bear", 2, 2, alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)])
            .with_x(5);

        let effect = ModifyPowerToughnessEffect::new(
            ChooseSpec::creature(),
            Value::X,
            Value::X,
            Until::EndOfTurn,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_pump_non_creature_fails() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create a non-creature artifact
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), "Artifact")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Artifact])
            .build();
        let obj = Object::from_card(id, &card, alice, Zone::Battlefield);
        game.add_object(obj);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(id)]);

        let effect =
            ModifyPowerToughnessEffect::new(ChooseSpec::creature(), 3, 3, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::TargetInvalid);
    }

    #[test]
    fn test_pump_no_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect =
            ModifyPowerToughnessEffect::new(ChooseSpec::creature(), 3, 3, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx);

        assert!(result.is_err());
    }

    #[test]
    fn test_pump_tagged_target_without_ctx_targets() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, "Tagged Bear", 2, 2, alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let snapshot = ObjectSnapshot::from_object(game.object(creature).unwrap(), &game);
        ctx.tag_object("tagged_target", snapshot);

        let effect = ModifyPowerToughnessEffect::new(
            ChooseSpec::Tagged("tagged_target".into()),
            3,
            3,
            Until::EndOfTurn,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            1
        );
    }

    #[test]
    fn test_pump_clone_box() {
        let effect = ModifyPowerToughnessEffect::pump(ChooseSpec::creature(), 3, Until::EndOfTurn);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("ModifyPowerToughnessEffect"));
    }
    #[test]
    fn frozen_resolution_bonus_stays_distinct_from_base_setting_and_counters() {
        let mut game = setup_game();
        let player = PlayerId(0);
        let creature = create_creature(&mut game, "Creature", 2, 2, player);
        let source = game.new_object_id();
        let target = ChooseSpec::SpecificObject(creature);
        let mut ctx = ExecutionContext::new_default(source, player).with_x(3);
        ModifyPowerToughnessEffect::new(target.clone(), Value::X, Value::X, Until::EndOfTurn)
            .execute(&mut game, &mut ctx)
            .unwrap();
        // A newer setting is still below the older additive bonus in layer 7.
        crate::effects::SetBasePowerToughnessEffect::new(target.clone(), 4, 4, Until::EndOfTurn)
            .execute(&mut game, &mut ctx)
            .unwrap();
        let registrations = game.effect_store.continuous_effects.effects_sorted().len();
        crate::effects::PutCountersEffect::new(
            crate::object::CounterType::PlusOnePlusOne,
            1,
            target,
        )
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            registrations
        );
        // Later X changes must not turn the resolving bonus into a live value.
        ctx.x_value = Some(9);
        assert_eq!(game.current_power(creature), Some(8));
        assert_eq!(game.current_toughness(creature), Some(8));
        assert_eq!(
            game.object(creature)
                .unwrap()
                .counters
                .get(&crate::object::CounterType::PlusOnePlusOne),
            Some(&1)
        );
    }

    #[test]
    fn widened_target_packet_registers_one_frozen_modifier_for_both_creatures() {
        let mut game = setup_game(); let alice = PlayerId::from_index(0);
        let left = create_creature(&mut game, "Left", 2, 2, alice);
        let right = create_creature(&mut game, "Right", 3, 3, alice);
        let source = game.new_object_id(); let spec = ChooseSpec::target_creature();
        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![ResolvedTarget::Object(left), ResolvedTarget::Object(right)]);
        ctx.target_assignments = vec![crate::game_state::TargetAssignment { spec: spec.clone(), range: 0..2 }];
        let effect = ModifyPowerToughnessEffect::new(spec, 2, 1, crate::effect::Until::EndOfTurn);
        effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(game.current_power(left), Some(4)); assert_eq!(game.current_power(right), Some(5));
        assert_eq!(game.current_toughness(left), Some(3)); assert_eq!(game.current_toughness(right), Some(4));
    }

    #[test]
    fn widened_scalar_pt_freezes_each_recipients_own_characteristic() {
        let mut game = setup_game(); let alice = PlayerId::from_index(0);
        let left = create_creature(&mut game, "Left", 2, 2, alice);
        let right = create_creature(&mut game, "Right", 3, 3, alice);
        let source = game.new_object_id(); let spec = ChooseSpec::target_creature();
        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![ResolvedTarget::Object(left), ResolvedTarget::Object(right)]);
        ctx.target_assignments = vec![crate::game_state::TargetAssignment { spec: spec.clone(), range: 0..2 }];
        let effect = ModifyPowerToughnessEffect::new(spec.clone(), Value::PowerOf(Box::new(spec)), 0, Until::EndOfTurn);
        execute_effect(&mut game, &Effect::new(effect), &mut ctx).unwrap();
        assert_eq!(game.current_power(left), Some(4));
        assert_eq!(game.current_power(right), Some(6));
    }
}
