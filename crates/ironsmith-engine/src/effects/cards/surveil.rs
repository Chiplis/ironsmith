//! Surveil effect implementation.

use crate::decisions::{SurveilSpec, make_decision};
use crate::effect::{EffectOutcome, Value};
use crate::effects::CompletedEffectOutputs;
use crate::effects::EffectExecutor;
use crate::effects::helpers::{resolve_player_filter, resolve_value};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::{KeywordActionEvent, KeywordActionKind};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::snapshot::ObjectSnapshot;
use crate::tag::{
    SURVEIL_KEPT_ON_TOP_TAG, SURVEIL_PUT_INTO_GRAVEYARD_TAG, SURVEILLED_THIS_TURN_TAG, TagKey,
};
use crate::target::PlayerFilter;
use crate::zone::Zone;
use std::collections::HashMap;

/// Effect that lets a player surveil N cards.
///
/// Per Rule 701.25, look at the top N cards, then put any number into your
/// graveyard and the rest on top of your library in any order.
///
/// # Fields
///
/// * `count` - Number of cards to surveil
/// * `player` - The player who surveils
///
/// # Example
///
/// ```ignore
/// // Surveil 2
/// let effect = SurveilEffect::new(2, PlayerFilter::You);
///
/// // Surveil 1
/// let effect = SurveilEffect::you(1);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SurveilEffect {
    /// Number of cards to surveil.
    pub count: Value,
    /// The player who surveils.
    pub player: PlayerFilter,
}

