use ironsmith::{
    decision::{DecisionMaker, LegalAction},
    decisions::context::{BooleanContext, SelectObjectsContext},
    game_loop::*,
    game_state::StackEntry,
    *,
};
use ironsmith_compiler_runtime::compile_to_runtime_definition as compile;
use ironsmith_core::cost_model::CompletedCastOrigin;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const BEAR: &str = "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2";
fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.step = None;
    g
}
fn put(g: &mut GameState, owner: PlayerId, zone: Zone, name: &str, text: &str) -> ObjectId {
    g.create_object_from_definition(&compile(name, text, false).unwrap(), owner, zone)
}
fn castable(g: &mut GameState, id: ObjectId) -> bool {
    g.refresh_continuous_state().unwrap();
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|action| matches!(action,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}

fn cast_using_generic_or_pool(g: &mut GameState, id: ObjectId) {
    let action = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
        .unwrap();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut result = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut Last,
    )
    .unwrap();
    for _ in 0..16 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let decision::GameProgress::NeedsDecisionCtx(c) = result else {
            panic!("casting stalled")
        };
        result = if let decisions::context::DecisionContext::HybridChoice(choice) = &c {
            let index = choice
                .options
                .iter()
                .find(|o| matches!(o.symbol, ManaSymbol::Generic(_)))
                .unwrap()
                .index;
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::HybridChoice(index),
                &mut Last,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &c, &mut Last)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none());
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.players[0].mana_pool.total(), 0);
}

struct Last;
impl DecisionMaker for Last {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .rev()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(c.min))
            .map(|o| o.id)
            .collect()
    }
}
#[test]
fn phase_rules_your_hand_includes_ownership() {
    for (owner, zone, expected) in [(A, Zone::Hand, 1), (A, Zone::Exile, 3), (B, Zone::Hand, 3)] {
        let mut g = game();
        for _ in 0..3 {
            put(&mut g, A, Zone::Library, "Bear", BEAR);
        }
        let id = put(
            &mut g,
            owner,
            Zone::Stack,
            "See the Truth",
            "Mana cost: {1}{U}\nType: Sorcery\nLook at the top three cards of your library. Put one of those cards into your hand and the rest on the bottom of your library in any order. If this spell was cast from anywhere other than your hand, put each of those cards into your hand instead.",
        );
        let o = g.object_mut(id).unwrap();
        o.initial_controller = A;
        o.optional_costs_paid.cast_origin = Some(CompletedCastOrigin {
            caster: A,
            zone,
            zone_owner: owner,
        });
        g.push_to_stack(StackEntry::new(id, A));
        resolve_stack_entry_with(&mut g, &mut Last)
            .unwrap()
            .expect_complete();
        assert_eq!(g.players[0].hand.len(), expected);
    }
}

