//! Distinguish names from types, control, and the time a count is made.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, LegalAction, ManaCost, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TextInputContext},
    events::EventKind,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, perform},
};
const BF: Zone = Zone::Battlefield;
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
fn site(n: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(vec![Land])
        .build()
}
fn lands(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        place(g, &site("Holding"), p, BF);
    }
}
fn basics(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        place(g, &named("Plains"), p, Zone::Library);
    }
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_card_type(x, Land))
        .count()
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn activate(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn names(c: &Case) {
    for unique in [false, true] {
        let mut g = game();
        let n = if unique { 3 } else { 2 };
        for name in ["East", "West", if unique { "North" } else { "East" }] {
            place(&mut g, &site(name), A, BF);
        }
        place(&mut g, &site("Other"), B, BF);
        let body = CardDefinitionBuilder::new(CardId::new(), "Target")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(6, 6))
            .mana_cost(ManaCost::from_generic(3))
            .build();
        match c.id {
            11176 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = place(&mut g, &body, A, Zone::Hand);
                let k = g.object(x).unwrap().stable_id;
                stage(&mut g, src, false, 0, vec![]);
                solve(&mut g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&id));
                assert_eq!(g.counter_count(id, PLUS), n);
            }
            12360 => {
                place(&mut g, &body, A, BF);
                let old = place(&mut g, &c.def, A, Zone::Hand);
                let key = g.object(old).unwrap().stable_id;
                let entry = g.move_object_with_etb_processing_with_dm(old, BF, &mut Find(1, true))
                    .unwrap();
                assert!(!entry.pending && entry.programs.is_empty());
                let copy = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(entry.original.into_result().unwrap().new_id, copy);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_name(copy).as_deref(), Some("Target"));
                assert_eq!(g.current_power(copy), Some(n as i32));
                assert_eq!(g.current_toughness(copy), Some(n as i32));
                place(&mut g, &site("Late"), A, BF);
                assert_eq!(g.current_power(copy), Some(n as i32 + 1));
            }
            12503 => {
                let src = place(&mut g, &c.def, A, BF);
                place(&mut g, &body, A, Zone::Library);
                stage(&mut g, src, true, 0, vec![]);
                solve(&mut g);
                assert_eq!(g.stack.len(), usize::from(unique));
            }
            _ => {
                let src = place(&mut g, &c.def, A, BF);
                if c.id == 74308 {
                    super::myriad::fund(&mut g, "uu");
                }
                let generic = if c.id == 74308 { 7 } else { 10 };
                super::myriad::fund(&mut g, &(generic - n - 1).to_string());
                assert!(activate(&g, src).is_none(), "one mana short");
                super::myriad::fund(&mut g, "1");
                assert!(activate(&g, src).is_some(), "exact reduced cost");
            }
        }
    }
}
fn tokens(c: &Case) {
    let mut g = game();
    let src = place(
        &mut g,
        &c.def,
        A,
        if c.id == 4236 { Zone::Stack } else { BF },
    );
    let artifact = matches!(c.id, 26879 | 26880 | 55993 | 55994);
    let mk = |name: &str| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(if artifact {
                vec![Artifact]
            } else {
                vec![Creature]
            })
            .subtypes(if artifact {
                vec![Subtype::Treasure]
            } else {
                vec![Subtype::Goblin]
            })
            .power_toughness(PowerToughness::fixed(3, 3))
            .build()
    };
    for name in ["First", "Second", "First"] {
        g.create_token_object_from_definition(&mk(name), A, BF);
    }
    g.create_token_object_from_definition(&mk("Third"), B, BF);
    place(&mut g, &mk("Fourth"), A, BF);
    match c.id {
        4236 => {
            basics(&mut g, A, 5);
            g.push_to_stack(StackEntry::new(src, A));
            solve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        26879 | 26880 => {
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            let id = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Gremlin) && x != src)
                .unwrap();
            assert_eq!(g.counter_count(id, PLUS), 3);
            assert_eq!(g.current_name(id).as_deref(), Some("Gremlin Token"));
        }
        44879 | 44880 => {
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_name(x).as_deref() == Some("Goblin Token"))
                    .count(),
                2
            );
            basics(&mut g, A, 6);
            stage(&mut g, src, true, 1, vec![]);
            solve(&mut g);
            assert_eq!(g.exile.len(), 3);
        }
        55993 | 55994 => {
            let t = creature(&mut g, "Small", 1, 1);
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            assert_eq!(g.counter_count(t, PLUS), 2);
        }
        _ => unreachable!(),
    }
}
fn compare(c: &Case) {
    for more in [false, true] {
        let mut g = three();
        basics(&mut g, A, 5);
        if c.id == 29567 {
            for face in &c.faces {
                g.register_linked_face_definition(face);
            }
            place(&mut g, &named("Plains"), B, BF);
            let target = place(&mut g, &named("Grizzly Bears"), B, BF);
            if !more {
                place(&mut g, &named("Island"), C, BF);
            }
            let src = place(&mut g, &c.def, A, Zone::Hand);
            g.refresh_continuous_state().unwrap();
            super::myriad::fund(&mut g, "1bb");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==src));
            assert_eq!(a.is_some(), more);
            if more {
                super::myriad::act(&mut g, A, a.unwrap(), &mut First).unwrap();
                solve(&mut g);
                assert!(!g.battlefield.contains(&target));
            }
            continue;
        }
        lands(&mut g, A, 3);
        lands(&mut g, B, if more { 4 } else { 3 });
        match c.id {
            3073 => {
                let src = place(&mut g, &c.def, A, BF);
                let hand = place(&mut g, &site("Holding"), A, Zone::Hand);
                let x = *g
                    .battlefield
                    .iter()
                    .find(|&&id| g.current_controller(id) == Some(B))
                    .unwrap();
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                let late = enter(&mut g, &site("Last"), B);
                g.refresh_continuous_state().unwrap();
                assert_eq!(count(&g, B), 3 + usize::from(more));
                assert_eq!(count(&g, A), 3);
                triggers(&mut g, src, usize::from(more));
                if more {
                    let mut h = g.clone();
                    h.move_object_by_effect(late, Zone::Graveyard).unwrap();
                    solve(&mut h);
                    assert!(h.player(A).unwrap().hand.contains(&hand));
                    solve(&mut g);
                    assert_eq!(count(&g, A), 4);
                }
            }
            6218 => {
                g.player_mut(C).unwrap().life = 22;
                let src = place(&mut g, &c.def, A, BF);
                stage(&mut g, src, true, 0, vec![]);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 24);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, Subtype::Treasure))
                        .count(),
                    usize::from(more)
                );
            }
            7931 => {
                let src = place(&mut g, &c.def, A, BF);
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                triggers(&mut g, src, 1);
                solve(&mut g);
                assert!(
                    g.turn_store
                        .turn_history
                        .player_searched_library_this_turn(A)
                );
                assert_eq!(count(&g, A), 3 + usize::from(more));
            }
            11589 | 11590 | 61171 => {
                if c.id == 11589 && more {
                    lands(&mut g, C, 5);
                }
                let id = enter(&mut g, &c.def, A);
                triggers(&mut g, id, usize::from(more));
                if more {
                    let mut h = g.clone();
                    lands(&mut h, A, 2);
                    solve(&mut h);
                    assert_eq!(count(&h, A), 5);
                    solve(&mut g);
                    assert_eq!(count(&g, A), if c.id == 11589 { 5 } else { 4 });
                }
            }
            46124 => {
                place(&mut g, &c.def, A, BF);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(more));
                if more {
                    assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
                    let mut h = g.clone();
                    lands(&mut h, A, 1);
                    solve(&mut h);
                    assert_eq!(count(&h, A), 4);
                    solve(&mut g);
                    assert_eq!(count(&g, A), 4);
                }
            }
            64366 | 64367 => {
                let src = place(&mut g, &c.def, A, BF);
                stage(&mut g, src, false, 0, vec![]);
                g.move_object_by_effect(src, Zone::Exile).unwrap();
                if more {
                    lands(&mut g, B, 1);
                    lands(&mut g, C, 5);
                }
                solve(&mut g);
                assert!(
                    g.turn_store
                        .turn_history
                        .player_searched_library_this_turn(A)
                );
                assert_eq!(count(&g, A), if more { 5 } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
fn conditions(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        match c.id {
            6359 => {
                for _ in 0..2 {
                    enter(&mut g, &site("Prior"), A);
                }
                place(&mut g, &c.def, A, BF);
                if yes {
                    enter(&mut g, &site("Later"), A);
                }
                let id = enter(&mut g, &named("Grizzly Bears"), A);
                assert_eq!(g.counter_count(id, PLUS), 2 + u32::from(yes));
            }
            8943 => {
                lands(&mut g, A, 9);
                let id = place(&mut g, &c.def, A, BF);
                stage(&mut g, id, false, 0, vec![]);
                if yes {
                    lands(&mut g, A, 1);
                }
                solve(&mut g);
                assert_eq!(g.is_flipped(id), yes);
            }
            11372 => {
                let x = place(&mut g, &named("Grizzly Bears"), A, BF);
                if yes {
                    place(&mut g, &named("Grizzly Bears"), A, BF);
                }
                let src = enter(&mut g, &c.def, A);
                triggers(&mut g, src, usize::from(yes));
                if yes {
                    g.move_object_by_effect(x, Zone::Hand).unwrap();
                    let mut lost = g.clone();
                    let n = lost.battlefield.len();
                    solve(&mut lost);
                    assert_eq!(lost.battlefield.len(), n);
                    for _ in 0..2 {
                        place(&mut g, &named("Ornithopter"), A, BF);
                    }
                    solve(&mut g);
                    assert_eq!(g.battlefield.len(), n + 3);
                }
            }
            39712 => {
                lands(&mut g, A, usize::from(yes));
                let src = enter(&mut g, &c.def, A);
                triggers(&mut g, src, 1);
                solve(&mut g);
                assert_eq!(count(&g, A), 0);
            }
            41088 | 44483 => {
                basics(&mut g, A, 1);
                let l = place(&mut g, &site("Switch"), A, BF);
                if !yes {
                    g.tap(l);
                }
                let id = enter(&mut g, &c.def, A);
                triggers(&mut g, id, usize::from(yes));
                if yes {
                    g.tap(l);
                    for restore in [false, true] {
                        let mut h = g.clone();
                        if restore {
                            h.untap(l);
                        }
                        solve(&mut h);
                        if c.id == 41088 {
                            assert_eq!(h.counter_count(id, PLUS), if restore { 2 } else { 0 });
                        } else {
                            assert_eq!(h.player(A).unwrap().hand.len(), usize::from(restore));
                        }
                    }
                }
            }
            45564 => {
                lands(&mut g, A, 7);
                let id = enter(&mut g, &c.def, A);
                triggers(&mut g, id, 1);
                solve(&mut g);
                assert!(g.battlefield.contains(&id));
                assert!(g.current_has_card_type(id, Creature));
                if yes {
                    enter(&mut g, &site("Next"), A);
                    triggers(&mut g, id, 1);
                    solve(&mut g);
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&x| g.current_has_card_type(x, Planeswalker))
                    );
                }
            }
            52232 | 52233 => {
                place(&mut g, &named("Forest"), B, BF);
                if yes {
                    lands(&mut g, A, 1);
                }
                let src = enter(&mut g, &c.def, A);
                let q = pend(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    solve(&mut g);
                }
                assert_eq!(count(&g, A), 0);
                assert!(g.battlefield.contains(&src));
            }
            57002 => {
                let x = place(&mut g, &site("Left"), A, BF);
                let y = place(&mut g, &site("Right"), A, BF);
                let src = enter(&mut g, &c.def, A);
                triggers(&mut g, src, 1);
                assert_eq!(g.stack[0].targets.len(), 2);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                if !yes {
                    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                }
                solve(&mut g);
                assert!(g.battlefield.contains(&src));
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes));
            }
            61891 => {
                let d = named("Seachrome Coast");
                if yes {
                    place(&mut g, &d, A, Zone::Graveyard);
                    spell(&mut g, c, vec![]);
                    solve(&mut g);
                } else {
                    enter(&mut g, &d, A);
                }
                assert_eq!(g.is_tapped(g.battlefield[0]), yes);
            }
            76776 => {
                let src = place(&mut g, &c.def, A, BF);
                if yes {
                    stage(&mut g, src, false, 0, vec![]);
                    solve(&mut g);
                }
                let id = enter(&mut g, &named("Bojuka Bog"), B);
                triggers(&mut g, id, usize::from(!yes));
                assert_eq!(g.current_has_subtype(id, Subtype::Mountain), yes);
            }
            _ => unreachable!(),
        }
    }
}
struct Find(usize, bool);
impl DecisionMaker for Find {
    fn decide_options(
        &mut self, g: &GameState, c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(copy) = c.options.iter().find(|o| o.legal
            && o.description.starts_with("Enter as a copy of")
            && o.object_id.is_some_and(|id| g.current_name(id).as_deref() == Some("Target")))
        {
            return vec![copy.index];
        }
        if c.options.iter().any(|o| o.description == "Put it into Hand")
            && c.options.iter().any(|o| o.description == "Put it into Battlefield")
        {
            let destination = if self.1 { "Put it into Battlefield" } else { "Put it into Hand" };
            return vec![c.options.iter().find(|o| o.legal && o.description == destination).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && self.1
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = First.decide_objects(g, c);
        if c.candidates
            .iter()
            .any(|x| g.object(x.id).is_some_and(|o| o.zone == Zone::Library))
        {
            ids.truncate(self.0);
        }
        ids
    }
}
fn search(c: &Case) {
    for more in [false, true] {
        let mut g = game();
        if c.id == 33232 {
            basics(&mut g, A, 2);
            for _ in 0..4 {
                place(&mut g, &named("Grizzly Bears"), A, Zone::Library);
            }
        } else {
            basics(&mut g, A, 6);
        }
        let mut find = Find(6, true);
        match c.id {
            8125 => {
                lands(&mut g, A, 2);
                spell(&mut g, c, vec![]);
                if more {
                    lands(&mut g, A, 1);
                }
            }
            9812 => {
                let t = creature(&mut g, "Mortal", 1, 1);
                g.move_object_by_effect(t, Zone::Graveyard).unwrap();
                let _ = pend(&mut g);
                find.1 = more;
                spell(&mut g, c, vec![]);
            }
            10392 => {
                creature(&mut g, "Twin", 2, 2);
                creature(&mut g, "Twin", 2, 3);
                spell(&mut g, c, vec![]);
                if more {
                    creature(&mut g, "New", 3, 3);
                }
            }
            14515 | 37299 | 48452 | 72978 => {
                find.0 = usize::from(more) + usize::from(c.id == 72978);
                spell(&mut g, c, vec![]);
            }
            22065 => {
                if more {
                    place(&mut g, &named("Forest"), A, BF);
                }
                spell(&mut g, c, vec![Target::Player(B)]);
            }
            22349 | 44162 | 69891 | 23410 | 33232 | 56610 => {
                let x = place(&mut g, &c.def, A, BF);
                if c.id == 22349 {
                    lands(&mut g, A, 2 + usize::from(more));
                }
                if matches!(c.id, 44162 | 69891) {
                    find.0 = usize::from(more);
                }
                if c.id == 23410 {
                    find.0 = usize::from(more);
                }
                if c.id == 56610 {
                    lands(&mut g, B, 2);
                    find.1 = more;
                }
                stage(
                    &mut g,
                    x,
                    false,
                    usize::from(c.id == 44162),
                    if c.id == 23410 {
                        vec![Target::Player(A)]
                    } else {
                        vec![]
                    },
                );
                if matches!(c.id, 22349 | 44162 | 69891 | 33232) {
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
            }
            44588 => {
                lands(&mut g, B, 5);
                find.0 = usize::from(more);
                spell(&mut g, c, vec![]);
            }
            _ => unreachable!(),
        }
        resolve_stack_entry_with(&mut g, &mut find)
            .unwrap()
            .expect_complete();
        let n = count(&g, A);
        let hand = g.player(A).unwrap().hand.len();
        match c.id {
            8125 => assert_eq!(n, if more { 6 } else { 4 }),
            9812 | 56610 => assert_eq!(
                (n, hand),
                (usize::from(more), usize::from(!more)),
                "battlefield option {more} library remaining {}",
                g.player(A).unwrap().library.len()
            ),
            10392 => assert_eq!(n, 1 + usize::from(more)),
            22065 => assert_eq!(g.player(B).unwrap().life, if more { 18 } else { 19 }),
            22349 => {
                assert_eq!(n, 3 + usize::from(more));
                assert_eq!(
                    g.battlefield.iter().filter(|&&x| g.is_tapped(x)).count(),
                    usize::from(!more)
                );
            }
            23410 => {
                assert_eq!(n, usize::from(more));
                assert!(
                    g.turn_store
                        .turn_history
                        .event_kind_count(EventKind::ShuffleLibrary)
                        > 0
                );
            }
            33232 => {
                assert_eq!(hand, 1);
                assert!(g.current_has_card_type(g.player(A).unwrap().hand[0], Land));
                assert_eq!(g.player(A).unwrap().library.len(), 5);
            }
            44588 => assert_eq!(n, usize::from(more)),
            _ => {
                assert_eq!(n, find.0);
                assert_eq!(hand, 0);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_card_type(x, Land) && g.is_tapped(x))
                        .count(),
                    n
                );
            }
        }
    }
}
fn landfall(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def, A, BF);
    match c.id {
        39399 => {
            for n in 0..=2 {
                let mut h = g.clone();
                for (i, p) in [A, B].into_iter().enumerate() {
                    let d = if i < n {
                        site("Land")
                    } else {
                        named("Grizzly Bears")
                    };
                    place(&mut h, &d, p, Zone::Library);
                }
                stage(&mut h, src, true, 0, vec![]);
                solve(&mut h);
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(|&&x| h.current_has_subtype(x, Subtype::Treasure))
                        .count(),
                    usize::from(n > 0)
                );
            }
        }
        45547 | 46715 => {
            for _ in 0..3 {
                place(&mut g, &named("Llanowar Elves"), A, Zone::Library);
            }
            for i in 1..=4 {
                enter(&mut g, &site("Site"), A);
                triggers(&mut g, src, 1);
                solve(&mut g);
                if c.id == 45547 {
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), i);
                    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(i >= 2));
                } else {
                    assert_eq!(g.player(A).unwrap().life, 24);
                    assert_eq!(
                        g.player(A).unwrap().mana_pool.total(),
                        if i >= 2 { 4 } else { 0 }
                    );
                    assert_eq!(g.player(B).unwrap().life, if i >= 3 { 16 } else { 20 });
                }
            }
        }
        46724 => {
            lands(&mut g, A, 7);
            basics(&mut g, A, 1);
            enter(&mut g, &site("Eight"), A);
            triggers(&mut g, src, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
            let mut h = g.clone();
            h.move_object_by_effect(src, Zone::Graveyard).unwrap();
            solve(&mut h);
            assert!(h.player(A).unwrap().hand.is_empty());
            solve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        56135 => {
            for p in [A, B] {
                enter(&mut g, &site("Site"), p);
                triggers(&mut g, src, 1);
                solve(&mut g);
            }
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.is_tapped(x) && g.current_has_subtype(x, Subtype::Powerstone))
                    .count(),
                2
            );
        }
        67286 => {
            for unique in [false, true] {
                let mut h = g.clone();
                for i in 0..7 {
                    place(
                        &mut h,
                        &site(&format!("Land {}", if unique { i } else { i % 6 })),
                        A,
                        Zone::Graveyard,
                    );
                }
                let s = place(&mut h, &named("Splendid Reclamation"), A, Zone::Stack);
                h.push_to_stack(StackEntry::new(s, A));
                solve(&mut h);
                triggers(&mut h, src, 7);
                while !h.stack.is_empty() {
                    solve(&mut h);
                }
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(
                            |&&x| h.object(x).unwrap().kind == ironsmith::ObjectKind::Token
                                && h.current_has_subtype(
                                    x,
                                    if unique {
                                        Subtype::Zombie
                                    } else {
                                        Subtype::Plant
                                    }
                                )
                        )
                        .count(),
                    7
                );
            }
        }
        _ => unreachable!(),
    }
}
fn other(c: &Case) {
    let mut g = game();
    match c.id {
        2224 | 67481 => {
            struct Name;
            impl DecisionMaker for Name {
                fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
                    "Grizzly Bears".into()
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    First.decide_objects(g, c)
                }
            }
            let d = named("Grizzly Bears");
            let x = place(&mut g, &d, B, BF);
            let y = place(&mut g, &d, B, Zone::Graveyard);
            if c.id == 2224 {
                spell(&mut g, c, vec![Target::Player(B)]);
            } else {
                let src = place(&mut g, &c.def, A, BF);
                stage(&mut g, src, false, 0, vec![Target::Player(B)]);
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            resolve_stack_entry_with(&mut g, &mut Name)
                .unwrap()
                .expect_complete();
            assert!(g.battlefield.contains(&x));
            assert!(!g.player(B).unwrap().graveyard.contains(&y));
        }
        14329 => {
            lands(&mut g, A, 3);
            let x = place(&mut g, &c.def, A, BF);
            let y = place(&mut g, &c.def, A, BF);
            super::myriad::fund(&mut g, "2");
            let a = activate(&g, x).unwrap();
            assert!(activate(&g, y).is_some());
            super::myriad::act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(count(&g, A), 4);
            g.turn.priority_player = Some(A);
            assert!(activate(&g, y).is_none());
        }
        19451 => {
            let x = creature(&mut g, "Witness", 2, 2);
            let y = place(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .shroud()
                    .build(),
                B,
                BF,
            );
            let z = creature(&mut g, "Other", 2, 2);
            spell(&mut g, c, vec![Target::Object(x)]);
            solve(&mut g);
            for v in [x, y] {
                assert_eq!(g.current_power(v), Some(4));
            }
            assert_eq!(g.current_power(z), Some(2));
        }
        51655 => {
            let x = place(&mut g, &site("Early"), A, BF);
            spell(&mut g, c, vec![]);
            solve(&mut g);
            let y = place(&mut g, &site("Late"), A, BF);
            assert_eq!(g.current_abilities(x).unwrap().len(), 1);
            assert!(g.current_abilities(y).unwrap().is_empty());
        }
        61298 => {
            let x = place(&mut g, &named("Grizzly Bears"), B, BF);
            place(&mut g, &named("Island"), A, BF);
            spell(&mut g, c, vec![]);
            let mut h = g.clone();
            solve(&mut h);
            assert!(h.battlefield.contains(&x));
            place(&mut g, &named("Tropical Island"), A, BF);
            solve(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        63182 => {
            let src = place(&mut g, &c.def, A, BF);
            let x = creature(&mut g, "Witness", 1, 1);
            attach(&mut g, src, x);
            place(&mut g, &site("East"), A, Zone::Library);
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            for p in [A, B] {
                place(&mut g, &site("East"), p, BF);
            }
            place(&mut g, &site("West"), A, BF);
            assert_eq!(g.current_power(x), Some(3));
        }
        67743 => {
            let src = place(&mut g, &c.def, A, BF);
            let x = place(&mut g, &named("Bojuka Bog"), A, BF);
            stage(&mut g, src, false, 1, vec![Target::Object(x)]);
            solve(&mut g);
            assert_eq!(g.current_name(src).as_deref(), Some("Bojuka Bog"));
            triggers(&mut g, src, 0);
        }
        68060 => {
            place(&mut g, &c.def, A, BF);
            place(&mut g, &named("Llanowar Elves"), A, BF);
            place(&mut g, &named("Exploration"), A, BF);
            for i in 0..4 {
                let x = place(&mut g, &site("Source"), A, Zone::Hand);
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: x }),
                    i < 3
                );
                if i < 3 {
                    perform(
                        SpecialAction::PlayLand { card_id: x },
                        &mut g,
                        A,
                        &mut First,
                    )
                    .unwrap();
                }
            }
        }
        73962 => {
            let x = place(&mut g, &named("Forest"), A, BF);
            let y = place(&mut g, &named("Forest"), B, BF);
            let z = place(&mut g, &named("Tropical Island"), B, BF);
            spell(&mut g, c, vec![Target::Object(x)]);
            solve(&mut g);
            assert!(
                g.battlefield.contains(&z)
                    && !g.battlefield.contains(&x)
                    && !g.battlefield.contains(&y)
            );
        }
        76265 => {
            let src = place(&mut g, &c.def, A, BF);
            let x = place(&mut g, &named("Forest"), A, BF);
            stage(&mut g, src, true, 0, vec![Target::Object(x)]);
            solve(&mut g);
            assert!(
                g.current_has_subtype(x, Subtype::Island)
                    && g.current_has_subtype(x, Subtype::Forest)
            );
            assert_eq!(g.current_abilities(x).unwrap().len(), 2);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "names" => names(c),
        "tokens" => tokens(c),
        "compare" => compare(c),
        "enter" => conditions(c),
        "search" => search(c),
        "landfall" => landfall(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
