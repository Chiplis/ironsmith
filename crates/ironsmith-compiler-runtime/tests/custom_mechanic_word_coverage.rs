//! Regression for the custom Ambush reminder previously accepted as a global discount.
use ironsmith_compiler_runtime::compile_to_runtime_definition;

#[test]
fn ambush_does_not_silently_discard_casting_and_entry_rules() {
    // Actual compileDraftInput expansion of Ambush {3}{R}, with its named cost bound.
    let rules = "During your declare attackers step, you may cast this spell for {3}{R}. It costs {1} less for each attacking creature. This creature enters tapped and attacking.";
    let text =
        format!("Mana cost: {{6}}{{R}}\nType: Creature — Human\nPower/Toughness: 3/3\n{rules}");
    let result = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
        compile_to_runtime_definition("Ambush Test", &text, false)
    });
    let filter_only =
        ironsmith_compiler::word_claims::with_enforcement_options(true, false, || {
            compile_to_runtime_definition("Ambush Test", &text, false)
        });
    match filter_only {
        Err(error) => println!("Filter-only coverage: {error}"),
        Ok(definition) => println!(
            "Filter-only coverage ACCEPTED ({} alternative casting methods): {}",
            definition.alternative_casts.len(),
            ironsmith_text::compiled_text_lines(&definition).join("\n")
        ),
    }
    match result {
        Err(error) => {
            let diagnostic = error.to_string();
            // Either coverage check may be the first to reject the
            // unmodeled casting window, discount and attacking entry.
            assert!(
                diagnostic.contains("object filter does not read 'enters'")
                    || diagnostic.contains("no reader reads 'declare attackers step"),
                "Unexpected rejection: {diagnostic}"
            );
            println!("Original Ambush with both coverage checks: {diagnostic}");
        }
        Ok(definition) => panic!(
            "Ambush was accepted with {} alternative casting methods. Verify timing, its own discount, and attacking entry: {}",
            definition.alternative_casts.len(),
            ironsmith_text::compiled_text_lines(&definition).join("\n")
        ),
    }
}

const COMBAT_PRICE: &str = "During your declare attackers step, any time you could cast an instant, you may cast this spell from your hand for {3}{R} rather than pay its mana cost. This cost is reduced by {1} for each attacking creature. If you cast this spell this way, it enters tapped and attacking.";

fn combat_definition() -> ironsmith::cards::CardDefinition {
    ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
        compile_to_runtime_definition("Combat entrant", &format!("Mana cost: {{6}}{{R}}\nType: Creature — Human\nPower/Toughness: 3/3\n{COMBAT_PRICE}"), false)
    }).unwrap()
}

use ironsmith::alternative_cast::CastingMethod;
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm, resolve_stack_entry_with,
};
use ironsmith::game_state::{Phase, Step};
use ironsmith::mana::ManaSymbol;
use ironsmith::{GameProgress, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

fn setup(attackers: usize) -> (GameState, ObjectId) {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game.turn.phase = Phase::Combat;
    game.turn.step = Some(Step::DeclareAttackers);
    game.combat = Some(Default::default());
    let body = compile_to_runtime_definition(
        "Vigilant attacker",
        "Type: Creature\nPower/Toughness: 2/2\nVigilance",
        false,
    )
    .unwrap();
    for _ in 0..attackers {
        let id = game.create_object_from_definition(&body, A, Zone::Battlefield);
        game.combat
            .as_mut()
            .unwrap()
            .attackers
            .push(ironsmith::combat_state::AttackerInfo {
                creature: id,
                target: ironsmith::AttackTarget::Player(B),
            });
        assert!(!game.is_tapped(id));
    }
    let id = game.create_object_from_definition(&combat_definition(), A, Zone::Hand);
    (game, id)
}
fn fund(game: &mut GameState, generic: u32) {
    let pool = &mut game.player_mut(A).unwrap().mana_pool;
    pool.add(ManaSymbol::Red, 1);
    pool.add(ManaSymbol::Colorless, generic);
}
fn action(game: &GameState, id: ObjectId, alternative: bool) -> Option<LegalAction> {
    compute_legal_actions(game, A).unwrap().into_iter().find(|action| matches!(action,
        LegalAction::CastSpell { spell_id, casting_method, .. } if *spell_id == id &&
        if alternative { matches!(casting_method, CastingMethod::Alternative(_)) } else { matches!(casting_method, CastingMethod::Normal) }))
}
fn cast(game: &mut GameState, id: ObjectId, alternative: bool) {
    let action = action(game, id, alternative).expect("expected legal casting action");
    let mut state = PriorityLoopState::new(2);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..64 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            assert_eq!(game.stack.len(), 1);
            return;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("{progress:?}")
        };
        progress =
            apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    panic!("cast did not finish");
}
#[test]
fn unknown_price_riders_and_filter_qualifiers_are_not_silently_consumed() {
    for rider in [
        "This cost is reduced by {1} for each imaginary creature.",
        "If you cast this spell this way, it enters tapped and draws a card.",
        "This cost is reduced by {1} for each attacking creature. You win the potato.",
    ] {
        let result = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
            compile_to_runtime_definition(
                "Bad price",
                &format!(
                    "Type: Creature\nPower/Toughness: 2/2\nYou may cast this spell from your hand for {{R}} rather than pay its mana cost. {rider}"
                ),
                false,
            )
        });
        assert!(result.is_err(), "unrecognized rider was accepted: {rider}");
    }
}
