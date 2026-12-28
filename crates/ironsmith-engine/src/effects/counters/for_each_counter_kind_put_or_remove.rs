//! For each counter kind on target, choose put or remove one.

use crate::effect::EffectOutcome;
use crate::effects::helpers::resolve_objects_for_effect;
use crate::effects::{EffectExecutor, PreparedActionCapability, PutCountersEffect, RemoveCountersEffect};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::{GameState, Target};
use crate::decisions::context::CounterChoice;
use crate::object::CounterType;
use crate::target::ChooseSpec;

/// For each distinct counter type on the target permanent, choose to either
/// put one counter of that type on it or remove one from it.
#[derive(Debug, Clone, PartialEq)]
pub struct ForEachCounterKindPutOrRemoveEffect {
    pub target: ChooseSpec,
    pub counter_source: Option<ChooseSpec>,
    pub all_kinds: bool,
    pub fixed_counter_type: Option<CounterType>,
    pub optional_action: bool,
    pub alternative_put_counter: Option<CounterType>,
    pub put_only: bool,
    pub choose_target_per_kind: bool,
}

impl ForEachCounterKindPutOrRemoveEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: true,
            fixed_counter_type: None,
            optional_action: false,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn one_kind(target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: false,
            fixed_counter_type: None,
            optional_action: false,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn fixed_counter_type(
        target: ChooseSpec,
        counter_type: CounterType,
        optional_action: bool,
    ) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: false,
            fixed_counter_type: Some(counter_type),
            optional_action,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn put_each_kind_from(counter_source: ChooseSpec, target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: Some(counter_source),
            all_kinds: true,
            fixed_counter_type: None,
            optional_action: false,
            put_only: true,
            alternative_put_counter: None,
            choose_target_per_kind: true,
        }
    }

    fn counter_label(counter_type: CounterType) -> String {
        super::kind_selection::counter_label(counter_type)
    }

    fn put_another_of_selected_kinds_on_players(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        players: &[crate::ids::PlayerId],
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        let mut requests = Vec::new();
        for player_id in players {
            let Some(player) = game.player(*player_id) else {
                continue;
            };
            let mut kinds = player.counter_types_with_counters();
            kinds.sort_by_key(|kind| format!("{kind:?}"));
            if kinds.is_empty() { continue; }
            let kinds = if self.all_kinds { kinds } else {
                let choice = CounterChoice::Put { target: Target::Player(*player_id), kinds: kinds.clone() };
                super::kind_selection::choose_kind(game, ctx, &kinds, Some(choice)).into_iter().collect()
            };
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
            }
            for counter_type in kinds {
                requests.push(
                    crate::events::Event::put_player_counters(
                        *player_id,
                        counter_type,
                        1,
                        ctx.cause.clone(),
                    )
                    .with_provenance(ctx.provenance),
                );
            }
        }
        if requests.is_empty() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::resolved(),
            ));
        }
        let children = super::execute_counter_batch_with_outputs(game, ctx, requests)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
        Ok(crate::effects::CompletedEffectOutputs::from_children(
            children,
            EffectOutcome::aggregate_summing_counts,
        ))
    }
}

