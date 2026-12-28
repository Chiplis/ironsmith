//! Control at announcement, at resolution, and after the effect's source disappears.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, CombatState, DecisionMaker,
    Effect, ManaCost, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    cards::tokens::food_token_definition,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const BF: Zone = Zone::Battlefield;
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn unit(p: i32, t: Subtype) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(p, 6))
}
fn add(g: &mut GameState, p: PlayerId, n: i32) -> ObjectId {
    g.create_object_from_definition(&unit(n, Subtype::Elf).build(), p, BF)
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn modify(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    fresh(g)
}
fn clean(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    fresh(g)
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    fresh(g)
}
fn ctrl(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p), "object {x:?}")
}
#[derive(Default)]
struct Pick {
    targets: Vec<Target>,
    objects: Vec<ObjectId>,
    prompts: Vec<PlayerId>,
    decline: bool,
    forbidden: Vec<Target>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.prompts.push(c.player);
        !self.decline && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert_eq!(c.player, A);
        if self.targets.is_empty() {
            assert!(c.requirements.iter().all(|r| r.min_targets == 0));
            return vec![];
        }
        c.requirements
            .iter()
            .map(|r| {
                assert!(
                    self.forbidden.iter().all(|t| !r.legal_targets.contains(t)),
                    "legal {:?}",
                    r.legal_targets
                );
                *self
                    .targets
                    .iter()
                    .find(|t| r.legal_targets.contains(t))
                    .unwrap_or_else(|| panic!("unexpected targets {:?}", r.legal_targets))
            })
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids: Vec<_> = self
            .objects
            .iter()
            .copied()
            .filter(|&x| c.candidates.iter().any(|a| a.legal && a.id == x))
            .take(c.max.unwrap_or(usize::MAX))
            .collect();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
}
fn queue(g: &mut GameState, mut q: TriggerQueue, d: &mut Pick) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn drain(g: &mut GameState, d: &mut Pick) {
    queue(g, TriggerQueue::new(), d)
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    fresh(g)
}
fn step(g: &mut GameState, t: Step, d: &mut Pick) {
    g.turn.phase = if t == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    queue(g, q, d)
}
fn hit(g: &mut GameState, attackers: &[(ObjectId, PlayerId)], d: &mut Pick) {
    let mut cs = CombatState::default();
    for &(creature, p) in attackers {
        cs.attackers.push(AttackerInfo {
            creature,
            target: AttackTarget::Player(p),
        })
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(cs.clone());
    fresh(g);
    let events = execute_combat_damage_step(g, &cs, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    queue(g, q, d);
    g.combat = None;
}
fn gift(c: &Case) {
    let blim = c.id < 7000;
    for mode in 0..=match c.id {
        34416 => 2,
        6899 | 34420 => 1,
        _ => 0,
    } {
        let mut g = three();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let x = add(&mut g, A, 1);
        let y = add(&mut g, C, 2);
        let z = add(&mut g, B, 2);
        if blim {
            modify(&mut g, y, Modification::ChangeController(B));
            modify(&mut g, z, Modification::ChangeController(A));
            for p in [A, B, C] {
                for _ in 0..4 {
                    g.create_object_from_definition(&unit(1, Subtype::Elf).build(), p, Zone::Hand);
                }
            }
        }
        let mut d = Pick {
            targets: vec![O(x), P(B)],
            decline: true,
            ..Default::default()
        };
        if blim {
            hit(&mut g, &[(s, B)], &mut d);
            assert_eq!(g.player(B).unwrap().life, 16)
        } else {
            step(&mut g, Step::BeginCombat, &mut d)
        }
        assert_eq!(g.stack.len(), 1);
        let ts = &g.stack[0].targets;
        assert!(ts.contains(&O(x)));
        assert_eq!(ts.contains(&P(B)), !blim);
        assert!(d.prompts.is_empty());
        let invalid = matches!(c.id, 6899 | 34416) && mode > 0;
        if invalid {
            if mode == 1 {
                modify(&mut g, x, Modification::ChangeController(C))
            } else {
                assert!(g.leave_game(B).unwrap());
                fresh(&mut g)
            }
        }
        d.decline = blim || c.id == 34420 && mode == 1;
        pop(&mut g, &mut d);
        if blim {
            assert!(!d.prompts.contains(&B));
            ctrl(&g, x, if invalid { C } else { B });
            for (p, start, loss) in [(A, 20, 1), (B, 16, 2), (C, 20, 0)] {
                let l = if invalid { 0 } else { loss };
                let pl = g.player(p).unwrap();
                assert_eq!((pl.life, pl.hand.len()), (start - l, 4 - l as usize));
            }
            if c.id == 6901 {
                remove(&mut g, s);
                clean(&mut g);
                ctrl(&g, x, B);
                assert!(g.leave_game(B).unwrap());
                fresh(&mut g);
                ctrl(&g, x, A)
            }
        } else {
            drain(&mut g, &mut d);
            if invalid || d.decline {
                assert!(g.stack.is_empty());
                ctrl(&g, x, if invalid && mode == 1 { C } else { A });
                assert_eq!(
                    d.prompts.is_empty(),
                    invalid,
                    "Iroh invalidation variant {mode}, prompted {:?}",
                    d.prompts
                )
            } else {
                assert_eq!(d.prompts, vec![A]);
                ctrl(&g, x, B);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut d);
                if c.id == 34415 {
                    assert!(g.leave_game(B).unwrap());
                    fresh(&mut g);
                    ctrl(&g, x, A)
                }
                if c.id == 34417 {
                    assert!(g.leave_game(A).unwrap());
                    assert!(!g.battlefield.contains(&x));
                    ctrl(&g, y, C)
                }
            }
        }
    }
}
fn pirates(c: &Case) {
    for alt in [false, true] {
        let mut g = three();
        let x = add(&mut g, B, 1);
        let y = add(&mut g, C, 1);
        let mut d = Pick {
            targets: vec![O(if c.id == 547 && alt { y } else { x })],
            ..Default::default()
        };
        let mut attackers = vec![];
        let n = if matches!(c.id, 548 | 551) && alt {
            2
        } else {
            3
        };
        for p in [B, C] {
            if p == C && c.id != 547 {
                continue;
            }
            for _ in 0..n {
                attackers.push((
                    g.create_object_from_definition(&unit(1, Subtype::Pirate).build(), A, BF),
                    p,
                ))
            }
        }
        hit(&mut g, &attackers, &mut d);
        if c.id == 548 {
            hit(&mut g, &attackers[..1], &mut d)
        }
        assert_eq!(g.player(B).unwrap().life, 20 - n - i32::from(c.id == 548));
        if c.id == 546 && alt {
            for &(a, _) in &attackers {
                remove(&mut g, a)
            }
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        fresh(&mut g);
        step(&mut g, Step::End, &mut d);
        if n < 3 {
            assert!(g.stack.is_empty());
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, d.targets);
        pop(&mut g, &mut d);
        modify(&mut g, s, Modification::ChangeController(B));
        ctrl(&g, s, B);
        ctrl(&g, if d.targets[0] == O(x) { x } else { y }, A);
        clean(&mut g);
        ctrl(&g, x, if d.targets[0] == O(x) { A } else { B });
        ctrl(&g, y, if d.targets[0] == O(y) { A } else { C });
    }
}
fn etb(g: &mut GameState, c: &Case, d: &mut Pick) -> ObjectId {
    let old = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let s = g.move_object_by_effect(old, BF).unwrap();
    fresh(g);
    drain(g, d);
    assert_eq!(g.stack.len(), 1);
    s
}
fn power(g: &mut GameState, x: ObjectId, n: i32) {
    modify(
        g,
        x,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: 0,
        },
    )
}
fn tap(c: &Case) {
    for mode in 0..=if matches!(c.id, 45354 | 45357) { 0 } else { 2 } {
        let multi = c.id == 45354;
        let mut g = if multi { three() } else { game() };
        let a = add(&mut g, A, 3);
        let b = add(&mut g, B, 3);
        let big = add(&mut g, B, 5);
        let mut d = Pick {
            objects: vec![a],
            targets: vec![O(b)],
            forbidden: vec![O(big)],
            ..Default::default()
        };
        let pair = multi.then(|| {
            let x = add(&mut g, A, 3);
            let y = add(&mut g, C, 2);
            d.objects.push(x);
            d.targets.push(O(y));
            (x, y)
        });
        let s = etb(&mut g, c, &mut d);
        assert!(g.stack[0].targets.is_empty());
        if c.id == 45356 && mode == 1 {
            remove(&mut g, s)
        }
        pop(&mut g, &mut d);
        drain(&mut g, &mut d);
        if c.id == 45356 && mode == 1 {
            while !g.stack.is_empty() {
                pop(&mut g, &mut d)
            }
            ctrl(&g, b, B);
            continue;
        }
        assert!(g.is_tapped(a));
        assert_eq!(g.stack.len(), 1 + usize::from(multi));
        assert!(g.stack.iter().any(|e| e.targets == vec![O(b)]));
        if let Some((x, y)) = pair {
            assert!(g.is_tapped(x));
            assert!(g.stack.iter().any(|e| e.targets == vec![O(y)]))
        }
        match (c.id, mode) {
            (45355, 1) => power(&mut g, a, -1),
            (45355, 2) => power(&mut g, b, 1),
            (45356, 2) => remove(&mut g, s),
            (45357, _) => {
                power(&mut g, b, -1);
                g.untap(a);
                assert!(!g.is_tapped(a))
            }
            (45358, _) => {
                if mode == 2 {
                    power(&mut g, a, -1)
                }
                remove(&mut g, a)
            }
            _ => {}
        }
        while !g.stack.is_empty() {
            pop(&mut g, &mut d)
        }
        let invalid = matches!((c.id, mode), (45355, 1 | 2) | (45356, 2) | (45358, 2));
        ctrl(&g, b, if invalid { B } else { A });
        ctrl(&g, big, B);
        if let Some((_, y)) = pair {
            ctrl(&g, y, A)
        }
        if g.battlefield.contains(&s) {
            remove(&mut g, s);
            ctrl(&g, b, B)
        }
    }
}
fn ranger(c: &Case) {
    for mode in 0..=2 {
        let mut g = game();
        let x = add(&mut g, B, 1);
        let y = add(&mut g, B, 9);
        let mut d = Pick {
            objects: vec![x],
            targets: vec![O(x)],
            forbidden: vec![O(y)],
            ..Default::default()
        };
        if mode == 2 {
            d.targets.clear()
        }
        let s = etb(&mut g, c, &mut d);
        assert_eq!(g.stack[0].targets, d.targets);
        if mode == 1 {
            power(&mut g, x, 9)
        }
        pop(&mut g, &mut d);
        ctrl(&g, x, if mode == 0 { A } else { B });
        assert_eq!(g.ring_temptations(A), u32::from(mode != 1));
        if mode == 0 {
            assert_eq!(g.current_ring_bearer(A), Some(x));
            power(&mut g, x, 9);
            ctrl(&g, x, A);
            remove(&mut g, s);
            ctrl(&g, x, B)
        }
    }
}
fn glance(c: &Case) {
    for win in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let x = add(&mut g, B, 2);
        if c.id == 9767 {
            modify(&mut g, x, Modification::ChangeController(A))
        }
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        for (p, v) in [(A, if win { 5 } else { 1 }), (B, 3)] {
            g.create_object_from_definition(
                &unit(1, Subtype::Elf)
                    .mana_cost(ManaCost::from_generic(v))
                    .build(),
                p,
                Zone::Library,
            );
        }
        fresh(&mut g);
        let mut d = Pick::default();
        let mut h = g.clone();
        h.turn.active_player = B;
        h.turn.priority_player = Some(B);
        step(&mut h, Step::End, &mut d);
        assert!(h.stack.is_empty());
        step(&mut g, Step::End, &mut d);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, A);
        pop(&mut g, &mut d);
        ctrl(&g, s, A);
        ctrl(&g, x, if win { A } else { B });
        remove(&mut g, s);
        clean(&mut g);
        ctrl(&g, x, if win { A } else { B });
    }
}
fn aura(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let land = c.id == 30633;
    let (a, x) = if land {
        (named("annex", "Annex"), named("island", "Island"))
    } else {
        (
            named("confiscate", "Confiscate"),
            unit(1, Subtype::Elf).build(),
        )
    };
    let x = g.create_object_from_definition(&x, B, BF);
    let a = g.create_object_from_definition(&a, A, BF);
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    fresh(&mut g);
    ctrl(&g, x, A);
    let mut d = Pick::default();
    if land {
        remove(&mut g, s);
        drain(&mut g, &mut d)
    } else {
        step(&mut g, Step::End, &mut d)
    }
    assert_eq!(g.stack.len(), 1);
    pop(&mut g, &mut d);
    ctrl(&g, x, B);
    ctrl(&g, a, A);
    assert_eq!(
        g.object(a).unwrap().attached_to,
        Some(AttachmentTarget::Object(x))
    );
}
fn last(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    fresh(g);
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects)),
            _ => None,
        })
        .last()
        .unwrap();
    let req = requirements(g, &p, A, Some(s), None);
    let mut e = StackEntry::ability(s, A, p).with_ability_index(idx);
    e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
}
fn rotation(c: &Case) {
    let mut g = three();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = add(&mut g, A, 1);
    let y = add(&mut g, B, 1);
    let z = add(&mut g, C, 1);
    let l = g.create_object_from_definition(&named("island", "Island"), B, BF);
    last(&mut g, s, vec![]);
    pop(&mut g, &mut Pick::default());
    ctrl(&g, s, A);
    ctrl(&g, l, B);
    let reverse = g.current_controller(x) == Some(C);
    let next = if reverse { C } else { B };
    ctrl(&g, x, next);
    ctrl(&g, y, if reverse { A } else { C });
    ctrl(&g, z, if reverse { B } else { A });
    assert!(g.leave_game(next).unwrap());
    fresh(&mut g);
    ctrl(&g, x, A);
    assert!(!g.battlefield.contains(&if reverse { z } else { y }));
}
fn expiry(c: &Case) {
    for before in [true, false] {
        let mut g = game();
        let s = g.create_object_from_definition(c.faces.last().unwrap(), A, BF);
        let x = g.create_object_from_definition(&unit(2, Subtype::Vampire).build(), B, BF);
        last(&mut g, s, vec![O(x)]);
        if before {
            modify(&mut g, s, Modification::ChangeController(B))
        }
        pop(&mut g, &mut Pick::default());
        let permanent = c.id == 60849;
        ctrl(&g, x, if before && !permanent { B } else { A });
        remove(&mut g, s);
        clean(&mut g);
        ctrl(&g, x, if permanent { A } else { B });
    }
}
fn bard(c: &Case) {
    let limit = if matches!(c.id, 5249 | 5256) { 3 } else { 1 };
    for n in 0..=limit {
        let mut g = three();
        let mut d = Pick::default();
        let s = g.create_object_from_definition(&named("mirror-gallery", "Mirror Gallery"), A, BF);
        for _ in 0..n {
            g.create_object_from_definition(&c.def, A, BF);
        }
        fresh(&mut g);
        let count = 1usize << n;
        if c.id == 5252 {
            let id =
                g.create_object_from_definition(&unit(2, Subtype::Elf).myriad().build(), A, BF);
            g.remove_summoning_sickness(id);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.mark_combat_phase_started();
            fresh(&mut g);
            let mut cs = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut cs,
                &mut q,
                &[AttackerDeclaration {
                    creature: id,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.combat = Some(cs);
            queue(&mut g, q, &mut d);
            pop(&mut g, &mut d);
            let copies: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| x != id && g.object(x).unwrap().name == "Witness")
                .collect();
            assert_eq!(copies.len(), count);
            step(&mut g, Step::EndCombat, &mut d);
            assert!(!g.stack.is_empty());
            while !g.stack.is_empty() {
                pop(&mut g, &mut d)
            }
            assert!(copies.iter().all(|x| !g.battlefield.contains(x)));
            assert!(g.battlefield.contains(&id));
            continue;
        }
        let e = match c.id {
            5249 => {
                for _ in 0..10 {
                    g.create_object_from_definition(
                        &unit(1, Subtype::Elf).build(),
                        A,
                        Zone::Library,
                    );
                }
                Effect::draw(1)
            }
            5250 => Effect::create_tokens(
                unit(3, Subtype::Elf)
                    .with_trigger(
                        ironsmith::triggers::Trigger::enters_battlefield(
                            ironsmith::ObjectFilter::creature(),
                            None,
                        ),
                        vec![Effect::gain_life(1)],
                    )
                    .build(),
                1,
            ),
            5251 => {
                g.create_object_from_definition(
                    &named("bilbo-fellow-conspirator", "Bilbo, Fellow Conspirator"),
                    A,
                    BF,
                );
                Effect::create_tokens(food_token_definition(), 1)
            }
            5256 => Effect::create_tokens(food_token_definition(), 1),
            _ => unreachable!(),
        };
        fresh(&mut g);
        g.push_to_stack(StackEntry::ability(s, A, vec![e]));
        pop(&mut g, &mut d);
        let num = |t: Subtype| {
            g.battlefield
                .iter()
                .filter(|&&x| g.current_subtypes(x).unwrap().contains(&t))
                .count()
        };
        match c.id {
            5249 => assert_eq!(g.player(A).unwrap().hand.len(), count),
            5250 => {
                assert_eq!(num(Subtype::Elf), count);
                for &x in &g.battlefield {
                    if g.object(x).unwrap().name == "Witness" {
                        assert_eq!(
                            (g.current_power(x), g.current_toughness(x)),
                            (Some(3), Some(6))
                        )
                    }
                }
                // Each entrant must see every other simultaneous arrival, including itself.
                drain(&mut g, &mut d);
                assert_eq!(g.stack.len(), count * count)
            }
            5251 => assert_eq!((num(Subtype::Food), num(Subtype::Treasure)), (count, count)),
            5256 => assert_eq!(num(Subtype::Food), count),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "gift" => gift(c),
        "pirates" => pirates(c),
        "rotation" => rotation(c),
        "tap" => tap(c),
        "glance" => glance(c),
        "aura" => aura(c),
        "ranger" => ranger(c),
        "expiry" => expiry(c),
        "bard" => bard(c),
        _ => unreachable!(),
    }
}
