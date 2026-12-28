//! Mill effect implementation.

use crate::effect::{EffectOutcome, ObjectSnapshot, Value};
use crate::effects::helpers::{resolve_player_filter, resolve_value_wide};


use crate::effects::{
    CompletedEffectOutputs, CostExecutableEffect, EffectExecutor, SimultaneousEffectCommit,
};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::processing::EventOutcome;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::PlayerFilter;
use crate::zone::Zone;

/// Effect that mills cards from a player's library to their graveyard.
///
/// # Fields
///
/// * `count` - How many cards to mill (can be fixed or variable)
/// * `player` - Which player mills
///
/// # Example
///
/// ```ignore
/// // Mill 3 cards
/// let effect = MillEffect::new(3, PlayerFilter::You);
/// ```
pub type MillEffect = ironsmith_core::MillEffect;

crate::effect_defaults!(MillEffect => MillEffect;
    EffectStructure, ManaProductionCapability
);

impl crate::effects::TargetingCapability for MillEffect {
    fn scalar_target_resolution_specs(&self)->Vec<crate::target::ChooseSpec>{
        crate::effects::helpers::scalar_player_target_spec(&self.player).into_iter().collect()
    }

    fn directly_mentions_player_filter(&self, needle: &crate::target::PlayerFilter) -> bool {
        self.player.mentions_player_filter(needle)
    }
}

impl crate::effects::CostCapability for MillEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }

    fn cost_description(&self) -> Option<String> {
        self.cost_description_parts().map(|parts| parts.text())
    }

    fn cost_description_parts(&self) -> Option<crate::effects::CostDescriptionParts> {
        use crate::effects::{CostDescriptionParts, CostVerb};
        if self.player == PlayerFilter::You
            && let Value::Fixed(count) = self.count
        {
            return Some(CostDescriptionParts::new(CostVerb::Mill, if count == 1 {
                "a card".to_string()
            } else {
                format!("{} cards", count)
            }));
        }
        None
    }
}

impl crate::effects::PreparedActionCapability for MillEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(Box::new(prepare_mill(self, game, ctx)?))
    }
}

impl crate::effects::EffectForecast for MillEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Milled)
    }
}

impl EffectExecutor for MillEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
        execute_prepared_mill_with_completion(
            prepare_mill(self, game, ctx)?,
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx, outcome, receipts, draws| {
                let committed = draws.finish(outcome, receipts, ctx);
                crate::effects::composition::complete_standalone_original_with_outputs(game, ctx, committed)
            },
        )
    }
}

