//! Damage prevention checked separately from replacement and counter placement.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, ColorSet, CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    combat_state::declare_blockers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::ColorsContext,
    effects::DealDamageEffect,
    game_loop::{
        check_and_apply_sbas, execute_combat_damage_step, put_triggers_on_stack_with_dm,
        queue_block_declaration_events, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::check_state_triggers,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn effect(g: &mut GameState, id: ObjectId, e: Effect) {
    let p = g.current_controller(id).unwrap();
    resolve(g, StackEntry::ability(id, p, vec![e]));
}
fn ability(c: &Case, id: ObjectId, activated: bool, last: bool) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    StackEntry::ability(
        id,
        A,
        if last {
            effects.last().unwrap()
        } else {
            effects.first().unwrap()
        }
        .clone(),
    )
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const P: CounterType = CounterType::PlusOnePlusOne;
const M: CounterType = CounterType::MinusOneMinusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn hit(g: &mut GameState, src: ObjectId, p: PlayerId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)),
    );
}
fn wound(g: &mut GameState, src: ObjectId, id: ObjectId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificObject(id)),
    );
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn blocks(g: &mut GameState, pairs: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    refresh(g);
    let mut cs = g.combat.take().unwrap();
    declare_blockers(g, &mut cs, pairs.to_vec()).unwrap();
    g.combat = Some(cs.clone());
    let mut q = TriggerQueue::new();
    queue_block_declaration_events(g, &cs, &mut q, pairs, None);
    q
}
fn walker(g: &mut GameState, p: PlayerId, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(n)
        .build();
    let id = g.create_object_from_definition(&d, p, Zone::Battlefield);
    assert_eq!(g.object(id).unwrap().loyalty(), Some(n));
    id
}
fn queue(g: &mut GameState, mut q: TriggerQueue, n: usize) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn cast(g: &mut GameState, d: &CardDefinition, to: Option<Target>, x: u32) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(id, A)
        .with_targets(to.into_iter().collect())
        .with_x(x);
    resolve(g, e);
}
fn change_ability(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    change(g, x, Modification::AddAbility(a));
}
fn add(g: &mut GameState, id: ObjectId, k: CounterType, n: u32) {
    if n > 0 {
        g.add_counters(id, k, n).unwrap();
        refresh(g);
    }
}
fn earth(g: &mut GameState, n: u32) {
    cast(g, &named("Earthquake", "earthquake"), None, n);
}
struct Choose(Color, usize);
impl DecisionMaker for Choose {
    fn decide_options(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        let options: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        assert_eq!(options.len(), 5);
        let chosen = options
            .iter()
            .find(|o| o.description.eq_ignore_ascii_case(self.0.name()))
            .unwrap();
        self.1 += 1;
        vec![chosen.index]
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        assert_eq!(c.count, 1);
        if let Some(cs) = &c.available_colors {
            assert_eq!(cs.len(), 5);
            for col in [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ] {
                assert!(cs.contains(&col));
            }
        }
        self.1 += 1;
        vec![self.0]
    }
}
fn angel(c: &Case) {
    for player in [false, true] {
        for color in [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ] {
            let mut g = game();
            let s = put(&mut g, &c.def, A);
            let y = unit(&mut g, A, 1, 20);
            let x = unit(&mut g, B, 2, 10);
            let deal = |g: &mut GameState, x| {
                if player {
                    hit(g, x, A, 2)
                } else {
                    wound(g, x, y, 2)
                }
            };
            let amount = |g: &GameState| {
                if player {
                    20 - life(g, A)
                } else {
                    g.damage_on(y) as i32
                }
            };
            deal(&mut g, x);
            let target = if player {
                Target::Player(A)
            } else {
                Target::Object(y)
            };
            let mut dm = Choose(color, 0);
            g.push_to_stack(ability(c, s, true, player).with_targets(vec![target]));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.1, 1);
            assert_eq!(amount(&g), 2);
            if !player && c.id == 4454 {
                change_ability(&mut g, y, StaticAbility::shroud());
            }
            deal(&mut g, x);
            assert_eq!(amount(&g), 4);
            let z = if c.id == 4451 {
                unit(&mut g, B, 2, 10)
            } else {
                x
            };
            change(
                &mut g,
                z,
                Modification::SetColors(ColorSet::COLORLESS.with(color)),
            );
            deal(&mut g, z);
            deal(&mut g, z);
            assert_eq!(amount(&g), 4);
            if c.id != 4453 {
                break;
            }
        }
    }
}
fn purists(c: &Case) {
    for level in [0, 1, 4, 5] {
        let mut g = game();
        let copies = if c.id == 30385 { 2 } else { 1 };
        for _ in 0..copies {
            let s = put(&mut g, &c.def, A);
            add(&mut g, s, CounterType::Level, level);
        }
        let n = copies
            * match level {
                0 => 0,
                1..=4 => 1,
                _ => 2,
            };
        let x = unit(&mut g, B, 1, 20);
        let y = unit(&mut g, A, 1, 20);
        if c.id == 30381 {
            earth(&mut g, 3);
            assert_eq!((life(&g, A), life(&g, B)), (17 + n, 17));
            assert_eq!((g.damage_on(y), g.damage_on(x)), ((3 - n) as u32, 3));
        } else {
            for src in [x, x, y] {
                hit(&mut g, src, A, 5);
                wound(&mut g, src, y, 5);
            }
            assert_eq!(life(&g, A), 20 - 3 * (5 - n));
            assert_eq!(g.damage_on(y), (3 * (5 - n)) as u32);
            if c.id == 30386 {
                let w = walker(&mut g, A, 8);
                wound(&mut g, x, w, 3);
                assert_eq!(g.counter_count(w, CounterType::Loyalty), 5);
            }
        }
    }
}
fn state(g: &mut GameState, n: usize) {
    // Damage resolution can already have deferred the state trigger at an
    // instruction boundary. Include it in the count and suppress duplicates.
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    let (entries, active) = check_state_triggers(g, &q.entries);
    *g.effect_store.active_state_trigger_conditions = active;
    assert_eq!(
        q.entries.len() + entries.len(),
        n,
        "incarnation state, stack size {}",
        g.stack.len()
    );
    for t in entries {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn lives(c: &Case) {
    for zone in [Zone::Exile, Zone::Graveyard, Zone::Hand, Zone::Library] {
        let mut g = game();
        let s = put(&mut g, &c.def, B);
        let x = unit(&mut g, A, 3, 4);
        let k = CounterType::Incarnation;
        if c.id == 45456 {
            g.move_object_by_effect(s, zone).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            queue(&mut g, q, 1);
            pop(&mut g);
            assert!(g.player(B).unwrap().has_lost);
            continue;
        }
        if c.id == 45452 {
            hit(&mut g, x, B, 2);
            assert_eq!((life(&g, B), g.counter_count(s, k)), (20, 1));
            DealDamageEffect::new(3, ChooseSpec::SpecificPlayer(B))
                .with_unpreventable(true)
                .execute(&mut g, &mut EffectContext::new_default(x, A))
                .unwrap();
            assert_eq!((life(&g, B), g.counter_count(s, k)), (17, 2));
            break;
        }
        add(&mut g, s, k, 8);
        state(&mut g, 0);
        if c.id == 45453 {
            let mut t = combat(x);
            let y = unit(&mut g, A, 4, 4);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            damage_step(&mut g, t);
            assert_eq!((life(&g, B), g.counter_count(s, k)), (20, 10));
            break;
        }
        hit(&mut g, x, B, 2);
        assert_eq!(g.counter_count(s, k), 9);
        state(&mut g, 1);
        assert_eq!(g.stack.len(), 1);
        if c.id == 45454 {
            g.pop_from_stack().unwrap();
            state(&mut g, 1);
        } else {
            hit(&mut g, x, B, 2);
            assert_eq!(g.counter_count(s, k), 10);
            state(&mut g, 0);
        }
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
        assert_eq!(g.exile.len(), 1);
        break;
    }
}
fn draw(c: &Case) {
    let mut g = game();
    stock(&mut g, 4);
    let x = unit(&mut g, B, 3, 4);
    let reflect = matches!(c.id, 15668 | 15669);
    let copies = if c.id == 15668 { 2 } else { 1 };
    for _ in 0..copies {
        cast(
            &mut g,
            &c.def,
            if reflect {
                Some(Target::Object(x))
            } else if c.id == 23452 {
                None
            } else {
                Some(Target::Player(A))
            },
            if c.id == 23452 { 2 } else { 0 },
        );
    }
    let total = if reflect { 20 + 3 * copies } else { 20 };
    assert_eq!(life(&g, A), total);
    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!reflect));
    for _ in 0..copies {
        hit(&mut g, x, A, 4);
    }
    assert_eq!(
        life(&g, A),
        total
            - match c.id {
                5061 => 3,
                75693 => 1,
                23452 => 2,
                _ => 0,
            }
    );
    let n = life(&g, A);
    hit(&mut g, x, A, 4);
    assert_eq!(life(&g, A), n - 4);
}
fn swarm(g: &mut GameState, x: ObjectId) {
    let y = unit(g, B, 3, 10);
    let z = unit(g, B, 4, 10);
    let mut t = blocked(x, y);
    t.blockers.insert(x, vec![y, z]);
    damage_step(g, t);
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(1, 12))
        .build();
    put(g, &d, p)
}
fn layers(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A, 3, 10);
    match c.id {
        47071 | 60629 | 68443 => {
            let s = put(&mut g, &c.def, B);
            if c.id == 47071 {
                put(&mut g, &c.def, B);
            }
            hit(&mut g, x, B, 3);
            assert_eq!(
                life(&g, B),
                match c.id {
                    47071 => 19,
                    68443 => 17,
                    _ => 20,
                }
            );
            let mut t = combat(x);
            let y = unit(&mut g, A, 4, 12);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            if c.id == 68443 {
                let mut tapped = g.clone();
                tapped.tap(s);
                damage_step(&mut tapped, t.clone());
                assert_eq!(life(&tapped, B), 10);
            }
            damage_step(&mut g, t);
            assert_eq!(
                life(&g, B),
                match c.id {
                    47071 => 16,
                    68443 => 12,
                    _ => 20,
                }
            );
        }
        58473 | 58475 | 58469 => {
            let s = put(&mut g, &c.def, A);
            attach(&mut g, s, x);
            if c.id == 58475 {
                swarm(&mut g, x);
                assert_eq!(g.damage_on(x), 3);
            } else if c.id == 58473 {
                let enemy = unit(&mut g, B, 1, 1);
                for expected in [2, 0] {
                    let more = put(&mut g, &c.def, A);
                    attach(&mut g, more, x);
                    let before = g.damage_on(x);
                    wound(&mut g, enemy, x, 6);
                    assert_eq!(g.damage_on(x) - before, expected);
                }
            } else {
                let z = unit(&mut g, A, 1, 1);
                unit(&mut g, A, 1, 1);
                earth(&mut g, 5);
                assert_eq!((g.damage_on(x), g.damage_on(z)), (2, 5));
            }
        }
        65798 => {
            put(&mut g, &c.def, A);
            let d = typed(&mut g, A, Subtype::Dinosaur);
            swarm(&mut g, d);
            assert_eq!(g.damage_on(d), 2);
        }
        69717 => {
            let y = put(&mut g, &c.def, B);
            wound(&mut g, x, y, 1);
            change_ability(&mut g, x, StaticAbility::first_strike());
            wound(&mut g, x, y, 2);
            assert_eq!(g.damage_on(y), 1);
        }
        39162 => {
            cast(&mut g, &c.def, Some(Target::Object(x)), 0);
            let later = unit(&mut g, B, 2, 3);
            wound(&mut g, later, x, 3);
            assert_eq!(g.damage_on(x), 0);
            change(&mut g, later, Modification::SetColors(ColorSet::RED));
            wound(&mut g, later, x, 1);
            assert_eq!(g.damage_on(x), 1);
        }
        71797 => {
            put(&mut g, &c.def, B);
            let d = named("Arc Lightning", "arc-lightning");
            let id = g.create_object_from_definition(&d, A, Zone::Stack);
            let ts = [Target::Player(B), Target::Object(x)];
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                d.spell_effect.as_ref().unwrap(),
                A,
                Some(id),
                None,
            )
            .pop()
            .unwrap();
            let mut e = StackEntry::new(id, A).with_targets(ts.to_vec());
            e.target_assignments
                .push(ironsmith::game_state::TargetAssignment {
                    spec: req.spec.clone(),
                    range: 0..2,
                });
            e.target_distributions
                .push(ironsmith::game_state::TargetDistribution {
                    spec: req.spec,
                    range: 0..2,
                    allocations: vec![(ts[0], 2), (ts[1], 1)],
                });
            resolve(&mut g, e);
            assert_eq!((life(&g, B), g.damage_on(x)), (19, 1));
        }
        _ => unreachable!(),
    }
}
fn combat_cases(c: &Case) {
    let mut g = game();
    match c.id {
        46147 | 71204 => {
            let s = put(&mut g, &c.def, A);
            if g.counter_count(s, P) == 0 {
                add(&mut g, s, P, 4);
            }
            assert_eq!(g.counter_count(s, P), 4);
            swarm(&mut g, s);
            assert_eq!((g.counter_count(s, P), g.damage_on(s)), (3, 0));
        }
        75910 | 75911 => {
            let x = unit(&mut g, A, 3, 10);
            let s = put(&mut g, &c.def, B);
            let want = if c.id == 75911 { 1 } else { 3 };
            let old = g.counter_count(s, CounterType::Ice);
            if old < want {
                add(&mut g, s, CounterType::Ice, want - old);
            } else if old > want {
                g.remove_counters(s, CounterType::Ice, old - want, None, None)
                    .unwrap();
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
            g.combat = Some(combat(x));
            let q = blocks(&mut g, &[(s, x)]);
            queue(&mut g, q, 1);
            pop(&mut g);
            assert_eq!(g.counter_count(s, CounterType::Ice), want - 1);
            let t = g.combat.clone().unwrap();
            damage_step(&mut g, t);
            assert_eq!(g.damage_on(s), 3);
            assert_eq!(g.damage_on(x), if want == 1 { 7 } else { 0 });
        }
        27363 => {
            let s = put(&mut g, &c.def, A);
            stock(&mut g, 1);
            let y = unit(&mut g, B, 5, 9);
            damage_step(&mut g, blocked(s, y));
            assert_eq!(g.damage_on(s), 0);
            assert_eq!(g.exile.len(), 1);
        }
        53299 => {
            let s = put(&mut g, &c.def, A);
            let x = typed(&mut g, A, Subtype::Soldier);
            let y = unit(&mut g, B, 4, 10);
            damage_step(&mut g, blocked(x, y));
            assert_eq!(g.damage_on(x), 0);
            assert!(!g.is_tapped(s));
            assert_eq!(g.damage_on(y), 1);
        }
        _ => unreachable!(),
    }
}
fn shields(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, B, 3, 10);
    let y = unit(&mut g, A, 1, 1);
    match c.id {
        66219 => {
            cast(&mut g, &c.def, Some(Target::Object(y)), 0);
            assert_eq!(g.counter_count(y, P), 0);
            wound(&mut g, x, y, 6);
            assert_eq!((g.damage_on(y), g.counter_count(y, P)), (3, 3));
            sba(&mut g);
            assert!(g.battlefield.contains(&y));
        }
        55836 => {
            let s = put(&mut g, &c.def, A);
            let z = unit(&mut g, A, 1, 10);
            let e = ability(c, s, true, false);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            resolve(&mut g, e);
            let late = unit(&mut g, A, 1, 9);
            for id in [y, z, late, z] {
                wound(&mut g, x, id, 1);
            }
            assert_eq!(
                (g.damage_on(y), g.damage_on(z), g.damage_on(late)),
                (0, 1, 1)
            );
        }
        57520 | 21587 => {
            let s = put(&mut g, &c.def, A);
            resolve(&mut g, ability(c, s, false, false));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            if c.id == 57520 {
                hit(&mut g, x, A, 3);
                hit(&mut g, x, A, 4);
                assert_eq!(life(&g, A), 20);
            } else {
                let z = put(&mut g, &named("Ornithopter", "ornithopter"), B);
                wound(&mut g, x, z, 2);
                wound(&mut g, x, y, 1);
                assert_eq!((g.damage_on(z), g.damage_on(y)), (0, 1));
            }
        }
        57521 => {
            let s = put(&mut g, &c.def, A);
            put(&mut g, &named("Urza's Armor", "urza-s-armor"), A);
            hit(&mut g, x, A, 3);
            assert_eq!(life(&g, A), 18);
            let q = drain(&mut g, s);
            queue(&mut g, q, 1);
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
        }
        20537 | 20538 => {
            let s = put(&mut g, &c.def, A);
            g.object_mut(y).unwrap().kind = ironsmith::ObjectKind::Token;
            refresh(&mut g);
            earth(&mut g, if c.id == 20538 { 7 } else { 2 });
            assert_eq!(g.damage_on(y), 0);
            assert_eq!(g.damage_on(s), if c.id == 20538 { 7 } else { 2 });
            sba(&mut g);
            assert!(g.battlefield.contains(&y));
        }
        _ => unreachable!(),
    }
}
fn unpreventable(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A, 5, 12);
    match c.id {
        16349 | 17579 | 24709 | 48904 => {
            let s = put(&mut g, &c.def, B);
            let e = put(&mut g, &named("Excruciator", "excruciator"), A);
            if c.id == 48904 {
                wound(&mut g, e, s, 4);
                assert_eq!((g.damage_on(s), g.counter_count(s, M)), (4, 0));
            } else {
                let n = if c.id == 24709 { 3 } else { 5 };
                hit(&mut g, e, B, n);
                if c.id == 17579 {
                    assert_eq!(life(&g, B), 17);
                } else {
                    assert_eq!(life(&g, B), 20);
                    assert_eq!(
                        g.counter_count(
                            s,
                            if c.id == 24709 {
                                CounterType::Depletion
                            } else {
                                CounterType::Named("delay".into())
                            }
                        ),
                        n as u32
                    );
                }
            }
        }
        21867 => {
            let s = put(&mut g, &c.def, A);
            stock(&mut g, 2);
            cast(
                &mut g,
                &named("Bandage", "bandage"),
                Some(Target::Player(B)),
                0,
            );
            hit(&mut g, s, B, 3);
            assert_eq!(life(&g, B), 17);
            hit(&mut g, x, B, 2);
            assert_eq!(life(&g, B), 16);
        }
        21869 | 12437 => {
            let y = put(&mut g, &named("Phytohydra", "phytohydra"), B);
            if c.id == 21869 {
                let s = put(&mut g, &c.def, A);
                wound(&mut g, s, y, 5);
            } else {
                cast(&mut g, &c.def, Some(Target::Object(y)), 0);
            }
            assert_eq!((g.damage_on(y), g.counter_count(y, P)), (0, 5));
        }
        12439 | 71584 => {
            let y = put(&mut g, &named("Phantom Nomad", "phantom-nomad"), B);
            if g.counter_count(y, P) == 0 {
                add(&mut g, y, P, 2);
            }
            assert_eq!(g.counter_count(y, P), 2);
            if c.id == 71584 {
                cast(&mut g, &c.def, None, 0);
                wound(&mut g, x, y, 5);
            } else {
                cast(&mut g, &c.def, Some(Target::Object(y)), 0);
            }
            assert_eq!((g.damage_on(y), g.counter_count(y, P)), (5, 1));
        }
        12441 | 71583 => {
            let y = unit(&mut g, B, 1, 10);
            change(&mut g, y, Modification::SetColors(ColorSet::WHITE));
            stock(&mut g, 4);
            if c.id == 71583 {
                cast(&mut g, &c.def, None, 0);
            }
            cast(
                &mut g,
                &named("Bandage", "bandage"),
                Some(Target::Object(y)),
                0,
            );
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            if c.id == 12441 {
                cast(&mut g, &c.def, Some(Target::Object(y)), 0);
            } else {
                wound(&mut g, x, y, 5);
            }
            assert_eq!(g.damage_on(y), 5);
        }
        64188 | 51263 => {
            put(&mut g, &c.def, A);
            let y = put(&mut g, &named("Phytohydra", "phytohydra"), B);
            damage_step(&mut g, blocked(x, y));
            assert_eq!((g.damage_on(y), g.counter_count(y, P)), (0, 5));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lives" => lives(c),
        "purists" => purists(c),
        "angel" => angel(c),
        "draw" => draw(c),
        "layers" => layers(c),
        "combat" => combat_cases(c),
        "shields" => shields(c),
        "unpreventable" => unpreventable(c),
        _ => unreachable!(),
    }
}
