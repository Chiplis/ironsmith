//! Exercise both controller-chosen permutations and the fixed order between players.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    ObjectFilter, ObjectKind, PlayerFilter, StackEntry, Step, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations, check_triggers,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
#[derive(Default)]
struct Plan {
    reverse: bool,
    decline: bool,
    orders: usize,
    options: usize,
    x: Option<u32>,
    targets: Vec<Target>,
}
impl DecisionMaker for Plan {
    fn decide_number(&mut self, _: &GameState, c: &ironsmith::decisions::context::NumberContext) -> u32 {
        self.x.unwrap_or(c.min).clamp(c.min, c.max)
    }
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
    assert_eq!(g.stack.len(), before + n, "stacked trigger count");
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
fn hedge(c: &Case) {
    let (land, nt) = match c.id {
        18863..=18866 => ("Plateau", 2),
        29447..=29450 => ("Scrubland", 1),
        29546..=29549 => ("Bayou", 2),
        45701..=45704 => ("Volcanic Island", 3),
        _ => ("Tropical Island", 1),
    };
    let mut first = vec![];
    for (reverse, decline, n) in [
        (false, false, 2),
        (true, false, 2),
        (false, true, 2),
        (false, false, 1),
    ] {
        let mut g = game();
        for _ in 0..n {
            add(&mut g, land, A, BF);
        }
        let x = creature(&mut g, "Witness", 3, 4);
        if land == "Tropical Island" {
            g.tap(x);
        }
        let y = add(&mut g, "Bonesplitter", B, BF);
        let z = add(&mut g, "Pacifism", B, BF);
        assert!(g.attach_object_to_target(z, AttachmentTarget::Object(x)));
        add(&mut g, "Forest", B, Hand);
        add(&mut g, "Mountain", A, GY);
        let mut dm = Plan {
            reverse,
            decline,
            targets: vec![Target::Player(B), Target::Object(x), Target::Object(y)],
            ..Default::default()
        };
        enter(&mut g, &c.def, A);
        gather(&mut g, &mut dm, if n == 1 { 0 } else { 2 });
        if n == 1 {
            continue;
        }
        assert_eq!(dm.orders, 1);
        assert_eq!(dm.options, 0);
        assert_eq!(g.stack.iter().map(|e| e.targets.len()).sum::<usize>(), nt);
        let state = |g: &GameState| match land {
            "Plateau" => (!g.battlefield.contains(&y), !g.battlefield.contains(&z)),
            "Scrubland" => (
                tokens(g) == 1,
                g.counter_count(x, CounterType::MinusOneMinusOne) == 1,
            ),
            "Bayou" => (hand(g, B) == 0, g.player(A).unwrap().library.len() == 1),
            "Volcanic Island" => (
                g.is_tapped(x) && g.is_tapped(y),
                g.player(B).unwrap().life == 18,
            ),
            _ => (g.player(A).unwrap().life == 23, hand(g, A) == 1),
        };
        resolve(&mut g, &mut dm);
        let (a, b) = state(&g);
        if !decline {
            assert_ne!(a, b);
            first.push(a);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(state(&g), (!decline, !decline));
    }
    assert_ne!(first[0], first[1]);
}
fn dual(c: &Case) {
    let mut order = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            reverse,
            targets: vec![Target::Player(B)],
            ..Default::default()
        };
        match c.id {
            36350 | 36351 => {
                g.create_object_from_definition(&c.def, A, BF);
                if c.id == 36351 {
                    let q = part(&mut g, B, Step::End);
                    assert!(q.entries.is_empty());
                }
                let y = add(&mut g, "Grizzly Bears", B, BF);
                add(&mut g, "Grizzly Bears", B, BF);
                let z = add(&mut g, "Forest", B, BF);
                add(&mut g, "Plains", A, Library);
                let q = part(&mut g, B, Step::End);
                put(&mut g, &mut dm, q, 2);
                if c.id == 36351 {
                    for i in [y, z] {
                        g.move_object_by_effect(i, Hand).unwrap();
                    }
                }
            }
            52321 | 61201 => {
                for p in [A, B] {
                    add(&mut g, "Forest", p, BF);
                }
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 2);
            }
            52977 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                add(&mut g, "Walking Corpse", A, GY);
                dm.x = Some(2);
                g.player_mut(A).unwrap().mana_pool.add(ironsmith::ManaSymbol::Black, 3);
                g.move_object_by_effect(x, GY).unwrap();
                let q = pending(&mut g);
                assert_eq!(q.entries.len(), 2, "both death triggers queued");
                put(&mut g, &mut dm, q, 2);
                dm.decline = true;
            }
            58424 => {
                g.create_object_from_definition(&c.def, A, BF);
                for p in [A, B] {
                    add(&mut g, "Forest", p, Library);
                }
                let spell = add(&mut g, "Prosperity", A, Zone::Stack);
                let mut e = StackEntry::new(spell, A);
                e.x_value = Some(1);
                g.push_to_stack(e);
                resolve(&mut g, &mut dm);
                assert_eq!((hand(&g, A), hand(&g, B)), (1, 1));
                gather(&mut g, &mut dm, 2);
            }
            _ => unreachable!(),
        }
        assert_eq!(dm.orders, 1);
        let state = |g: &GameState| match c.id {
            36350 | 36351 => (tokens(g) == 1, g.player(A).unwrap().library.is_empty()),
            52321 => (hand(g, A) == 1, g.player(B).unwrap().graveyard.len() == 1),
            61201 => (hand(g, A) == 1, g.player(B).unwrap().life == 19),
            58424 => (
                g.player(A).unwrap().life == 22,
                g.player(B).unwrap().life == 18,
            ),
            _ => (false, false),
        };
        if c.id == 52977 {
            assert_eq!(g.stack.iter().map(|e| e.targets.len()).sum::<usize>(), 1);
            order.push(g.stack[1].targets.is_empty());
        }
        resolve(&mut g, &mut dm);
        if !matches!(c.id, 52977 | 36351) {
            let (a, b) = state(&g);
            assert_ne!(a, b);
            order.push(a);
        }
        resolve(&mut g, &mut dm);
        if c.id == 52977 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        } else if c.id == 36351 {
            assert_eq!(state(&g), (false, false));
        } else {
            assert_eq!(state(&g), (true, true));
        }
    }
    if c.id != 36351 {
        assert_ne!(order[0], order[1]);
    }
}
fn forced(c: &Case) {
    for control in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            decline: true,
            ..Default::default()
        };
        match c.id {
            16931 | 29704 | 29114 => {
                let y = match c.id {
                    16931 => add(&mut g, "Walking Corpse", A, BF),
                    29704 => add(&mut g, "Serra Angel", A, BF),
                    _ => add(&mut g, "Grizzly Bears", B, if control { Hand } else { BF }),
                };
                if control && c.id != 29114 {
                    g.move_object_by_effect(y, Hand).unwrap();
                }
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, usize::from(!control));
                if !control {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                    resolve(&mut g, &mut dm);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert!(!g.battlefield.contains(&y));
                    if c.id == 16931 {
                        assert_eq!(g.exile.len(), 1);
                    } else {
                        assert_eq!(
                            g.player(if c.id == 29704 { A } else { B })
                                .unwrap()
                                .graveyard
                                .len(),
                            1
                        );
                    }
                }
            }
            24172 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                add(&mut g, "Forest", A, Library);
                let dead = g.move_object_by_effect(x, GY).unwrap();
                gather(&mut g, &mut dm, 1);
                if control {
                    g.move_object_by_effect(dead, Hand).unwrap();
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), if control { 0 } else { 2 });
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(control));
            }
            24549..=24550 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                for p in [A, B] {
                    add(&mut g, "Forest", p, Library);
                }
                play(
                    &mut g,
                    Effect::deal_damage(
                        if control { 10 } else { 1 },
                        ChooseSpec::SpecificObject(x),
                    ),
                );
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&x), !control);
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
                resolve(&mut g, &mut dm);
                for p in [A, B] {
                    assert_eq!(hand(&g, p), 1);
                }
            }
            65369 | 65370 => {
                let s = g.create_object_from_definition(&c.def, A, BF);
                let x = creature(&mut g, "Giant", 7, 8);
                if control {
                    g.tap(x);
                }
                let q = attack(&mut g, &[s]);
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    (g.calculated_power(x), g.calculated_toughness(x)),
                    (Some(4), Some(4))
                );
                assert!(!g.is_tapped(x));
                play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
                assert!(g.battlefield.contains(&x));
            }
            22675 => {
                g.create_object_from_definition(&c.def, A, BF);
                let x = creature(&mut g, "Raider", 2, 2);
                add(&mut g, "Forest", A, Library);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, CounterType::Shield), 1);
                if control {
                    g.remove_counters(x, CounterType::Shield, 1, None, None)
                        .unwrap();
                }
                let q = hit(&g, x);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, CounterType::Shield), 0);
                assert_eq!(hand(&g, A), usize::from(!control));
            }
            24117 => {
                for p in [A, B] {
                    g.create_object_from_definition(&c.def, p, BF);
                }
                let x = creature(&mut g, "Source", 2, 2);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(
                        1,
                        ChooseSpec::Player(PlayerFilter::Specific(B)),
                    )],
                ));
                resolve(&mut g, &mut dm);
                for i in 0..=if control { 2 } else { 0 } {
                    gather(&mut g, &mut dm, 1);
                    assert_eq!(g.stack[0].controller, if i % 2 == 0 { B } else { A });
                    dm.decline = !control || i == 2;
                    resolve(&mut g, &mut dm);
                }
                gather(&mut g, &mut dm, 0);
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    if control { (19, 18) } else { (20, 19) }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn death(c: &Case) {
    let mut results = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            reverse,
            ..Default::default()
        };
        if c.id == 71270 {
            if reverse {
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
            }
            for p in [A, B] {
                g.create_object_from_definition(&c.def, p, BF);
            }
            play(&mut g, Effect::destroy_all(ObjectFilter::creature()));
            gather(&mut g, &mut dm, 2);
            let (a, b) = if reverse { (B, A) } else { (A, B) };
            assert_eq!((g.stack[0].controller, g.stack[1].controller), (a, b));
            resolve(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.object(g.exile[0]).unwrap().owner, b);
            assert_eq!(hand(&g, a), 1);
            add(&mut g, "Grizzly Bears", b, GY);
            resolve(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(hand(&g, b), 1);
            continue;
        }
        let s = g.create_object_from_definition(&c.def, A, if c.id == 8513 { GY } else { BF });
        add(
            &mut g,
            "Grizzly Bears",
            if c.id == 8513 { A } else { B },
            BF,
        );
        add(&mut g, "Craw Wurm", B, BF);
        let filter = if c.id == 8513 {
            ObjectFilter::creature()
        } else {
            ObjectFilter::creature().controlled_by(PlayerFilter::Specific(B))
        };
        play(&mut g, Effect::destroy_all(filter));
        gather(&mut g, &mut dm, 2);
        assert_eq!(dm.orders, 1);
        resolve(&mut g, &mut dm);
        resolve(&mut g, &mut dm);
        results.push(match c.id {
            8513 => {
                assert_eq!(g.exile.len(), 1);
                tokens(&g) as i32
            }
            38168 => g.calculated_power(s).unwrap(),
            42186 => {
                assert_eq!(g.exile.len(), 1);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                i32::from(g.current_name(g.exile[0]).as_deref() == Some("Craw Wurm"))
            }
            _ => unreachable!(),
        });
    }
    if c.id != 71270 {
        results.sort();
        assert_eq!(
            results,
            if c.id == 38168 {
                vec![2, 6]
            } else {
                vec![0, 1]
            }
        );
    }
}
fn step(c: &Case) {
    let mut first = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            reverse,
            ..Default::default()
        };
        let s = g.create_object_from_definition(&c.def, A, BF);
        let watch = |n: &str, e| {
            CardDefinitionBuilder::new(CardId::new(), n)
                .card_types(vec![CardType::Enchantment])
                .with_trigger(Trigger::beginning_of_end_step(PlayerFilter::Any), vec![e])
                .build()
        };
        let x = creature(&mut g, "Bear", 2, 2);
        g.tap(x);
        let y = add(&mut g, "Grizzly Bears", A, Zone::Exile);
        let ours = if c.id == 61064 {
            Effect::move_to_zone(ChooseSpec::SpecificObject(y), BF, false)
        } else {
            Effect::gain_life(3)
        };
        g.create_object_from_definition(&watch("Ours", ours), A, BF);
        g.create_object_from_definition(&watch("Theirs", Effect::gain_life(5)), B, BF);
        let q = part(&mut g, A, Step::End);
        put(&mut g, &mut dm, q, 3);
        assert_eq!(dm.orders, 1);
        assert_eq!(g.stack[2].controller, B);
        assert!(g.stack[..2].iter().all(|e| e.controller == A));
        if c.id == 61064 {
            assert_eq!(
                g.stack.iter().find(|e| e.object_id == s).unwrap().targets,
                vec![Target::Object(x)]
            );
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(B).unwrap().life, 25);
        first.push(g.stack[1].object_id == s);
        resolve(&mut g, &mut dm);
        resolve(&mut g, &mut dm);
        if c.id == 61064 {
            assert!(!g.battlefield.contains(&x));
            assert!(!g.exile.contains(&y));
        } else {
            assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (23, 24)
            );
        }
    }
    assert_ne!(first[0], first[1]);
}
fn entry(c: &Case) {
    let mut results = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let mut dm = Plan {
            reverse,
            ..Default::default()
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Newcomer")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(1)],
            )
            .build();
        match c.id {
            21653 | 31957 => {
                for p in [A, B, A, B] {
                    g.create_object_from_definition(&d, p, Hand);
                }
                let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(spell, A));
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), 4);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().life, 20);
                gather(&mut g, &mut dm, 4);
                assert_eq!(
                    g.stack.iter().map(|e| e.controller).collect::<Vec<_>>(),
                    vec![A, A, B, B]
                );
                assert_eq!(dm.orders, 2);
                for i in 0..4 {
                    resolve(&mut g, &mut dm);
                    if i == 1 {
                        assert_eq!(
                            (g.player(A).unwrap().life, g.player(B).unwrap().life),
                            (20, 22)
                        );
                    }
                }
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            49720 => {
                if reverse {
                    g.turn.active_player = B;
                    g.turn.priority_player = Some(B);
                }
                let s = g.create_object_from_definition(&c.def, A, BF);
                for _ in 0..2 {
                    add(&mut g, "Grizzly Bears", A, BF);
                }
                let x = enter(&mut g, &d, B);
                gather(&mut g, &mut dm, 2);
                assert_eq!(g.stack[0].object_id, if reverse { x } else { s });
                resolve(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), !reverse);
                assert_eq!(g.player(B).unwrap().life, if reverse { 20 } else { 21 });
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(g.player(B).unwrap().life, 21);
            }
            32416 => {
                let s = g.create_object_from_definition(&c.def, A, BF);
                let x = creature(&mut g, "Original", 2, 2);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                for n in ["Craw Wurm", "Grizzly Bears"] {
                    add(&mut g, n, B, Hand);
                }
                play(
                    &mut g,
                    Effect::move_to_zone(
                        ChooseSpec::All(ObjectFilter::creature().in_zone(Hand)),
                        BF,
                        false,
                    ),
                );
                gather(&mut g, &mut dm, 2);
                assert_eq!(dm.orders, 1);
                let mut names = vec![];
                for _ in 0..2 {
                    resolve(&mut g, &mut dm);
                    g.refresh_continuous_state().unwrap();
                    let Some(AttachmentTarget::Object(z)) = g.object(s).unwrap().attached_to else {
                        panic!("aura detached")
                    };
                    assert_eq!(g.current_controller(z), Some(A));
                    names.push(g.current_name(z).unwrap());
                }
                assert_ne!(names[0], names[1]);
                results.push(names);
            }
            _ => unreachable!(),
        }
    }
    if c.id == 32416 {
        assert_eq!(results[0][0], results[1][1]);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entry" => entry(c),
        "death" => death(c),
        "step" => step(c),
        "forced" => forced(c),
        "hedge" => hedge(c),
        "dual" => dual(c),
        _ => unreachable!(),
    }
}