/// Freeze every player's count and original top-card identities before any
/// participant commits a simultaneous instruction. Replacement effects may
/// change libraries or the count's inputs while another proposal commits.
#[derive(Debug)]
struct MillProposal {
    player: PlayerId,
    /// The number of cards the instruction asked for, before the library cap
    /// (CR 701.17b); replacements modify this proposed number (CR 616.1).
    requested: u64,
    cards: Vec<(ObjectId, Option<ObjectSnapshot>)>,
}
impl crate::effects::SimultaneousEffectProposal for MillProposal {
    fn commit_original(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<SimultaneousEffectCommit, ExecutionError> {
        execute_prepared_mill(*self, game, ctx, true)
    }
    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        execute_prepared_mill(*self, game, ctx, false).map(|commit| commit.outcome)
    }
}
fn prepare_mill(
    effect: &MillEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<MillProposal, ExecutionError> {
    let player = resolve_player_filter(game, &effect.player, ctx)?;
    let requested = resolve_value_wide(game, &effect.count, ctx)?.max(0) as u64;
    let count =
        requested.min(game.player(player).map_or(0, |player| player.library.len()) as u64) as usize;
    let cards = game
        .player(player)
        .into_iter()
        .flat_map(|player| player.library.iter().rev())
        .filter(|id| !ctx.replacement.entry_reserved_objects.contains(id))
        .take(count)
        .map(|&id| (id, ObjectSnapshot::from_object_id(game, id)))
        .collect();
    Ok(MillProposal {
        player,
        requested,
        cards,
    })
}

/// "If an opponent would mill one or more cards, they mill twice that many
/// cards instead." (Bruvac): propose the mill as a keyword action so amount
/// replacements change its number before any card moves (CR 614.1a, 616.1,
/// 701.17). Returns `None` while a replacement-order choice is pending.
fn apply_mill_amount_replacements(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    mut proposal: MillProposal,
) -> Result<Option<MillProposal>, ExecutionError> {
    use crate::events::processing::{TraitEventResult, process_trait_event_with_execution_context};
    use crate::events::{KeywordActionEvent, KeywordActionKind};
    if proposal.requested == 0
        || !crate::static_abilities::misc::event_amount_replacement::may_have_keyword_action_replacements(game)
    {
        return Ok(Some(proposal));
    }
    let event = crate::events::Event::new_with_provenance(
        KeywordActionEvent::new(
            KeywordActionKind::Mill,
            proposal.player,
            ctx.source,
            u32::try_from(proposal.requested).unwrap_or(u32::MAX),
        ),
        ctx.provenance,
    );
    let amount = match process_trait_event_with_execution_context(game, event, ctx)? {
        TraitEventResult::Proceed(event) | TraitEventResult::Modified(event) => {
            crate::events::downcast_event::<KeywordActionEvent>(event.inner())
                .filter(|action| action.action == KeywordActionKind::Mill)
                .map(|action| u64::from(action.amount))
                .ok_or_else(|| {
                    ExecutionError::InternalError("mill replacement changed action kind".into())
                })?
        }
        TraitEventResult::Prevented => 0,
        TraitEventResult::NeedsChoice { .. } | TraitEventResult::NeedsInteraction { .. } => {
            if ctx.decision_maker.awaiting_choice() {
                return Ok(None);
            }
            return Err(ExecutionError::InternalError(
                "mill proposal suspended without a decision".into(),
            ));
        }
        TraitEventResult::Replaced { .. } | TraitEventResult::Expanded { .. } => {
            return Err(ExecutionError::InternalError(
                "mill proposals only accept amount replacements".into(),
            ));
        }
    };
    if amount == proposal.requested {
        return Ok(Some(proposal));
    }
    // The frozen top cards stay the ones milled; a larger number continues
    // down the library from where the frozen proposal stopped.
    let player = proposal.player;
    let library_len = game.player(player).map_or(0, |player| player.library.len()) as u64;
    let count = amount.min(library_len) as usize;
    if count <= proposal.cards.len() {
        proposal.cards.truncate(count);
    } else {
        let frozen: std::collections::HashSet<ObjectId> =
            proposal.cards.iter().map(|(id, _)| *id).collect();
        let game: &GameState = game;
        let reserved = &ctx.replacement.entry_reserved_objects;
        let additional = game
            .player(player)
            .into_iter()
            .flat_map(|player| player.library.iter().rev())
            .filter(|id| !frozen.contains(id) && !reserved.contains(id))
            .take(count - proposal.cards.len())
            .map(|&id| (id, ObjectSnapshot::from_object_id(game, id)))
            .collect::<Vec<_>>();
        proposal.cards.extend(additional);
    }
    proposal.requested = amount;
    Ok(Some(proposal))
}
fn execute_prepared_mill(
    proposal: MillProposal,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    defer_additions: bool,
) -> Result<SimultaneousEffectCommit, ExecutionError> {
    execute_prepared_mill_with_completion(
        proposal,
        game,
        ctx,
        || SimultaneousEffectCommit::finished(EffectOutcome::count(0)),
        |game, ctx, outcome, receipts, draws| {
            let committed = draws.finish(outcome, receipts, ctx);
            if defer_additions {
                // The enclosing simultaneous owner completes every original
                // before freezing this mill's replacement-created draw tails.
                Ok(committed)
            } else {
                crate::effects::composition::complete_standalone_original_with_outputs(game, ctx, committed)
                    .map(CompletedEffectOutputs::into_outcome)
                    .map(SimultaneousEffectCommit::finished)
            }
        },
    )
}

fn execute_prepared_mill_with_completion<'a, R>(
    proposal: MillProposal,
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    pending: impl Fn() -> R,
    complete: impl FnOnce(
        &mut GameState,
        &mut ExecutionContext<'a>,
        EffectOutcome,
        Vec<(
            ObjectId,
            crate::events::processing::PreparedEventOutcome<
                crate::effects::zones::AppliedZoneChange,
            >,
        )>,
        crate::effects::zones::ZoneInstructionDraws,
    ) -> Result<R, ExecutionError>,
) -> Result<R, ExecutionError> {
    if ctx.decision_maker.awaiting_choice() {
        return Ok(pending());
    }
    crate::effects::composition::execute_transaction(game, ctx, &pending, |game, ctx| {
        let Some(proposal) = apply_mill_amount_replacements(game, ctx, proposal)? else {
            return Ok(pending());
        };
        let player_id = proposal.player;
        let incomplete = (proposal.cards.len() as u64) < proposal.requested;
        let memories = proposal
            .cards
            .iter()
            .filter_map(|(id, snapshot)| snapshot.clone().map(|snapshot| (*id, snapshot)))
            .collect::<std::collections::HashMap<_, _>>();
        let moves = proposal
            .cards
            .into_iter()
            .filter(|(id, _)| {
                game.object(*id)
                    .is_some_and(|object| object.zone == Zone::Library)
                    && game
                        .player(player_id)
                        .is_some_and(|player| player.library.contains(id))
            })
            .map(|(id, snapshot)| {
                crate::effects::zones::PreparedZoneMove::capture(
                    game,
                    id,
                    Zone::Library,
                    Zone::Graveyard,
                    ctx.cause.clone(),
                    snapshot,
                )
            })
            .collect();
        let opened_batch = game.open_simultaneous_action();
        crate::effects::zones::commit_zone_moves_with_completion(
            game,
            ctx,
            moves,
            &pending,
            |game, ctx, receipts| {
                let mut actual_mills = Vec::new();
                let mut milled = Vec::new();
                let mut milled_memory = Vec::new();
                let mut any_prevented = false;
                for (card_id, receipt) in receipts {
                    let card_id = *card_id;
                    let pre_memory = memories.get(&card_id).cloned();
                    match &receipt.original {
                        EventOutcome::Proceed(change) => {
                            if let Some(new_id) = change.new_object_id {
                                actual_mills.push((card_id, new_id, change.final_zone));
                            }
                            if change.final_zone.is_public()
                                && let Some(new_id) = change.new_object_id
                            {
                                milled.push(new_id);
                                if let Some(memory) = pre_memory {
                                    milled_memory.push(memory);
                                }
                            }
                        }
                        EventOutcome::Prevented => {
                            any_prevented = true;
                        }
                        EventOutcome::Replaced | EventOutcome::NotApplicable => {}
                    }
                }
                // This notification belongs to the keyword action, not every library
                // zone change. Public replacements (for example exile) still carry the
                // milled card; hidden replacements reveal no characteristics (701.17c).
                // Capture completed-state characteristics after every member moved.
                if !actual_mills.is_empty() {
                    let batch = game
                        .simultaneous_action_batch()
                        .expect("mill opened an action");
                    for (original_card, card, destination) in actual_mills {
                        let snapshot = game.object(card).filter(|object| destination.is_public() && !game.is_face_down(object.id))
                    .map(|object| crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(object, game));
                        let event = crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::CardMilledEvent {
                                player: player_id,
                                original_card,
                                card,
                                snapshot,
                            },
                            ctx.provenance,
                        )
                        .with_simultaneous_batch(batch);
                        game.queue_trigger_event(ctx.provenance, event);
                    }
                }
                game.close_simultaneous_action(opened_batch);

                let result_memory = milled.iter().filter_map(|id| {
                    game.object(*id).map(|object| {
                        ObjectSnapshot::from_object_with_calculated_characteristics(object, game)
                    })
                }).collect();
                let has_graveyard_arrival = milled.iter()
                    .any(|id| game.object(*id).is_some_and(|o| o.zone == Zone::Graveyard));
                let original_outcome = if !milled.is_empty() {
                    EffectOutcome::with_objects(milled.clone())
                        .with_affected_objects(milled)
                        .with_affected_object_memory(milled_memory)
                        .with_execution_fact(crate::effect::ExecutionFact::ResultObjectMemory(result_memory))
                } else if any_prevented {
                    EffectOutcome::prevented()
                } else {
                    EffectOutcome::count(0)
                };
                // A public replacement such as exile still supplies a
                // milled card, but never an arrival in the graveyard.
                // Publish an explicit empty action where no such arrival
                // occurred to prevent falling back to all affected objects.
                let original_outcome = if has_graveyard_arrival {
                    original_outcome
                } else {
                    original_outcome.with_action_objects(
                        crate::effect::PriorEffectAction::PutIntoGraveyard,
                        Some(player_id),
                        Vec::new(),
                    )
                };
                Ok(if incomplete {
                    original_outcome.with_execution_fact(crate::effect::ExecutionFact::IncompleteMill)
                } else {
                    original_outcome
                })
            },
            complete,
        )
    })
}

