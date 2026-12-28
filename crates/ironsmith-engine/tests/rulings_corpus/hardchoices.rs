//! Choice windows and changes of identity during casting and resolution.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as G, Hand as H, Library as LIB, Stack as S};
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
fn real(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn add(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn instant(n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), format!("Probe {n}"))
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
#[derive(Default)]
struct Pick {
    target: Option<Target>,
    x: u32,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&t));
            return vec![t];
        }
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(c.candidates.len()))
            .collect()
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick::default())
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, mut q: TriggerQueue, t: Option<Target>) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick { target: t, x: 0 }).unwrap();
}
fn action(g: &mut GameState, id: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)
                || matches!(a,LegalAction::ActivateAbility{source,..}if *source==id)
        })
}
fn use_it(g: &mut GameState, id: ObjectId, t: Option<Target>, x: u32) {
    let a = action(g, id).expect("legal action");
    act(g, A, a, &mut Pick { target: t, x }).unwrap();
}
fn mimic(g: &mut GameState, s: ObjectId, n: u32) {
    let a = g.stack.last().unwrap();
    assert!(a.is_ability);
    let k = a.target_id();
    g.remove_summoning_sickness(s);
    fund(g, if n == 1 { "2" } else { "4" });
    use_it(g, s, Some(O(k)), n);
    assert!(g.is_tapped(s));
    let e = g.stack.iter().find(|e| e.object_id == s).unwrap();
    assert_eq!(e.x_value, Some(n));
    assert_eq!(e.targets, [O(k)]);
}
fn linked(c: &Case) {
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    for name in ["One", "Two", "Three"] {
        let v = CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .supertypes(vec![ironsmith::Supertype::Legendary])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        add(&mut g, &v, BF);
    }
    for n in 2..=9 {
        add(&mut g, &instant(n), LIB);
    }
    let id = add(&mut g, &real("clive-s-hideaway", "Clive's Hideaway"), S);
    let stable = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    resolve(&mut g);
    let land = g.find_object_by_stable_id(stable).unwrap();
    stack(&mut g, TriggerQueue::new(), None);
    assert_eq!(g.stack.len(), 1);
    for copy in [false, true] {
        let mut h = g.clone();
        if copy {
            mimic(&mut h, s, 1);
            resolve(&mut h);
            assert_eq!(h.stack.len(), 2);
            assert_ne!(h.stack[0].target_id(), h.stack[1].target_id());
        }
        let n = 1 + usize::from(copy);
        for _ in 0..n {
            resolve(&mut h);
        }
        assert_eq!(h.exile.len(), n);
        let ids: Vec<_> = h
            .exile
            .iter()
            .map(|&x| {
                assert!(h.is_face_down(x));
                h.object(x).unwrap().stable_id
            })
            .collect();
        h.untap(land);
        fund(&mut h, "2");
        use_it(&mut h, land, None, 0);
        resolve(&mut h);
        assert_eq!(h.stack.len(), n, "each linked card may be cast");
        for k in ids {
            assert!(
                h.stack
                    .iter()
                    .any(|e| Some(e.object_id) == h.find_object_by_stable_id(k))
            );
        }
        for _ in 0..n {
            resolve(&mut h);
        }
        assert_eq!(h.player(A).unwrap().life, 20 + n as i32);
    }
}
fn activated(c: &Case) {
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    let watcher = add(
        &mut g,
        &real("burning-tree-shaman", "Burning-Tree Shaman"),
        BF,
    );
    let p = add(&mut g, &real("prodigal-sorcerer", "Prodigal Sorcerer"), BF);
    g.remove_summoning_sickness(p);
    use_it(&mut g, p, Some(P(B)), 0);
    assert_eq!(g.stack[1].object_id, watcher);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 19);
    mimic(&mut g, s, 2);
    assert_eq!(g.stack[2].object_id, watcher);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 18);
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    stack(&mut g, TriggerQueue::new(), None);
    assert_eq!(g.stack.len(), 3);
    assert!(
        g.stack
            .iter()
            .all(|e| e.is_ability && e.object_id != watcher)
    );
    for _ in 0..3 {
        resolve(&mut g);
    }
    assert_eq!(g.player(A).unwrap().life, 18);
    assert_eq!(g.player(B).unwrap().life, 17);
    // Two ETB triggers already caused by Panharmonicon. A single Gogo copy adds just one.
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    add(&mut g, &real("panharmonicon", "Panharmonicon"), BF);
    for _ in 0..4 {
        add(&mut g, &instant(0), LIB);
    }
    let x = add(&mut g, &real("elvish-visionary", "Elvish Visionary"), S);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(&mut g);
    stack(&mut g, TriggerQueue::new(), None);
    assert_eq!(g.stack.len(), 2);
    mimic(&mut g, s, 1);
    resolve(&mut g);
    stack(&mut g, TriggerQueue::new(), None);
    assert_eq!(g.stack.len(), 3);
    for _ in 0..3 {
        resolve(&mut g);
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 3);
}
fn payment(c: &Case) {
    let mut g = game();
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let t = add(&mut g, &real("grizzly-bears", "Grizzly Bears"), G);
    for n in [0, 3, 4] {
        add(&mut g, &instant(n), G);
    }
    let x = add(&mut g, &c.def, H);
    fund(&mut g, "5");
    let mut control = g.clone();
    fund(&mut control, "b");
    assert!(
        !action(&mut control, x).is_some(),
        "four values outside a main phase"
    );
    let j = add(&mut g, &real("jack-o-lantern", "Jack-o'-Lantern"), G);
    let stable = g.object(j).unwrap().stable_id;
    use_it(&mut g, x, Some(O(t)), 0);
    assert!(
        g.exile
            .contains(&g.find_object_by_stable_id(stable).unwrap())
    );
    assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, [O(t)]);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    assert_eq!(
        g.current_name(g.battlefield[0]).as_deref(),
        Some("Grizzly Bears")
    );
}
fn split(c: &Case) {
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    let halves = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
    for d in &halves {
        g.register_linked_face_definition(d);
    }
    for _ in 0..2 {
        g.create_object_from_definition(&instant(5), B, LIB);
    }
    let v = g.create_object_from_definition(&halves[0], B, LIB);
    let key = g.object(v).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::tap(ChooseSpec::SpecificObject(s))],
    ));
    resolve(&mut g);
    stack(&mut g, TriggerQueue::new(), Some(P(B)));
    resolve(&mut g);
    let hidden = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&hidden) && g.is_face_down(hidden));
    let other = add(&mut g, &instant(0), S);
    g.push_to_stack(StackEntry::new(other, A));
    let permanent = creature(&mut g, "Ice target", 1, 3);
    for (d, t) in [(&halves[0], P(B)), (&halves[1], O(permanent))] {
        let id = g.create_object_from_definition(d, B, S);
        g.push_to_stack(StackEntry::new(id, B).with_targets(vec![t]));
    }
    fund(&mut g, "u");
    use_it(&mut g, s, None, 0);
    resolve(&mut g);
    assert!(!g.is_face_down(hidden));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, other);
    assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
}
fn reselect(c: &Case) {
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    let x = creature(&mut g, "Original", 2, 2);
    let y = creature(&mut g, "Other", 3, 3);
    let d = CardDefinitionBuilder::new(CardId::new(), "Tap")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(0))
        .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
            ironsmith::ObjectFilter::creature(),
        )))])
        .build();
    let id = add(&mut g, &d, H);
    use_it(&mut g, id, Some(O(x)), 0);
    assert_eq!(g.stack[1].object_id, s);
    assert_eq!(g.stack[0].targets, [O(x)]);
    let mut outcomes = [false; 2];
    for n in 1..=64 {
        let mut h = g.clone();
        h.set_random_seed(n);
        resolve(&mut h);
        let t = h.stack[0].targets[0];
        assert!(t == O(x) || t == O(y));
        outcomes[usize::from(t == O(y))] = true;
        resolve(&mut h);
        assert_eq!(h.is_tapped(x), t == O(x));
        assert_eq!(h.is_tapped(y), t == O(y));
        if outcomes == [true, true] {
            break;
        }
    }
    assert_eq!(
        outcomes,
        [true, true],
        "both the original and other target must be reachable"
    );
}
fn visibility(c: &Case) {
    let mut g = game();
    let s = add(&mut g, &c.def, BF);
    let bottom = add(&mut g, &instant(0), LIB);
    let top = add(&mut g, &real("lightning-bolt", "Lightning Bolt"), LIB);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.remove_summoning_sickness(s);
    let mut q = TriggerQueue::new();
    let mut cs = ironsmith::CombatState::default();
    ironsmith::apply_attacker_declarations(
        &mut g,
        &mut cs,
        &mut q,
        &[ironsmith::AttackerDeclaration {
            creature: s,
            target: ironsmith::AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(cs);
    stack(&mut g, q, None);
    resolve(&mut g);
    assert!(
        g.effect_store
            .grant_registry
            .grants_private_library_top_view_of(&g, A, A)
    );
    assert!(g.static_library_top_visible_during_announcements(A));
    struct Window(bool, ObjectId);
    impl DecisionMaker for Window {
        fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
            assert_eq!(g.player(A).unwrap().library.last(), Some(&self.1));
            assert!(g.has_library_top_announcement());
            assert!(!g.static_library_top_visible_during_announcements(A));
            assert!(g.static_library_top_visible_during_announcements(B));
            assert!(c.requirements[0].legal_targets.contains(&P(B)));
            self.0 = true;
            vec![P(B)]
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
    }
    let a = action(&mut g, top).unwrap();
    let mut dm = Window(false, bottom);
    act(&mut g, A, a, &mut dm).unwrap();
    assert!(dm.0);
    assert_eq!(g.player(A).unwrap().life, 19);
    assert!(!g.has_library_top_announcement());
    assert!(g.static_library_top_visible_during_announcements(A));
    assert!(
        g.effect_store
            .grant_registry
            .grants_private_library_top_view_of(&g, A, A)
    );
    assert_eq!(g.player(A).unwrap().library.last(), Some(&bottom));
    resolve(&mut g);
    assert_eq!(g.player(B).unwrap().life, 17);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "linked" => linked(c),
        "activation" => activated(c),
        "payment" => payment(c),
        "split" => split(c),
        "reselect" => reselect(c),
        "visibility" => visibility(c),
        _ => unreachable!(),
    }
}