crate::effect_defaults!(ForEachCounterKindPutOrRemoveEffect => ForEachCounterKindPutOrRemoveEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for ForEachCounterKindPutOrRemoveEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction(
            game,
            ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                // CR 122.1: players can have counters too. "For each kind of counter
                // on target permanent or player, give that permanent or player
                // another counter of that kind" puts one more of every kind the
                // chosen player has.
                if self.put_only
                    && self.counter_source.is_none()
                    && self.fixed_counter_type.is_none()
                    && self.target.is_target()
                    && matches!(
                        self.target.base(),
                        ChooseSpec::ObjectOrPlayer(..) | ChooseSpec::Player(_)
                    )
                {
                    let players = crate::effects::helpers::matching_player_targets_for_spec(
                        game,
                        &self.target,
                        ctx,
                    );
                    if !players.is_empty() {
                        return self.put_another_of_selected_kinds_on_players(game, ctx, &players);
                    }
                }

                let target_ids = resolve_objects_for_effect(game, ctx, &self.target)?;
                if target_ids.is_empty() {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::resolved(),
                    ));
                }

                let source_ids = if let Some(counter_source) = &self.counter_source {
                    resolve_objects_for_effect(game, ctx, counter_source)?
                } else {
                    target_ids.clone()
                };
                let shared_counter_kinds = super::kind_selection::kinds_on(game, &source_ids);

                let mut outcomes = Vec::new();
                let mut adjustments = Vec::new();
                let target_groups = if self.counter_source.is_some() {
                    vec![target_ids]
                } else {
                    target_ids
                        .into_iter()
                        .map(|target_id| vec![target_id])
                        .collect()
                };
                for target_group in target_groups {
                    let mut counter_kinds = if self.counter_source.is_some() {
                        shared_counter_kinds.clone()
                    } else {
                        super::kind_selection::kinds_on(game, &target_group)
                    };
                    if counter_kinds.is_empty() && self.fixed_counter_type.is_none() {
                        continue;
                    }
                    counter_kinds.sort_by_key(|counter_type| format!("{counter_type:?}"));

                    let selected_kinds = if let Some(counter_type) = self.fixed_counter_type {
                        vec![counter_type]
                    } else if self.all_kinds {
                        counter_kinds
                    } else {
                        let choice = match target_group.as_slice() {
                            &[target] if self.put_only => Some(CounterChoice::Put {
                                target: Target::Object(target), kinds: counter_kinds.clone(),
                            }),
                            &[target] => Some(CounterChoice::PutOrRemove {
                                target, kinds: counter_kinds.clone(),
                            }),
                            _ => None,
                        };
                        let Some(counter_type) =
                            super::kind_selection::choose_kind(game, ctx, &counter_kinds, choice)
                        else {
                            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                                EffectOutcome::count(0),
                            ));
                        };
                        vec![counter_type]
                    };

                    for counter_type in selected_kinds {
                        let target_id = if self.choose_target_per_kind {
                            let candidates = target_group
                                .iter()
                                .copied()
                                .filter(|id| game.object(*id).is_some())
                                .collect::<Vec<_>>();
                            let selected = crate::effects::composition::captured_selection::choose_captured_object(game, ctx, ctx.controller, &candidates,
                                &format!("Choose an object to receive a {} counter", Self::counter_label(counter_type)),
                                crate::effects::composition::captured_selection::CapturedChoicePolicy { prompt_empty: true, ..crate::effects::composition::captured_selection::CapturedChoicePolicy::EXPLICIT_FIRST })?;
                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                                    EffectOutcome::count(0),
                                ));
                            }
                            let Some(target_id) = selected else {
                                continue;
                            };
                            target_id
                        } else {
                            let Some(target_id) = target_group.first().copied() else {
                                continue;
                            };
                            target_id
                        };

                        if self.put_only {
                            outcomes.push(super::kind_selection::put_kind_on_recipients(
                                game,
                                ctx,
                                counter_type,
                                &[target_id],
                                None,
                                false,
                            )?);
                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                                    EffectOutcome::count(0),
                                ));
                            }
                            continue;
                        }

                        let label = Self::counter_label(counter_type);
                        let mut options = vec![
                            (0, format!("Put one {label} counter on it")),
                            (1, self.alternative_put_counter.map(|kind| format!("Put one {} counter on it", Self::counter_label(kind)))
                                .unwrap_or_else(|| format!("Remove one {label} counter from it"))),
                        ];
                        if self.optional_action {
                            options.push((2, if self.alternative_put_counter.is_some() { "Don't put a counter".to_string() } else { format!("Don't add or remove a {label} counter") }));
                        }
                        let Some(choice) = super::kind_selection::choose_binding_for_player(
                            game,
                            ctx,
                            ctx.controller,
                            &format!("Choose for {label} counter"),
                            &options,
                            false,
                            Some(CounterChoice::Adjust {
                                target: target_id,
                                kind: counter_type,
                                alternative: self.alternative_put_counter,
                            }),
                        ) else {
                            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                                EffectOutcome::count(0),
                            ));
                        };

                        if choice == 2 {
                            continue;
                        }

                        let spec = ChooseSpec::SpecificObject(target_id);
                        let proposal = match (choice, self.alternative_put_counter) {
                            (1, None) => RemoveCountersEffect::new(counter_type, 1, spec)
                                .prepare_simultaneous_player_action(game, ctx)?,
                            (1, Some(other)) => PutCountersEffect::new(other, 1, spec)
                                .prepare_simultaneous_player_action(game, ctx)?,
                            _ => PutCountersEffect::new(counter_type, 1, spec)
                                .prepare_simultaneous_player_action(game, ctx)?,
                        };
                        adjustments.push(proposal);
                    }
                }

                // One adjustment instruction (including time travel) chooses
                // for every recipient before any counters change. Prepare
                // replacements in that same world, then commit together.
                if !adjustments.is_empty() {
                    for proposal in &mut adjustments {
                        proposal.prepare_original(game, ctx)?;
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                                EffectOutcome::count(0),
                            ));
                        }
                    }
                    outcomes = crate::effects::composition::execute_simultaneous_originals_with_default_outputs(
                        game, ctx, adjustments.len() > 1, |game, ctx| {
                            let mut originals = Vec::with_capacity(adjustments.len());
                            let mut batch = None;
                            for proposal in adjustments {
                                let mut original = proposal.commit_original_with_outputs(game, ctx)?;
                                if ctx.decision_maker.awaiting_choice() {
                                    return Ok(Vec::new());
                                }
                                super::placement::group_counter_placement_events(
                                    game, ctx, &mut original.outcome.outcome.events, &mut batch,
                                );
                                originals.push(original);
                            }
                            Ok(originals)
                        },
                    )?;
                }

                Ok(crate::effects::CompletedEffectOutputs::from_children(
                    outcomes,
                    EffectOutcome::aggregate_summing_counts,
                ))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::object::Object;
    use crate::snapshot::ObjectSnapshot;
    use crate::types::CardType;
    use crate::zone::Zone;
    use std::collections::HashMap;

    #[test]
    fn alternative_counter_put_freezes_distinct_kinds_and_preserves_declining() {
        struct Pick { index: usize, calls: usize, options: usize }
        impl crate::decision::DecisionMaker for Pick {
            fn decide_options(&mut self, _: &GameState, ctx: &crate::decisions::context::SelectOptionsContext) -> Vec<usize> {
                self.calls += 1;
                assert_eq!(ctx.options.len(), self.options);
                if self.options == 3 { assert!(ctx.options.iter().all(|option| !option.description.contains("Remove"))); }
                vec![self.index]
            }
        }
        for choice in [1, 2] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0);
            let origin = creature(&mut game, "Counter source", alice);
            let duplicate = creature(&mut game, "Duplicate kind source", alice);
            let destination = creature(&mut game, "Counter recipient", alice);
            game.object_mut(origin).unwrap().counters.insert(CounterType::Charge, 4);
            game.object_mut(origin).unwrap().counters.insert(CounterType::Flying, 3);
            game.object_mut(duplicate).unwrap().counters.insert(CounterType::Charge, 7);
            let mut filter = crate::target::ObjectFilter::permanent();
            filter.controller = Some(crate::target::PlayerFilter::You);
            let mut effect = ForEachCounterKindPutOrRemoveEffect::new(ChooseSpec::SpecificObject(destination));
            effect.counter_source = Some(ChooseSpec::All(filter));
            effect.optional_action = true;
            effect.alternative_put_counter = Some(CounterType::PlusOnePlusOne);
            let mut dm = Pick { index: choice, calls: 0, options: 3 };
            let outcome = {
                let mut ctx = ExecutionContext::new(destination, alice, &mut dm);
                effect.execute(&mut game, &mut ctx).unwrap()
            };
            assert_eq!(dm.calls, 2, "new kinds on the recipient cannot extend the captured iteration");
            assert_eq!(game.counter_count(destination, CounterType::PlusOnePlusOne), if choice == 1 { 2 } else { 0 });
            assert_eq!(game.counter_count(origin, CounterType::Charge), 4);
            assert_eq!(game.counter_count(origin, CounterType::Flying), 3);
            assert_eq!(outcome.as_count(), if choice == 1 { Some(2) } else { None }, "declining every action returns the ordinary resolved outcome");
        }
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = creature(&mut game, "Ordinary counter action", alice);
        game.object_mut(source).unwrap().counters.insert(CounterType::Charge, 4);
        game.object_mut(source).unwrap().counters.insert(CounterType::Flying, 3);
        let ordinary = ForEachCounterKindPutOrRemoveEffect::new(ChooseSpec::SpecificObject(source));
        let mut dm = Pick { index: 1, calls: 0, options: 2 };
        {
            let mut ctx = ExecutionContext::new(source, alice, &mut dm);
            ordinary.execute(&mut game, &mut ctx).unwrap();
        }
        assert_eq!(dm.calls, 2);
        assert_eq!(game.counter_count(source, CounterType::Charge), 3);
        assert_eq!(game.counter_count(source, CounterType::Flying), 2);
    }

    fn creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    #[test]
    fn counter_adjustments_share_the_same_pre_choice_state() {
        struct Adjust {
            objects: [ObjectId; 3],
            calls: usize,
        }
        impl crate::decision::DecisionMaker for Adjust {
            fn decide_options(
                &mut self,
                game: &GameState,
                _: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                for id in self.objects {
                    assert_eq!(game.counter_count(id, CounterType::Charge), 2);
                }
                let choice = self.calls;
                self.calls += 1;
                vec![choice]
            }
        }
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let objects = ["First", "Second", "Third"].map(|name| {
            let id = creature(&mut game, name, alice);
            game.add_counters(id, CounterType::Charge, 2).unwrap();
            id
        });
        let effect = ForEachCounterKindPutOrRemoveEffect::fixed_counter_type(
            ChooseSpec::All(crate::filter::ObjectFilter::creature().in_zone(Zone::Battlefield)),
            CounterType::Charge,
            true,
        );
        let mut dm = Adjust { objects, calls: 0 };
        effect.execute(&mut game, &mut ExecutionContext::new(objects[0], alice, &mut dm)).unwrap();
        assert_eq!(dm.calls, 3);
        let mut counts = objects.map(|id| game.counter_count(id, CounterType::Charge));
        counts.sort();
        assert_eq!(counts, [1, 2, 3]);
    }

    #[test]
    fn put_each_kind_from_set_chooses_one_destination_for_every_distinct_kind() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let first_counter_source = creature(&mut game, "First source", alice);
        let second_counter_source = creature(&mut game, "Second source", alice);
        let first_destination = creature(&mut game, "First Fish", alice);
        let second_destination = creature(&mut game, "Second Fish", alice);
        game.add_counters(first_counter_source, CounterType::Charge, 1)
            .expect("source should accept a charge counter");
        game.add_counters(second_counter_source, CounterType::Flying, 1)
            .expect("source should accept a flying counter");

        let snapshots = [first_destination, second_destination]
            .into_iter()
            .map(|object_id| {
                ObjectSnapshot::from_object(game.object(object_id).expect("destination"), &game)
            })
            .collect::<Vec<_>>();
        let target_tag = crate::tag::TagKey::from("created");
        let mut decisions = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut decisions)
            .with_tagged_objects(HashMap::from([(target_tag.clone(), snapshots)]));

        let effect = ForEachCounterKindPutOrRemoveEffect::put_each_kind_from(
            ChooseSpec::All(
                crate::filter::ObjectFilter::creature()
                    .you_control()
                    .in_zone(Zone::Battlefield),
            ),
            ChooseSpec::Tagged(target_tag),
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("counter-kind distribution should resolve");

        assert_eq!(
            game.counter_count(first_destination, CounterType::Charge),
            1
        );
        assert_eq!(
            game.counter_count(first_destination, CounterType::Flying),
            1
        );
        assert_eq!(
            game.counter_count(second_destination, CounterType::Charge),
            0
        );
        assert_eq!(
            game.counter_count(second_destination, CounterType::Flying),
            0
        );
    }
}