impl CostExecutableEffect for MillEffect {
    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), crate::effects::CostValidationError> {
        let player_id = match self.player {
            PlayerFilter::You => controller,
            PlayerFilter::Specific(id) => id,
            _ => controller,
        };
        if matches!(self.count, Value::X) {
            return Err(crate::effects::CostValidationError::Other(
                "dynamic X mill costs are not supported".into(),
            ));
        }
        let ctx = crate::effects::ExecutionContext::new_default(source, controller);
        let count = resolve_value_wide(game, &self.count, &ctx)
            .map_err(|err| crate::effects::CostValidationError::Other(format!("{err:?}")))?
            .max(0) as u64;
        let available = game.player(player_id).map_or(0, |p| p.library.len());
        if (available as u64) >= count {
            Ok(())
        } else {
            Err(crate::effects::CostValidationError::NotEnoughCards)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::effect::Effect;
    use crate::effects::execute_effect;
    use crate::ids::{CardId, PlayerId};
    use crate::tag::TagKey;
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn add_cards_to_library(game: &mut GameState, owner: PlayerId, count: usize) -> Vec<ObjectId> {
        (0..count)
            .map(|idx| {
                let card = CardBuilder::new(
                    CardId::from_raw(20_000 + idx as u32),
                    format!("Library Card {idx}"),
                )
                .card_types(vec![CardType::Instant])
                .build();
                game.create_object_from_card(&card, owner, Zone::Library)
            })
            .collect()
    }

    #[test]
    fn mill_moves_cards_through_zone_change_and_returns_graveyard_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let original_ids = add_cards_to_library(&mut game, alice, 3);
        let original_top_two = vec![original_ids[2], original_ids[1]];
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = MillEffect::you(2);
        let outcome = effect.execute(&mut game, &mut ctx).expect("execute mill");
        let crate::effect::OutcomeValue::Objects(milled_ids) = outcome.value else {
            panic!("expected mill to return moved graveyard objects");
        };

        assert_eq!(milled_ids.len(), 2);
        assert_eq!(game.player(alice).expect("alice").library.len(), 1);
        assert_eq!(game.player(alice).expect("alice").graveyard, milled_ids);
        for original_id in original_top_two {
            assert!(
                game.object(original_id).is_none(),
                "original milled object should not remain after zone change"
            );
        }
    }

    #[test]
    fn tagged_mill_tags_post_move_graveyard_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        add_cards_to_library(&mut game, alice, 1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = Effect::mill(1).tag("milled");
        let outcome = execute_effect(&mut game, &effect, &mut ctx).expect("execute tagged mill");
        let crate::effect::OutcomeValue::Objects(milled_ids) = outcome.value else {
            panic!("expected tagged mill to return milled object ids");
        };

        let tagged = ctx
            .tagged_objects
            .get(&TagKey::from("milled"))
            .expect("milled tag should exist");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].object_id, milled_ids[0]);
        assert_eq!(tagged[0].zone, Zone::Graveyard);
    }

    #[test]
    fn mill_mills_as_many_cards_as_possible() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        add_cards_to_library(&mut game, alice, 1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let outcome = MillEffect::you(3)
            .execute(&mut game, &mut ctx)
            .expect("mill resolves");
        let crate::effect::OutcomeValue::Objects(milled_ids) = outcome.value else {
            panic!("expected mill to return moved object ids");
        };

        assert_eq!(
            milled_ids.len(),
            1,
            "mill should move the only available card"
        );
        assert!(
            game.player(alice)
                .expect("alice should exist")
                .library
                .is_empty(),
            "library should be emptied when milling more cards than are available"
        );
        assert_eq!(
            game.player(alice).expect("alice should exist").graveyard,
            milled_ids,
            "the available top card should end up in the graveyard"
        );
    }

    #[test]
    fn mill_tracks_replaced_public_zone_cards_as_milled() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        add_cards_to_library(&mut game, alice, 1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        execute_effect(
            &mut game,
            &Effect::new(crate::effects::ExileInsteadOfGraveyardEffect::you()),
            &mut ctx,
        )
        .expect("replacement effect should resolve");

        let outcome = execute_effect(&mut game, &Effect::mill(1).tag("milled"), &mut ctx)
            .expect("execute tagged mill");
        let crate::effect::OutcomeValue::Objects(milled_ids) = outcome.value else {
            panic!("expected tagged mill to return milled object ids");
        };

        assert_eq!(
            milled_ids.len(),
            1,
            "replacement mill should still report the moved card"
        );
        let milled_id = milled_ids[0];
        let milled = game
            .object(milled_id)
            .expect("milled card should still exist");
        assert_eq!(
            milled.zone,
            Zone::Exile,
            "replacement should move the milled card to exile"
        );

        let tagged = ctx
            .tagged_objects
            .get(&TagKey::from("milled"))
            .expect("milled tag should exist");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].object_id, milled_id);
        assert_eq!(
            tagged[0].zone,
            Zone::Exile,
            "milled tags should follow the card into a replaced public zone"
        );
    }
}

