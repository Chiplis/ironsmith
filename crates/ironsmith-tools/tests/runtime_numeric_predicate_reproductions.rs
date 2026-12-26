//! Boundary probes prompted by numeric conditions missing from scalar wire fields.
//! Some numbers are correctly encoded in strings or named static abilities.
use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::decision::{
    GameProgress, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, advance_priority_with_dm, apply_decision_context_with_dm,
    apply_priority_response_with_dm, generate_and_queue_step_triggers, resolve_stack_entry_with,
};
use ironsmith::triggers::TriggerQueue;
use ironsmith::{CardDefinition, CardId, CardType, GameState, PlayerId, Zone};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

fn setup() -> GameState {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.turn_number = 3;
    game.turn.active_player = PlayerId(0);
    game.turn.priority_player = Some(PlayerId(0));
    game.turn.phase = ironsmith::Phase::FirstMain;
    game.turn.step = None;
    game
}
fn filler(kind: CardType) -> CardDefinition {
    let builder = CardDefinitionBuilder::new(CardId::new(), "Numeric boundary fixture")
        .card_types(vec![kind]);
    if kind == CardType::Creature {
        builder
            .power_toughness(ironsmith::PowerToughness::fixed(2, 3))
            .build()
    } else {
        builder.build()
    }
}
fn finish(game: &mut GameState, queue: &mut TriggerQueue) -> Result<(), String> {
    let mut dm = SelectFirstDecisionMaker;
    for _ in 0..24 {
        advance_priority_with_dm(game, queue, &mut dm).map_err(|e| e.to_string())?;
        if game.stack.is_empty() {
            return Ok(());
        }
        resolve_stack_entry_with(game, &mut dm).map_err(|e| e.to_string())?.expect_complete();
    }
    Err("resolution budget".into())
}
fn upkeep(game: &mut GameState, player: PlayerId) -> Result<(), String> {
    // Seed a reachable start-of-upkeep board; ETB and linked-face transitions are separate coverage.
    game.effect_store.pending_trigger_events.clear();
    game.turn.phase = ironsmith::Phase::Beginning;
    game.turn.step = Some(ironsmith::Step::Upkeep);
    game.turn.active_player = player;
    game.turn.priority_player = Some(player);
    let mut queue = TriggerQueue::new();
    generate_and_queue_step_triggers(game, &mut queue);
    finish(game, &mut queue)
}
fn shadowborn(
    def: &CardDefinition,
    creatures: usize,
    noncreatures: usize,
    your_upkeep: bool,
) -> Value {
    let mut game = setup();
    game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    game.create_object_from_definition(&filler(CardType::Creature), PlayerId(0), Zone::Battlefield);
    for _ in 0..creatures {
        game.create_object_from_definition(
            &filler(CardType::Creature),
            PlayerId(0),
            Zone::Graveyard,
        );
    }
    for _ in 0..noncreatures {
        game.create_object_from_definition(
            &filler(CardType::Instant),
            PlayerId(0),
            Zone::Graveyard,
        );
    }
    let error = upkeep(&mut game, PlayerId(if your_upkeep { 0 } else { 1 })).err();
    json!({"resolution_error":error,"remaining_creatures":game.battlefield.len()})
}
fn stabwhisker(def: &CardDefinition, hand: usize, your_upkeep: bool) -> Value {
    let mut game = setup();
    game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    for _ in 0..hand {
        game.create_object_from_definition(&filler(CardType::Instant), PlayerId(1), Zone::Hand);
    }
    let error = upkeep(&mut game, PlayerId(if your_upkeep { 0 } else { 1 })).err();
    json!({"resolution_error":error,"alice_life":game.player(PlayerId(0)).unwrap().life,"bob_life":game.player(PlayerId(1)).unwrap().life})
}
fn magus(def: &CardDefinition, hand: usize) -> Result<Value, String> {
    let mut game = setup();
    let source = game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    game.remove_summoning_sickness(source);
    for _ in 0..hand {
        game.create_object_from_definition(&filler(CardType::Instant), PlayerId(0), Zone::Hand);
    }
    for _ in 0..3 {
        game.create_object_from_definition(&filler(CardType::Instant), PlayerId(0), Zone::Library);
    }
    let action = compute_legal_actions(&game, PlayerId(0)).expect("fixture has complete replacement state")
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source:id,..} if *id==source));
    let legal = action.is_some();
    let mut error = None;
    if let Some(action) = action {
        let mut queue = TriggerQueue::new();
        let mut state = PriorityLoopState::new(game.players_in_game());
        let mut dm = SelectFirstDecisionMaker;
        let mut progress = apply_priority_response_with_dm(
            &mut game,
            &mut queue,
            &mut state,
            &PriorityResponse::PriorityAction(action),
            &mut dm,
        )
        .map_err(|e| e.to_string())?;
        for _ in 0..16 {
            if state.pending_activation.is_none() && !game.stack.is_empty() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                return Err(format!("activation stalled:{progress:?}"));
            };
            progress =
                apply_decision_context_with_dm(&mut game, &mut queue, &mut state, &ctx, &mut dm)
                    .map_err(|e| e.to_string())?;
        }
        if game.stack.is_empty() {
            return Err("activation failed to reach stack".into());
        }
        error = finish(&mut game, &mut queue).err();
    }
    Ok(
        json!({"resolution_error":error,"draw_ability_legal":legal,"hand_size":game.player(PlayerId(0)).unwrap().hand.len(),"source_tapped":game.is_tapped(source)}),
    )
}
fn winter(def: &CardDefinition, count: usize) -> Value {
    let mut game = setup();
    game.create_object_from_definition(def, PlayerId(0), Zone::Battlefield);
    for kind in [
        CardType::Creature,
        CardType::Artifact,
        CardType::Land,
        CardType::Instant,
        CardType::Sorcery,
        CardType::Enchantment,
        CardType::Planeswalker,
        CardType::Battle,
    ]
    .into_iter()
    .take(count)
    {
        game.create_object_from_definition(&filler(kind), PlayerId(0), Zone::Graveyard);
    }
    game.update_cant_effects();
    json!({"resolution_error":null,"alice_max_hand":game.player(PlayerId(0)).unwrap().max_hand_size,"bob_max_hand":game.player(PlayerId(1)).unwrap().max_hand_size})
}
fn record(
    rows: &mut Vec<Value>,
    card: &str,
    scenario: Value,
    expected: Value,
    result: Result<Value, String>,
) {
    let (status, actual) = match result {
        Ok(actual) => (
            if actual == expected {
                "expected_result_observed"
            } else if !actual["resolution_error"].is_null() {
                "resolution_failed"
            } else {
                "semantic_mismatch"
            },
            actual,
        ),
        Err(error) => ("fixture_or_announcement_error", json!({"error":error})),
    };
    rows.push(json!({"card":card,"scenario":scenario,"expected":expected,"actual":actual,"status":status}));
}
fn hash(path: &std::path::Path) -> String {
    Sha256::digest(std::fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
