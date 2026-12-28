//! Control who makes each sacrifice decision. Track physical permanents and which
//! were still on the battlefield at subsequent choices.
use super::myriad::fund;
use super::*;
use CardType::{Artifact, Creature, Enchantment, Land, Planeswalker};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, ManaCost, ManaSymbol, StackEntry, Step,
    Subtype, Target, TriggerEvent, TriggerQueue, Until,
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
    object::AttachmentTarget::{Object, Player},
};
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    no: bool,
    lose_life: bool,
    menu: Vec<Vec<String>>,
    limit: Option<usize>,
    watched: Vec<ObjectId>,
    snapshots: Vec<(PlayerId, usize)>,
    prefer: Vec<ObjectId>,
    target: Option<ObjectId>,
    who: Vec<PlayerId>,
    seen: Vec<(PlayerId, Vec<ObjectId>)>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.who.push(c.player);
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.who.push(c.player);
        self.menu
            .push(c.options.iter().map(|o| o.description.clone()).collect());
        if self.lose_life
            && let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && ["lose", "neither", "decline", "don't", "do not"]
                        .iter()
                        .any(|p| o.description.to_lowercase().contains(p))
            })
        {
            return vec![o.index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|x| x.legal && x.description == "Confirm payment")
        {
            return vec![if self.no { 0 } else { o.index }];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        self.seen.push((c.player, v.clone()));
        self.snapshots.push((
            c.player,
            self.watched
                .iter()
                .filter(|&&x| g.battlefield.contains(&x))
                .count(),
        ));
        v.sort_by_key(|id| {
            self.prefer
                .iter()
                .position(|x| x == id)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.no {
            c.min
        } else {
            c.max
                .unwrap_or(v.len())
                .min(self.limit.unwrap_or(usize::MAX))
                .max(c.min)
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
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
    } else if s == Step::BeginCombat {
        Phase::Combat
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
    subject(
        &serde_json::json!({"route":n.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[n]}),
    )
    .remove(0)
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
fn item(g: &mut GameState, p: PlayerId, ty: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Item")
        .card_types(vec![ty])
        .build();
    let x = put(g, &d, p, F);
    if ty == Planeswalker {
        g.add_counters(x, CounterType::Loyalty, 4).unwrap();
    }
    x
}
fn etb(g: &mut GameState, c: &Case) -> ObjectId {
    let s = put(g, &c.def, A, Zone::Stack);
    let k = key(g, s);
    g.push_to_stack(StackEntry::new(s, A));
    go(g);
    stage(g, &mut Pick::default());
    at(g, k, F)
}
fn live(g: &GameState, x: ObjectId) -> bool {
    g.battlefield.contains(&x)
}
fn self_sac(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            273 | 364 | 24398 | 41716 => {
                let z = piece(&mut g, B, F);
                let x = etb(&mut g, c);
                let k = key(&g, x);
                dm.prefer.push(x);
                if alt {
                    for _ in 0..2 {
                        piece(&mut g, A, F);
                    }
                }
                pop(&mut g, &mut dm);
                at(&g, k, G);
                assert!(!live(&g, z));
                assert_eq!(
                    g.players[0].graveyard.len(),
                    if alt && c.id == 273 { 2 } else { 1 }
                );
            }
            16524 => {
                let y = piece(&mut g, A, F);
                let x = etb(&mut g, c);
                let k = key(&g, x);
                dm.no = alt;
                pop(&mut g, &mut dm);
                at(&g, k, if alt { X } else { F });
                assert_eq!(live(&g, y), alt);
            }
            16470 => {
                let y = piece(&mut g, A, F);
                let x = put(&mut g, &c.def, A, F);
                assert!(g.attach_object_to_target(x, Object(y)));
                if alt {
                    piece(&mut g, A, F);
                }
                dm.prefer.push(y);
                step(&mut g, Step::Upkeep);
                pop(&mut g, &mut dm);
                assert!(!live(&g, y));
            }
            16511 => {
                let x = put(&mut g, &c.def, A, F);
                if alt {
                    put(&mut g, &c.def, A, F);
                } else {
                    piece(&mut g, A, F);
                }
                step(&mut g, Step::Upkeep);
                if !alt {
                    g.move_object_by_effect(x, X).unwrap();
                }
                assert_eq!(g.stack.len(), if alt { 2 } else { 1 });
                for _ in 0..g.stack.len() {
                    go(&mut g);
                }
                assert!(g.battlefield.is_empty());
            }
            38343 => {
                for n in if alt { [11, 20] } else { [1, 10] } {
                    let mut h = game();
                    for _ in 0..n {
                        piece(&mut h, B, F);
                    }
                    etb(&mut h, c);
                    go(&mut h);
                    assert_eq!(h.players[1].graveyard.len(), if alt { 2 } else { 1 });
                }
            }
            65068 => {
                put(&mut g, &c.def, A, F);
                if alt {
                    put(&mut g, &c.def, A, F);
                }
                piece(&mut g, B, F);
                let y = piece(&mut g, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(y, B));
                go(&mut g);
                stage(&mut g, &mut dm);
                let n = if alt { 2 } else { 1 };
                assert_eq!(g.stack.len(), n);
                for _ in 0..n {
                    go(&mut g);
                }
                assert_eq!(g.players[1].graveyard.len(), n);
            }
            _ => unreachable!(),
        }
    }
}
fn keep(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick {
            no: true,
            ..Default::default()
        };
        match c.id {
            3141 => {
                put(&mut g, &c.def, A, F);
                g.turn.active_player = B;
                for _ in 0..3 {
                    piece(&mut g, B, F);
                }
                step(&mut g, Step::End);
                dm.no = false;
                dm.limit = Some(usize::from(alt));
                pop(&mut g, &mut dm);
                assert_eq!(g.players[1].graveyard.len(), if alt { 2 } else { 3 });
            }
            10157 | 10159 => {
                let a = item(&mut g, A, Artifact);
                let b = piece(&mut g, A, F);
                let p = item(&mut g, A, Planeswalker);
                let x = if c.id == 10157 {
                    spell(&mut g, c, vec![]);
                    piece(&mut g, A, F)
                } else {
                    etb(&mut g, c)
                };
                dm.prefer = if alt { vec![x, a, b] } else { vec![a, b, x] };
                pop(&mut g, &mut dm);
                assert_eq!(live(&g, x), alt);
                assert_eq!(live(&g, p), c.id == 10159);
                if !alt {
                    assert!(live(&g, a) && live(&g, b));
                }
            }
            14200 | 14201 => {
                let x = put(&mut g, &c.def, A, F);
                assert!(g.attach_object_to_target(x, Player(B)));
                g.turn.active_player = B;
                let y = piece(&mut g, B, F);
                let z = item(&mut g, B, Planeswalker);
                step(&mut g, Step::Upkeep);
                dm.prefer.push(if alt { y } else { z });
                pop(&mut g, &mut dm);
                assert_eq!(live(&g, y), !alt);
                assert_eq!(live(&g, z), alt);
                assert_eq!(g.players[1].life, 20);
                assert!(dm.who.contains(&B));
            }
            15800 => {
                let y = if alt {
                    item(&mut g, A, Planeswalker)
                } else {
                    piece(&mut g, A, F)
                };
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut dm);
                assert!(!live(&g, y));
            }
            17885 => {
                let x = put(&mut g, &c.def, A, F);
                g.turn.active_player = B;
                let land = item(&mut g, B, Land);
                let y = if alt {
                    item(&mut g, B, Artifact)
                } else {
                    piece(&mut g, B, F)
                };
                step(&mut g, Step::Upkeep);
                pop(&mut g, &mut dm);
                assert!(live(&g, x) && live(&g, land) && !live(&g, y));
                assert_eq!(g.players[1].life, 20);
            }
            19574 => {
                let x = put(&mut g, &c.def, A, F);
                piece(&mut g, A, L);
                piece(&mut g, A, G);
                step(&mut g, Step::Upkeep);
                if alt {
                    piece(&mut g, A, G);
                }
                pop(&mut g, &mut dm);
                assert_eq!(live(&g, x), alt);
                assert_eq!(g.players[0].hand.len(), usize::from(!alt));
                if alt {
                    assert_eq!(g.exile.len(), 2);
                }
            }
            _ => {
                let x = put(&mut g, &c.def, A, F);
                let p = if c.id == 43162 { B } else { A };
                g.turn.active_player = p;
                let y = if matches!(c.id, 55310 | 76368) {
                    item(&mut g, p, Artifact)
                } else {
                    piece(&mut g, p, F)
                };
                step(&mut g, Step::Upkeep);
                if !alt && c.id != 76368 {
                    g.move_object_by_effect(y, X).unwrap();
                }
                dm.no = !alt;
                pop(&mut g, &mut dm);
                if alt {
                    assert!(!live(&g, y) && live(&g, x));
                    assert_eq!(g.player(p).unwrap().life, 20);
                    if c.id == 76219 {
                        assert_eq!(g.players[1].life, 18);
                    }
                } else {
                    match c.id {
                        19729 => assert!(!live(&g, x)),
                        38677 | 76219 => assert_eq!(g.players[0].life, 13),
                        43162 => assert_eq!(g.players[1].life, 18),
                        55310 | 76368 => {
                            assert!(g.is_tapped(x));
                            assert_eq!(g.players[0].life, if c.id == 55310 { 16 } else { 18 });
                            if c.id == 76368 {
                                assert!(live(&g, y));
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
    }
}
fn pay(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let mut dm = Pick {
            no: mode != 1,
            ..Default::default()
        };
        let x = if c.id == 4961 {
            etb(&mut g, c)
        } else {
            put(&mut g, &c.def, A, F)
        };
        let y = match c.id {
            48389 | 60178 => {
                let y = piece(&mut g, A, F);
                assert!(g.attach_object_to_target(x, Object(y)));
                y
            }
            _ => x,
        };
        if c.id != 4961 {
            step(&mut g, Step::Upkeep);
        }
        assert_eq!(g.stack.len(), 1);
        let fuel = match c.id {
            4961 => Some(piece(&mut g, A, H)),
            13142 => Some(piece(&mut g, A, F)),
            20730 => Some(item(&mut g, A, Enchantment)),
            _ => {
                fund(
                    &mut g,
                    match c.id {
                        11184 | 11185 => "gg",
                        18578 => "1u",
                        _ => "2",
                    },
                );
                None
            }
        };
        if mode == 2 {
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(y),
                    Until::Forever,
                )],
            ));
            go(&mut g);
            assert_eq!(g.current_controller(y), Some(B));
        }
        pop(&mut g, &mut dm);
        assert_eq!(
            live(&g, y),
            mode != 0,
            "mode {mode}, decision seats {:?}, options {:?}",
            dm.who,
            dm.menu
        );
        if mode == 2 {
            assert_eq!(g.current_controller(y), Some(B));
        }
        if let Some(z) = fuel {
            assert_eq!(
                if c.id == 4961 {
                    g.players[0].hand.contains(&z)
                } else {
                    live(&g, z)
                },
                mode != 1
            );
        } else {
            assert_eq!(
                g.players[0].mana_pool.total(),
                if mode == 1 { 0 } else { 2 }
            );
        }
    }
}
fn check_order(dm: &Pick, ps: &[PlayerId]) {
    let mut order = vec![];
    for &(p, n) in &dm.snapshots {
        assert_eq!(n, dm.watched.len(), "removed before all choices");
        if !order.contains(&p) {
            order.push(p);
        }
    }
    assert_eq!(order.as_slice(), ps);
}
fn tariff(c: &Case) {
    if matches!(c.id, 65383 | 22388) {
        let mut g = three();
        let mut dm = Pick {
            no: true,
            ..Default::default()
        };
        g.turn.active_player = B;
        for p in [A, B, C] {
            let a = piece(&mut g, p, F);
            let b = piece(&mut g, p, F);
            dm.watched.extend([a, b]);
            dm.prefer.push(b);
        }
        spell(&mut g, c, vec![]);
        pop(&mut g, &mut dm);
        for &x in &dm.prefer {
            assert!(!live(&g, x));
        }
        assert_eq!(g.battlefield.len(), if c.id == 65383 { 3 } else { 0 });
        check_order(&dm, &[B, C, A]);
        return;
    }
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        if c.id == 22390 {
            piece(&mut g, A, F);
            piece(&mut g, A, F);
            if alt {
                fund(&mut g, "1");
            }
            spell(&mut g, c, vec![]);
            pop(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), usize::from(alt));
            assert_eq!(g.players[0].mana_pool.total(), 0);
            continue;
        }
        let small = piece(&mut g, A, F);
        spell(&mut g, c, vec![]);
        let d = body()
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Generic(2),
                ManaSymbol::Green,
            ]))
            .build();
        let big = put(&mut g, &d, A, F);
        match c.id {
            65379 => {
                if alt {
                    g.move_object_by_effect(big, X).unwrap();
                }
            }
            65380 => {
                put(&mut g, &named(if alt { "Forest" } else { "Island" }), A, F);
                fund(&mut g, "2");
            }
            65381 => {
                dm.no = true;
                fund(&mut g, "2g");
                if alt {
                    g.move_object_by_effect(small, X).unwrap();
                    g.move_object_by_effect(big, X).unwrap();
                }
            }
            65382 => fund(&mut g, if alt { "2g" } else { "2u" }),
            _ => unreachable!(),
        }
        pop(&mut g, &mut dm);
        assert_eq!(live(&g, big), alt && matches!(c.id, 65380 | 65382));
        assert_eq!(live(&g, small), !(alt && matches!(c.id, 65379 | 65381)));
        if c.id == 65381 {
            assert_eq!(g.players[0].mana_pool.total(), 3);
        }
    }
}
fn power(n: i32) -> CardDefinition {
    body().power_toughness(PowerToughness::fixed(n, 3)).build()
}
fn will(c: &Case) {
    let mut g = three();
    let mut dm = Pick::default();
    let s = put(&mut g, &c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.chosen_modes = Some(match c.id {
        64952 | 64955 => vec![0],
        64954 => vec![1],
        _ => vec![0, 1],
    });
    g.push_to_stack(e);
    if matches!(c.id, 64952 | 64955) {
        let a = put(&mut g, &power(if c.id == 64955 { 5 } else { 4 }), B, F);
        let b = put(&mut g, &power(5), B, F);
        let y = put(&mut g, &power(2), C, F);
        let z = put(&mut g, &power(7), C, F);
        dm.prefer.push(b);
        pop(&mut g, &mut dm);
        assert!(live(&g, a) && !live(&g, b) && live(&g, y) && !live(&g, z));
        if c.id == 64955 {
            assert!(
                dm.seen
                    .iter()
                    .any(|(p, v)| *p == B && v.contains(&a) && v.contains(&b))
            );
        }
        return;
    }
    let weak = put(&mut g, &power(2), C, G);
    let k = key(&g, weak);
    let own = put(&mut g, &power(8), A, G);
    let best = if c.id == 64956 {
        g.create_token_object_from_definition(&power(6), B, F)
    } else {
        put(&mut g, &power(4), B, F)
    };
    let id = key(&g, best);
    if c.id == 64954 {
        g.add_counters(best, CounterType::PlusOnePlusOne, 3)
            .unwrap();
        g.move_object_by_effect(best, G).unwrap();
    }
    pop(&mut g, &mut dm);
    at(&g, k, X);
    assert!(g.players[0].graveyard.contains(&own));
    if c.id == 64956 {
        assert_eq!(g.exile.len(), 1);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.find_object_by_stable_id(id).is_none());
    } else {
        at(&g, id, X);
    }
    assert_eq!(g.battlefield.len(), if c.id == 64956 { 2 } else { 4 });
    for &x in &g.battlefield {
        assert_eq!(g.current_power(x), Some(0));
        assert_eq!(g.current_toughness(x), Some(1));
    }
}
fn group(c: &Case) {
    for alt in [false, true] {
        let mut g = three();
        let mut dm = Pick::default();
        if matches!(c.id, 65576..=65578) {
            let x = put(&mut g, &c.def, A, F);
            program(&mut g, c, x, true, 0, vec![]);
            for p in [A, B, C] {
                for _ in 0..if alt && p == C { 2 } else { 3 } {
                    dm.watched.push(item(&mut g, p, Land));
                }
            }
            pop(&mut g, &mut dm);
            for p in [A, B, C] {
                assert_eq!(
                    g.player(p).unwrap().graveyard.len(),
                    if alt && p == C { 0 } else { 2 }
                );
            }
            if c.id == 65577 {
                if alt {
                    check_order(&dm, &[A, B]);
                } else {
                    check_order(&dm, &[A, B, C]);
                }
            }
            continue;
        }
        if c.id == 48482 {
            for p in [B, C] {
                for _ in 0..2 {
                    let d = if p == B {
                        body().card_types(vec![Creature, Artifact]).build()
                    } else {
                        body().build()
                    };
                    if !alt {
                        put(&mut g, &d, p, F);
                    }
                }
            }
            spell(&mut g, c, vec![]);
            go(&mut g);
            assert_eq!(g.battlefield.len(), if alt { 0 } else { 2 });
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), usize::from(!alt));
            }
            continue;
        }
        for p in [B, C] {
            for _ in 0..3 {
                dm.watched.push(piece(&mut g, p, F));
            }
            if c.id == 48483 {
                for _ in 0..2 {
                    dm.watched.push(put(
                        &mut g,
                        &body().card_types(vec![Artifact, Creature]).build(),
                        p,
                        F,
                    ));
                }
            }
        }
        if matches!(c.id, 11578 | 16682) {
            let x = put(&mut g, &c.def, A, F);
            piece(&mut g, A, L);
            step(&mut g, Step::BeginCombat);
            dm.no = !alt;
            pop(&mut g, &mut dm);
            assert_eq!(
                g.is_tapped(x),
                alt,
                "seats {:?}, choices {:?}, options {:?}",
                dm.who,
                dm.seen,
                dm.menu
            );
            if c.id == 11578 {
                assert_eq!(g.players[0].life, if alt { 23 } else { 20 });
                assert_eq!(g.players[0].hand.len(), usize::from(alt));
            } else {
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    u32::from(alt)
                );
            }
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), usize::from(alt));
            }
            if alt {
                check_order(&dm, &[B, C]);
            }
        } else {
            if alt {
                g.turn.active_player = C;
            }
            if c.id == 40552 {
                piece(&mut g, A, H);
                piece(&mut g, A, H);
                etb(&mut g, c);
            } else {
                spell(&mut g, c, vec![]);
            }
            pop(&mut g, &mut dm);
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), 2);
            }
            if alt {
                check_order(&dm, &[C, B]);
            } else {
                check_order(&dm, &[B, C]);
            }
        }
    }
}
fn opponent(c: &Case) {
    for mode in 0..if c.id == 63433 { 3 } else { 2 } {
        let alt = mode != 0;
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            3237 => {
                piece(&mut g, A, L);
                let x = piece(&mut g, B, F);
                dm.watched.push(x);
                piece(&mut g, B, H);
                piece(&mut g, B, H);
                if alt {
                    g.player_mut(B).unwrap().life = 3;
                }
                let src = put(&mut g, &c.def, A, F);
                program(&mut g, c, src, true, 0, vec![P(B)]);
                pop(&mut g, &mut dm);
                assert_eq!(g.players[1].hand.len(), 1);
                assert!(!live(&g, x));
                assert_eq!(g.players[1].life, if alt { 0 } else { 17 });
                assert_eq!(g.players[0].life, 23);
                assert_eq!(g.players[0].hand.len(), 1);
                assert!(g.stack.is_empty());
                assert!(
                    dm.seen
                        .iter()
                        .zip(dm.snapshots.iter())
                        .any(|((p, v), (_, n))| *p == B && v.len() == 2 && *n == 0)
                );
            }
            3880 => {
                let x = put(&mut g, &c.def, A, F);
                let y = put(&mut g, &body().indestructible().build(), B, F);
                let z = piece(&mut g, B, F);
                dm.target = Some(y);
                g.turn.phase = Phase::Combat;
                damage(&mut g, x, DamageTarget::Player(B), 3);
                stage(&mut g, &mut dm);
                assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
                if alt {
                    let t = g.new_object_id();
                    g.push_to_stack(StackEntry::ability(
                        t,
                        A,
                        vec![Effect::gain_control_with_duration(
                            ChooseSpec::SpecificObject(y),
                            Until::Forever,
                        )],
                    ));
                    go(&mut g);
                }
                go(&mut g);
                assert_eq!(live(&g, y), alt);
                assert!(live(&g, z));
            }
            5327 | 53565 => {
                let x = piece(&mut g, B, F);
                let y = piece(&mut g, B, F);
                let k = key(&g, y);
                spell(&mut g, c, vec![O(x), O(y)]);
                if alt {
                    g.move_object_by_effect(x, X).unwrap();
                }
                dm.prefer.push(y);
                pop(&mut g, &mut dm);
                at(&g, k, G);
                if !alt {
                    assert!(dm.who.contains(&B));
                    if c.id == 5327 {
                        assert_eq!(g.players[1].hand.len(), 1);
                    } else {
                        assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
                    }
                }
            }
            13058 | 26350 | 15708 => {
                spell(&mut g, c, vec![P(B)]);
                let n: usize = if c.id == 15708 {
                    if alt { 3 } else { 1 }
                } else {
                    usize::from(alt)
                };
                let ids = (0..n).map(|_| piece(&mut g, B, F)).collect::<Vec<_>>();
                dm.prefer = ids.iter().rev().copied().collect();
                pop(&mut g, &mut dm);
                assert_eq!(g.players[1].graveyard.len(), n.min(2));
                if n == 3 {
                    assert!(live(&g, ids[0]));
                }
                if c.id == 26350 {
                    assert_eq!(g.players[1].life, 19);
                } else if c.id == 13058 {
                    assert_eq!(g.players[0].life, if alt { 23 } else { 20 });
                }
            }
            34307 | 42473 => {
                let x = piece(&mut g, B, F);
                let y = if c.id == 34307 {
                    piece(&mut g, B, F)
                } else {
                    item(&mut g, B, Enchantment)
                };
                if c.id == 34307 {
                    piece(&mut g, A, L);
                    piece(&mut g, A, L);
                    spell(&mut g, c, vec![P(B)]);
                } else {
                    spell(&mut g, c, vec![]);
                }
                dm.no = true;
                dm.prefer.push(if alt { x } else { y });
                pop(&mut g, &mut dm);
                assert_eq!(live(&g, x), !alt);
                assert_eq!(live(&g, y), alt);
                assert!(dm.who.contains(&B));
                if c.id == 34307 {
                    assert_eq!(g.players[0].hand.len(), 2);
                    assert_eq!(g.players[1].life, 16);
                }
            }
            38994 => {
                piece(&mut g, B, H);
                if alt {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                        .card_types(vec![Planeswalker])
                        .subtypes(vec![Subtype::Liliana])
                        .build();
                    let y = put(&mut g, &d, A, F);
                    g.add_counters(y, CounterType::Loyalty, 4).unwrap();
                }
                let id = put(&mut g, &c.def, A, H);
                fund(&mut g, "1b");
                let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==id)).unwrap();
                super::myriad::act(&mut g, A, action, &mut dm).unwrap();
                go(&mut g);
                assert_eq!(g.players[1].hand.len(), usize::from(!alt));
            }
            53066 => {
                if alt {
                    piece(&mut g, B, H);
                }
                spell(&mut g, c, vec![P(B)]);
                go(&mut g);
                assert_eq!(g.players[1].life, 10);
                assert_eq!(g.players[1].hand.len(), usize::from(alt));
            }
            63433 => {
                let dual = CardDefinitionBuilder::new(CardId::new(), "Works")
                    .card_types(vec![Artifact, Land])
                    .build();
                put(&mut g, &dual, B, F);
                if alt {
                    item(&mut g, B, if mode == 1 { Land } else { Artifact });
                }
                spell(&mut g, c, vec![P(B)]);
                go(&mut g);
                assert!(g.battlefield.is_empty(), "dual land variant {mode}");
                assert_eq!(g.players[1].life, 18);
            }
            65420 | 66036 => {
                let n = if c.id == 65420 { 3 } else { 2 };
                let count = if alt { n } else { 1 };
                for _ in 0..count {
                    piece(&mut g, A, F);
                    piece(&mut g, B, F);
                }
                spell(&mut g, c, vec![]);
                go(&mut g);
                for p in [A, B] {
                    assert_eq!(
                        g.player(p).unwrap().graveyard.len(),
                        count + usize::from(p == A)
                    );
                }
            }
            67905 => {
                if alt {
                    piece(&mut g, B, F);
                    piece(&mut g, B, H);
                }
                dm.no = true;
                dm.lose_life = true;
                etb(&mut g, c);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets, vec![P(B)]);
                pop(&mut g, &mut dm);
                assert_eq!(g.players[1].life, 17, "menu {:?}", dm.menu);
                assert_eq!(g.players[1].hand.len(), usize::from(alt));
                assert!(g.players[1].graveyard.is_empty());
            }
            _ => unreachable!(),
        }
    }
}
fn protected(c: &Case) {
    for prevent in [false, true] {
        let mut g = game();
        if prevent {
            put(&mut g, &c.def, B, F);
        }
        let y = piece(&mut g, B, F);
        let x = put(&mut g, &named("Mogis, God of Slaughter"), A, F);
        g.turn.active_player = B;
        step(&mut g, Step::Upkeep);
        let mut dm = Pick {
            prefer: vec![y],
            ..Default::default()
        };
        pop(&mut g, &mut dm);
        assert_eq!(live(&g, y), prevent);
        assert_eq!(g.players[1].life, if prevent { 18 } else { 20 });
        g.move_object_by_effect(x, X).unwrap();
        if !prevent {
            piece(&mut g, B, F);
        }
        let before = g.players[1].graveyard.len();
        if matches!(c.id, 59023 | 65128 | 65254) {
            let id = put(&mut g, &named("Killing Wave"), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A).with_x(3));
            dm.no = true;
            pop(&mut g, &mut dm);
            assert_eq!(g.players[1].life, if prevent { 18 } else { 20 });
        } else {
            let d =
                subject(&serde_json::json!({"route":"geth-s-verdict","faces":["Geth's Verdict"]}))
                    .remove(0);
            let s = put(&mut g, &d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![P(B)]));
            go(&mut g);
            assert_eq!(g.players[1].life, if prevent { 17 } else { 19 });
        }
        assert_eq!(g.players[1].graveyard.len(), before + usize::from(!prevent));
        if matches!(c.id, 65252 | 65254) {
            piece(&mut g, B, H);
            let d = named("Mind Rot");
            let id = put(&mut g, &d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A).with_targets(vec![P(B)]));
            go(&mut g);
            assert_eq!(g.players[1].hand.len(), usize::from(prevent));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "self" => self_sac(c),
        "keep" => keep(c),
        "pay" => pay(c),
        "tariff" => tariff(c),
        "will" => will(c),
        "group" => group(c),
        "opponent" => opponent(c),
        "protected" => protected(c),
        _ => unreachable!(),
    }
}