#[cfg(test)]
mod additional_contract_tests {
    use super::*;
    use crate::effect::Effect;
    use crate::ids::{CardId, PlayerId};
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    struct ObserveOriginalMill {
        alice: PlayerId,
        pause: bool,
        pending: bool,
        questions: usize,
    }
    impl crate::decision::DecisionMaker for ObserveOriginalMill {
        fn decide_boolean(
            &mut self,
            game: &GameState,
            _: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.questions += 1;
            assert_eq!(
                game.player(self.alice).unwrap().graveyard.len(),
                2,
                "the entire original mill precedes its added instructions"
            );
            assert!(game.player(self.alice).unwrap().library.is_empty());
            self.pending = self.pause;
            !self.pause
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }
    fn check_additional_mill(mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = crate::card::CardBuilder::new(CardId::new(), "Mill addition fixture")
            .card_types(vec![crate::types::CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, alice, Zone::Library);
        let top = game.create_object_from_card(&card, alice, Zone::Library);
        let source = game.create_object_from_card(&card, bob, Zone::Battlefield);
        let effects = if mode == 3 {
            vec![Effect::new(crate::effects::PutCountersEffect::new(
                crate::object::CounterType::PlusOnePlusOne,
                1,
                crate::target::ChooseSpec::tagged("it"),
            ))]
        } else if mode == 1 {
            vec![Effect::gain_life(3), Effect::lose_life(Value::X)]
        } else {
            vec![
                Effect::gain_life(3),
                Effect::may(vec![Effect::gain_life(4)]),
            ]
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                source,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    crate::target::ObjectFilter::specific(top),
                    Some(Zone::Library),
                    Some(Zone::Graveyard),
                ),
                ReplacementAction::Additionally(effects),
            ),
        );
        game.take_pending_trigger_events();
        let library = game.player(alice).unwrap().library.clone();
        let before_id = game.next_object_id_counter();
        let parent_tag =
            crate::snapshot::ObjectSnapshot::from_object(game.object(source).unwrap(), &game);
        let mut dm = ObserveOriginalMill {
            alice,
            pause: mode == 2,
            pending: false,
            questions: 0,
        };
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ctx.set_tagged_objects("it", vec![parent_tag.clone()]);
        let result = MillEffect::you(2).execute(&mut game, &mut ctx);
        if mode == 1 {
            assert!(matches!(result, Err(ExecutionError::UnresolvableValue(_))));
        } else {
            let outcome = result.unwrap();
            if mode == 2 {
                assert!(ctx.decision_maker.awaiting_choice());
                assert!(outcome.events.is_empty());
            } else {
                let crate::effect::OutcomeValue::Objects(ids) = &outcome.value else {
                    panic!("original mill summary");
                };
                assert_eq!(ids.len(), 2);
                assert_eq!(
                    outcome
                        .affected_object_memory()
                        .unwrap()
                        .iter()
                        .filter(|memory| memory.zone == Zone::Library)
                        .count(),
                    2,
                    "original pre-mill memory survives alongside any added action memory"
                );
                assert!(game.player(alice).unwrap().library.is_empty());
                if mode == 3 {
                    let arrived = ids[0];
                    assert_eq!(
                        game.object(arrived)
                            .unwrap()
                            .counters
                            .get(&crate::object::CounterType::PlusOnePlusOne),
                        Some(&1)
                    );
                    assert!(
                        !game
                            .object(source)
                            .unwrap()
                            .counters
                            .contains_key(&crate::object::CounterType::PlusOnePlusOne)
                    );
                    assert!(
                        outcome
                            .execution_facts
                            .iter()
                            .filter_map(|fact| match fact {
                                crate::effect::ExecutionFact::AffectedObjectMemory(memory) =>
                                    Some(memory.as_slice()),
                                _ => None,
                            })
                            .flatten()
                            .any(|memory| memory.object_id == arrived
                                && memory.zone == Zone::Graveyard),
                        "the added counter action must retain its own post-move memory"
                    );
                    assert!(
                        !outcome
                            .affected_object_memory()
                            .unwrap_or(&[])
                            .iter()
                            .any(|memory| memory.object_id == arrived
                                && memory.zone == Zone::Graveyard),
                        "auxiliary post-move counter memory is not original movement memory"
                    );
                } else {
                    assert_eq!(game.player(bob).unwrap().life, 27);
                    let gains = outcome
                        .events
                        .iter()
                        .filter_map(|e| e.downcast::<crate::events::LifeGainEvent>())
                        .collect::<Vec<_>>();
                    assert_eq!(
                        gains.iter().map(|e| e.amount).collect::<Vec<_>>(),
                        vec![3, 4]
                    );
                    assert!(gains.iter().all(|e| e.player == bob));
                }
            }
        }
        assert_eq!(ctx.source, source);
        assert_eq!(ctx.controller, alice);
        assert_eq!(
            ctx.get_tagged_all("it").unwrap()[0].object_id,
            parent_tag.object_id
        );
        assert!(ctx.replacement.suppressed_replacement_effects.is_empty());
        drop(ctx);
        assert_eq!(game.player(alice).unwrap().life, 20);
        if mode == 1 || mode == 2 {
            assert_eq!(game.player(alice).unwrap().library, library);
            assert!(game.player(alice).unwrap().graveyard.is_empty());
            assert_eq!(game.player(bob).unwrap().life, 20);
            assert_eq!(game.next_object_id_counter(), before_id);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
        } else {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
        }
        if mode == 2 {
            assert_eq!(dm.questions, 1);
            let mut replay = ObserveOriginalMill {
                alice,
                pause: false,
                pending: false,
                questions: 0,
            };
            let mut ctx = ExecutionContext::new(source, alice, &mut replay);
            let outcome = MillEffect::you(2).execute(&mut game, &mut ctx).unwrap();
            assert!(!ctx.decision_maker.awaiting_choice());
            drop(ctx);
            assert_eq!(replay.questions, 1);
            assert_eq!(game.player(bob).unwrap().life, 27);
            let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
                panic!("replayed original mill summary");
            };
            assert_eq!(ids.len(), 2);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
            assert_eq!(
                outcome
                    .events
                    .iter()
                    .filter_map(|e| e.downcast::<crate::events::LifeGainEvent>())
                    .map(|e| e.amount)
                    .collect::<Vec<_>>(),
                vec![3, 4]
            );
        }
    }
    #[test]
    fn additional_mill_runs_after_original_batch_and_keeps_primary_objects() {
        check_additional_mill(0);
    }
    #[test]
    fn additional_mill_error_restores_entire_batch_and_program_prefix() {
        check_additional_mill(1);
    }
    #[test]
    fn additional_mill_pending_restores_then_replays_once() {
        check_additional_mill(2);
    }
    #[test]
    fn additional_mill_binds_arriving_card_and_keeps_counter_facts() {
        check_additional_mill(3);
    }
}