impl SurveilEffect {
    /// Create a new surveil effect.
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    /// The controller surveils N.
    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

crate::effect_defaults!(SurveilEffect => SurveilEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for SurveilEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction(
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let player_id = resolve_player_filter(game, &self.player, ctx)?;
                let count = resolve_value(game, &self.count, ctx)?.max(0) as usize;

                if count == 0 {
                    return Ok(CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                // CR 614.1a, 616.1: the surveil is proposed before any card is
                // looked at, so "look at an additional two cards each time you
                // surveil" (Enhanced Surveillance) modifies its number.
                // Nothing could replace or modify it: skip the replacement
                // pass (and its state copy) and perform the action directly.
                if !crate::static_abilities::misc::event_amount_replacement::may_have_keyword_action_replacements(game) {
                    return execute_surveil_body(game, ctx, player_id, count);
                }
                crate::effects::composition::execute_keyword_action_with_outputs(
                    game,
                    ctx,
                    crate::events::Event::new_with_provenance(
                        KeywordActionEvent::new(
                            KeywordActionKind::Surveil,
                            player_id,
                            ctx.source,
                            u32::try_from(count).unwrap_or(u32::MAX),
                        ),
                        ctx.provenance,
                    ),
                    crate::effects::composition::KeywordActionOutput::Body,
                    crate::effects::composition::KeywordActionAmount::BodyMagnitude,
                    |game, ctx, action| {
                        execute_surveil_body(game, ctx, action.player, action.amount as usize)
                    },
                )
            },
        )
    }
}

/// Surveil `count` cards for `player_id` once the proposed surveil proceeds.
fn execute_surveil_body(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    player_id: PlayerId,
    count: usize,
) -> Result<CompletedEffectOutputs, ExecutionError> {
    if count == 0 {
        return Ok(CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    }
    // Get the top N cards (they're at the end of the library vec)
    let top_cards_top_to_bottom: Vec<ObjectId> = game
        .player(player_id)
        .map(|p| p.library.iter().rev().take(count).copied().collect())
        .unwrap_or_default();

    if top_cards_top_to_bottom.is_empty() {
        // CR 701.25d: surveilling with an empty library is still a
        // surveil for "whenever you surveil" triggers.
        return crate::effects::composition::complete_keyword_action_with_outputs(
            game,
            ctx,
            CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            KeywordActionEvent::new(
                KeywordActionKind::Surveil,
                player_id,
                ctx.source,
                0,
            ),
        );
    }

    let surveil_count = top_cards_top_to_bottom.len();
    ctx.set_tagged_objects(TagKey::from(SURVEIL_KEPT_ON_TOP_TAG), Vec::new());
    ctx.set_tagged_objects(TagKey::from(SURVEIL_PUT_INTO_GRAVEYARD_TAG), Vec::new());
    let surveilled_snapshots = top_cards_top_to_bottom
        .iter()
        .filter_map(|card_id| {
            game.object(*card_id)
                .map(|object| ObjectSnapshot::from_object(object, game))
        })
        .collect::<Vec<_>>();
    let kept_on_top_snapshots = surveilled_snapshots.clone();

    game.remember_library_group(player_id, player_id, &top_cards_top_to_bottom, false);
    let observation = super::look_at_cards_with_outputs(
        game,
        ctx,
        player_id,
        player_id,
        Zone::Library,
        &top_cards_top_to_bottom,
        format!("Surveil {surveil_count} card(s)"),
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    }

    let spec = SurveilSpec::new(ctx.source, top_cards_top_to_bottom.clone());
    let cards_to_graveyard: Vec<ObjectId> = make_decision(
        game,
        &mut ctx.decision_maker,
        player_id,
        Some(ctx.source),
        spec,
    );
    if ctx.decision_maker.awaiting_choice() {
        return Ok(CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    }

    let kept_on_top_top_to_bottom: Vec<ObjectId> = top_cards_top_to_bottom
        .iter()
        .filter(|c| !cards_to_graveyard.contains(c))
        .copied()
        .collect();
    let ordered_top_cards = super::order_library_cards_top_to_bottom(
        game,
        ctx,
        player_id,
        "Reorder cards to keep on top of your library",
        &kept_on_top_top_to_bottom,
    );
    if ctx.decision_maker.awaiting_choice() {
        return Ok(CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    }

    // Put cards going to graveyard. CR 701.25a + 614.1: this is an
    // ordinary zone change, so "would be put into a graveyard"
    // replacements (Rest in Peace, Leyline of the Void, Dauthi
    // Voidwalker) apply to it, exactly as they do for mill.
    let moves = cards_to_graveyard
        .iter()
        .filter_map(|id| {
            game.object(*id).map(|object| {
                crate::effects::zones::PreparedZoneMove::capture(
                    game,
                    *id,
                    object.zone,
                    Zone::Graveyard,
                    ctx.cause.clone(),
                    None,
                )
            })
        })
        .collect();
    let opened_batch = game.open_simultaneous_action();
    let mut keyword_outputs = None;
    let mut outputs = crate::effects::zones::execute_zone_moves_with_outputs(
        game,
        ctx,
        moves,
        |game, ctx, receipts| {
            // The cards this surveil actually put into a graveyard, as their
            // new graveyard objects (CR 400.7), for "put that card into your
            // hand" follow-ups.
            let put_into_graveyard = receipts
                .iter()
                .filter_map(|(_, receipt)| match &receipt.original {
                    crate::events::processing::EventOutcome::Proceed(change)
                        if change.final_zone == Zone::Graveyard =>
                    {
                        change.new_object_id
                    }
                    _ => None,
                })
                .filter_map(|id| {
                    game.object(id)
                        .map(|object| ObjectSnapshot::from_object(object, game))
                })
                .collect::<Vec<_>>();
            // Record the resulting incarnations. A card kept on top and
            // later milled is a different object from the one surveilled.
            let mut surveilled_snapshots = surveilled_snapshots;
            for moved in &put_into_graveyard {
                if let Some(seen) = surveilled_snapshots.iter_mut()
                    .find(|seen| seen.stable_id == moved.stable_id)
                {
                    *seen = moved.clone();
                }
            }
            ctx.set_tagged_objects(
                TagKey::from(SURVEIL_PUT_INTO_GRAVEYARD_TAG),
                put_into_graveyard,
            );
            super::arrange_library_cards(
                game,
                player_id,
                &ordered_top_cards,
                &[],
                "surveil arranged cards kept on top",
            );
            game.remember_library_group(player_id, player_id, &ordered_top_cards, false);
            game.close_simultaneous_action(opened_batch);
            let mut object_tags = HashMap::new();
            object_tags
                .insert(TagKey::from(SURVEILLED_THIS_TURN_TAG), surveilled_snapshots);
            let keyword =
                crate::effects::composition::complete_keyword_action_with_outputs(
                    game,
                    ctx,
                    CompletedEffectOutputs::aggregate_only(EffectOutcome::count(
                        surveil_count as i32,
                    )),
                    KeywordActionEvent::new(
                        KeywordActionKind::Surveil,
                        player_id,
                        ctx.source,
                        surveil_count as u32,
                    )
                    .with_object_tags(object_tags),
                )?;
            let outcome = EffectOutcome::aggregate_with_primary_result(
                keyword.outcome.clone(),
                [observation.outcome.clone()],
            );
            keyword_outputs = Some(keyword);
            Ok(outcome)
        },
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    }
    outputs.retain_published_children([observation]);
    outputs.retain_published_children(keyword_outputs);
    // "Then for each card you put on top of your library" reads exactly the
    // cards this surveil kept on top.
    let kept_snapshots = surveilled_snapshots_kept(&kept_on_top_snapshots, &kept_on_top_top_to_bottom);
    ctx.set_tagged_objects(TagKey::from(SURVEIL_KEPT_ON_TOP_TAG), kept_snapshots);
    Ok(outputs)
}

fn surveilled_snapshots_kept(
    snapshots: &[ObjectSnapshot],
    kept: &[ObjectId],
) -> Vec<ObjectSnapshot> {
    snapshots
        .iter()
        .filter(|snapshot| kept.contains(&snapshot.object_id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::DecisionMaker;
    use crate::effects::ExecutionContext;
    use crate::filter::ObjectFilterExt as _;
    use crate::ids::CardId;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn add_library_card(game: &mut GameState, owner: PlayerId, name: &str) -> ObjectId {
        let id = game.new_object_id();
        let card = crate::card::CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]]))
            .card_types(vec![CardType::Instant])
            .build();
        let object = Object::from_card(id, &card, owner, Zone::Library);
        game.add_object(object);
        id
    }

    fn library_names_bottom_to_top(game: &GameState, player: PlayerId) -> Vec<String> {
        game.player(player)
            .expect("player should exist")
            .library
            .iter()
            .filter_map(|id| game.object(*id).map(|object| object.name.to_string()))
            .collect()
    }

    fn graveyard_names_top_to_bottom(game: &GameState, player: PlayerId) -> Vec<String> {
        game.player(player)
            .expect("player should exist")
            .graveyard
            .iter()
            .rev()
            .filter_map(|id| game.object(*id).map(|object| object.name.to_string()))
            .collect()
    }

    struct ScriptedSurveilDecisionMaker {
        partition: Vec<ObjectId>,
        top_order: Vec<ObjectId>,
    }

    impl DecisionMaker for ScriptedSurveilDecisionMaker {
        fn decide_partition(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::PartitionContext,
        ) -> Vec<ObjectId> {
            self.partition.clone()
        }

        fn decide_order(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::OrderContext,
        ) -> Vec<ObjectId> {
            if ctx.description.contains("keep on top") {
                return self.top_order.clone();
            }
            ctx.items.iter().map(|(id, _)| *id).collect()
        }
    }

    #[test]
    fn surveil_zero_emits_no_event() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let a = add_library_card(&mut game, alice, "A");
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let outcome = SurveilEffect::you(0)
            .execute(&mut game, &mut ctx)
            .expect("surveil 0 should resolve");

        assert_eq!(outcome.value, crate::effect::OutcomeValue::Count(0));
        assert!(outcome.events.is_empty());
        assert_eq!(
            library_names_bottom_to_top(&game, alice),
            vec!["A".to_string()]
        );
        assert!(game.player(alice).expect("alice").library.contains(&a));
    }

    #[test]
    fn surveil_can_move_selected_cards_to_graveyard_and_reorder_the_rest() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let _a = add_library_card(&mut game, alice, "A");
        let b = add_library_card(&mut game, alice, "B");
        let c = add_library_card(&mut game, alice, "C");
        let d = add_library_card(&mut game, alice, "D");
        let source = game.new_object_id();
        let mut decision_maker = ScriptedSurveilDecisionMaker {
            partition: vec![c],
            top_order: vec![b, d],
        };

        let outcome = {
            let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
            SurveilEffect::you(3)
                .execute(&mut game, &mut ctx)
                .expect("surveil should resolve")
        };

        assert_eq!(outcome.value, crate::effect::OutcomeValue::Count(3));
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(
            library_names_bottom_to_top(&game, alice),
            vec!["A".to_string(), "D".to_string(), "B".to_string()]
        );
        assert_eq!(
            graveyard_names_top_to_bottom(&game, alice),
            vec!["C".to_string()]
        );
    }

