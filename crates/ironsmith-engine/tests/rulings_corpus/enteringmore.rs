//! Exercise source departure before and after trigger creation, with an
//! unchanged branch to distinguish missing triggers from lost references.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ObjectFilter, ObjectKind, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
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
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn gone(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, x: ObjectId, t: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(t)));
    g.refresh_continuous_state().unwrap();
}
fn count(g: &GameState, n: &str) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_name(x).as_deref() == Some(n))
        .count()
}
fn clocks(c: &Case) {
    for &leave in if c.id == 8131 {
        &[false][..]
    } else {
        &[false, true][..]
    } {
        let mut g = game();
        let mut dm = Plan::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let y = add(&mut g, "Grizzly Bears", A, BF);
        add(&mut g, "Grizzly Bears", A, Library);
        let q = match c.id {
            8130 | 8131 => {
                g.add_counters(s, CounterType::Flood, 3);
                g.mark_main_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                q
            }
            11008 | 11009 => {
                g.add_counters(s, CounterType::Named("fury".into()), 2);
                part(&mut g, if c.id == 11008 { A } else { B }, Step::End)
            }
            16218 => {
                for _ in 0..3 {
                    add(&mut g, "Grizzly Bears", B, BF);
                }
                part(&mut g, A, Step::Upkeep)
            }
            17884 | 17886 => part(&mut g, B, Step::Upkeep),
            18524 => {
                let aura = add(&mut g, "Pacifism", A, BF);
                attach(&mut g, aura, s);
                part(&mut g, A, Step::Upkeep)
            }
            30557 => {
                attach(&mut g, s, y);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                g.mark_combat_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                q
            }
            34364 => {
                play(
                    &mut g,
                    Effect::put_counters(PLUS, 2, ChooseSpec::SpecificObject(y)),
                );
                assert_eq!(g.counter_count(y, PLUS), 2);
                if leave {
                    gone(&mut g, s);
                }
                part(&mut g, A, Step::End)
            }
            52545 => part(&mut g, A, Step::Upkeep),
            _ => unreachable!(),
        };
        if c.id == 34364 && leave {
            assert!(q.entries.is_empty());
            continue;
        }
        put(&mut g, &mut dm, q, 1);
        if leave {
            gone(&mut g, s);
        } else if c.id == 30557 {
            gone(&mut g, y);
        }
        resolve(&mut g, &mut dm);
        match c.id {
            8130 | 8131 => {
                if !leave {
                    assert_eq!(g.counter_count(s, CounterType::Flood), 0);
                }
                assert_eq!(hand(&g, A), usize::from(leave));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if leave { 0 } else { 3 }
                );
            }
            11008 | 11009 => assert_eq!(
                g.player(g.turn.active_player).unwrap().life,
                if leave { 18 } else { 17 }
            ),
            16218 => assert_eq!(count(&g, "Grizzly Bears"), 5),
            17884 | 17886 => {
                assert_eq!(hand(&g, A), 1);
                assert_eq!(tokens(&g), 1);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (22, 18)
                );
            }
            18524 => assert_eq!(tokens(&g), 1),
            30557 => assert_eq!(tokens(&g), usize::from(leave)),
            34364 => assert_eq!(tokens(&g), 2),
            52545 => assert_eq!(g.player(A).unwrap().life, 19),
            _ => unreachable!(),
        }
    }
}
fn project(c: &Case) {
    for &mode in match c.id {
        29186 => &[0, 1][..],
        29187 => &[0, 2][..],
        29188 => &[0, 3, 4][..],
        _ => unreachable!(),
    } {
        let mut g = game();
        let mut dm = Plan::default();
        g.create_object_from_definition(&c.def, A, BF);
        for _ in 0..2 {
            add(&mut g, "Island", A, Library);
        }
        if mode == 4 {
            add(&mut g, "Grizzly Bears", A, GY);
        }
        let x = enter(&mut g, &named("Grizzly Bears"), A);
        gather(&mut g, &mut dm, usize::from(mode != 4));
        if mode == 4 {
            continue;
        }
        match mode {
            1 => gone(&mut g, x),
            2 => {
                let t = g.move_object_by_effect(x, Zone::Exile).unwrap();
                play(
                    &mut g,
                    Effect::move_to_zone(ChooseSpec::SpecificObject(t), BF, false),
                );
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            3 => {
                add(&mut g, "Grizzly Bears", A, BF);
            }
            _ => {}
        }
        resolve(&mut g, &mut dm);
        assert_eq!(
            hand(&g, A),
            usize::from(matches!(mode, 0 | 2)),
            "{} mode {mode}",
            c.name
        );
    }
}
fn departing(c: &Case) {
    if (29186..=29188).contains(&c.id) {
        return project(c);
    }
    for leave in [false, true] {
        let mut g = game();
        let mut dm = Plan::default();
        let x = g.create_object_from_definition(&c.def, A, BF);
        for _ in 0..3 {
            add(&mut g, "Forest", A, Library);
        }
        match c.id {
            2510 => {
                let y = enter(&mut g, &named("Forest"), A);
                gather(&mut g, &mut dm, 1);
                g.set_current_controller(y, B).unwrap();
                if leave {
                    gone(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            18153 | 18154 | 56753 => {
                let d = named("Shivan Dragon");
                let y = enter(&mut g, &d, A);
                dm.targets = vec![Target::Player(B)];
                let n = if c.id == 56753 { 1 } else { 2 };
                gather(&mut g, &mut dm, n);
                if leave {
                    add(&mut g, "Shivan Dragon", A, BF);
                }
                for _ in 0..n {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(
                    g.player(B).unwrap().life,
                    20 - i32::from(leave) - if c.id == 56753 { 2 } else { 1 }
                );
                if c.id != 56753 {
                    assert!(g.object_has_ability(y, &StaticAbility::haste()));
                }
            }
            32147 => {
                let mut d = named("Grizzly Bears");
                d.card.subtypes.push(Subtype::Golem);
                let y = g.create_object_from_definition(&d, A, BF);
                let gear = add(&mut g, "Bonesplitter", A, BF);
                gone(&mut g, gear);
                gather(&mut g, &mut dm, 1);
                if leave {
                    gone(&mut g, x);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(y, PLUS), 1);
            }
            34247 => {
                let y = creature(&mut g, "Old", 2, 3);
                attach(&mut g, x, y);
                let mut d = named("Grizzly Bears");
                d.card.subtypes.push(Subtype::Artificer);
                let z = enter(&mut g, &d, A);
                gather(&mut g, &mut dm, 1);
                if leave {
                    gone(&mut g, z);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.object(x).unwrap().attached_to,
                    Some(AttachmentTarget::Object(if leave { y } else { z }))
                );
            }
            44338..=44340 => {
                fund(&mut g, "4");
                play(&mut g, Effect::draw(2));
                assert_eq!(hand(&g, A), 2);
                gather(&mut g, &mut dm, 2);
                if leave {
                    gone(&mut g, x);
                }
                for i in 1..=2 {
                    resolve(&mut g, &mut dm);
                    assert_eq!(tokens(&g), i);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 4 - i as u32);
                    if !leave {
                        assert_eq!(g.counter_count(x, PLUS), i as u32);
                    }
                }
            }
            46645 => {
                add(&mut g, "Island", A, Hand);
                let y = enter(&mut g, &named("Grizzly Bears"), A);
                gather(&mut g, &mut dm, 1);
                if leave {
                    gone(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 0);
                if !leave {
                    assert_eq!(g.counter_count(y, PLUS), 1);
                    assert!(g.current_has_subtype(y, Subtype::Vampire));
                }
            }
            47867 => {
                dm.decline = leave;
                dm.targets = vec![Target::Player(A)];
                enter(&mut g, &named("Grizzly Bears"), B);
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].controller, A);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, if leave { 20 } else { 18 });
            }
            57850 => {
                enter(&mut g, &named("Glorious Anthem"), A);
                gather(&mut g, &mut dm, 1);
                if leave {
                    gone(&mut g, x);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                if !leave {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
            61135 => {
                let y = add(&mut g, "Grizzly Bears", B, BF);
                dm.targets = vec![Target::Object(y)];
                let z = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                if leave {
                    gone(&mut g, z);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_controller(y), Some(if leave { B } else { A }));
            }
            66145..=66147 => {
                if c.id == 66145 {
                    gone(&mut g, x);
                }
                let a = add(&mut g, "Glorious Anthem", A, BF);
                if !leave {
                    add(&mut g, "Glorious Anthem", A, BF);
                }
                let d = named("Grizzly Bears");
                let y = enter(&mut g, if c.id == 66145 { &c.def } else { &d }, A);
                let host = if c.id == 66145 { y } else { x };
                gather(&mut g, &mut dm, usize::from(!leave));
                if leave {
                    g.add_counters(y, PLUS, 2);
                    gather(&mut g, &mut dm, 0);
                } else {
                    gone(&mut g, a);
                    assert_eq!(g.calculated_power(y), Some(3));
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.calculated_power(host), Some(4));
                    assert!(g.object_has_ability(host, &StaticAbility::vigilance()));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn copies(c: &Case) {
    for leave in [false, true] {
        let mut g = game();
        let mut dm = Plan::default();
        let s = g.create_object_from_definition(&c.def, A, BF);
        if matches!(c.id, 43262 | 43263) {
            g.set_chosen_subtype(s, Subtype::Bear);
        }
        if c.id < 10000 {
            fund(&mut g, "1g1g");
        }
        let name = if c.id == 18795 {
            "Elvish Visionary"
        } else {
            "Grizzly Bears"
        };
        for _ in 0..2 {
            add(&mut g, "Forest", A, Library);
        }
        let y = enter(&mut g, &named(name), A);
        g.tap(y);
        g.add_counters(y, PLUS, 3);
        let n = if c.id == 18795 { 2 } else { 1 };
        gather(&mut g, &mut dm, n);
        if leave {
            if matches!(c.id, 18794 | 18795) {
                gone(&mut g, s);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
            } else {
                gone(&mut g, y);
            }
        }
        for _ in 0..n {
            resolve(&mut g, &mut dm);
        }
        assert_eq!(tokens(&g), 1);
        let z = *g
            .battlefield
            .iter()
            .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
            .unwrap();
        assert_eq!(g.current_name(z).as_deref(), Some(name));
        assert_eq!(g.counter_count(z, PLUS), 0);
        assert!(!g.is_tapped(z));
        if c.id == 18795 {
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 2);
        }
        if c.id < 10000 {
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
    }
}
fn batch(c: &Case) {
    let mut g = game();
    let mut dm = Plan::default();
    if matches!(c.id, 57585 | 57586) {
        let old = enter(&mut g, &c.def, A);
        gather(&mut g, &mut dm, 1);
        resolve(&mut g, &mut dm);
        assert_eq!(tokens(&g), 3);
        let new = enter(&mut g, &c.def, A);
        gather(&mut g, &mut dm, 1);
        if c.id == 57586 {
            resolve(&mut g, &mut dm);
            assert_eq!(tokens(&g), 6);
        }
        gone(&mut g, if c.id == 57585 { new } else { old });
        gather(&mut g, &mut dm, 1);
        resolve(&mut g, &mut dm);
        assert_eq!(tokens(&g), 0);
        if c.id == 57585 {
            resolve(&mut g, &mut dm);
            assert_eq!(tokens(&g), 3);
        }
        return;
    }
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = add(&mut g, "Grizzly Bears", A, BF);
    match c.id {
        26268 | 26269 | 55772 => {
            add(&mut g, "Grizzly Bears", A, BF);
            let t = creature(&mut g, "Token", 2, 3);
            g.object_mut(t).unwrap().kind = ObjectKind::Token;
            play(&mut g, Effect::destroy_all(ObjectFilter::creature()));
            let n = if c.id == 55772 { 1 } else { 2 };
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), n);
            if c.id == 55772 {
                put(&mut g, &mut dm, q, n);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
            } else {
                let mut q = q;
                struct Distinct(usize);
                impl DecisionMaker for Distinct {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::decisions::context::SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.description.to_lowercase().contains("mode") {
                            let chosen = c
                                .options
                                .iter()
                                .find(|o| o.legal && o.index == self.0)
                                .unwrap();
                            self.0 += 1;
                            vec![chosen.index]
                        } else {
                            ironsmith::decision::SelectFirstDecisionMaker.decide_options(g, c)
                        }
                    }
                    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
                        c.items.iter().map(|o| o.0).collect()
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Distinct(0)).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_ne!(g.stack[0].chosen_modes, g.stack[1].chosen_modes);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 2);
            }
        }
        37165 => {
            let a = add(&mut g, "Pacifism", A, BF);
            attach(&mut g, a, s);
            let b = add(&mut g, "Pacifism", A, BF);
            attach(&mut g, b, x);
            let mut all = g.clone();
            play(&mut all, Effect::destroy_all(ObjectFilter::permanent()));
            gather(&mut all, &mut dm, 2);
            play(&mut g, Effect::destroy_all(ObjectFilter::creature()));
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.battlefield.is_empty());
            gather(&mut g, &mut dm, 0);
        }
        59074 | 59075 => {
            fund(&mut g, "1w");
            if c.id == 59075 {
                g.set_current_controller(x, B).unwrap();
                gone(&mut g, x);
            } else {
                play(&mut g, Effect::destroy_all(ObjectFilter::permanent()));
            }
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
        }
        _ => unreachable!(),
    }
}
fn grant(c: &Case) {
    for mode in 0..4 {
        let mut g = game();
        let mut dm = Plan::default();
        let x = add(&mut g, "Darksteel Relic", A, BF);
        add(&mut g, "Forest", A, Library);
        let s = enter(&mut g, &c.def, A);
        gather(&mut g, &mut dm, 1);
        if mode == 0 {
            gone(&mut g, s);
        }
        resolve(&mut g, &mut dm);
        g.refresh_continuous_state().unwrap();
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x));
        if mode == 0 {
            assert!(a.is_none());
            continue;
        }
        dm.targets = vec![Target::Player(B)];
        act(&mut g, A, a.unwrap(), &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        if mode == 1 {
            gone(&mut g, s);
        } else if mode == 2 {
            gone(&mut g, x);
        }
        resolve(&mut g, &mut dm);
        if c.id < 51319 {
            assert_eq!(g.player(B).unwrap().life, 18);
        } else {
            assert_eq!(hand(&g, A), 1);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "step" => clocks(c),
        "batch" => batch(c),
        "grant" => grant(c),
        "copy" => copies(c),
        "depart" => departing(c),
        _ => unreachable!(),
    }
}
