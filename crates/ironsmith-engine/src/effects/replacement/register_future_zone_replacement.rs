use crate::effect::{EffectOutcome, OutcomeStatus};
use crate::effects::{EffectExecutionCategory, EffectExecutor, ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::replacement::{ReplacementAction, ReplacementEffect};

pub type RegisterFutureZoneReplacementEffect = ironsmith_core::RegisterFutureZoneReplacementEffect;

fn freeze_tagged_filter_context(
    filter: &crate::target::ObjectFilter,
    ctx: &ExecutionContext<'_>,
) -> std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>> {
    let mut frozen = std::collections::HashMap::new();
    for constraint in &filter.tagged_constraints {
        let Some(snapshots) = ctx.get_tagged_all(constraint.tag.as_str()) else {
            continue;
        };
        frozen.insert(constraint.tag.clone(), snapshots.clone());
    }
    frozen
}

crate::effect_defaults!(RegisterFutureZoneReplacementEffect => RegisterFutureZoneReplacementEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectForecast for RegisterFutureZoneReplacementEffect {
    fn primary_execution_category(&self) -> EffectExecutionCategory {
        EffectExecutionCategory::ReplacementRegistration
    }
}

impl EffectExecutor for RegisterFutureZoneReplacementEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if self.mode == crate::effects::ReplacementApplyMode::OneShot
            && self.from_zone == Some(crate::zone::Zone::Stack)
            && self.require_cause_source_match
            && self.filter.zone.is_some_and(|zone| zone != crate::zone::Zone::Stack)
            && self.filter.cast_by == Some(crate::target::PlayerFilter::You)
            && self.filter.tagged_constraints.is_empty()
        {
            game.turn_store.next_cast_zone_replacements.push((ctx.source, ctx.controller, self.clone()));
            return Ok(EffectOutcome::resolved());
        }
        let frozen = freeze_tagged_filter_context(&self.filter, ctx);
        let mut filter = self.filter.clone();
        if self.mode == crate::effects::ReplacementApplyMode::OneShot
            && self.from_zone == Some(crate::zone::Zone::Stack)
        {
            // An already-cast spell is a particular stack object. A returned
            // card cast again is a new spell, while a permission tagged before
            // casting must still be able to follow its card onto the stack.
            for constraint in &mut filter.tagged_constraints {
                if constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && frozen.get(&constraint.tag).is_some_and(|snapshots| {
                        !snapshots.is_empty()
                            && snapshots
                                .iter()
                                .all(|snapshot| snapshot.zone == crate::zone::Zone::Stack)
                    })
                {
                    constraint.relation = crate::filter::TaggedOpbjectRelation::SameObjectId;
                }
            }
        }
        let mut matcher = crate::events::zones::matchers::WouldChangeZoneMatcher::new(
            filter,
            self.from_zone,
            self.to_zone,
        )
        .with_frozen_tagged_objects(frozen);
        // Linked exile of an already cast spell "as it resolves" only
        // replaces the finishing move, never a counter or fizzle.
        if self.mode == crate::effects::ReplacementApplyMode::OneShot
            && self.link_exiled_to_source
            && self.from_zone == Some(crate::zone::Zone::Stack)
            && self.to_zone == Some(crate::zone::Zone::Graveyard)
            && self.replacement_zone == crate::zone::Zone::Exile
            && self.filter.zone == Some(crate::zone::Zone::Stack)
            && !self.filter.tagged_constraints.is_empty()
        {
            matcher.require_resolving_object_match = true;
        }
        if let Some(cause_filter) = self.cause_filter.clone() {
            matcher = matcher.with_cause_filter(cause_filter);
        }
        if self.require_cause_source_match {
            matcher = matcher.requiring_cause_source_match();
        }
        let action =
            if self.link_exiled_to_source && self.replacement_zone == crate::zone::Zone::Exile {
                ReplacementAction::ExileWithSourceLink
            } else {
                ReplacementAction::ChangeDestination(self.replacement_zone)
            };
        let replacement =
            ReplacementEffect::with_matcher(ctx.source, ctx.controller, matcher, action);

        crate::effects::ApplyReplacementEffect {
                effect: replacement,
                mode: self.mode,
            }.execute(game, ctx)?;

        Ok(EffectOutcome::from_status(OutcomeStatus::Succeeded))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::decision::SelectFirstDecisionMaker;
    use crate::effects::{ReplacementApplyMode, execute_effect};
    use crate::ids::{CardId, PlayerId};
    use crate::target::{ChooseSpec, ObjectFilter};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn create_creature(game: &mut GameState, owner: PlayerId, name: &str) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    fn create_spell(game: &mut GameState, owner: PlayerId, name: &str) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Sorcery])
            .build();
        game.create_object_from_card(&card, owner, Zone::Stack)
    }

    fn move_to_graveyard(
        game: &mut GameState,
        ctx: &mut ExecutionContext<'_>,
        object: crate::ids::ObjectId,
    ) {
        execute_effect(
            game,
            &crate::effect::Effect::move_to_zone(
                ChooseSpec::SpecificObject(object),
                Zone::Graveyard,
                false,
            ),
            ctx,
        )
        .expect("zone change should resolve");
    }

    #[test]
    fn until_end_of_turn_future_replacement_is_multi_use_and_expires() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, alice, "Future Replacement Source");
        let first = create_creature(&mut game, alice, "First Creature");
        let second = create_creature(&mut game, alice, "Second Creature");
        let third = create_creature(&mut game, alice, "Third Creature");
        let first_stable = game.object(first).unwrap().stable_id;
        let second_stable = game.object(second).unwrap().stable_id;
        let third_stable = game.object(third).unwrap().stable_id;

        let effect = RegisterFutureZoneReplacementEffect::new(
            ObjectFilter::creature(),
            Some(Zone::Battlefield),
            Some(Zone::Graveyard),
            Zone::Exile,
            ReplacementApplyMode::UntilEndOfTurn,
        );
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        effect
            .execute(&mut game, &mut ctx)
            .expect("future replacement should register");

        move_to_graveyard(&mut game, &mut ctx, first);
        move_to_graveyard(&mut game, &mut ctx, second);
        assert_eq!(
            game.object(game.find_object_by_stable_id(first_stable).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        assert_eq!(
            game.object(game.find_object_by_stable_id(second_stable).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        assert_eq!(game.effect_store.replacement_effects.effects().len(), 1);

        game.effect_store
            .replacement_effects
            .clear_until_end_of_turn_effects();
        move_to_graveyard(&mut game, &mut ctx, third);
        assert_eq!(
            game.object(game.find_object_by_stable_id(third_stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    }

    #[test]
    fn linked_future_replacement_records_every_exiled_object() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, alice, "Linked Replacement Source");
        let first = create_creature(&mut game, alice, "First Linked Creature");
        let second = create_creature(&mut game, alice, "Second Linked Creature");
        let first_stable = game.object(first).unwrap().stable_id;
        let second_stable = game.object(second).unwrap().stable_id;

        let effect = RegisterFutureZoneReplacementEffect::new(
            ObjectFilter::permanent().controlled_by(crate::target::PlayerFilter::You),
            Some(Zone::Battlefield),
            Some(Zone::Graveyard),
            Zone::Exile,
            ReplacementApplyMode::UntilEndOfTurn,
        )
        .linking_exiled_to_source();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        effect
            .execute(&mut game, &mut ctx)
            .expect("linked future replacement should register");

        move_to_graveyard(&mut game, &mut ctx, first);
        move_to_graveyard(&mut game, &mut ctx, second);
        let linked = game.get_exiled_with_source_links(source);
        let first = game.find_object_by_stable_id(first_stable).unwrap();
        let second = game.find_object_by_stable_id(second_stable).unwrap();
        assert!(linked.contains(&first));
        assert!(linked.contains(&second));
        assert!(matches!(
            &game.effect_store.replacement_effects.effects()[0].replacement,
            ReplacementAction::ExileWithSourceLink
        ));
    }

    #[test]
    fn tagged_future_replacement_freezes_the_exact_stack_object() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, alice, "Cast Replacement Source");
        let cast_spell = create_spell(&mut game, alice, "Spell Cast This Way");
        let other_spell = create_spell(&mut game, alice, "Unrelated Spell");
        let cast_stable = game.object(cast_spell).unwrap().stable_id;
        let other_stable = game.object(other_spell).unwrap().stable_id;

        let tag = crate::tag::TagKey::from("cast_this_way");
        let cast_snapshot =
            crate::snapshot::ObjectSnapshot::from_object(game.object(cast_spell).unwrap(), &game);
        let effect = RegisterFutureZoneReplacementEffect::new(
            ObjectFilter::tagged(tag.clone()).in_zone(Zone::Stack),
            Some(Zone::Stack),
            Some(Zone::Graveyard),
            Zone::Exile,
            ReplacementApplyMode::OneShot,
        );
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ctx.set_tagged_objects(tag, vec![cast_snapshot]);
        effect
            .execute(&mut game, &mut ctx)
            .expect("tagged future replacement should register");

        move_to_graveyard(&mut game, &mut ctx, other_spell);
        let other_after = game.find_object_by_stable_id(other_stable).unwrap();
        assert_eq!(game.object(other_after).unwrap().zone, Zone::Graveyard);
        assert_eq!(game.effect_store.replacement_effects.effects().len(), 1);

        move_to_graveyard(&mut game, &mut ctx, cast_spell);
        let cast_after = game.find_object_by_stable_id(cast_stable).unwrap();
        assert_eq!(game.object(cast_after).unwrap().zone, Zone::Exile);
        assert!(game.effect_store.replacement_effects.effects().is_empty());
    }

    #[test]
    fn one_shot_cast_spell_replacement_does_not_follow_a_later_cast() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, alice, "Replacement source");
        let spell = create_spell(&mut game, alice, "Cast spell");
        let tag = crate::tag::TagKey::from("cast_spell");
        let snapshot =
            crate::snapshot::ObjectSnapshot::from_object(game.object(spell).unwrap(), &game);
        let effect = RegisterFutureZoneReplacementEffect::new(
            ObjectFilter::tagged(tag.clone()).in_zone(Zone::Stack),
            Some(Zone::Stack),
            Some(Zone::Graveyard),
            Zone::Exile,
            ReplacementApplyMode::OneShot,
        );
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ctx.set_tagged_objects(tag, vec![snapshot]);
        effect.execute(&mut game, &mut ctx).unwrap();
        let returned = game.move_object_by_effect(spell, Zone::Hand).unwrap();
        let recast = game.move_object_by_effect(returned, Zone::Stack).unwrap();
        let stable = game.object(recast).unwrap().stable_id;
        move_to_graveyard(&mut game, &mut ctx, recast);
        let final_id = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(final_id).unwrap().zone, Zone::Graveyard);
    }

    #[test]
    fn tagged_future_replacement_tracks_stable_identity_through_a_later_cast() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, alice, "Delayed Cast Replacement Source");
        let card = CardBuilder::new(CardId::new(), "Chosen Graveyard Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let graveyard_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let chosen_stable = game.object(graveyard_id).unwrap().stable_id;
        let chosen_snapshot =
            crate::snapshot::ObjectSnapshot::from_object(game.object(graveyard_id).unwrap(), &game);
        let unrelated = create_spell(&mut game, alice, "Unrelated Stack Spell");
        let unrelated_stable = game.object(unrelated).unwrap().stable_id;

        let tag = crate::tag::TagKey::from("chosen_graveyard_card");
        let effect = RegisterFutureZoneReplacementEffect::new(
            ObjectFilter::tagged(tag.clone()).in_zone(Zone::Stack),
            Some(Zone::Stack),
            Some(Zone::Graveyard),
            Zone::Exile,
            ReplacementApplyMode::UntilEndOfTurn,
        );
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ctx.set_tagged_objects(tag, vec![chosen_snapshot]);
        effect
            .execute(&mut game, &mut ctx)
            .expect("delayed tagged replacement should register");

        let stack_id = game
            .move_object_by_effect(graveyard_id, Zone::Stack)
            .expect("chosen card should become a new stack object");
        assert_ne!(graveyard_id, stack_id);

        move_to_graveyard(&mut game, &mut ctx, unrelated);
        let unrelated_after = game.find_object_by_stable_id(unrelated_stable).unwrap();
        assert_eq!(game.object(unrelated_after).unwrap().zone, Zone::Graveyard);

        move_to_graveyard(&mut game, &mut ctx, stack_id);
        let chosen_after = game.find_object_by_stable_id(chosen_stable).unwrap();
        assert_eq!(game.object(chosen_after).unwrap().zone, Zone::Exile);
    }
    #[test]
    fn shared_registration_keeps_all_four_lifetime_modes_and_publishes_once() {
        for mode in [ReplacementApplyMode::OneShot, ReplacementApplyMode::UntilEndOfTurn,
            ReplacementApplyMode::UntilYourNextTurn, ReplacementApplyMode::Resolution] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let player = PlayerId(0);
            let source = game.new_object_id();
            let turn = game.turn.turn_number;
            let mut ctx = ExecutionContext::new_default(source, player);
            RegisterFutureZoneReplacementEffect::new(ObjectFilter::creature(), Some(Zone::Battlefield),
                Some(Zone::Graveyard), Zone::Exile, mode).execute(&mut game, &mut ctx).unwrap();
            let store = &mut game.effect_store.replacement_effects;
            assert_eq!(store.effects().len(), 1);
            assert_eq!(store.one_shot_effects_snapshot().len(), usize::from(mode == ReplacementApplyMode::OneShot));
            assert_eq!(store.until_end_of_turn_effects_snapshot().len(), usize::from(mode == ReplacementApplyMode::UntilEndOfTurn));
            store.clear_one_shot_effects();
            store.clear_until_end_of_turn_effects();
            assert_eq!(store.effects().len(), usize::from(matches!(mode, ReplacementApplyMode::UntilYourNextTurn | ReplacementApplyMode::Resolution)));
            store.expire_at_turn_start(turn + 1, &[PlayerId(1)]);
            assert_eq!(store.effects().len(), usize::from(matches!(mode, ReplacementApplyMode::UntilYourNextTurn | ReplacementApplyMode::Resolution)));
            store.expire_at_turn_start(turn + 2, &[player]);
            assert_eq!(store.effects().len(), usize::from(mode == ReplacementApplyMode::Resolution));
        }
    }

}
