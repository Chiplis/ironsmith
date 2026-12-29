use ironsmith::{Zone::*, decision::DecisionMaker, game_loop::resolve_stack_entry_with, *};

struct Decisions;
impl DecisionMaker for Decisions {}

#[test]
fn phase_rules_landfall_token_copies_preserve_each_listener() {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let a = PlayerId(0);
    let def =
        |n, t| ironsmith_compiler_runtime::compile_to_runtime_definition(n, t, false).unwrap();
    let forest = def("Forest", "Type: Basic Land — Forest\n({T}: Add {G}.)");
    for _ in 0..6 {
        g.create_object_from_definition(&forest, a, Battlefield);
    }
    let scute = def(
        "Scute Swarm",
        "Type: Creature — Insect\nPower/Toughness: 1/1\nLandfall — Whenever a land you control enters, create a 1/1 green Insect creature token. If you control six or more lands, create a token that's a copy of this creature instead.",
    );
    let squirrel = def(
        "Chatterfang, Squirrel General",
        "Type: Legendary Creature — Squirrel Warrior\nPower/Toughness: 3/3\nForestwalk\nIf one or more tokens would be created under your control, those tokens plus that many 1/1 green Squirrel creature tokens are created instead.",
    );
    g.create_object_from_definition(&squirrel, a, Battlefield);
    g.create_object_from_definition(&scute, a, Battlefield);
    for n in 0..4 {
        let f = g.create_object_from_definition(&forest, a, Hand);
        g.move_object_by_effect(f, Battlefield).unwrap();
        let mut q = TriggerQueue::new();
        game_loop::drain_pending_trigger_events(&mut g, &mut q);
        game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Decisions).unwrap();
        let count = g.stack.len();
        assert_eq!(count, 1 << n);
        for _ in 0..count {
            resolve_stack_entry_with(&mut g, &mut Decisions)
                .unwrap()
                .expect_complete();
        }
        assert_eq!(g.battlefield.len(), 8 + n + 1 + 2 * ((2 << n) - 1));
        let mut expected = g.battlefield.to_vec();
        expected.sort();
        assert_eq!(g.object_ids_in_deterministic_order(), expected);
    }
}
