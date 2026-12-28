//! Observe which player makes each choice and whether the chosen cards have
//! changed zones since announcement. Keep otherwise interchangeable cards
//! distinct by stable identity.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{
    Ability, AbilityKind, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        build_target_assignments, check_and_apply_sbas,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
};
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    no: bool,
    carol: bool,
    prefer: Vec<ObjectId>,
    target: Option<ObjectId>,
    declared: Option<Vec<Target>>,
    who: Vec<PlayerId>,
    seen: Vec<(PlayerId, Vec<ObjectId>)>,
    opponent_hand: Vec<usize>,
    reverse: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.who.push(c.player);
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.who.push(c.player);
        if c.options.iter().any(|x| x.description == "Carol") {
            self.opponent_hand.push(g.player(A).unwrap().hand.len());
            return vec![
                c.options
                    .iter()
                    .find(|x| x.description == if self.carol { "Carol" } else { "Bob" })
                    .unwrap()
                    .index,
            ];
        }
        let mut v: Vec<_> = c
            .options
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.index)
            .collect();
        if self.reverse {
            v.reverse();
        }
        v.truncate(c.min.max(1));
        v
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        self.seen.push((c.player, v.clone()));
        v.sort_by_key(|id| {
            self.prefer
                .iter()
                .position(|x| x == id)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(targets) = &self.declared {
            return targets.clone();
        }
        if let Some(x) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(x)));
            return vec![Target::Object(x)];
        }
        First.decide_targets(g, c)
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn go(g: &mut GameState) {
    pop(g, &mut Pick::default())
}
fn stage(g: &mut GameState, dm: &mut Pick) {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn piece(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    put(g, &body().build(), p, z)
}
fn key(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn at(g: &GameState, k: StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn named(n: &str) -> CardDefinition {
    subject(&serde_json::json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn program(
    g: &mut GameState,
    c: &Case,
    s: ObjectId,
    trigger: bool,
    i: usize,
    targets: Vec<Target>,
) {
    let v = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some(t.effects.clone()),
            AbilityKind::Activated(t) if !trigger => Some(t.effects.clone()),
            _ => None,
        })
        .nth(i)
        .unwrap();
    g.push_to_stack(StackEntry::ability(s, A, v).with_targets(targets));
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> StableId {
    let s = put(g, &c.def, A, Zone::Stack);
    let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
    let a = build_target_assignments(&req, &ts, 0).unwrap();
    g.push_to_stack(
        StackEntry::new(s, A)
            .with_targets(ts)
            .with_target_assignments(a),
    );
    key(g, s)
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn damage(g: &mut GameState, s: ObjectId, t: DamageTarget, n: u32) {
    g.turn.step = Some(Step::CombatDamage);
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(s, t, n, true, EventCause::combat_damage(s)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn skull(c: &Case) {
    for illegal in [false, true] {
        let mut g = three();
        let x = piece(&mut g, A, G);
        let k = key(&g, x);
        let y = piece(&mut g, B, G);
        let z = piece(&mut g, B, G);
        let zk = key(&g, z);
        let s = put(&mut g, &c.def, A, H);
        g.move_object_by_effect(s, F).unwrap();
        let empty = matches!(c.id, 59730 | 59734);
        let mut dm = Pick {
            target: Some(x),
            prefer: vec![z],
            carol: empty,
            ..Default::default()
        };
        stage(&mut g, &mut dm);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        assert!(dm.opponent_hand.is_empty());
        if illegal {
            g.move_object_by_effect(x, X).unwrap();
        }
        pop(&mut g, &mut dm);
        at(&g, k, if illegal { X } else { H });
        assert!(g.player(B).unwrap().graveyard.contains(&y));
        if illegal {
            assert!(dm.opponent_hand.is_empty());
        } else {
            assert_eq!(dm.opponent_hand, vec![1]);
        }
        if illegal || empty {
            at(&g, zk, G);
            assert!(g.player(B).unwrap().hand.is_empty());
        } else {
            at(&g, zk, H);
            assert!(dm.who.contains(&B));
        }
        assert!(g.player(C).unwrap().hand.is_empty());
    }
}
fn evil(c: &Case) {
    let cases: &[(usize, usize, bool)] = match c.id {
        16365 => &[(4, 1, false), (4, 4, false)],
        16366 => &[(4, 0, true), (4, 0, false)],
        16367 => &[(4, 0, false)],
        16368 => &[(1, 0, false), (2, 0, false), (3, 0, false)],
        _ => &[(0, 0, false)],
    };
    for &(n, removed, bolas) in cases {
        let mut g = three();
        let d=subject(&serde_json::json!({"route":"nicol-bolas-dragon-god","faces":["Nicol Bolas, Dragon-God"]})).remove(0);
        let old = (c.id == 16366 && !bolas).then(|| put(&mut g, &d, A, F));
        let ids: Vec<_> = (0..n).map(|_| piece(&mut g, A, G)).collect();
        let announced: Vec<_> = ids.iter().copied().map(Target::Object).collect();
        let id = put(&mut g, &c.def, A, H);
        let s = key(&g, id);
        fund(&mut g, "2b");
        let cast = action(&g, id).expect("up to four targets");
        act(
            &mut g,
            A,
            cast,
            &mut Pick {
                declared: Some(announced.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(g.stack[0].targets, announced);
        at(&g, s, Zone::Stack);
        if let Some(y) = old {
            g.move_object_by_effect(y, X).unwrap();
        }
        if bolas {
            put(&mut g, &d, A, F);
        }
        for &id in &ids[..removed] {
            g.move_object_by_effect(id, X).unwrap();
        }
        let mut dm = Pick {
            carol: true,
            prefer: ids.iter().rev().copied().collect(),
            ..Default::default()
        };
        pop(&mut g, &mut dm);
        let left = n - removed;
        let kept = if bolas { 0 } else { left.min(2) };
        at(&g, s, if n > 0 && left == 0 { G } else { X });
        assert_eq!(g.player(A).unwrap().hand.len(), left - kept);
        for (i, id) in ids.iter().enumerate().skip(removed) {
            assert_eq!(g.player(A).unwrap().graveyard.contains(id), i >= n - kept);
        }
        if !bolas && left > 2 {
            assert!(dm.who.contains(&C) && !dm.who.contains(&B));
        }
    }
}
fn opponent(c: &Case) {
    for alt in [false, true] {
        let mut g = three();
        let mut dm = Pick::default();
        match c.id {
            1197 | 1199 => {
                spell(&mut g, c, vec![Target::Player(B)]);
                let d = named("Forest");
                let keep = put(&mut g, &d, B, H);
                let y = if alt {
                    piece(&mut g, B, H)
                } else {
                    put(&mut g, &d, B, G)
                };
                let k = key(&g, y);
                pop(&mut g, &mut dm);
                at(&g, k, X);
                assert!(g.player(B).unwrap().hand.contains(&keep));
                assert_eq!(g.player(A).unwrap().life, 19);
            }
            14217 | 14218 => {
                for _ in 0..3 {
                    piece(&mut g, A, L);
                    piece(&mut g, B, H);
                }
                let x = piece(&mut g, B, F);
                if alt {
                    g.object_mut(x).unwrap().owner = A;
                }
                spell(&mut g, c, vec![Target::Player(B)]);
                assert_eq!(g.stack[0].targets.len(), 1);
                let y = if alt { x } else { piece(&mut g, A, G) };
                let k = key(&g, y);
                pop(&mut g, &mut dm);
                at(&g, k, H);
                assert_eq!(g.player(A).unwrap().hand.len(), 4);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (25, 15)
                );
            }
            15570 | 15571 => {
                put(&mut g, &c.def, A, F);
                step(&mut g, Step::End);
                let x = piece(&mut g, A, G);
                let y = piece(&mut g, A, G);
                let k = key(&g, y);
                if alt != (c.id == 15570) {
                    continue;
                }
                let opp = if alt { Some(piece(&mut g, B, G)) } else { None };
                dm.carol = !alt;
                dm.prefer = vec![y];
                pop(&mut g, &mut dm);
                assert!(g.player(A).unwrap().graveyard.contains(&x));
                at(&g, k, F);
                if let Some(z) = opp {
                    assert!(!g.player(B).unwrap().graveyard.contains(&z));
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&i| g.current_controller(i) == Some(B))
                    );
                }
                assert!(
                    dm.seen
                        .iter()
                        .any(|(p, v)| *p == if alt { B } else { C } && v.contains(&y))
                );
            }
            24807 | 58800 => {
                spell(&mut g, c, vec![Target::Player(B)]);
                let x = piece(&mut g, A, G);
                let y = piece(&mut g, A, G);
                let z = piece(&mut g, A, G);
                dm.prefer = vec![x, y, z];
                if alt {
                    fund(&mut g, if c.id == 24807 { "g" } else { "b" });
                }
                let k = key(&g, if alt { y } else { x });
                pop(&mut g, &mut dm);
                at(&g, k, H);
                let seen: Vec<_> = dm.seen.iter().filter(|(p, _)| *p == B).collect();
                assert_eq!(seen.len(), 1 + usize::from(alt));
                if alt {
                    assert!(!seen[1].1.contains(&x));
                }
            }
            45106 | 45107 => {
                let s = put(&mut g, &c.def, A, F);
                let t = piece(&mut g, B, G);
                let tk = key(&g, t);
                damage(&mut g, s, DamageTarget::Player(B), 3);
                dm.target = Some(t);
                stage(&mut g, &mut dm);
                assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
                if alt {
                    g.move_object_by_effect(t, X).unwrap();
                }
                let x = piece(&mut g, A, G);
                let y = piece(&mut g, A, G);
                let yk = key(&g, y);
                dm.prefer = vec![y];
                pop(&mut g, &mut dm);
                at(&g, tk, if alt { X } else { H });
                at(&g, yk, if alt { G } else { F });
                assert_eq!(dm.seen.iter().any(|(p, v)| *p == B && v.contains(&x)), !alt);
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        8098 => {
            let x = put(
                &mut g,
                &body().color_indicator(ColorSet::BLUE).build(),
                A,
                F,
            );
            let k = key(&g, x);
            let id = put(&mut g, &c.faces[0], A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            go(&mut g);
            at(&g, k, H);
        }
        15738 => {
            for ty in [false, true] {
                let mut h = game();
                put(&mut h, &c.def, A, F);
                step(&mut h, Step::Upkeep);
                let x = if ty {
                    piece(&mut h, A, G)
                } else {
                    put(&mut h, &named("Forest"), A, G)
                };
                let k = key(&h, x);
                go(&mut h);
                at(&h, k, if ty { F } else { H });
            }
        }
        39215 => {
            let x = piece(&mut g, A, L);
            let y = piece(&mut g, A, G);
            let a = key(&g, x);
            let b = key(&g, y);
            let s = put(&mut g, &c.def, A, Zone::Stack);
            let mut e = StackEntry::new(s, A);
            e.chosen_modes = Some(vec![0, 1]);
            g.push_to_stack(e);
            go(&mut g);
            at(&g, a, F);
            at(&g, b, F);
        }
        52579 => {
            let s = put(&mut g, &c.def, A, Zone::Stack);
            let sk = key(&g, s);
            g.object_mut(s).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(s, A).with_x(2));
            let x = piece(&mut g, A, H);
            let y = piece(&mut g, A, H);
            let a = key(&g, x);
            let b = key(&g, y);
            go(&mut g);
            assert_ne!(x, at(&g, a, H));
            assert_ne!(y, at(&g, b, H));
            at(&g, sk, X);
        }
        65853 => {
            for yes in [false, true] {
                let mut h = game();
                let s = put(&mut h, &c.def, A, F);
                program(&mut h, c, s, true, 0, vec![]);
                piece(&mut h, A, L);
                piece(&mut h, A, L);
                if yes {
                    put(&mut h, &named("Forest"), A, L);
                } else {
                    piece(&mut h, A, L);
                }
                pop(
                    &mut h,
                    &mut Pick {
                        no: true,
                        ..Default::default()
                    },
                );
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(yes));
                assert_eq!(
                    h.battlefield
                        .iter()
                        .any(|&x| h.current_has_subtype(x, Subtype::Treasure)),
                    !yes
                );
            }
        }
        72584 => {
            let ids: Vec<_> = (0..3)
                .map(|_| put(&mut g, &named("Forest"), A, G))
                .collect();
            let k = key(&g, ids[0]);
            spell(&mut g, c, ids.iter().copied().map(Target::Object).collect());
            for &id in &ids[1..] {
                g.move_object_by_effect(id, X).unwrap();
            }
            go(&mut g);
            assert!(g.is_tapped(at(&g, k, F)));
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.object(i).unwrap().kind == ObjectKind::Token
                        && g.current_has_subtype(i, Subtype::Plant))
            );
        }
        _ => {
            let early = piece(&mut g, A, F);
            let ek = key(&g, early);
            g.move_object_by_effect(early, G).unwrap();
            let s = put(&mut g, &c.def, A, F);
            let sk = key(&g, s);
            if matches!(c.id, 45628 | 45629) {
                program(&mut g, c, s, false, 0, vec![]);
                g.move_object_by_effect(s, G).unwrap();
            } else {
                program(&mut g, c, s, true, 0, vec![]);
            }
            let y = piece(&mut g, A, H);
            let yk = key(&g, y);
            g.move_object_by_effect(y, G).unwrap();
            let late = piece(&mut g, if c.id == 45629 { B } else { A }, F);
            g.object_mut(late).unwrap().owner = A;
            let lk = key(&g, late);
            g.move_object_by_effect(late, G).unwrap();
            if c.id == 25940 {
                g.move_object_by_effect(s, G).unwrap();
            }
            go(&mut g);
            at(&g, ek, H);
            at(&g, lk, H);
            at(&g, yk, if c.id == 25940 { H } else { G });
            if c.id == 25940 {
                at(&g, sk, H);
            }
        }
    }
}
fn wipe(g: &mut GameState) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::destroy_all(ObjectFilter::permanent())],
    ));
    go(g);
}
fn death(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let s = put(&mut g, &c.def, A, F);
        let sk = key(&g, s);
        let mut dm = Pick::default();
        match c.id {
            44142 => {
                let a = put(&mut g, &c.def, A, G);
                let b = put(&mut g, &c.def, B, G);
                let ak = key(&g, a);
                let bk = key(&g, b);
                step(&mut g, Step::Upkeep);
                if gone {
                    g.move_object_by_effect(s, G).unwrap();
                }
                go(&mut g);
                for (k, p) in [(ak, A), (bk, B)] {
                    let y = at(&g, k, if gone { G } else { F });
                    if !gone {
                        assert_eq!(g.current_controller(y), Some(p));
                    }
                }
                if gone {
                    at(&g, sk, G);
                }
            }
            68475 | 68476 => {
                let x = put(&mut g, &named("Bonesplitter"), A, F);
                let k = key(&g, x);
                wipe(&mut g);
                stage(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 1);
                go(&mut g);
                if gone {
                    let y = at(&g, k, G);
                    let z = g.move_object_by_effect(y, X).unwrap();
                    g.move_object_by_effect(z, G).unwrap();
                }
                step(&mut g, Step::End);
                go(&mut g);
                at(&g, k, if gone { G } else { H });
            }
            71270 | 71271 => {
                let a = piece(&mut g, A, G);
                let b = piece(&mut g, B, G);
                let ak = key(&g, a);
                let bk = key(&g, b);
                if c.id == 71270 {
                    let y = put(&mut g, &c.def, B, F);
                    let k = key(&g, y);
                    wipe(&mut g);
                    stage(&mut g, &mut dm);
                    assert_eq!(g.stack.len(), 2);
                    assert_eq!(g.stack[1].controller, B);
                    go(&mut g);
                    at(&g, k, X);
                    at(&g, sk, H);
                    let y = piece(&mut g, B, F);
                    let k = key(&g, y);
                    g.move_object_by_effect(y, G).unwrap();
                    go(&mut g);
                    at(&g, k, H);
                    at(&g, sk, H);
                } else {
                    let x = g.move_object_by_effect(s, G).unwrap();
                    stage(&mut g, &mut dm);
                    if gone {
                        g.move_object_by_effect(x, X).unwrap();
                    }
                    go(&mut g);
                    at(&g, sk, X);
                }
                at(&g, ak, H);
                at(&g, bk, H);
            }
            42918 | 64780 | 64781 => {
                g.object_mut(s).unwrap().owner = B;
                let x = piece(&mut g, A, G);
                let k = key(&g, x);
                put(&mut g, &named("Forest"), A, G);
                let y = g.move_object_by_effect(s, G).unwrap();
                stage(&mut g, &mut dm);
                if gone && c.id == 64780 {
                    g.move_object_by_effect(y, X).unwrap();
                }
                go(&mut g);
                at(&g, sk, X);
                at(&g, k, if c.id == 42918 { F } else { H });
            }
            _ => {
                if c.id == 2825 {
                    g.object_mut(s).unwrap().owner = B;
                    piece(&mut g, B, L);
                }
                let x = g.move_object_by_effect(s, G).unwrap();
                if matches!(c.id, 2665 | 32721) {
                    dm.target = Some(x);
                }
                stage(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 1);
                if c.id == 2825 {
                    let mut h = g.clone();
                    pop(
                        &mut h,
                        &mut Pick {
                            no: true,
                            ..Default::default()
                        },
                    );
                    at(&h, sk, G);
                    dm.reverse = gone;
                    pop(&mut g, &mut dm);
                    let y = at(&g, sk, L);
                    assert!(g.player(B).unwrap().library.contains(&y));
                    assert!(dm.who.contains(&A) && !dm.who.contains(&B));
                } else {
                    if gone {
                        let z = g.move_object_by_effect(x, X).unwrap();
                        g.move_object_by_effect(z, G).unwrap();
                    }
                    pop(&mut g, &mut dm);
                    at(
                        &g,
                        sk,
                        if gone {
                            G
                        } else {
                            match c.id {
                                2665 | 2824 => L,
                                32721 => X,
                                _ => H,
                            }
                        },
                    );
                }
            }
        }
    }
}
fn action(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::ActivateAbility{source,..} if *source==x)
                || matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x)
        })
}
fn targets(c: &Case) {
    if c.id == 46333 {
        return aura(c);
    }
    let mut g = game();
    match c.id {
        765 | 53397 | 28822 => {
            let x = put(&mut g, &c.def, A, H);
            fund(
                &mut g,
                match c.id {
                    765 => "3gu",
                    53397 => "1b",
                    _ => "2b",
                },
            );
            assert!(action(&g, x).is_none());
            let a = piece(&mut g, A, H);
            g.move_object_by_effect(a, G).unwrap();
            if c.id == 765 {
                assert!(action(&g, x).is_none());
                piece(&mut g, A, F);
            }
            if c.id == 28822 {
                assert!(action(&g, x).is_none());
                let y = piece(&mut g, B, F);
                g.move_object_by_effect(y, G).unwrap();
            }
            let a = action(&g, x).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            go(&mut g);
            if c.id == 28822 {
                assert_eq!(g.current_controller(g.battlefield[0]), Some(A));
            } else {
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    if c.id == 765 { 2 } else { 1 }
                );
            }
        }
        28475 | 71087 | 55791 => {
            let s = put(&mut g, &c.def, A, if c.id == 28475 { G } else { F });
            let k = key(&g, s);
            if c.id == 71087 {
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                piece(&mut g, A, H);
                fund(&mut g, "1b");
            } else if c.id == 55791 {
                for _ in 0..2 {
                    put(&mut g, &named("Bonesplitter"), A, G);
                }
            } else {
                piece(&mut g, A, G);
                fund(&mut g, "5bb");
            }
            assert!(action(&g, s).is_none());
            let y = g
                .move_object_by_effect(s, if c.id == 28475 { F } else { G })
                .unwrap();
            g.remove_summoning_sickness(y);
            let a = action(&g, y).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            go(&mut g);
            if c.id == 28475 {
                assert_eq!(g.battlefield.len(), 2);
            } else {
                at(&g, k, if c.id == 55791 { X } else { H });
            }
        }
        36536 | 39032 => {
            let s = put(&mut g, &c.def, A, F);
            let y = piece(&mut g, B, G);
            let k = key(&g, y);
            if c.id == 36536 {
                program(&mut g, c, s, false, 4, vec![Target::Object(y)]);
            } else {
                piece(&mut g, A, G);
                program(&mut g, c, s, false, 2, vec![]);
            }
            go(&mut g);
            let x = at(&g, k, F);
            assert_eq!(
                g.current_controller(x),
                Some(if c.id == 36536 { B } else { A })
            );
            if c.id == 36536 {
                g.move_object_by_effect(s, G).unwrap();
                at(&g, k, F);
            } else {
                assert_eq!(g.battlefield.len(), 3);
            }
        }
        41199 => {
            let s = put(&mut g, &c.def, A, F);
            let y = put(
                &mut g,
                &body()
                    .card_types(vec![CardType::Creature, CardType::Artifact])
                    .build(),
                A,
                G,
            );
            let k = key(&g, y);
            program(&mut g, c, s, true, 0, vec![Target::Object(y)]);
            go(&mut g);
            at(&g, k, X);
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        60910 | 60911 => {
            for modes in [vec![0], vec![1], vec![0, 1]] {
                let mut h = game();
                let y = piece(&mut h, A, Zone::Stack);
                let k = key(&h, y);
                h.push_to_stack(StackEntry::new(y, A));
                let t = piece(&mut h, A, G);
                let tk = key(&h, t);
                let x = put(&mut h, &c.def, A, Zone::Stack);
                let req = requirements(
                    &h,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(x),
                    Some(&modes),
                );
                let ts: Vec<_> = modes
                    .iter()
                    .map(|&i| Target::Object(if i == 0 { y } else { t }))
                    .collect();
                if modes.contains(&1) {
                    assert!(
                        !req.last()
                            .unwrap()
                            .legal_targets
                            .contains(&Target::Object(y))
                    );
                }
                let assigns = build_target_assignments(&req, &ts, 0).unwrap();
                let mut e = StackEntry::new(x, A)
                    .with_targets(ts)
                    .with_target_assignments(assigns);
                e.chosen_modes = Some(modes.clone());
                h.push_to_stack(e);
                go(&mut h);
                at(&h, k, if modes.contains(&0) { G } else { Zone::Stack });
                at(&h, tk, if modes.contains(&1) { H } else { G });
            }
        }
        65253 => {
            let s = put(&mut g, &c.def, A, F);
            let k = key(&g, s);
            let n = g.counter_count(s, CounterType::Loyalty);
            if n > 3 {
                g.remove_counters(s, CounterType::Loyalty, n - 3, None, None)
                    .unwrap();
            } else if n < 3 {
                g.add_counters(s, CounterType::Loyalty, 3 - n).unwrap();
            }
            let last = g
                .current_abilities(s)
                .unwrap()
                .iter()
                .rposition(|a| matches!(a.kind, AbilityKind::Activated(_)))
                .unwrap();
            let offer = |g: &GameState| {
                ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==s&&*ability_index==last))
            };
            assert!(offer(&g).is_none());
            let y = piece(&mut g, A, G);
            let a = offer(&g).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
            stage(&mut g, &mut Pick::default());
            go(&mut g);
            at(&g, k, G);
        }
        _ => unreachable!(),
    }
}
fn aura(c: &Case) {
    for legal in [false, true] {
        let mut g = game();
        let host = if legal {
            Some(put(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Protected Forest")
                    .card_types(vec![CardType::Land])
                    .subtypes(vec![Subtype::Forest])
                    .with_ability(Ability::static_ability(StaticAbility::shroud()))
                    .build(),
                B,
                F,
            ))
        } else {
            None
        };
        let x = put(
            &mut g,
            &named("Utopia Sprawl"),
            if c.id == 66047 { B } else { A },
            match c.id {
                11712 => F,
                66047 => H,
                _ => G,
            },
        );
        let k = key(&g, x);
        match c.id {
            11712 => {
                for _ in 0..7 {
                    piece(&mut g, A, G);
                }
                let y = put(
                    &mut g,
                    &CardDefinitionBuilder::new(CardId::new(), "Fragile Forest")
                        .card_types(vec![CardType::Land, CardType::Enchantment])
                        .subtypes(vec![Subtype::Forest])
                        .build(),
                    B,
                    F,
                );
                assert!(g.attach_object_to_target(x, Object(y)));
                spell(&mut g, c, vec![]);
            }
            20396 => {
                put(&mut g, &c.def, A, F);
                let y = put(&mut g, &named("Plains"), A, H);
                g.move_object_by_effect(y, F).unwrap();
                stage(
                    &mut g,
                    &mut Pick {
                        target: Some(x),
                        ..Default::default()
                    },
                );
            }
            62369 => {
                put(&mut g, &c.def, A, F);
                step(&mut g, Step::Upkeep);
            }
            66047 => {
                put(&mut g, &c.def, A, F);
                let s = g.new_object_id();
                g.push_to_stack(StackEntry::ability(s, B, vec![Effect::discard(1)]));
                go(&mut g);
                stage(&mut g, &mut Pick::default());
            }
            46333 => {
                spell(&mut g, c, vec![Target::Object(x)]);
            }
            69868 => {
                spell(&mut g, c, vec![]);
            }
            _ => unreachable!(),
        }
        assert_eq!(g.stack.len(), 1);
        go(&mut g);
        if let Some(y) = host {
            let z = at(&g, k, F);
            assert_eq!(g.object(z).unwrap().attached_to, Some(Object(y)));
            assert_eq!(g.current_controller(z), Some(A));
        } else {
            at(&g, k, G);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "skull" => skull(c),
        "evil" => evil(c),
        "opponent" => opponent(c),
        "late" => late(c),
        "death" => death(c),
        "targets" => targets(c),
        "aura" => aura(c),
        _ => unreachable!(),
    }
}