#[cfg(test)]
mod replacement_subject_contract_tests {
    use super::*;

    #[test]
    fn a_replacement_mill_supplies_every_tagged_card_to_the_following_action() {
        use crate::cards::builders::CardDefinitionBuilder;
        use crate::events::zones::matchers::WouldChangeZoneMatcher;
        use crate::replacement::{ReplacementAction, ReplacementEffect};
        use crate::{CardId, CardType, Effect, ObjectFilter, ChooseSpec};
        for player in [PlayerId::from_index(0), PlayerId::from_index(1)] {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let card = CardDefinitionBuilder::new(CardId::new(), "Replacement mill subject")
                .card_types(vec![CardType::Artifact]).build();
            let source = game.create_object_from_definition(&card, player, Zone::Battlefield);
            for _ in 0..3 { game.create_object_from_definition(&card, player, Zone::Library); }
            game.effect_store.replacement_effects.add_one_shot_effect(ReplacementEffect::with_matcher(
                source, player,
                WouldChangeZoneMatcher::new(ObjectFilter::default(), Some(Zone::Library), Some(Zone::Graveyard)),
                ReplacementAction::Instead(vec![Effect::new(MillEffect::new(2, PlayerFilter::Specific(player)))]),
            ));
            let mut ctx = ExecutionContext::new_default(source, player);
            let outcome = crate::effects::execute_effect(&mut game, &Effect::mill(1).tag("milled"), &mut ctx).unwrap();
            assert_eq!(outcome.output_objects().len(), 2);
            let cards = ctx.get_tagged_all(&crate::tag::TagKey::from("milled")).unwrap();
            assert_eq!(cards.len(), 2);
            assert!(cards.iter().all(|card| card.zone == Zone::Graveyard));
            crate::effects::execute_effect(&mut game, &Effect::new(crate::effects::MoveToZoneEffect::new(
                ChooseSpec::tagged("milled"), Zone::Exile, false,
            )), &mut ctx).unwrap();
            assert!(game.player(player).unwrap().graveyard.is_empty());
            assert_eq!(game.exile.len(), 2);
            assert_eq!(game.player(player).unwrap().library.len(), 1);
            game.validate_zone_consistency().unwrap();
        }
    }

