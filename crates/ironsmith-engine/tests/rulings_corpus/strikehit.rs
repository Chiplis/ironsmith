use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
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
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use ironsmith::{
    AbilityKind, TurnRunner, TurnRunnerState as State, static_abilities::StaticAbilityId as K,
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, e) = g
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
    let o = g.object(s).unwrap();
    let e = StackEntry::ability(s, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts);
    g.push_to_stack(e);
    resolve(g, true)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    resolve(g, true);
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    change(g, x, Modification::AddAbility(s));
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn life(g: &GameState) -> i32 {
    g.player(B).unwrap().life
}
fn first(g: &GameState, x: ObjectId) -> bool {
    g.current_has_static_ability_id(x, K::FirstStrike)
}
fn double(g: &GameState, x: ObjectId) -> bool {
    g.current_has_static_ability_id(x, K::DoubleStrike)
}
// Keep the same turn runner so eligibility in the normal step uses its first-step snapshot.
fn step(g: &mut GameState, r: &mut TurnRunner, until: State) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    for _ in 0..7 {
        if r.state().sync_name() == until.sync_name() {
            return q;
        }
        r.advance(g, &mut q).unwrap();
    }
    panic!(
        "expected {}, got {}",
        until.sync_name(),
        r.state().sync_name()
    )
}
fn early(g: &mut GameState) -> (TurnRunner, TriggerQueue) {
    let mut r = TurnRunner::from_state_for_sync(State::DeclareBlockersPriority);
    let q = step(g, &mut r, State::CombatDamageFirstStrikePriority);
    (r, q)
}
fn normal(g: &mut GameState, r: &mut TurnRunner) -> TriggerQueue {
    step(g, r, State::CombatDamageRegularPriority)
}
fn equipment(g: &mut GameState, x: ObjectId) -> ObjectId {
    let s = named_a(g, "Bonesplitter", "bonesplitter");
    attach(g, s, x);
    s
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn lose(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let mut remove = s;
    let x = match c.id {
        2674 => {
            g.player_mut(C).unwrap().poison_counters = 3;
            s
        }
        4319 | 61709 => {
            for _ in 0..3 {
                remove = filler(&mut g, A, T::Artifact, Zone::Battlefield);
            }
            s
        }
        5530 | 20234 => {
            remove = named_a(&mut g, "Raging Goblin", "raging-goblin");
            s
        }
        5539 | 40904 => {
            let x = vanilla(&mut g);
            attach(&mut g, s, x);
            if c.id == 40904 {
                remove = named_a(&mut g, "Savannah Lions", "savannah-lions");
            }
            x
        }
        6581 | 51530 | 62660 => vanilla(&mut g),
        4071 => fighter(&mut g, A, Subtype::Pirate),
        7629 => fighter(&mut g, A, Subtype::Giant),
        7803 | 25479 | 63356 => fighter(&mut g, A, Subtype::Sliver),
        8874 => fighter(&mut g, A, Subtype::Ox),
        22301 => {
            g.add_counters(s, P, 1).unwrap();
            s
        }
        32558 | 37037 => {
            remove = fighter(
                &mut g,
                A,
                if c.id == 32558 {
                    Subtype::Dinosaur
                } else {
                    Subtype::Giant
                },
            );
            s
        }
        33347 => {
            let x = vanilla(&mut g);
            g.add_counters(x, P, 1).unwrap();
            x
        }
        35247 => {
            for _ in 0..7 {
                remove = vanilla(&mut g);
            }
            vanilla(&mut g)
        }
        37405 => {
            let x = fighter(&mut g, A, Subtype::Warrior);
            equipment(&mut g, x);
            x
        }
        37754 => named_a(&mut g, "White Knight", "white-knight"),
        42964 | 50129 => {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Scout")
                .card_types(vec![T::Artifact, T::Creature])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build();
            d.card.is_token = c.id == 42964;
            place(&mut g, &d, A)
        }
        47975 | 61382 => {
            let types = if c.id == 47975 {
                vec![T::Land, T::Instant, T::Sorcery, T::Artifact]
            } else {
                vec![T::Instant; 3]
            };
            for t in types {
                remove = filler(&mut g, A, t, Zone::Graveyard);
            }
            s
        }
        51712 => s,
        63378 => fighter(&mut g, A, Subtype::Vampire),
        64184 => {
            remove = equipment(&mut g, s);
            s
        }
        _ => unreachable!(),
    };
    let q = go(&mut g, &[x]);
    if c.id == 22301 {
        targets(&mut g, q, s, 1);
        resolve(&mut g, true);
    }
    block(&mut g, &[]);
    g.refresh_continuous_state().unwrap();
    let was = double(&g, x);
    assert!(first(&g, x) || was);
    if c.id == 37754 {
        assert!(
            was,
            "Kwende must grant double strike to White Knight before removal"
        );
    }
    let hit = power(&g, x);
    let (mut r, _) = early(&mut g);
    assert_eq!(life(&g), 40 - hit);
    match c.id {
        2674 => {
            g.leave_game(C).unwrap();
        }
        22301 | 33347 => {
            g.remove_counters(x, P, 1, None, None).unwrap();
        }
        51712 => {
            filler(&mut g, A, T::Land, Zone::Hand);
        }
        _ => leave(&mut g, remove),
    }
    g.refresh_continuous_state().unwrap();
    assert!(!double(&g, x));
    if !was {
        assert!(!first(&g, x));
    }
    normal(&mut g, &mut r);
    assert_eq!(life(&g), 40 - hit);
}
fn later(c: &Case) {
    for had in [false, true] {
        if had && !matches!(c.id, 62987 | 68354 | 72103) {
            continue;
        }
        let mut g = table(3);
        let x = match c.id {
            4935 | 61667 | 62987 | 70284 => place(&mut g, &c.def, A),
            72103 if had => fighter(&mut g, A, Subtype::Vampire),
            _ => vanilla(&mut g),
        };
        if c.id == 70284 {
            g.player_mut(A).unwrap().life = 24;
        }
        if c.id == 64122 || c.id == 68354 || had && c.id == 62987 {
            grant(
                &mut g,
                x,
                if c.id == 68354 && had {
                    S::double_strike()
                } else {
                    S::first_strike()
                },
            );
        }
        let other = vanilla(&mut g);
        grant(&mut g, other, S::first_strike());
        go(&mut g, &[x, other]);
        block(&mut g, &[]);
        let hit = power(&g, x);
        let already = first(&g, x) || double(&g, x);
        let (mut r, _) = early(&mut g);
        let after = 37 - if already { hit } else { 0 };
        assert_eq!(life(&g), after);
        match c.id {
            4935 => {
                for _ in 0..2 {
                    named_a(&mut g, "Bonesplitter", "bonesplitter");
                }
                ability(&mut g, x, vec![]);
            }
            61667 => {
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, Zone::Library);
                }
                use ironsmith::{EffectContext, EffectExecutor, effects::DrawCardsEffect};
                DrawCardsEffect::you(2)
                    .execute(&mut g, &mut EffectContext::new(x, A, &mut First))
                    .unwrap();
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            62987 => {
                g.grant_citys_blessing(A);
            }
            70284 => {
                g.player_mut(A).unwrap().life = 25;
            }
            53919 | 64121 | 64122 => {
                let s = place(&mut g, &c.def, A);
                ability(&mut g, s, vec![Target::Object(x)]);
            }
            _ => spell(&mut g, c, vec![Target::Object(x)]),
        }
        g.refresh_continuous_state().unwrap();
        if matches!(c.id, 4935 | 61667 | 62987 | 64121 | 64122 | 70284) {
            assert!(double(&g, x));
        } else if c.id == 72103 {
            assert_eq!(power(&g, x), 5);
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Vampire]));
            assert_eq!(first(&g, x), had);
        } else {
            assert!(first(&g, x));
        }
        if c.id == 68354 {
            assert_eq!(power(&g, x), hit + 2);
        }
        let amount = if already && !double(&g, x) {
            0
        } else {
            power(&g, x)
        };
        normal(&mut g, &mut r);
        assert_eq!(life(&g), after - amount);
    }
}
fn twice(c: &Case) {
    let mut g = table(3);
    let s = if c.id == 68799 {
        None
    } else {
        Some(place(&mut g, &c.def, A))
    };
    let x = match c.id {
        43575 | 59966 => s.unwrap(),
        37753 => named_a(&mut g, "White Knight", "white-knight"),
        72002 => fighter(&mut g, A, Subtype::Knight),
        _ => vanilla(&mut g),
    };
    let two = matches!(c.id, 8299 | 37753 | 37755 | 66192 | 72002);
    if c.id == 37755 {
        let id = g.create_object_from_definition(
            &named("Guided Strike", "guided-strike"),
            A,
            Zone::Stack,
        );
        filler(&mut g, A, T::Land, Zone::Library);
        g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
        resolve(&mut g, true);
        assert!(first(&g, x));
    } else if c.id != 37753 {
        grant(
            &mut g,
            x,
            if matches!(c.id, 8299 | 66192 | 72002) {
                S::double_strike()
            } else {
                S::first_strike()
            },
        );
    }
    match c.id {
        8299 => {
            equipment(&mut g, x);
            attach(&mut g, s.unwrap(), x);
        }
        18817 => attach(&mut g, s.unwrap(), x),
        37753 | 37755 => {}
        43575 | 59966 | 72002 => ability(&mut g, s.unwrap(), vec![]),
        66192 => {
            let mut h = table(3);
            let a = vanilla(&mut h);
            grant(&mut h, a, S::double_strike());
            let id = h.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = h.object(id).unwrap().stable_id;
            h.push_to_stack(StackEntry::new(id, A));
            resolve(&mut h, true);
            let src = h.find_object_by_stable_id(k).unwrap();
            let q = drain(&mut h);
            targets(&mut h, q, src, 1);
            resolve(&mut h, true);
            go(&mut h, &[a]);
            block(&mut h, &[]);
            let (mut r, _) = early(&mut h);
            assert_eq!(life(&h), 37);
            normal(&mut h, &mut r);
            assert_eq!(life(&h), 34);
            return;
        }
        68799 => {
            grant(&mut g, x, S::trample());
            spell(&mut g, c, vec![]);
        }
        _ => unreachable!(),
    }
    go(&mut g, &[x]);
    block(&mut g, &[]);
    assert_eq!(double(&g, x), two);
    let n = power(&g, x);
    let (mut r, _) = early(&mut g);
    assert_eq!(life(&g), 40 - n);
    normal(&mut g, &mut r);
    assert_eq!(life(&g), 40 - n * if two { 2 } else { 1 });
}
fn counter(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let n = power(&g, s);
    if matches!(c.id, 18345 | 18346 | 40988) {
        let mut xs = vec![s];
        let mut ds = vec![];
        if c.id != 40988 {
            xs.push(vanilla(&mut g));
        }
        if c.id == 18345 {
            let y = vanilla(&mut g);
            let b = fighter(&mut g, B, Subtype::Elf);
            grant(&mut g, b, S::first_strike());
            xs.push(y);
            ds.push((b, y));
        }
        go(&mut g, &xs);
        block(&mut g, &ds);
        let (mut r, q) = early(&mut g);
        assert_eq!(life(&g), 40 - n);
        assert_eq!(g.counter_count(s, P), 0);
        targets(&mut g, q, s, 1);
        resolve(&mut g, true);
        assert_eq!(g.counter_count(s, P), 1);
        if c.id == 18345 {
            assert!(!g.battlefield.contains(&xs[2]));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        if c.id != 40988 {
            assert_eq!(g.counter_count(xs[1], P), 1);
        }
        normal(&mut g, &mut r);
        assert_eq!(life(&g), 40 - n - if c.id == 40988 { n + 1 } else { 4 });
        return;
    }
    if c.id == 70287 {
        for recover in [false, true] {
            let mut h = table(3);
            let t = place(&mut h, &c.def, B);
            h.player_mut(B).unwrap().life = 25;
            let x = vanilla(&mut h);
            let y = vanilla(&mut h);
            set(&mut h, y, 12);
            grant(&mut h, x, S::first_strike());
            go(&mut h, &[x, y]);
            block(&mut h, &[(t, y)]);
            assert!(double(&h, t));
            let (mut r, _) = early(&mut h);
            assert_eq!(life(&h), 22);
            assert_eq!(h.damage_on(y), n as u32);
            assert!(!double(&h, t));
            if recover {
                h.player_mut(B).unwrap().life = 26;
                h.refresh_continuous_state().unwrap();
            }
            normal(&mut h, &mut r);
            assert_eq!(h.damage_on(y), n as u32 * if recover { 2 } else { 1 });
        }
        return;
    }
    let b = fighter(&mut g, B, Subtype::Elf);
    set(&mut g, b, 10);
    if c.id == 48980 {
        grant(&mut g, b, S::first_strike());
    }
    if c.id == 42521 {
        grant(&mut g, b, S::reach());
    }
    go(&mut g, &[s]);
    block(&mut g, &[(b, s)]);
    let (mut r, q) = early(&mut g);
    match c.id {
        42521 | 49211 => {
            assert_eq!(g.damage_on(b), n as u32);
            targets(&mut g, q, s, 1);
            resolve(&mut g, true);
            if c.id == 49211 {
                assert_eq!(g.exile.len(), 1);
            } else {
                assert_eq!(g.counter_count(s, P), 1);
            }
        }
        48857 => assert_eq!(power(&g, b), 10 - n),
        48980 => assert_eq!(g.counter_count(s, P), 10),
        _ => unreachable!(),
    }
    step(&mut g, &mut r, State::CombatDamageRegularSbas);
    match c.id {
        42521 => assert_eq!(g.damage_on(s), 10),
        49211 => assert_eq!(g.damage_on(s), 0),
        48857 => assert_eq!(g.damage_on(s), (10 - n) as u32),
        48980 => assert_eq!(g.damage_on(b), (n + 10) as u32),
        _ => unreachable!(),
    }
}
fn single(g: &mut GameState) -> TriggerQueue {
    let mut r = TurnRunner::from_state_for_sync(State::DeclareBlockersPriority);
    normal(g, &mut r)
}
fn receive(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, if c.id == 63371 { A } else { B });
    if c.id == 42028 {
        for _ in 0..3 {
            filler(&mut g, A, T::Land, Zone::Battlefield);
        }
    }
    let mut xs = vec![];
    for _ in 0..3 {
        let x = vanilla(&mut g);
        if c.id == 42028 {
            grant(&mut g, x, S::double_strike());
        }
        xs.push(x);
    }
    if c.id == 13160 {
        g.tap(s);
    }
    go(&mut g, &xs);
    block(&mut g, &[]);
    if c.id == 42028 {
        let (mut r, q) = early(&mut g);
        assert_eq!(count(&q, s), 3);
        targets(&mut g, q, s, 3);
        struct SacrificeLand;
        impl DecisionMaker for SacrificeLand {
            fn decide_objects(
                &mut self,
                g: &GameState,
                c: &ironsmith::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                let land = c
                    .candidates
                    .iter()
                    .find(|o| o.legal && g.current_has_card_type(o.id, T::Land))
                    .unwrap();
                vec![land.id]
            }
        }
        while !g.stack.is_empty() {
            resolve_stack_entry_with(&mut g, &mut SacrificeLand)
                .unwrap()
                .expect_complete();
        }
        let left = xs.iter().filter(|&&x| g.battlefield.contains(&x)).count();
        let q = normal(&mut g, &mut r);
        assert_eq!(left, 3);
        assert_eq!(count(&q, s), left);
        return;
    }
    let q = single(&mut g);
    if c.id == 13160 {
        targets(&mut g, q, s, 1);
        resolve(&mut g, true);
        assert_eq!(g.current_controller(s), Some(A));
        assert!(!g.is_tapped(s));
    } else {
        targets(&mut g, q, s, 3);
        for n in 1..=3 {
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, CounterType::Named("point".into())), n);
        }
    }
}
struct Draw(bool);
impl DecisionMaker for Draw {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        assert_eq!(c.player, A);
        self.0 && c.can_accept
    }
}
fn choice(c: &Case) {
    for yes in [true, false] {
        let mut g = table(3);
        let s = place(&mut g, &c.def, if c.id == 19520 { C } else { A });
        let x = match c.id {
            74115 => {
                if yes {
                    named_a(&mut g, "Raging Goblin", "raging-goblin");
                }
                s
            }
            69292 => {
                let x = fighter(&mut g, A, Subtype::Wolf);
                if yes {
                    change(
                        &mut g,
                        x,
                        Modification::AddSubtypes(vec![Subtype::Werewolf]),
                    );
                }
                x
            }
            73277 => {
                let x = fighter(&mut g, A, Subtype::Sliver);
                if yes {
                    set(&mut g, x, 8);
                }
                x
            }
            _ => vanilla(&mut g),
        };
        if c.id == 8442 && yes {
            g.add_counters(x, P, 1).unwrap();
        }
        filler(&mut g, A, T::Land, Zone::Library);
        go(&mut g, &[x]);
        block(&mut g, &[]);
        let q = single(&mut g);
        if c.id == 74115 {
            assert_eq!(count(&q, s), usize::from(yes));
            continue;
        }
        if c.id == 8442 && !yes {
            g.add_counters(x, P, 1).unwrap();
            assert_eq!(count(&q, s), 0);
            continue;
        }
        if c.id == 73277 {
            assert_eq!(life(&g), if yes { 32 } else { 37 });
            targets(&mut g, q, x, 1);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().poison_counters, 1);
            continue;
        }
        targets(&mut g, q, s, 1);
        resolve_stack_entry_with(&mut g, &mut Draw(yes))
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(c.id == 69292 || yes)
        );
        assert!(g.player(C).unwrap().hand.is_empty());
    }
}
fn split(c: &Case) {
    use ironsmith::{
        TriggerEvent,
        events::{DamageEvent, DamageTarget, EventCause},
    };
    for players in [vec![B], vec![B, C]] {
        let mut g = table(3);
        let s = place(&mut g, &c.def, A);
        go(&mut g, &[s]);
        block(&mut g, &[]);
        g.turn.step = Some(Step::CombatDamage);
        for &p in &players {
            let ev = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    s,
                    DamageTarget::Player(p),
                    1,
                    true,
                    EventCause::combat_damage(s),
                ),
                Default::default(),
            );
            g.queue_trigger_event(ev.provenance(), ev);
        }
        let q = drain(&mut g);
        assert_eq!(count(&q, s), players.len());
        if c.id == 21142 {
            targets(&mut g, q, s, players.len());
            while !g.stack.is_empty() {
                resolve(&mut g, true);
            }
            assert_eq!(g.counter_count(s, P), players.len() as u32);
        }
    }
}
fn record(c: &Case) {
    for n in 0..=2 {
        let mut g = table(3);
        let xs = (0..n).map(|_| vanilla(&mut g)).collect::<Vec<_>>();
        go(&mut g, &xs);
        for x in xs {
            leave(&mut g, x);
        }
        g.combat = None;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let s = place(&mut g, &c.def, A);
        filler(&mut g, A, T::Land, Zone::Library);
        let mut q = TriggerQueue::new();
        TurnRunner::from_state_for_sync(State::EndStep)
            .advance(&mut g, &mut q)
            .unwrap();
        if c.id == 11007 {
            assert_eq!(count(&q, s), usize::from(n == 0));
            if n == 0 {
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
            }
            assert_eq!(g.player(A).unwrap().life, if n == 0 { 39 } else { 40 });
        } else {
            targets(&mut g, q, s, 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n == 2));
            assert_eq!(g.battlefield.len(), if n == 2 { 1 } else { 2 });
        }
    }
}
struct Max(usize, ObjectId);
impl DecisionMaker for Max {
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        let r = &c.requirements[0];
        assert_eq!(r.max_targets, Some(self.0));
        if self.0 == 1 && r.legal_targets.contains(&Target::Object(self.1)) {
            return vec![Target::Object(self.1)];
        }
        r.legal_targets.iter().take(self.0).cloned().collect()
    }
}
fn group(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let spectator = vanilla(&mut g);
    let n = if c.id == 4315 { 5 } else { 3 };
    let xs = (0..n)
        .map(|_| fighter(&mut g, A, Subtype::Zombie))
        .collect::<Vec<_>>();
    for _ in 0..3 {
        filler(&mut g, A, T::Land, Zone::Library);
    }
    if c.id != 72232 {
        assert_eq!(count(&go(&mut g.clone(), &xs[..2]), s), 0);
    }
    let before = power(&g, s);
    let mut q = go(&mut g, &xs);
    q.entries.retain(|e| e.source == s);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Max(1, spectator)).unwrap();
    assert_eq!(g.stack.len(), if c.id == 4315 { 2 } else { 1 });
    for x in xs {
        leave(&mut g, x);
    }
    if c.id == 3476 {
        leave(&mut g, s);
    }
    while !g.stack.is_empty() {
        resolve(&mut g, true);
    }
    match c.id {
        3476 => assert_eq!(g.counter_count(spectator, P), 1),
        4315 => {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 43);
            assert_eq!(life(&g), 37);
        }
        36007 => assert_eq!(power(&g, spectator), 4),
        41463 => assert!(
            g.battlefield
                .iter()
                .any(|&x| g.current_has_subtype(x, Subtype::Clue))
        ),
        57198 => assert_eq!(power(&g, s), before + 2),
        72232 => {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            assert_eq!(g.player(A).unwrap().life, 43);
        }
        _ => unreachable!(),
    }
}
fn battlefront(c: &Case) {
    let mut g = table(3);
    g.set_attack_multiple_players(true);
    let s = place(&mut g, &c.def, A);
    let x = vanilla(&mut g);
    let y = vanilla(&mut g);
    let old = matches!(c.id, 25770 | 41062);
    if old {
        go(&mut g, &[x]);
        g.combat = None;
        g.leave_game(B).unwrap();
    }
    let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(8)
        .build();
    let mut ds = vec![(s, At::Player(C))];
    if !old {
        let w = place(&mut g, &w, B);
        ds.push((y, At::Planeswalker(w)));
    }
    let mut q = attack(&mut g, &ds);
    let max = if old { 2 } else { 1 };
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Max(max, s)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets.len(), max);
    resolve(&mut g, true);
    let actual = [s, x, y]
        .into_iter()
        .filter(|&id| {
            if c.id < 30000 {
                g.is_goaded(id)
            } else {
                g.counter_count(id, P) == 1
            }
        })
        .count();
    assert_eq!(actual, max);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lose" => lose(c),
        "later" => later(c),
        "twice" => twice(c),
        "counter" => counter(c),
        "choice" => choice(c),
        "receive" => receive(c),
        "split" => split(c),
        "record" => record(c),
        "group" => group(c),
        "battlefront" => battlefront(c),
        _ => unreachable!(),
    }
}