    #[test]
    fn surveil_event_marks_all_seen_cards_for_this_turn_filters() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let a = add_library_card(&mut game, alice, "A");
        let b = add_library_card(&mut game, alice, "B");
        let c = add_library_card(&mut game, alice, "C");
        let source = game.new_object_id();
        let mut decision_maker = ScriptedSurveilDecisionMaker {
            partition: vec![c],
            top_order: vec![b],
        };

        let outcome = {
            let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
            SurveilEffect::you(2)
                .execute(&mut game, &mut ctx)
                .expect("surveil should resolve")
        };
        game.turn_store
            .turn_history
            .record_event(&outcome.events[0], None, None);

        let graveyard_card = game
            .player(alice)
            .expect("alice")
            .graveyard
            .last()
            .copied()
            .expect("surveilled card should be in graveyard");
        let graveyard_filter = crate::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Graveyard),
            surveilled_this_turn: true,
            ..Default::default()
        });
        assert!(graveyard_filter.matches(
            game.object(graveyard_card).unwrap(),
            &game.filter_context_for(alice, None),
            &game
        ));

        let library_filter = crate::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Library),
            surveilled_this_turn: true,
            ..Default::default()
        });
        assert!(library_filter.matches(
            game.object(b).unwrap(),
            &game.filter_context_for(alice, None),
            &game
        ));
        assert!(!library_filter.matches(
            game.object(a).unwrap(),
            &game.filter_context_for(alice, None),
            &game
        ));

        game.turn_store.turn_history.clear_for_new_turn();
        assert!(!graveyard_filter.matches(
            game.object(graveyard_card).unwrap(),
            &game.filter_context_for(alice, None),
            &game
        ));
    }

    #[test]
    fn surveil_order_normalization_ignores_invalid_ids_and_keeps_unspecified_cards() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let _a = add_library_card(&mut game, alice, "A");
        let b = add_library_card(&mut game, alice, "B");
        let _c = add_library_card(&mut game, alice, "C");
        let _d = add_library_card(&mut game, alice, "D");
        let bogus = ObjectId::from_raw(999_999);
        let source = game.new_object_id();
        let mut decision_maker = ScriptedSurveilDecisionMaker {
            partition: vec![],
            top_order: vec![b, bogus],
        };

        {
            let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
            SurveilEffect::you(3)
                .execute(&mut game, &mut ctx)
                .expect("surveil should resolve");
        }

        assert_eq!(
            library_names_bottom_to_top(&game, alice),
            vec![
                "A".to_string(),
                "C".to_string(),
                "D".to_string(),
                "B".to_string()
            ]
        );
    }
}