fn end_step_exile(bottom: &str, with_top: bool) -> GameState {
    let mut g = game();
    put(
        &mut g,
        A,
        Zone::Battlefield,
        "Shadow",
        "Type: Enchantment\nAt the beginning of your end step, exile the bottom card of each opponent's library face down. For as long as those cards remain exiled, you may look at them, you may cast permanent spells from among them, and you may spend mana as though it were mana of any color to cast those spells.",
    );
    put(&mut g, B, Zone::Library, "Bottom", bottom);
    if with_top {
        put(&mut g, B, Zone::Library, "Top", BEAR);
    }
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    let event = triggers::generate_step_trigger_events(&g).unwrap();
    for t in triggers::check_triggers(&g, &event) {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Last).unwrap();
    resolve_stack_entry_with(&mut g, &mut Last)
        .unwrap()
        .expect_complete();
    assert_eq!(g.exile.len(), 1);
    g
}
#[test]
fn phase_rules_bottom_is_not_a_choice() {
    let g = end_step_exile(BEAR, true);
    assert_eq!(g.object(g.exile[0]).unwrap().name, "Bottom");
}
#[test]
fn phase_rules_face_down_permanent_cast_permission() {
    for (text, allowed) in [
        ("Mana cost: {1}{G}\nType: Sorcery\nDraw a card.", false),
        (BEAR, true),
    ] {
        let mut g = end_step_exile(text, false);
        let id = g.exile[0];
        assert!(g.is_face_down(id));
        turn::execute_cleanup_step(&mut g);
        g.turn.turn_number += 2;
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.players[0].mana_pool.add(ManaSymbol::Red, 2);
        assert_eq!(castable(&mut g, id), allowed);
        assert!(g.is_face_down(id));
    }
}
#[test]
fn phase_rules_artifact_tax_uses_caster() {
    let mut g = game();
    put(
        &mut g,
        B,
        Zone::Battlefield,
        "Hum of the Radix",
        "Type: Enchantment\nEach artifact spell costs {1} more to cast for each artifact its controller controls.",
    );
    put(&mut g, A, Zone::Battlefield, "Relic", "Type: Artifact");
    let id = put(
        &mut g,
        A,
        Zone::Hand,
        "Trinket",
        "Mana cost: {2}\nType: Artifact",
    );
    g.players[0].mana_pool.add(ManaSymbol::Colorless, 2);
    assert!(!castable(&mut g, id));
    g.players[0].mana_pool.add(ManaSymbol::Colorless, 1);
    assert!(castable(&mut g, id));
    cast_using_generic_or_pool(&mut g, id);
}
#[test]
fn phase_rules_affinity_prices_generic_hybrid_branches() {
    let mut g = game();
    put(
        &mut g,
        A,
        Zone::Battlefield,
        "Dragon",
        "Type: Creature — Dragon\nPower/Toughness: 4/4\nInstant and sorcery spells you cast have affinity for creatures.",
    );
    for _ in 1..5 {
        put(&mut g, A, Zone::Battlefield, "Bear", BEAR);
    }
    let id = put(
        &mut g,
        A,
        Zone::Hand,
        "Hybrid",
        "Mana cost: {2/B}{2/B}{2/B}\nType: Sorcery\nDraw a card.",
    );
    assert!(!castable(&mut g, id));
    let mut mixed = g.clone();
    mixed.players[0].mana_pool.add(ManaSymbol::Black, 1);
    assert!(castable(&mut mixed, id));
    put(&mut g, A, Zone::Battlefield, "Bear", BEAR);
    assert!(castable(&mut g, id));
    cast_using_generic_or_pool(&mut g, id);
}
#[test]
fn phase_rules_no_unqualified_flash_from_unrecognized_class() {
    for qualifier in [
        "Cat",
        "Creature",
        "Noncreature",
        "Multicolored",
        "Commander",
    ] {
        let text = format!(
            "Type: Creature — Human\nPower/Toughness: 1/1\n{qualifier} spells you cast have flash."
        );
        let definition = compile("Scholar", text, false).unwrap();
        assert!(
            !definition.abilities.is_empty(),
            "lost {qualifier} spell grant"
        );
    }
    assert!(compile("Scholar","Type: Creature — Human\nPower/Toughness: 1/1\nFamiliar spells you cast have flash. (Bats, Birds, Cats, Dragons, Faeries, Foxes, Frogs, Imps, Lizards, and Spiders are familiars, as well as any creature with \"Familiar\" in its name.)",false).is_err());
}
#[test]
fn phase_rules_no_static_discount_from_undated_next_spell() {
    for clause in [
        "The next spell you cast this turn costs {1} less to cast.",
        "The next planeswalker spell you cast this turn costs {1} less to cast.",
    ] {
        let definition = compile("Deal", format!("Type: Sorcery\n{clause}"), false).unwrap();
        assert!(
            definition.spell_effect.is_some(),
            "lost one-shot for {clause}"
        );
    }
    let full = compile("Sparks Ablaze", "Type: Sorcery\nSparks Ablaze deals 2 damage to target creature or planeswalker. If that creature or planeswalker would die this turn, exile it instead. The next planeswalker spell you cast costs {1} less to cast.", false).unwrap();
    assert!(full.spell_effect.is_some());
    assert!(full.abilities.is_empty());

    let mut g = game();
    let discount = put(
        &mut g,
        A,
        Zone::Stack,
        "Spark",
        "Type: Sorcery\nThe next planeswalker spell you cast costs {1} less to cast.",
    );
    g.push_to_stack(StackEntry::new(discount, A));
    resolve_stack_entry_with(&mut g, &mut Last)
        .unwrap()
        .expect_complete();
    turn::execute_cleanup_step(&mut g);
    g.turn.turn_number += 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.step = None;
    let creature = put(
        &mut g,
        A,
        Zone::Hand,
        "Cub",
        "Mana cost: {1}\nType: Creature — Bear\nPower/Toughness: 1/1",
    );
    let walker = "Mana cost: {1}\nType: Planeswalker\nLoyalty: 3";
    let first = put(&mut g, A, Zone::Hand, "First", walker);
    let second = put(&mut g, A, Zone::Hand, "Second", walker);
    assert!(!castable(&mut g, creature));
    assert!(castable(&mut g, first));
    cast_using_generic_or_pool(&mut g, first);
    resolve_stack_entry_with(&mut g, &mut Last)
        .unwrap()
        .expect_complete();
    assert!(!castable(&mut g, second));
}
#[test]
fn phase_rules_no_optional_payment_from_unknown_activation_alternative() {
    compile("Crafter", "Type: Creature — Human\nPower/Toughness: 1/1\nYou may pay {0} rather than pay the equip cost of the first equip ability you activate each turn.", false).unwrap();
    for prefix in ["Max speed — ", ""] {
        assert!(compile("Reaver",format!("Type: Creature — Human\nPower/Toughness: 1/1\n{prefix}You may pay {{0}} rather than pay the unearth cost of the first unearth ability you activate each turn."),false).is_err());
    }
}
