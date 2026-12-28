//! Check turn boundaries, player-specific history and shared life totals.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker,
    Effect, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const D: PlayerId = PlayerId(3);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, p).with_targets(targets));
    g.find_object_by_stable_id(stable).unwrap()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    let d = body();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn lost(g: &GameState, p: PlayerId) -> bool {
    g.player(p).unwrap().has_lost
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn history(g: &GameState, p: PlayerId, gain: u32, loss: u32) {
    let h = &g.turn_store.turn_history;
    assert_eq!(
        (
            h.total_life_gained_for_players(&[p]),
            h.total_life_lost_for_players(&[p])
        ),
        (gain, loss)
    );
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn combat(g: &mut GameState, id: ObjectId, t: &CombatState) -> TriggerQueue {
    let ev = execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn queue(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), n, "trigger count for {id:?}");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn phase(g: &mut GameState, id: ObjectId, upkeep: bool, n: usize) {
    let q = step(g, upkeep);
    queue(g, q, id, n);
}
fn pending(g: &mut GameState, id: ObjectId, n: usize) {
    let q = drain(g, id);
    queue(g, q, id, n);
}
fn accept(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
}
fn hit(g: &mut GameState, p: PlayerId, n: i32) {
    act(
        g,
        if p == A { B } else { A },
        vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p))],
    );
}
fn past(c: &Case) {
    let opp = c.name == "Feast on the Fallen";
    let soldier = c.name == "First Response";
    let p = if opp { B } else { A };
    for n in [0, 2, 8] {
        let mut g = game();
        g.turn.active_player = B;
        hit(&mut g, if opp { A } else { B }, 3);
        if n > 0 {
            hit(&mut g, p, n);
        }
        assert_eq!(life(&g, p), 20 - n);
        act(&mut g, p, vec![Effect::gain_life(9)]);
        history(&g, p, 9, n as u32);
        let witness = creature(&mut g, "Witness", 1, 2);
        let id = put(&mut g, &c.def, A);
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
        assert_eq!(
            g.turn_store
                .previous_turn_history
                .total_life_lost_for_players(&[p]),
            n as u32
        );
        phase(&mut g, id, true, usize::from(n > 0));
        if n > 0 {
            resolve(&mut g);
        }
        if soldier {
            assert_eq!(g.battlefield.len(), 2 + usize::from(n > 0));
            if n > 0 {
                let token = *g
                    .battlefield
                    .iter()
                    .find(|&&x| x != witness && x != id)
                    .unwrap();
                assert!(g.current_has_subtype(token, Subtype::Soldier));
                assert_eq!(g.current_power(token), Some(1));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                assert!(!ironsmith::can_attack(g.object(token).unwrap(), &g));
                g.remove_summoning_sickness(token);
                assert!(ironsmith::can_attack(g.object(token).unwrap(), &g));
            }
        } else {
            assert_eq!(
                g.counter_count(if opp { witness } else { id }, PLUS),
                u32::from(n > 0)
            );
        }
        g.next_turn();
        assert_eq!(
            g.turn_store
                .previous_turn_history
                .total_life_lost_for_players(&[p]),
            0
        );
        phase(&mut g, id, true, 0);
    }
}
fn ascend(c: &Case) {
    if c.id == 7201 {
        for both in [false, true] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            let victim = put(&mut g, &body(), B);
            g.add_counters(id, CounterType::Quest, 3);
            assert_eq!(g.counter_count(id, CounterType::Quest), 3);
            act(
                &mut g,
                A,
                vec![Effect::destroy_all(if both {
                    ironsmith::ObjectFilter::permanent()
                } else {
                    ironsmith::ObjectFilter::creature()
                })],
            );
            assert!(!g.battlefield.contains(&victim));
            assert_eq!(g.battlefield.contains(&id), !both);
            pending(&mut g, id, usize::from(!both));
            if !both {
                accept(&mut g);
                assert_eq!((life(&g, A), life(&g, B)), (22, 18));
            }
        }
    } else if c.id == 39919 {
        for timing in 0..3 {
            let mut g = game();
            g.turn.active_player = B;
            let id = put(&mut g, &c.def, A);
            if timing == 0 {
                hit(&mut g, A, 1);
            }
            phase(&mut g, id, false, usize::from(timing != 0));
            if timing == 1 {
                hit(&mut g, A, 1);
            }
            if timing != 0 {
                accept(&mut g);
            }
            assert_eq!(
                g.counter_count(id, CounterType::Quest),
                u32::from(timing == 2)
            );
        }
    } else if c.id == 7485 {
        for n in [1, 2, 4] {
            let mut g = game();
            hit(&mut g, A, 2);
            hit(&mut g, A, n);
            act(&mut g, A, vec![Effect::lose_life(4), Effect::gain_life(11)]);
            let id = put(&mut g, &c.def, A);
            phase(&mut g, id, false, usize::from(n >= 2));
            if n >= 2 {
                resolve(&mut g);
            }
            assert_eq!(g.battlefield.contains(&id), n < 2);
        }
    } else {
        let knight = c.name.starts_with("Knight");
        for (x, y) in [(1, 1), (2, 2), (2, 4), (4, 0)] {
            let mut g = table(false);
            for (p, n) in [(B, x), (C, y)] {
                if n > 0 {
                    if n == 4 {
                        act(&mut g, p, vec![Effect::pay_life(2), Effect::pay_life(2)]);
                    } else {
                        act(&mut g, p, vec![Effect::lose_life(n)]);
                    }
                    act(&mut g, p, vec![Effect::gain_life(6)]);
                }
            }
            let id = put(&mut g, &c.def, A);
            let ok = x.max(y) >= if knight { 4 } else { 2 };
            phase(&mut g, id, false, usize::from(ok));
            if ok {
                accept(&mut g);
            } else {
                hit(&mut g, B, 4);
                pending(&mut g, id, 0);
            }
            assert_eq!(
                g.counter_count(id, if knight { PLUS } else { CounterType::Quest }),
                u32::from(ok)
            );
        }
    }
}
fn new(c: &Case) {
    for n in [0, 5] {
        let mut g = table(false);
        hit(&mut g, A, 3);
        if n > 0 {
            hit(&mut g, B, n);
            act(&mut g, B, vec![Effect::gain_life(10)]);
            if c.id == 14320 {
                g.concede_game(B).unwrap();
            }
        }
        let id = cast(&mut g, &c.def, A, vec![]);
        assert_eq!(g.counter_count(id, PLUS), n as u32);
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&id), n > 0);
        assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(n == 0));
    }
}
fn first(c: &Case) {
    let loss = c.id == 71988;
    let dead = c.id == 15944;
    for early in [false, true] {
        let mut g = game();
        library(&mut g, A, 3);
        if loss {
            g.turn.active_player = B;
        }
        let event = |g: &mut GameState| {
            if loss {
                hit(g, B, 3)
            } else {
                act(g, A, vec![Effect::gain_life(6)])
            }
        };
        if early {
            event(&mut g);
            try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new()).unwrap();
        }
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if dead {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        event(&mut g);
        pending(&mut g, id, usize::from(!early));
        if !early {
            resolve(&mut g);
        }
        event(&mut g);
        pending(&mut g, id, 0);
        match c.id {
            71988 => {
                assert_eq!(g.counter_count(id, PLUS), u32::from(!early));
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!early));
            }
            15944 => assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!early)),
            10151 | 10152 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| x != id && g.current_has_subtype(x, Subtype::Cat))
                    .count(),
                usize::from(!early)
            ),
            72124 => {
                g.next_turn();
                event(&mut g);
                pending(&mut g, id, 1);
            }
            _ => unreachable!(),
        }
    }
}
fn gift(c: &Case) {
    if c.id == 39938 {
        for (gain, loss) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            if gain {
                act(&mut g, A, vec![Effect::gain_life(3)]);
            }
            if loss {
                hit(&mut g, A, 1);
            }
            phase(
                &mut g,
                id,
                false,
                usize::from(gain) + usize::from(gain && loss),
            );
            act(&mut g, A, vec![Effect::gain_life(3), Effect::lose_life(3)]);
            while !g.stack.is_empty() {
                resolve(&mut g);
            }
            pending(&mut g, id, 0);
            assert_eq!(g.battlefield.len(), 1 + usize::from(gain && loss));
            assert_eq!(life(&g, B), 20 - i32::from(gain));
        }
    } else if c.id == 39455 {
        for before in [false, true] {
            let mut g = game();
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let id = put(&mut g, &c.faces[0], A);
            let d = CardDefinitionBuilder::new(CardId::new(), "End gain")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::triggered(
                    ironsmith::triggers::Trigger::beginning_of_end_step(
                        ironsmith::PlayerFilter::Any,
                    ),
                    vec![Effect::gain_life(4)],
                ))
                .build();
            let watcher = put(&mut g, &d, A);
            if before {
                act(&mut g, A, vec![Effect::gain_life(3)]);
            }
            let q = step(&mut g, false);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == id).count(),
                usize::from(before)
            );
            queue(&mut g, q, watcher, 1);
            resolve(&mut g);
            assert_eq!(life(&g, A), if before { 27 } else { 24 });
            pending(&mut g, id, 0);
        }
    } else {
        let threshold = match c.id {
            72031 => 4,
            53445 | 75622 => 1,
            _ => 3,
        };
        let defs = if c.id == 53445 {
            assert_eq!(c.faces.len(), 2);
            c.faces.iter().collect::<Vec<_>>()
        } else {
            vec![&c.def]
        };
        for d in defs {
            for n in [threshold - 1, threshold, 10] {
                let mut g = table(false);
                library(&mut g, A, 2);
                let id = put(&mut g, d, A);
                for p in [B, C, D] {
                    put(&mut g, &body(), p);
                }
                if n > 0 {
                    act(&mut g, A, vec![Effect::gain_life(1)]);
                }
                if n > 1 {
                    act(&mut g, A, vec![Effect::gain_life(n - 1)]);
                }
                act(&mut g, A, vec![Effect::lose_life(n + 1)]);
                let ok = n >= threshold;
                phase(&mut g, id, false, usize::from(ok));
                if ok {
                    resolve(&mut g);
                }
                match c.id {
                    66984 => assert_eq!(g.player(A).unwrap().hand.len(), usize::from(ok)),
                    32892 => {
                        for p in [B, C, D] {
                            assert_eq!(life(&g, p), if ok { 17 } else { 20 });
                        }
                    }
                    75622 => {
                        for p in [B, C, D] {
                            assert_eq!(g.player(p).unwrap().graveyard.len(), usize::from(ok));
                        }
                    }
                    _ => {
                        assert_eq!(g.battlefield.len(), 4 + usize::from(ok));
                        if ok {
                            let token = *g.battlefield.last().unwrap();
                            let name = match c.id {
                                28767 => "Griffin",
                                29427 => "Bird",
                                53445 => "Blood",
                                72031 => "Angel",
                                _ => unreachable!(),
                            };
                            assert_eq!(
                                g.current_name(token).unwrap().trim_end_matches(" Token"),
                                name
                            );
                        }
                    }
                }
            }
        }
    }
}
fn activation(c: &Case, id: ObjectId, i: usize) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| {
            if let AbilityKind::Activated(x) = &a.kind {
                // Kaito also has ninjutsu, which is not a loyalty ability.
                if matches!(c.id, 35779 | 35782) && !x.is_loyalty_ability() {
                    return None;
                }
                Some(x.effects.clone())
            } else {
                None
            }
        })
        .nth(i)
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn players(c: &Case) {
    let departure = matches!(c.id, 5894 | 35779 | 66294);
    for (n, leaves) in [
        (0usize, false),
        (1, false),
        (2, false),
        (0, true),
        (1, true),
        (2, true),
    ] {
        if leaves && !departure {
            continue;
        }
        let mut g = table(false);
        let id = put(&mut g, &c.def, A);
        library(&mut g, A, 6);
        for &p in [A, B, C].iter().take(n + 1) {
            act(
                &mut g,
                p,
                vec![
                    Effect::gain_life(6),
                    Effect::pay_life(1),
                    Effect::lose_life(2),
                ],
            );
            assert_eq!(life(&g, p), 23);
        }
        if leaves {
            g.concede_game(B).unwrap();
            assert!(lost(&g, B));
        }
        match c.id {
            35779 | 35782 => {
                play(&mut g, activation(c, id, 1));
                assert_eq!(g.player(A).unwrap().hand.len(), n);
            }
            5894 => {
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                queue(&mut g, q, id, 1);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().mana_pool.colorless, 2 * n as u64);
            }
            _ => {
                phase(&mut g, id, false, 1);
                resolve(&mut g);
                let blood = c.id == 63237;
                let name = if blood { Subtype::Blood } else { Subtype::Clue };
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, name))
                        .count(),
                    n + usize::from(blood)
                );
            }
        }
    }
}
fn frodo(c: &Case) {
    for n in [2, 3, 9] {
        let mut g = game();
        act(
            &mut g,
            A,
            vec![
                Effect::gain_life(1),
                Effect::gain_life(n - 1),
                Effect::lose_life(n + 1),
            ],
        );
        let id = put(&mut g, &c.def, A);
        g.remove_summoning_sickness(id);
        let mut q = TriggerQueue::new();
        let mut combat = CombatState::default();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        queue(&mut g, q, id, usize::from(n >= 3));
        act(&mut g, A, vec![Effect::gain_life(7)]);
        if n >= 3 {
            resolve(&mut g);
        }
        pending(&mut g, id, 0);
        assert_eq!(g.player(A).unwrap().ring_temptations, u32::from(n >= 3));
    }
}
fn strike(c: &Case) {
    let mut g = game();
    match c.id {
        61215 | 61216 | 39593 => {
            let link = c.id != 61216;
            let mut d = c.def.clone();
            if link {
                d.abilities
                    .push(Ability::static_ability(StaticAbility::lifelink()));
            }
            let id = put(&mut g, &d, A);
            g.write_life_total(A, 1);
            if !link {
                g.write_life_total(B, 1);
            }
            phase(&mut g, id, true, 1);
            resolve(&mut g);
            let expected = match c.id {
                61215 => (2, 19),
                61216 => (0, 0),
                _ => (1, 20),
            };
            assert_eq!((life(&g, A), life(&g, B)), expected);
            if c.id == 39593 {
                history(&g, A, 7, 7);
            } else if link {
                history(&g, A, 2, 1);
            }
            sba(&mut g);
            assert_eq!((lost(&g, A), lost(&g, B)), (!link, !link));
        }
        39594 | 39595 => {
            let id = put(&mut g, &c.def, A);
            let second = if c.id == 39595 {
                put(&mut g, &c.def, A)
            } else {
                put(&mut g, &body(), A)
            };
            let mut q = step(&mut g, true);
            assert_eq!(q.entries.len(), if c.id == 39595 { 2 } else { 1 });
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            let top = g.stack.last().unwrap().object_id;
            resolve(&mut g);
            assert_eq!(g.battlefield.as_slice(), &[top]);
            assert!(top == id || top == second);
            if c.id == 39595 {
                resolve(&mut g);
                assert!(g.battlefield.is_empty());
            }
            assert_eq!(life(&g, A), 20);
        }
        17179 | 17180 => {
            for n in [13, 1] {
                let mut h = game();
                h.write_life_total(A, n);
                h.write_life_total(B, 1);
                let id = cast(&mut h, &c.def, A, vec![]);
                pending(&mut h, id, 1);
                resolve(&mut h);
                assert_eq!((life(&h, A), life(&h, B)), (if n == 13 { 8 } else { 0 }, 0));
                sba(&mut h);
                assert_eq!((lost(&h, A), lost(&h, B)), (n == 1, true));
            }
        }
        17098 => {
            let mut h = table(false);
            let id = put(&mut h, &c.def, A);
            for n in [1, 10] {
                act(&mut h, A, vec![Effect::gain_life(n)]);
                pending(&mut h, id, 1);
                resolve(&mut h);
            }
            for p in [B, C, D] {
                assert_eq!(life(&h, p), 18);
            }
            assert_eq!(life(&h, A), 31);
        }
        24840 | 24841 => {
            for (p, n) in [(A, 3), (B, 10)] {
                let mut h = game();
                h.turn.active_player = p;
                h.write_life_total(A, n);
                let id = put(&mut h, &c.def, A);
                phase(&mut h, id, false, 1);
                resolve(&mut h);
                assert_eq!((life(&h, A), life(&h, B)), (5, 20));
                history(&h, A, (5 - n).max(0) as u32, (n - 5).max(0) as u32);
            }
        }
        66511 => {
            for n in [2, 4, 7] {
                let mut h = game();
                let id = put(&mut h, &c.def, A);
                for _ in 0..n {
                    h.create_object_from_definition(&body(), A, Zone::Hand);
                }
                phase(&mut h, id, true, 1);
                resolve(&mut h);
                assert_eq!(life(&h, A), 20 + (n - 4).max(0));
                history(&h, A, (n - 4).max(0) as u32, 0);
            }
        }
        7886 | 7888 => {
            for count in 0..=2 {
                let mut h = game();
                h.write_life_total(A, 3);
                for _ in 0..count {
                    put(&mut h, &c.def, A);
                }
                act(&mut h, A, vec![Effect::set_life_total(10)]);
                assert_eq!(life(&h, A), 3 + 7 * (1 << count));
                act(&mut h, A, vec![Effect::set_life_total(2)]);
                assert_eq!(life(&h, A), 2);
            }
        }
        _ => unreachable!(),
    }
}
fn pools(g: &GameState, x: i32, y: i32) {
    assert_eq!([A, B, C, D].map(|p| life(g, p)), [x, x, y, y]);
}
fn team(c: &Case) {
    let mut g = table(true);
    pools(&g, 30, 30);
    match c.id {
        2436 => {
            let id = put(&mut g, &c.def, A);
            for p in [C, D] {
                for _ in 0..2 {
                    g.create_object_from_definition(&body(), p, Zone::Hand);
                }
            }
            play(&mut g, activation(c, id, 0));
            pools(&g, 30, 26);
            for p in [C, D] {
                assert_eq!(g.player(p).unwrap().hand.len(), 1);
                assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
            }
            g.create_object_from_definition(&body(), D, Zone::Graveyard);
            play(&mut g, activation(c, id, 2));
            pools(&g, 30, 23);
        }
        3143 => {
            let id = put(&mut g, &c.def, A);
            hit(&mut g, C, 2);
            hit(&mut g, D, 2);
            pools(&g, 30, 26);
            phase(&mut g, id, false, 1);
            resolve(&mut g);
            pools(&g, 30, 22);
            for p in [C, D] {
                history(&g, p, 0, 4);
            }
        }
        3640 => {
            for vampire in [false, true] {
                let mut h = table(true);
                let d = CardDefinitionBuilder::new(CardId::new(), "Vampire")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Vampire])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                put(&mut h, &d, if vampire { A } else { B });
                for p in [B, C, D] {
                    for _ in 0..3 {
                        h.create_object_from_definition(&body(), p, Zone::Hand);
                    }
                }
                cast(&mut h, &c.def, A, vec![]);
                pools(
                    &h,
                    if vampire { 32 } else { 30 },
                    if vampire { 26 } else { 30 },
                );
                for p in [B, C, D] {
                    assert_eq!(h.player(p).unwrap().hand.len(), if p == B { 3 } else { 1 });
                }
            }
        }
        10446 | 51330 | 73259 => {
            let id = put(&mut g, &c.def, A);
            let src = if c.id == 73259 {
                id
            } else {
                let x = creature(&mut g, "Attacker", 1, 1);
                assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
                x
            };
            g.write_life_total(B, 11);
            g.write_life_total(C, 20);
            let mut t = CombatState::default();
            t.attackers.push(AttackerInfo {
                creature: src,
                target: AttackTarget::Player(D),
            });
            let q = combat(&mut g, id, &t);
            queue(&mut g, q, id, 1);
            if c.id == 10446 {
                pools(&g, 11, 16);
                resolve(&mut g);
                pools(&g, 22, 16);
                history(&g, A, 11, 0);
                history(&g, B, 0, 0);
            } else {
                pools(&g, 11, 19);
                resolve(&mut g);
                pools(&g, 11, 9);
                history(&g, D, 0, 11);
                history(&g, C, 0, 0);
            }
        }
        28077 | 72085 => {
            let id = put(&mut g, &c.def, A);
            let gain = c.id == 72085;
            hit(&mut g, B, 2);
            pools(&g, 28, 30);
            pending(&mut g, id, 0);
            act(&mut g, B, vec![Effect::gain_life(4)]);
            pools(&g, 32, 30);
            pending(&mut g, id, 0);
            hit(&mut g, A, 2);
            pending(&mut g, id, 1);
            resolve(&mut g);
            act(&mut g, A, vec![Effect::gain_life(4)]);
            pending(&mut g, id, usize::from(gain));
            if gain {
                resolve(&mut g);
                assert_eq!(g.counter_count(id, PLUS), 2);
            }
        }
        30103 => {
            let id = put(&mut g, &c.def, A);
            phase(&mut g, id, true, 2);
            resolve(&mut g);
            pools(&g, 15, 30);
            resolve(&mut g);
            pools(&g, 7, 30);
        }
        34298 => {
            g.write_life_total(B, 8);
            library(&mut g, A, 30);
            library(&mut g, B, 5);
            cast(&mut g, &c.def, A, vec![]);
            pools(&g, 30, 30);
            history(&g, A, 22, 0);
            history(&g, B, 0, 0);
        }
        53189 => {
            g.write_life_total(B, 13);
            g.write_life_total(D, 21);
            cast(&mut g, &c.def, A, vec![]);
            pools(&g, 13, 13);
            let mut losses =
                [C, D].map(|p| g.turn_store.turn_history.total_life_lost_for_players(&[p]));
            losses.sort();
            assert_eq!(losses, [0, 8]);
        }
        60890 => {
            let id = put(&mut g, &c.def, A);
            g.write_life_total(B, 13);
            g.write_life_total(D, 21);
            for p in [B, C] {
                play(
                    &mut g,
                    activation(c, id, 0).with_targets(vec![Target::Player(A), Target::Player(p)]),
                );
                if p == B {
                    pools(&g, 13, 21);
                } else {
                    pools(&g, 21, 13);
                }
            }
        }
        68683 => {
            for (hp, op) in [(30, 1), (31, 2), (29, 1), (29, 2)] {
                let mut h = table(true);
                h.write_life_total(B, hp);
                for p in [A, B, B, B, C, D] {
                    put(&mut h, &body(), p);
                }
                if op == 2 {
                    put(&mut h, &body(), D);
                }
                let n = h.battlefield.len();
                cast(&mut h, &c.def, A, vec![]);
                pools(&h, hp + if hp < 30 { 6 } else { 0 }, 30);
                assert_eq!(h.battlefield.len(), n + if op > 1 { 3 } else { 0 });
            }
        }
        73514 => {
            let id = put(&mut g, &c.def, A);
            play(&mut g, activation(c, id, 1));
            act(&mut g, B, vec![Effect::gain_life(3)]);
            pending(&mut g, id, 0);
            act(&mut g, A, vec![Effect::gain_life(5)]);
            pending(&mut g, id, 1);
            resolve(&mut g);
            pools(&g, 38, 20);
        }
        73867 => {
            act(&mut g, B, vec![Effect::gain_life(5)]);
            let first = cast(&mut g, &c.def, A, vec![]);
            assert_eq!(g.counter_count(first, PLUS), 0);
            act(&mut g, A, vec![Effect::gain_life(2)]);
            pools(&g, 37, 30);
            let second = cast(&mut g, &c.def, A, vec![]);
            assert_eq!(g.counter_count(second, PLUS), 2);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "team" => team(c),
        "past" => past(c),
        "ascend" => ascend(c),
        "new" => new(c),
        "first" => first(c),
        "gift" => gift(c),
        "players" => players(c),
        "strike" => strike(c),
        "frodo" => frodo(c),
        _ => unreachable!(),
    }
}
