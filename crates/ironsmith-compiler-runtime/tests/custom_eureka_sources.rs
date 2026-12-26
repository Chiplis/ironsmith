//! Full raw Eureka family and source-defined token choices, without runtime name dispatch.
#[path = "custom_final_next_wave_support.rs"]
mod source;
use ironsmith::decision::{
    DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::decisions::context::{BooleanContext, SelectOptionsContext};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm,
};
use ironsmith::{CardDefinition, GameProgress, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-eureka-complete.json"
    ))
    .unwrap()
}
fn definitions(key: &str) -> Vec<CardDefinition> {
    let data = fixture();
    let card = data["mechanics"][0]["representative_cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["source_card_key"] == key)
        .unwrap();
    assert!(
        card["executable_text"].is_string(),
        "parent must materialize the complete source fixture first: {key}"
    );
    source::definitions(card).map(Vec::from)
        .unwrap_or_else(|error| panic!("strict complete source {key}: {error}"))
}
struct Choices {
    mode: usize,
    mode_choices: usize,
    pay: bool,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.pay
    }
    fn decide_targets(
        &mut self,
        game: &GameState,
        context: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<ironsmith::Target> {
        if !context.requirements.is_empty()
            && context.requirements.iter().all(|requirement| {
                requirement
                    .legal_targets
                    .contains(&ironsmith::Target::Player(B))
            })
        {
            vec![ironsmith::Target::Player(B)]
        } else {
            SelectFirstDecisionMaker.decide_targets(game, context)
        }
    }
    fn decide_options(&mut self, game: &GameState, context: &SelectOptionsContext) -> Vec<usize> {
        if context.options.len() == 3
            && context
                .options
                .iter()
                .all(|option| option.description.to_ascii_lowercase().contains("create"))
        {
            self.mode_choices += 1;
            return vec![context.options[self.mode].index];
        }
        SelectFirstDecisionMaker.decide_options(game, context)
    }
}
fn game() -> GameState {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game.turn.step = None;
    game
}
fn research(game: &GameState) -> u32 {
    game.player(A)
        .unwrap()
        .counter_count(ironsmith::CounterType::Named("research".into()))
}
fn set_research(game: &mut GameState, count: u32) {
    game.player_mut(A)
        .unwrap()
        .other_counters
        .insert(ironsmith::CounterType::Named("research".into()), count);
}
fn put(game: &mut GameState, dm: &mut Choices) {
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
}
fn event(game: &mut GameState, dm: &mut Choices, draw: bool) {
    game.turn.active_player = if draw { A } else { B };
    game.turn.priority_player = Some(A);
    let event = if draw {
        ironsmith::triggers::TriggerEvent::new(
            ironsmith::events::BeginningOfDrawStepEvent::new(A),
            Default::default(),
        )
    } else {
        ironsmith::triggers::TriggerEvent::new(
            ironsmith::events::BeginningOfEndStepEvent::new(B),
            Default::default(),
        )
    };
    game.queue_trigger_event(Default::default(), event);
    put(game, dm);
}
fn settle(game: &mut GameState, dm: &mut Choices) {
    for _ in 0..16 {
        put(game, dm);
        if game.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(game, dm).unwrap().expect_complete();
    }
    panic!("stack did not settle");
}
fn announce(game: &mut GameState, action: LegalAction, dm: &mut Choices) {
    let mut state = PriorityLoopState::new(2);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() {
            ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
            return;
        }
        let GameProgress::NeedsDecisionCtx(context) = progress else {
            panic!("{progress:?}")
        };
        progress =
            apply_decision_context_with_dm(game, &mut queue, &mut state, &context, dm).unwrap();
    }
    panic!("announcement stalled");
}
fn free_cast(game: &mut GameState, dm: &mut Choices, resolve: bool) {
    game.turn.priority_player = Some(A);
    let definition = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Response spell",
        "Mana cost: {0}\nType: Instant\nYou gain 1 life.",
        false,
    )
    .unwrap();
    let spell = game.create_object_from_definition(&definition, A, Zone::Hand);
    let action = compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|action| matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
        .unwrap();
    announce(game, action, dm);
    if resolve {
        ironsmith::game_loop::resolve_stack_entry_with(game, dm).unwrap().expect_complete();
    }
}
fn token_ids(game: &GameState) -> Vec<ObjectId> {
    game.battlefield
        .iter()
        .copied()
        .filter(|id| game.object(*id).unwrap().kind == ironsmith::object::ObjectKind::Token)
        .collect()
}
#[test]
fn missing_formal_token_blueprint_cannot_fall_back_to_an_empty_named_artifact() {
    let data = fixture();
    let mut card = data["mechanics"][0]["representative_cards"][0].clone();
    assert!(card["executable_text"].is_string());
    card["custom_token_definitions"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(source::definitions(&card).is_err());
}
