//! Entering combat bypasses declaration requirements and declaration triggers.
use super::myriad::fund;
use super::*;
use ironsmith::{
    Ability, AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker,
    ManaCost, SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype, Target,
    TriggerQueue, Until,
    combat_state::{get_attack_target, get_blockers, is_attacking, is_blocked},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn targets(g: &mut GameState, q: TriggerQueue, id: ObjectId, n: usize) {
    assert_eq!(stack(g, q, id), n);
    assert_eq!(g.stack.len(), n);
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
struct Pick {
    walker: bool,
    sac: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.sac
            && c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(x)))
        {
            return vec![Target::Object(x)];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(s) = self.sac
            && c.candidates.iter().any(|x| x.legal && x.id == s)
        {
            return vec![s];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.walker
            && let Some(x) = c.options.iter().find(|o| {
                o.legal && (o.description == "Witness" || o.description.contains("Attack Witness"))
            })
        {
            self.walker = false;
            return vec![x.index];
        }
        First.decide_options(g, c)
    }
}
fn finish(g: &mut GameState, mut dm: Pick) {
    let n = g.stack.len();
    for _ in 0..n {
        resolve_stack_entry_with(g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    assert!(g.stack.is_empty());
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    finish(
        g,
        Pick {
            walker: false,
            sac: None,
        },
    );
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn body(sub: Subtype, n: i32, mv: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Guest")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let src = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, p).with_targets(ts));
    resolve(g);
}
fn boundary(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::EndCombat });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn damage(g: &mut GameState) {
    g.turn.step = Some(Step::CombatDamage);
    let state = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &state, false);
}
struct Bounce {
    decline: bool,
    answered: bool,
    choice: Option<ObjectId>,
}
impl DecisionMaker for Bounce {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        let yes = c.can_accept && (!self.answered || !self.decline);
        self.answered = true;
        yes
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.decline && c.min == 0 {
            return vec![];
        }
        if let Some(x) = self.choice
            && c.candidates.iter().any(|o| o.id == x && o.legal)
        {
            return vec![x];
        }
        First.decide_objects(g, c)
    }
}
fn blocking(c: &Case) {
    let mut g = game();
    let witness = place(&mut g, &named("Noble Stand", "noble-stand"), B);
    let x = if c.id == 42549 {
        place(&mut g, &body(Subtype::Human, 3, 2).unblockable().build(), A)
    } else {
        vanilla(&mut g)
    };
    if c.id < 1000 {
        let s = place(&mut g, &c.def, B);
        let key = g.object(s).unwrap().stable_id;
        let alt = if matches!(c.id, 935 | 937) {
            let d = body(Subtype::Goblin, 4, 4)
                .with_ability(Ability::static_ability(S::cant_block()))
                .build();
            Some(g.create_object_from_definition(&d, B, Zone::Hand))
        } else {
            None
        };
        go(&mut g, &[x]);
        let q = block(&mut g, &[(s, x)]);
        assert_eq!(count(&q, witness), 1);
        targets(&mut g, q, s, 1);
        let decline = matches!(c.id, 933 | 934);
        resolve_stack_entry_with(
            &mut g,
            &mut Bounce {
                decline,
                answered: false,
                choice: alt,
            },
        )
        .unwrap()
        .expect_complete();
        assert!(!g.battlefield.contains(&s));
        assert_eq!(g.damage_on(x), 0);
        let y = g.find_object_by_stable_id(key).unwrap();
        let co = g.combat.as_ref().unwrap();
        assert!(is_blocked(co, x));
        let bs = get_blockers(co, x);
        if decline {
            assert!(g.player(B).unwrap().hand.contains(&y));
            assert!(bs.is_empty());
            damage(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
        } else {
            assert_eq!(bs.len(), 1);
            if c.id == 936 {
                assert_eq!(bs[0], y);
            } else {
                assert!(g.object_has_ability(bs[0], &S::cant_block()));
            }
            assert_eq!(count(&drain(&mut g), witness), 0);
        }
        return;
    }
    if c.id == 42553 {
        place(&mut g, &named("Doubling Season", "doubling-season"), B);
    }
    go(&mut g, &[x]);
    block(&mut g, &[]);
    if c.id == 24259 {
        damage(&mut g);
        assert_eq!(g.player(B).unwrap().life, 17);
        spell(&mut g, &c.def, B, vec![Target::Object(x)]);
    } else {
        spell(&mut g, &c.def, B, vec![]);
    }
    let blockers = get_blockers(g.combat.as_ref().unwrap(), x).to_vec();
    assert_eq!(blockers.len(), if c.id == 42553 { 2 } else { 1 });
    for &t in &blockers {
        assert_eq!(g.current_controller(t), Some(B));
        assert_eq!(g.damage_on(t), 0);
    }
    assert_eq!(count(&drain(&mut g), witness), 0);
    if c.id == 24259 {
        assert_eq!(g.damage_on(x), 0);
        assert_eq!(g.player(B).unwrap().life, 17);
    }
    if c.id == 42558 {
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        let mut q = boundary(&mut g, false);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert!(!g.battlefield.contains(&blockers[0]));
    }
}
fn choose(c: &Case) -> bool {
    matches!(
        c.id,
        1560 | 3658
            | 9817
            | 11316
            | 23948
            | 24153
            | 26438
            | 29498
            | 32311
            | 33416
            | 36190
            | 36908
            | 38095
            | 42174
            | 42409
            | 47818
            | 48036
            | 48533
            | 48812
            | 52031
            | 56250
            | 58044
            | 63662
            | 67297
            | 68411
            | 74235
            | 74353
            | 75509
            | 76452
    )
}
fn queued(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, target: Option<ObjectId>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            walker: false,
            sac: target,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
    if let Some(t) = target {
        assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
    }
}
fn entrants(g: &GameState, before: &[ObjectId]) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|t| !before.contains(t) && g.current_is_creature(*t))
        .collect()
}
fn entering(g: &GameState, x: ObjectId, t: At, tapped: bool) {
    assert_eq!(g.current_controller(x), Some(A));
    assert_eq!(g.is_tapped(x), tapped);
    assert!(!g.creature_attacked_this_turn(x));
    let co = g.combat.as_ref().unwrap();
    assert!(is_attacking(co, x));
    assert_eq!(get_attack_target(co, x), Some(&t));
}
fn summon(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let w = if choose(c) || matches!(c.id, 35699 | 35701) {
        Some(walker(&mut g, B))
    } else {
        None
    };
    let observer = named_a(&mut g, "Druids' Repository", "druids-repository");
    let other = vanilla(&mut g);
    let mut ds = vec![s];
    let mut target = None;
    let sub = match c.id {
        35697..=35701 | 42408 | 42409 => Subtype::Dragon,
        49933 | 58043 => Subtype::Soldier,
        68407..=68411 => Subtype::Elemental,
        _ => Subtype::Human,
    };
    let mut def = body(
        sub,
        if matches!(c.id, 68407..=68411) { 1 } else { 2 },
        if c.id == 47815 { 4 } else { 1 },
    );
    if matches!(c.id, 1558 | 23946 | 35698 | 75507 | 76650) {
        def = def.defender();
    }
    let mut d = def.build();
    if c.id == 29492 {
        d = named("Elvish Visionary", "elvish-visionary");
    }
    let mut p = A;
    let z = match c.id {
        1556..=1560 | 29491..=29498 | 68407..=68411 | 76452 => Zone::Graveyard,
        11315 | 11316 => {
            p = B;
            Zone::Graveyard
        }
        3657 | 3658 | 23945..=23948 | 52030 | 52031 | 75506..=75509 => Zone::Library,
        67294 | 67297 => Zone::Battlefield,
        76649..=76653 => {
            p = B;
            Zone::Hand
        }
        _ => Zone::Hand,
    };
    let guest = if c.id == 29493 {
        let y = place(&mut g, &d, A);
        g.add_counters(y, P, 5).unwrap();
        g.move_object_by_effect(y, z).unwrap()
    } else if c.id == 23947 {
        filler(&mut g, A, T::Land, Zone::Library)
    } else {
        g.create_object_from_definition(&d, p, z)
    };
    let id = g.object(guest).unwrap().stable_id;
    if z == Zone::Graveyard || z == Zone::Battlefield {
        target = Some(guest);
    }
    match c.id {
        1556..=1560 => {
            fund(&mut g, "wwww");
            if c.id == 1559 {
                g.create_object_from_definition(&d, A, z);
            }
            if c.id == 1556 {
                named_a(&mut g, "Glorious Anthem", "glorious-anthem");
            }
        }
        3657 | 3658 => ds.push(other),
        11315 | 11316 => {
            attach(&mut g, s, other);
            ds = vec![other];
        }
        23945..=23948 => {
            ds.push(other);
            target = Some(other);
        }
        29491..=29498 => {
            g.add_counters(s, P, 5).unwrap();
        }
        35701 => {
            let q = attack(&mut g, &[(s, At::Planeswalker(w.unwrap()))]);
            assert_eq!(count(&q, s), 0);
            return;
        }
        36907 => {
            ds.push(other);
            let mut h = g.clone();
            let second = body(Subtype::Human, 2, 2).build();
            let high = h.create_object_from_definition(&second, A, Zone::Hand);
            h.move_object_by_effect(guest, Zone::Exile).unwrap();
            let q = go(&mut h, &ds);
            queued(&mut h, q, s, None);
            h.move_object_by_effect(other, Zone::Exile).unwrap();
            finish(
                &mut h,
                Pick {
                    walker: false,
                    sac: Some(high),
                },
            );
            assert!(h.player(A).unwrap().hand.contains(&high));
        }
        42408 | 42409 => {
            set(&mut g, other, 6);
            ds.push(other);
        }
        47814..=47818 => {
            set(&mut g, s, 4);
            ds.extend([other, vanilla(&mut g)]);
            filler(&mut g, A, T::Land, Zone::Library);
        }
        58042 => set(&mut g, s, 3),
        58043 => {
            for _ in 0..3 {
                named_a(&mut g, "Veteran Swordsmith", "veteran-swordsmith");
            }
        }
        68408 => set(&mut g, s, 3),
        75506..=75509 => ds = vec![other],
        _ => {}
    }
    let q = go(&mut g, &ds);
    assert_eq!(count(&q, observer), ds.len());
    queued(&mut g, q, s, target);
    match c.id {
        35699 => {
            // Keep the trigger from the declaration targeting B intact,
            // then redirect only Kaalia before resolution.
            assert_eq!(
                get_attack_target(g.combat.as_ref().unwrap(), s),
                Some(&At::Player(B))
            );
            assert_eq!(g.combat.as_ref().unwrap().attackers[0].creature, s);
            g.combat.as_mut().unwrap().attackers[0].target = At::Player(C);
        }
        47815 | 58042 | 68408 => {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        47816 => {
            g.move_object_by_effect(other, Zone::Exile).unwrap();
        }
        68410 => {
            let mut h = g.clone();
            set(&mut h, s, 1);
            resolve(&mut h);
            assert!(h.player(A).unwrap().graveyard.contains(&guest));
        }
        _ => {}
    }
    let before = g.battlefield.clone();
    finish(
        &mut g,
        Pick {
            walker: choose(c),
            sac: Some(guest),
        },
    );
    let arrivals = entrants(&g, &before);
    if c.id == 23947 {
        assert!(arrivals.is_empty());
        assert_eq!(g.player(A).unwrap().library.len(), 1);
        assert!(!g.battlefield.contains(&other));
        return;
    }
    assert_eq!(arrivals.len(), 1);
    let x = arrivals[0];
    entering(
        &g,
        x,
        if choose(c) {
            At::Planeswalker(w.unwrap())
        } else {
            At::Player(B)
        },
        true,
    );
    let post = drain(&mut g);
    assert_eq!(count(&post, observer), 0);
    if matches!(c.id, 29491..=29498) {
        assert!(g.exile.contains(&g.find_object_by_stable_id(id).unwrap()));
        assert_eq!(g.current_name(x).unwrap(), d.card.name.as_str());
        if c.id == 29492 {
            assert_eq!(count(&post, x), 1);
        }
        if c.id == 29493 {
            assert_eq!(g.current_power(x), Some(2));
            assert_eq!(g.counter_count(x, P), 0);
        }
    } else {
        assert_eq!(g.object(x).unwrap().stable_id, id);
    }
    if c.id == 1556 {
        assert_eq!(g.current_power(x), Some(3));
    }
    if c.id == 58043 {
        assert!(g.current_power(x).unwrap() >= g.current_power(s).unwrap());
    }
    if matches!(c.id, 32308 | 68409 | 76653) {
        let dead = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        let mut q = boundary(&mut g, true);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert!(g.object(dead).is_some_and(|o| o.zone == Zone::Graveyard));
    }
}
fn arni(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let x = place(&mut g, &body(Subtype::Human, 3, 4).build(), A);
    let mid = g.create_object_from_definition(&body(Subtype::Elf, 2, 2).build(), A, Zone::Hand);
    let low = g.create_object_from_definition(&body(Subtype::Elf, 1, 1).build(), A, Zone::Hand);
    let witness = named_a(&mut g, "Druids' Repository", "druids-repository");
    let q = go(&mut g, &[x]);
    targets(&mut g, q, s, 1);
    if c.id == 3575 {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
    }
    if c.id == 3577 {
        let mut h = g.clone();
        resolve(&mut h);
        assert!(h.player(A).unwrap().hand.contains(&mid));
    }
    fund(&mut g, "1r");
    finish(
        &mut g,
        Pick {
            walker: false,
            sac: Some(mid),
        },
    );
    let co = g.combat.as_ref().unwrap();
    let newcomer = co
        .attackers
        .iter()
        .find(|a| a.creature != x)
        .unwrap()
        .creature;
    assert_eq!(g.current_power(newcomer), Some(2));
    entering(&g, newcomer, At::Player(B), true);
    if c.id == 3576 {
        let q = drain(&mut g);
        assert_eq!(count(&q, witness), 0);
        targets(&mut g, q, s, 1);
        fund(&mut g, "1r");
        finish(
            &mut g,
            Pick {
                walker: false,
                sac: Some(low),
            },
        );
        assert!(g.player(A).unwrap().hand.is_empty());
        assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
    }
}
fn returns(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let key = g.object(s).unwrap().stable_id;
    let w = choose(c).then(|| walker(&mut g, B));
    let witness = named_a(&mut g, "Druids' Repository", "druids-repository");
    let (ds, cost) = match c.id {
        33415 | 33416 => (
            vec![named_a(
                &mut g,
                "Isamaru, Hound of Konda",
                "isamaru-hound-of-konda",
            )],
            "2b",
        ),
        48532 | 48533 => {
            for _ in 0..6 {
                filler(&mut g, A, T::Land, Zone::Graveyard);
            }
            (vec![fighter(&mut g, A, Subtype::Rat)], "2b")
        }
        _ => (
            vec![vanilla(&mut g), vanilla(&mut g), vanilla(&mut g)],
            if c.id < 50000 { "rr" } else { "2r" },
        ),
    };
    let q = go(&mut g, &ds);
    assert_eq!(count(&q, witness), ds.len());
    targets(&mut g, q, s, 1);
    fund(&mut g, cost);
    finish(
        &mut g,
        Pick {
            walker: choose(c),
            sac: None,
        },
    );
    let t = g.find_object_by_stable_id(key).unwrap();
    entering(
        &g,
        t,
        w.map(At::Planeswalker).unwrap_or(At::Player(B)),
        true,
    );
    if matches!(c.id, 48812 | 48813) {
        assert_eq!(g.counter_count(t, P), 1);
    }
    assert_eq!(count(&drain(&mut g), witness), 0);
}
fn tokens(c: &Case) {
    let mut g = table(3);
    let witness = named_a(&mut g, "Druids' Repository", "druids-repository");
    let w = if choose(c) || c.id == 57731 {
        Some(walker(&mut g, B))
    } else {
        None
    };
    let y = vanilla(&mut g);
    let s = match c.id {
        17957 | 64002..=64004 => place(&mut g, &c.faces[1], A),
        38089 | 38095 => {
            spell(&mut g, &c.def, A, vec![Target::Object(y)]);
            y
        }
        _ => place(&mut g, &c.def, A),
    };
    let mut source = s;
    let mut ds = vec![s];
    let mut target = None;
    let mut cost = "";
    let mut check = None;
    match c.id {
        9815..=9817 => cost = "2gg",
        17957 => {
            attach(&mut g, s, y);
            source = y;
            ds = vec![y];
        }
        19445 => {
            target = Some(y);
            ds = vec![y];
        }
        20709 | 20714 | 74343 | 74353 => ds = vec![y],
        24152 | 24153 => {
            g.add_counters(y, P, 4).unwrap();
            target = Some(y);
            ds.push(y);
        }
        26435 | 26436 | 26438 => {
            let mut d = body(Subtype::Human, 2, 2).defender().build();
            d.card.is_token = true;
            place(&mut g, &d, A);
        }
        36189 | 36190 => cost = "2",
        42173 | 42174 => {
            cost = "w";
            ds = vec![y];
        }
        48035 | 48036 => change(&mut g, s, Modification::AddCardTypes(vec![T::Creature])),
        56250 => target = Some(y),
        57729..=57731 => {
            attach(&mut g, s, y);
            ds = vec![y];
            if c.id == 57731 {
                let q = attack(&mut g, &[(y, At::Planeswalker(w.unwrap()))]);
                assert_eq!(count(&q, s), 0);
                return;
            }
        }
        64002..=64004 => {
            g.add_counters(s, P, 3).unwrap();
            g.add_counters(s, CounterType::Charge, 1).unwrap();
            check = Some(named_a(&mut g, "Kavu Lair", "kavu-lair"));
        }
        _ => {}
    }
    let q = go(&mut g, &ds);
    assert_eq!(count(&q, witness), ds.len());
    queued(&mut g, q, source, target);
    if c.id == 57730 {
        g.player_mut(B).unwrap().life = 15;
    }
    fund(&mut g, cost);
    let before = g.battlefield.clone();
    finish(
        &mut g,
        Pick {
            walker: choose(c),
            sac: None,
        },
    );
    let ts = entrants(&g, &before);
    if c.id == 19445 {
        assert_eq!(
            get_attack_target(g.combat.as_ref().unwrap(), y),
            Some(&At::Player(B))
        );
        assert_eq!(
            ts.len(),
            1,
            "Echoing Assault must create an attacking copy of the legal attacker"
        );
    }
    assert_eq!(
        ts.len(),
        if matches!(c.id, 20709 | 20714 | 48035 | 48036) {
            2
        } else {
            1
        }
    );
    let co = g.combat.as_ref().unwrap();
    let mut dest = vec![];
    for &t in &ts {
        let target = get_attack_target(co, t).unwrap().clone();
        dest.push(target.clone());
        entering(&g, t, target, !matches!(c.id, 48035 | 48036));
    }
    if choose(c) {
        assert!(dest.contains(&At::Planeswalker(w.unwrap())));
    }
    let q = drain(&mut g);
    assert_eq!(count(&q, witness), 0);
    match c.id {
        20709 | 20714 => assert!(dest.contains(&At::Player(B)) && dest.contains(&At::Player(C))),
        58764 => assert_eq!(dest, vec![At::Player(C)]),
        57729 | 57730 => assert_eq!(dest, vec![At::Player(B)]),
        24152 => {
            assert_eq!(g.current_power(ts[0]), Some(3));
            assert_eq!(g.counter_count(ts[0], P), 0);
        }
        26436 => assert!(g.object_has_ability(ts[0], &S::defender())),
        64002..=64004 => {
            assert_eq!(g.counter_count(ts[0], P), 3);
            assert_eq!(g.counter_count(ts[0], CounterType::Charge), 0);
            assert_eq!(count(&q, check.unwrap()), 0);
        }
        _ => {}
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "block" => blocking(c),
        "arni" => arni(c),
        "return" => returns(c),
        "summon" => summon(c),
        "tokens" => tokens(c),
        _ => unreachable!(),
    }
}
