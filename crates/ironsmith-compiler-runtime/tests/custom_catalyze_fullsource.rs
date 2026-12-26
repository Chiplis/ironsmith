//! Full immutable Catalyze source, paid casting continuation, and action replacement.
//! Parent runs validation; this module does not introduce gameplay rules.
use ironsmith::cards::CardDefinition;
use ironsmith::decision::{DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::decisions::context::{BooleanContext, SelectOptionsContext};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm,
};
use ironsmith::game_state::Phase;
use ironsmith::mana::ManaSymbol;
use ironsmith::triggers::TriggerQueue;
use ironsmith::{GameProgress, GameState, ObjectId, PlayerId, Zone};
use ironsmith_compiler_runtime::compile_to_runtime_definition;


const A: PlayerId = PlayerId::from_index(0);

#[derive(Default)]
struct Choices {
    pay: Vec<&'static str>,
    seen_optional_costs: Vec<String>,
    pay_index: Option<usize>,
    decline_optional: bool,
    library_top: bool,
}

impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        !self.decline_optional
    }
    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        if ctx.description.starts_with("Choose optional costs") {
            self.seen_optional_costs
                .extend(ctx.options.iter().map(|option| option.description.clone()));
            if let Some(index) = self.pay_index {
                return ctx.options.iter().filter(|option| option.legal && option.index == index).map(|option| option.index).collect();
            }
            return ctx
                .options
                .iter()
                .filter(|option| {
                    option.legal
                        && self.pay.iter().any(|needle| {
                            option.description.to_ascii_lowercase().contains(needle)
                        })
                })
                .map(|option| option.index)
                .collect();
        }
        if self.library_top {
            if let Some(option) = ctx.options.iter().find(|option| option.legal && option.description.to_ascii_lowercase().contains("top of")) {
                return vec![option.index];
            }
        }
        SelectFirstDecisionMaker.decide_options(game, ctx)
    }
}

fn game() -> GameState {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.phase = Phase::FirstMain;
    game.turn.step = None;
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game
}

fn mana(game: &mut GameState, symbol: ManaSymbol, amount: u32) {
    game.player_mut(A).unwrap().mana_pool.add(symbol, amount);
}

fn fixture(name: &str, text: &str) -> CardDefinition {
    ironsmith_compiler::word_claims::with_enforcement_options(true, true, || compile_to_runtime_definition(name, text, false)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn cast(game: &mut GameState, definition: &CardDefinition, dm: &mut Choices) -> ObjectId {
    let spell = game.create_object_from_definition(definition, A, Zone::Hand);
    let action = compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell))
        .expect("the spell is castable");
    let mut queue = TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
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
            ironsmith::game_loop::put_triggers_on_stack(game, &mut queue).unwrap();
            return game.stack.first().unwrap().object_id;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("{progress:?}");
        };
        progress = apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, dm).unwrap();
    }
    panic!("cast did not finish");
}


#[path = "custom_final_next_wave_support.rs"]
mod source_support;
fn source_routes(name: &str) -> [CardDefinition; 2] {
    let value: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-catalyze-fullsource.json")).unwrap();
    let card = value["mechanics"].as_array().unwrap().iter().flat_map(|row| row["representative_cards"].as_array().unwrap()).find(|card| card["name"] == name).unwrap();
    source_support::definitions(card).unwrap_or_else(|error| panic!("full source {name}: {error}"))
}
