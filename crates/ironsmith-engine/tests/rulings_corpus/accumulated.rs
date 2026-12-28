//! Resolve each trigger independently and check what the next event can trigger.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect, ObjectKind,
    PlayerFilter, StackEntry, Step, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations, check_triggers,
    combat_state::declare_blockers,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::queue_block_declaration_events,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
#[derive(Default)]
struct Plan {
    reverse: bool,
    decline: bool,
    orders: usize,
    options: usize,
    targets: Vec<Target>,
}
impl DecisionMaker for Plan {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.orders += 1;
        let mut v = c.items.iter().map(|o| o.0).collect::<Vec<_>>();
        if self.reverse {
            v.reverse();
        }
        v
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.options += 1;
        !self.decline && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let mut v = vec![];
        for r in &c.requirements {
            for t in self.targets.iter().chain(r.legal_targets.iter()) {
                if v.len() >= r.min_targets.max(1) {
                    break;
                }
                if r.legal_targets.contains(t) && !v.contains(t) {
                    v.push(*t);
                }
            }
        }
        v
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(if self.decline { c.min } else { c.min.max(1) })
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn hit(g: &GameState, x: ObjectId) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(B),
            1,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn blocks(g: &mut GameState, pairs: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.refresh_continuous_state().unwrap();
    let mut cs = g.combat.take().unwrap();
    declare_blockers(g, &mut cs, pairs.to_vec()).unwrap();
    g.combat = Some(cs.clone());
    let mut q = TriggerQueue::new();
    queue_block_declaration_events(g, &cs, &mut q, pairs, None);
    q
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(g: &mut GameState, p: PlayerId, n: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(n, 8))
        .build();
    g.create_object_from_definition(&d, p, BF)
}
fn blocked(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = if c.id == 68548 { body(&mut g, A, 2) } else { s };
    let base = g.calculated_power(x).unwrap();
    let open = body(&mut g, A, 1);
    let y = body(&mut g, B, 3);
    let z = body(&mut g, B, 5);
    let gear = add(&mut g, "Bonesplitter", B, BF);
    let _ = attack(&mut g, &[x, open]);
    g.turn.step = Some(Step::DeclareBlockers);
    if c.id == 68548 {
        let mut h = g.clone();
        assert!(blocks(&mut h, &[]).entries.is_empty());
    }
    let mut q = blocks(&mut g, &[(y, x), (z, x)]);
    q.entries.retain(|e| e.source == s);
    let count = if matches!(c.id, 16169 | 55320 | 55321 | 68548 | 72211) {
        1
    } else {
        2
    };
    put(&mut g, &mut dm, q, count);
    if c.id == 3987 {
        g.move_object_by_effect(z, GY).unwrap();
    }
    if c.id == 58191 {
        for i in [y, z] {
            g.add_counters(i, PLUS, 1);
        }
    }
    let mut values = vec![];
    for _ in 0..count {
        resolve(&mut g, &mut dm);
        values.push(g.calculated_power(x));
    }
    match c.id {
        3987 | 3988 => {
            assert_eq!(g.player(B).unwrap().life, 14);
            assert_eq!(g.damage_on(y), 3);
            if c.id == 3988 {
                assert_eq!(g.damage_on(z), 3);
            }
        }
        16169 | 72211 => {
            assert_eq!(g.calculated_power(x), Some(base + 1));
            g.move_object_by_effect(z, GY).unwrap();
            assert_eq!(g.calculated_power(x), Some(base + 1));
        }
        47233 | 59557 => assert_eq!((g.damage_on(y), g.damage_on(z)), (1, 1)),
        55320 | 55321 => {
            assert!(!g.battlefield.contains(&gear));
            assert_eq!(g.turn.step, Some(Step::DeclareBlockers));
        }
        58190..=58192 => {
            let after = g.calculated_power(x);
            values.sort();
            assert_eq!(
                values,
                if c.id == 58191 {
                    vec![Some(4), Some(6)]
                } else {
                    vec![Some(3), Some(5)]
                }
            );
            for i in [y, z] {
                g.add_counters(i, PLUS, 3);
            }
            assert_eq!(g.calculated_power(x), after);
        }
        68548 => {
            assert!(g.battlefield.contains(&open));
            assert_ne!(g.battlefield.contains(&x), g.battlefield.contains(&y));
            assert_eq!(g.battlefield.contains(&y), g.battlefield.contains(&z));
        }
        _ => unreachable!(),
    }
}
fn assaults(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    match c.id {
        24336 | 24337 => {
            let second = g.create_object_from_definition(&c.def, A, BF);
            let p = if c.id == 24336 { A } else { B };
            dm.targets.push(Target::Player(p));
            for _ in 0..15 {
                add(&mut g, "Island", p, Library);
            }
            let q = attack(&mut g, &[s, second]);
            put(&mut g, &mut dm, q, 2);
            for n in [7, 3] {
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(p).unwrap().library.len(), n);
            }
        }
        31271 | 52254 => {
            let base = g.calculated_power(s).unwrap();
            for n in [2, 4] {
                g.untap(s);
                g.combat = None;
                g.mark_combat_phase_started();
                let q = attack(&mut g, &[s]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(s), Some(base + n));
            }
        }
        73276 => {
            g.create_object_from_definition(&c.def, A, BF);
            g.refresh_continuous_state().unwrap();
            let q = hit(&g, s);
            put(&mut g, &mut dm, q, 2);
            for n in 1..=2 {
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().poison_counters, n);
            }
        }
        19715 => {
            let y = body(&mut g, A, 3);
            let second = g.create_object_from_definition(&c.def, A, BF);
            for a in [s, second] {
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(y)));
            }
            for _ in 0..4 {
                add(&mut g, "Forest", B, BF);
            }
            g.refresh_continuous_state().unwrap();
            let q = attack(&mut g, &[y]);
            put(&mut g, &mut dm, q, 2);
            for n in [2, 4] {
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            }
        }
        _ => unreachable!(),
    }
}
fn draw(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    g.create_object_from_definition(&c.def, A, BF);
    for p in [A, B] {
        for _ in 0..6 {
            add(&mut g, "Island", p, Library);
        }
    }
    if c.id == 12890 {
        g.create_object_from_definition(&c.def, B, BF);
        play(&mut g, Effect::target_draws(1, PlayerFilter::Specific(B)));
        gather(&mut g, &mut dm, 1);
        resolve(&mut g, &mut dm);
        gather(&mut g, &mut dm, 2);
        resolve(&mut g, &mut dm);
        assert_eq!((hand(&g, A), hand(&g, B)), (2, 3));
        gather(&mut g, &mut dm, 2);
        dm.decline = true;
        for _ in 0..3 {
            resolve(&mut g, &mut dm);
        }
        gather(&mut g, &mut dm, 0);
        return;
    }
    play(&mut g, Effect::target_draws(3, PlayerFilter::Specific(B)));
    gather(&mut g, &mut dm, 3);
    for (i, n) in [2, 2, 4].into_iter().enumerate() {
        dm.decline = i == 1;
        resolve(&mut g, &mut dm);
        if c.id == 71282 {
            assert_eq!(g.player(B).unwrap().life, 19 - i as i32);
        } else {
            assert_eq!(hand(&g, A), n);
        }
    }
}
fn deal(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn end(c: &Case) {
    for control in [false, true] {
        let mut g = game();
        let mut dm = Plan::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        match c.id {
            10460 | 10461 => {
                let small = add(&mut g, "Grizzly Bears", A, GY);
                let big = add(&mut g, "Craw Wurm", A, GY);
                dm.targets.push(Target::Object(big));
                play(&mut g, Effect::gain_life(1));
                play(&mut g, Effect::gain_life(1));
                play(&mut g, Effect::lose_life(4));
                if control {
                    play(&mut g, Effect::gain_life(4));
                }
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, 1);
                let chosen = if control { big } else { small };
                let key = g.object(chosen).unwrap().stable_id;
                assert_eq!(g.stack[0].targets, vec![Target::Object(chosen)]);
                play(&mut g, Effect::gain_life(4));
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
            18144 | 18146 => {
                let x = body(&mut g, A, 2);
                let y = body(&mut g, A, 2);
                g.set_as_commander(y, A);
                let z = body(&mut g, B, 1);
                g.refresh_continuous_state().unwrap();
                deal(&mut g, x, A, ChooseSpec::SpecificPlayer(B), 2);
                deal(
                    &mut g,
                    if control { y } else { x },
                    A,
                    ChooseSpec::SpecificObject(z),
                    3,
                );
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(g.damage_on(z), 3);
                if c.id == 18146 {
                    g.set_current_controller(x, B).unwrap();
                    g.refresh_continuous_state().unwrap();
                }
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, usize::from(!control));
                if !control {
                    resolve(&mut g, &mut dm);
                    assert_eq!(tokens(&g), 1);
                }
            }
            46098 | 46099 | 46126 | 46127 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Visitor")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(4)
                    .build();
                if !control {
                    for _ in 0..2 {
                        let x = enter(&mut g, &d, A);
                        g.move_object_by_effect(x, GY).unwrap();
                    }
                }
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, usize::from(!control));
                if !control {
                    resolve(&mut g, &mut dm);
                    if c.id < 46100 {
                        assert_eq!(g.player(B).unwrap().life, 18);
                    } else {
                        assert_eq!(tokens(&g), 1);
                    }
                }
            }
            67381 => {
                for p in [A, B] {
                    for _ in 0..2 {
                        add(&mut g, "Forest", p, Hand);
                    }
                    play(
                        &mut g,
                        Effect::discard_player(2, PlayerFilter::Specific(p), false),
                    );
                    assert_eq!(hand(&g, p), 0);
                }
                let q = part(&mut g, if control { B } else { A }, Step::End);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
            }
            _ => unreachable!(),
        }
        assert!(g.battlefield.contains(&s));
    }
}
fn paid(c: &Case) {
    for decline in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            decline,
            ..Default::default()
        };
        let s = g.create_object_from_definition(&c.def, A, BF);
        let cost = if matches!(c.id, 36621 | 57393) { 2 } else { 1 };
        super::myriad::fund(&mut g, "4");
        add(&mut g, "Forest", A, Library);
        let mut host = s;
        let q = match c.id {
            2482 => {
                let ev = g.add_counters(s, PLUS, 3).unwrap();
                let mut q = TriggerQueue::new();
                q.entries.extend(check_triggers(&g, &ev));
                q
            }
            36621 => {
                g.tap(s);
                play(&mut g, Effect::untap(ChooseSpec::SpecificObject(s)));
                pending(&mut g)
            }
            _ => {
                host = enter(
                    &mut g,
                    &named(match c.id {
                        18976 => "Grizzly Bears",
                        57393 => "Forest",
                        _ => "Bonesplitter",
                    }),
                    A,
                );
                pending(&mut g)
            }
        };
        put(&mut g, &mut dm, q, 1);
        resolve(&mut g, &mut dm);
        let n = usize::from(!decline);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 4 - cost * n as u32);
        match c.id {
            2482 => assert_eq!(tokens(&g), n),
            18976 => assert_eq!(g.counter_count(host, PLUS), n as u32),
            21115 => assert_eq!(
                g.player(A).unwrap().counter_count(CounterType::Energy),
                2 * n as u32
            ),
            36621 | 57393 => assert_eq!(hand(&g, A), n),
            71214 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (20 + n as i32, 20 - n as i32)
            ),
            _ => unreachable!(),
        }
    }
}
fn once(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let n = if matches!(c.id, 45941 | 54401) {
        g.create_object_from_definition(&c.def, A, BF);
        2
    } else {
        1
    };
    match c.id {
        45941 | 45942 | 45946 => {
            for i in 0..3 {
                play(&mut g, Effect::gain_life(2));
                gather(&mut g, &mut dm, if i == 2 { 0 } else { n });
                dm.decline = i == 0;
                if i != 2 {
                    for _ in 0..n {
                        resolve(&mut g, &mut dm);
                    }
                }
                assert_eq!(
                    g.counter_count(s, PLUS),
                    if i == 0 { 0 } else { 2 * n as u32 }
                );
            }
            if c.id == 45946 {
                g.set_current_controller(s, B).unwrap();
                play(
                    &mut g,
                    Effect::gain_life_player(2, ChooseSpec::SpecificPlayer(B)),
                );
                gather(&mut g, &mut dm, 0);
            }
        }
        38383 | 56876 => {
            for _ in 0..8 {
                add(&mut g, "Grizzly Bears", A, Library);
            }
            for i in 0..3 {
                if c.id == 38383 {
                    g.tap(s);
                    play(&mut g, Effect::scry(1));
                } else {
                    play(&mut g, Effect::mill(2));
                }
                gather(&mut g, &mut dm, usize::from(i != 2));
                dm.decline = i == 0;
                if i != 2 {
                    resolve(&mut g, &mut dm);
                }
                if c.id == 38383 {
                    assert_eq!(g.is_tapped(s), i != 1);
                } else {
                    assert_eq!(tokens(&g), if i == 0 { 0 } else { 2 });
                }
            }
        }
        54399..=54402 => {
            let victims = (0..3)
                .map(|_| add(&mut g, "Grizzly Bears", A, GY))
                .collect::<Vec<_>>();
            let sacrifices = (0..4)
                .map(|_| add(&mut g, "Craw Wurm", A, BF))
                .collect::<Vec<_>>();
            let fire = |g: &mut GameState, dm: &mut Plan, x: ObjectId, expected: usize| {
                g.push_to_stack(StackEntry::ability(x, A, vec![Effect::sacrifice_source()]));
                resolve(g, dm);
                gather(g, dm, expected);
            };
            dm.targets = vec![Target::Object(victims[0])];
            fire(&mut g, &mut dm, sacrifices[0], n);
            dm.decline = true;
            for _ in 0..n {
                resolve(&mut g, &mut dm);
            }
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
            dm.decline = false;
            if c.id == 54401 {
                for i in 0..2 {
                    dm.targets = vec![Target::Object(victims[i])];
                    fire(&mut g, &mut dm, sacrifices[i + 1], 2 - i);
                    resolve(&mut g, &mut dm);
                    if i == 0 {
                        resolve(&mut g, &mut dm);
                    }
                }
            } else {
                fire(&mut g, &mut dm, sacrifices[1], 1);
                if c.id == 54399 {
                    dm.targets = vec![Target::Object(victims[1])];
                    fire(&mut g, &mut dm, sacrifices[2], 1);
                    resolve(&mut g, &mut dm);
                }
                resolve(&mut g, &mut dm);
            }
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_name(x).as_deref() == Some("Grizzly Bears")
                        && g.is_tapped(x))
                    .count(),
                n
            );
            dm.targets = vec![Target::Object(victims[2])];
            fire(&mut g, &mut dm, sacrifices[3], 0);
        }
        _ => unreachable!(),
    }
}
fn damage(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = body(&mut g, B, 1);
    if c.id == 31053 {
        deal(&mut g, x, B, ChooseSpec::SpecificObject(s), 3);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.battlefield.contains(&s));
        gather(&mut g, &mut dm, 1);
        resolve(&mut g, &mut dm);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    for _ in 0..6 {
        add(&mut g, "Forest", A, Library);
    }
    if c.id == 22848 {
        let ids = [x, body(&mut g, B, 1), body(&mut g, B, 1)];
        for _ in 0..2 {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            let mut q = TriggerQueue::new();
            for id in ids {
                let e = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        id,
                        DamageTarget::Player(A),
                        1,
                        true,
                        EventCause::combat_damage(id),
                    ),
                    Default::default(),
                );
                q.entries.extend(check_triggers(&g, &e));
            }
            put(&mut g, &mut dm, q, 3);
            for _ in 0..3 {
                resolve(&mut g, &mut dm);
            }
        }
        assert_eq!(hand(&g, A), 6);
    } else {
        for i in 0..3 {
            deal(&mut g, x, B, ChooseSpec::SpecificPlayer(A), 3);
            gather(&mut g, &mut dm, usize::from(c.id != 22849 || i < 2));
            if c.id == 22849 && i == 1 {
                g.tap(s);
            }
            if !g.stack.is_empty() {
                resolve(&mut g, &mut dm);
            }
            assert_eq!(hand(&g, A), if c.id == 22849 { 1 } else { i + 1 });
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "once" => once(c),
        "paid" => paid(c),
        "attack" => assaults(c),
        "draw" => draw(c),
        "end" => end(c),
        "damage" => damage(c),
        "blocked" => blocked(c),
        _ => unreachable!(),
    }
}