    #[test]
    fn simultaneous_replacement_mills_keep_each_players_followup_local() {
        use crate::cards::builders::CardDefinitionBuilder;
        use crate::events::zones::matchers::WouldChangeZoneMatcher;
        use crate::replacement::{ReplacementAction, ReplacementEffect};
        use crate::{CardId, CardType, Effect, ObjectFilter, ChooseSpec};
        for sequential in [false, true] {
            let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            let card = CardDefinitionBuilder::new(CardId::new(), "Mill participant")
                .card_types(vec![CardType::Artifact]).build();
            let source = game.create_object_from_definition(&card, PlayerId::from_index(0), Zone::Battlefield);
            for index in 0..3 {
                let player = PlayerId::from_index(index);
                for _ in 0..5 { game.create_object_from_definition(&card, player, Zone::Library); }
                game.effect_store.replacement_effects.add_one_shot_effect(ReplacementEffect::with_matcher(
                    source, player,
                    WouldChangeZoneMatcher::new(ObjectFilter::default().owned_by(PlayerFilter::Specific(player)), Some(Zone::Library), Some(Zone::Graveyard)),
                    ReplacementAction::Instead(vec![Effect::new(MillEffect::new(i32::from(index) + 1, PlayerFilter::Specific(player)))]),
                ));
            }
            let mut each = crate::effects::ForPlayersEffect::new(PlayerFilter::Any, vec![
                Effect::new(MillEffect::new(1, PlayerFilter::IteratedPlayer)).tag("milled"),
                Effect::gain_life_player(Value::TaggedSnapshotCount {
                    tag: "milled".into(), filter: ObjectFilter::default(),
                }, ChooseSpec::Player(PlayerFilter::IteratedPlayer)),
                Effect::new(crate::effects::MoveToZoneEffect::new(ChooseSpec::tagged("milled"), Zone::Exile, false)),
            ]);
            each.sequential = sequential;
            let mut ctx = ExecutionContext::new_default(source, PlayerId::from_index(0));
            crate::effects::execute_effect(&mut game, &Effect::new(each), &mut ctx).unwrap();
            for index in 0..3 {
                let player = PlayerId::from_index(index);
                assert_eq!(game.player(player).unwrap().life, 21 + i32::from(index), "participant={index}, sequential={sequential}");
                assert_eq!(game.player(player).unwrap().library.len(), 4 - usize::from(index));
                assert!(game.player(player).unwrap().graveyard.is_empty());
                assert_eq!(game.exile.iter().filter(|id| game.object(**id).unwrap().owner == player).count(), usize::from(index) + 1);
            }
            game.validate_zone_consistency().unwrap();
        }
    }

}
