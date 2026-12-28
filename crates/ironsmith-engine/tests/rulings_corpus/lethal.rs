//! Damage timing and later deaths. Unrelated sacrifices are used to
//! distinguish exile-on-death replacements from immediate damage effects.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, Effect, StackEntry, StaticAbility, Subtype, Target,
    TriggerQueue, Until,
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    turn::execute_cleanup_step,
};
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId, a: i32, b: i32) -> ObjectId {
    put(g, p, &body(a, b).build())
}
fn other(g: &mut GameState, p: PlayerId, ty: CardType) -> ObjectId {
    put(
        g,
        p,
        &CardDefinitionBuilder::new(CardId::new(), "Other")
            .card_types(vec![ty])
            .build(),
    )
}
fn load(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1, 1).build(), p, z);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn attacker(cs: &mut CombatState, x: ObjectId, p: PlayerId) {
    cs.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
}
fn damage(g: &mut GameState, cs: &CombatState) -> TriggerQueue {
    refresh(g);
    let events = execute_combat_damage_step(g, cs, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn sba(g: &mut GameState) -> TriggerQueue {
    refresh(g);
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn activate(g: &GameState, s: ObjectId, n: usize) -> StackEntry {
    let (i, e) = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) => Some((i, x.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("activated ability");
    StackEntry::ability(s, A, e).with_ability_index(i)
}
fn entry(
    g: &mut GameState,
    d: &CardDefinition,
    targets: &[ObjectId],
    m: Option<Vec<usize>>,
) -> StackEntry {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        m.as_deref(),
    );
    let mut e = StackEntry::new(id, A)
        .with_targets(targets.iter().copied().map(Target::Object).collect())
        .with_chosen_modes(m);
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn sacrifice(g: &mut GameState, x: ObjectId, exile: bool) {
    let sid = g.object(x).unwrap().stable_id;
    let p = g.current_controller(x).unwrap();
    play(
        g,
        StackEntry::ability(x, p, vec![Effect::sacrifice_source()]),
    );
    let now = g.find_object_by_stable_id(sid).unwrap();
    assert_eq!(
        g.object(now).unwrap().zone,
        if exile { Zone::Exile } else { Zone::Graveyard },
        "later sacrifice"
    );
}
fn exile(c: &Case) {
    let prevention = matches!(c.id, 8903 | 9056 | 10788 | 40296 | 50785 | 60267);
    for stop in [false, true] {
        if stop && !prevention {
            continue;
        }
        let g = &mut game();
        let mut b = body(1, 20);
        if matches!(c.id, 9056 | 60267) {
            b = b.with_ability(Ability::static_ability(StaticAbility::indestructible()));
        }
        let x = put(g, B, &b.build());
        let mut targets = vec![x];
        if stop && c.id != 9056 {
            play(
                g,
                StackEntry::ability(
                    x,
                    B,
                    vec![Effect::prevent_all_damage_to_target(
                        ChooseSpec::SpecificObject(x),
                        Until::EndOfTurn,
                    )],
                ),
            );
        }
        let mut mass = false;
        match c.id {
            2418 | 14283 | 24327 | 40563 | 71285 => {
                targets.clear();
                mass = true;
            }
            57774 => {
                for _ in 0..2 {
                    targets.push(unit(g, B, 1, 20));
                }
            }
            20086 => {
                let mut cs = CombatState::default();
                attacker(&mut cs, x, A);
                g.combat = Some(cs);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
            }
            _ => {}
        }
        let small = if c.id == 24327 {
            Some(unit(g, B, 1, 2))
        } else {
            None
        };
        let e = if matches!(c.id, 10788 | 10792) {
            let s = put(g, A, &c.def);
            activate(g, s, 2)
                .with_targets(vec![Target::Object(x)])
                .with_x(2)
        } else {
            let m = match c.id {
                1073 | 64208 => Some(vec![0]),
                8903 => Some(vec![1]),
                _ => None,
            };
            let e = entry(g, &c.def, &targets, m);
            if matches!(c.id, 9056..=9058) {
                e.with_x(if c.id == 9056 && stop { 0 } else { 2 })
            } else {
                e
            }
        };
        play(g, e);
        let shrink = matches!(c.id, 6765 | 24327 | 40563 | 44787 | 46152);
        if !shrink {
            assert_eq!(g.damage_on(x) > 0, !stop, "damage");
        } else {
            assert_eq!(g.current_toughness(x).unwrap() < 20, c.id != 44787);
        }
        if matches!(c.id, 9056 | 60267) {
            assert_eq!(
                g.object_has_ability(x, &StaticAbility::indestructible()),
                c.id == 9056 && stop
            );
        }
        sba(g);
        assert!(g.battlefield.contains(&x));
        if let Some(t) = small {
            assert!(!g.battlefield.contains(&t));
            assert_eq!(g.exile.len(), 1);
        }
        let mut later = g.clone();
        execute_cleanup_step(&mut later);
        sacrifice(&mut later, x, false);
        let affected = !(stop && matches!(c.id, 9056 | 10788));
        sacrifice(g, x, affected);
        if c.id == 57774 {
            for &t in &targets[1..] {
                sacrifice(g, t, true);
            }
        }
        let fresh = unit(g, B, 1, 8);
        sacrifice(g, fresh, mass && matches!(c.id, 24327 | 40563));
    }
}
fn loss(c: &Case) {
    for lethal in [false, true] {
        let g = &mut game();
        g.turn.active_player = B;
        g.player_mut(A).unwrap().life = if lethal { 1 } else { 2 };
        let s = put(g, A, &c.def);
        let mut cs = CombatState::default();
        let free = unit(g, B, 1, 3);
        attacker(&mut cs, free, A);
        let x = if matches!(c.id, 11161 | 41183) {
            let x = unit(g, B, 2, 1);
            if c.id == 11161 {
                g.add_counters(x, CounterType::Bounty, 1).unwrap();
            }
            attacker(&mut cs, x, A);
            let guard = unit(g, A, 2, 8);
            cs.blockers.insert(x, vec![guard]);
            x
        } else {
            let x = if matches!(c.id, 5485 | 35542 | 61837 | 73086) {
                unit(g, A, 1, 1)
            } else {
                s
            };
            let a = unit(g, B, 10, 12);
            attacker(&mut cs, a, A);
            cs.blockers.insert(a, vec![x]);
            x
        };
        let mut q = damage(g, &cs);
        assert_eq!(g.player(A).unwrap().life, if lethal { 0 } else { 1 });
        assert!(g.damage_on(x) >= g.current_toughness(x).unwrap() as u32);
        check_and_apply_sbas(g, &mut q).unwrap();
        assert_eq!(g.player(A).unwrap().has_lost, lethal);
        assert!(g.stack.is_empty());
        if !lethal {
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&x));
            assert!(
                q.entries.iter().any(|v| v.source == s),
                "death triggers when its controller survives"
            );
        }
    }
}
fn gain(c: &Case) {
    let g = &mut game();
    let s = put(g, A, &c.def);
    let x = match c.id {
        1290 | 1355 => {
            let e = activate(g, s, 1);
            play(g, e);
            *g.battlefield.iter().find(|&&i| i != s).unwrap()
        }
        21825 | 38813 => {
            let x = unit(g, A, 2, 2);
            attach(g, s, x);
            x
        }
        _ => s,
    };
    let mut cs = CombatState::default();
    attacker(&mut cs, x, B);
    let h = put(
        g,
        A,
        &body(2, 2)
            .with_ability(Ability::static_ability(StaticAbility::lifelink()))
            .build(),
    );
    attacker(&mut cs, h, B);
    let hp = g.current_toughness(x).unwrap();
    let b = unit(g, B, hp, 10);
    cs.blockers.insert(x, vec![b]);
    let mut q = damage(g, &cs);
    assert_eq!(g.player(A).unwrap().life, 22);
    let src = if c.id == 21825 { s } else { x };
    assert_eq!(q.entries.iter().any(|e| e.source == src), c.id != 15943);
    check_and_apply_sbas(g, &mut q).unwrap();
    assert!(!g.battlefield.contains(&x));
    if c.id == 15943 {
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert!(q.entries.is_empty());
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
}
fn pair(c: &Case) {
    let g = &mut game();
    match c.id {
        34751 => load(g, B, Zone::Graveyard, 9),
        53668 => load(g, A, Zone::Graveyard, 2),
        41330 => {
            g.grant_citys_blessing(A);
        }
        _ => {}
    }
    let s = put(g, A, &c.def);
    let x = if c.id == 21516 {
        let t = unit(g, A, 1, 2);
        attach(g, s, t);
        t
    } else {
        s
    };
    let p = if matches!(c.id, 21516 | 34751 | 75118) {
        B
    } else {
        A
    };
    let d = body(6, 2)
        .color_indicator(ColorSet::WHITE)
        .with_ability(Ability::static_ability(StaticAbility::flying()))
        .build();
    let y = if c.id == 28912 {
        g.create_token_object_from_definition(&d, p, Zone::Battlefield)
    } else {
        put(g, p, &d)
    };
    let witness = unit(g, A, 1, 4);
    refresh(g);
    let n = g.current_toughness(x).unwrap();
    assert!(n > 0);
    if c.id == 5925 {
        let mut cs = CombatState::default();
        for i in [x, y] {
            attacker(&mut cs, i, B);
            let b = unit(g, B, if i == x { 1 } else { 2 }, 15);
            cs.blockers.insert(i, vec![b]);
        }
        let mut q = damage(g, &cs);
        check_and_apply_sbas(g, &mut q).unwrap();
        assert!(!g.battlefield.contains(&y));
        stack(g, &mut q);
        resolve(g);
        assert_eq!(g.counter_count(witness, CounterType::PlusOnePlusOne), 1);
        return;
    }
    g.mark_damage(x, n as u32);
    g.mark_damage(y, 2);
    let mut q = sba(g);
    assert!(
        !g.battlefield.contains(&x) && !g.battlefield.contains(&y),
        "both creatures die together"
    );
    if !matches!(c.id, 34751 | 53668 | 75118) {
        assert!(
            q.entries.iter().any(|e| e.source == x),
            "counter trigger survives"
        );
        stack(g, &mut q);
        while !g.stack.is_empty() {
            resolve(g);
        }
        if matches!(c.id, 61208 | 61652 | 62567) {
            assert_eq!(g.counter_count(witness, CounterType::PlusOnePlusOne), 1);
        }
    }
}
fn contact(c: &Case) {
    let g = &mut game();
    if c.id == 67805 {
        load(g, B, Zone::Graveyard, 7);
    }
    let s = put(g, A, &c.def);
    let mut cs = CombatState::default();
    attacker(&mut cs, s, B);
    if matches!(c.id, 32732 | 32733) {
        let simultaneous = c.id == 32733;
        let y = unit(g, B, 2, if simultaneous { 2 } else { 4 });
        cs.blockers.insert(s, vec![y]);
        let mut q = damage(g, &cs);
        assert_eq!(g.damage_on(y), 2);
        check_and_apply_sbas(g, &mut q).unwrap();
        assert!(!g.battlefield.contains(&s));
        if simultaneous {
            assert_eq!(g.exile.len(), 1);
            assert!(!g.battlefield.contains(&y));
        } else {
            sacrifice(g, y, false);
        }
        return;
    }
    let t = unit(g, B, 0, 10);
    cs.blockers.insert(s, vec![t]);
    let col = if c.id == 11806 {
        ColorSet::WHITE
    } else {
        ColorSet::GREEN
    };
    let y = put(g, A, &body(2, 1).color_indicator(col).build());
    attacker(&mut cs, y, B);
    let b = unit(g, B, 1, 1);
    cs.blockers.insert(y, vec![b]);
    let mut q = damage(g, &cs);
    assert!(g.damage_on(t) > 0);
    check_and_apply_sbas(g, &mut q).unwrap();
    assert!(!g.battlefield.contains(&y));
    assert_eq!(g.battlefield.contains(&t), c.id != 69322);
    if c.id == 11806 {
        assert_eq!(g.player(A).unwrap().life, 25);
    }
    if c.id == 67805 {
        refresh(g);
        assert!(g.object_has_ability(s, &StaticAbility::deathtouch()));
    }
}
struct Yes;
impl ironsmith::DecisionMaker for Yes {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
}
fn grant(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(a),
        )
        .until(Until::EndOfTurn),
    );
    refresh(g);
}
fn impact(c: &Case) {
    let g = &mut game();
    load(g, A, Zone::Library, 8);
    if c.id == 7518 {
        load(g, A, Zone::Hand, 3);
    }
    let s = put(g, A, &c.def);
    let mut cs = CombatState::default();
    let x = if c.id == 44740 {
        let x = unit(g, A, 5, 5);
        attach(g, s, x);
        x
    } else {
        s
    };
    if matches!(c.id, 23295 | 44740 | 64928) {
        grant(g, x, StaticAbility::trample());
    }
    refresh(g);
    let hp = g.current_toughness(x).unwrap();
    let power = g.current_power(x).unwrap();
    if c.id == 10378 {
        g.player_mut(A).unwrap().life = 10 + power;
    }
    if c.id == 53541 {
        g.turn.active_player = B;
        let free = unit(g, B, 1, 1);
        attacker(&mut cs, free, A);
        let a = unit(g, B, hp, 9);
        attacker(&mut cs, a, A);
        cs.blockers.insert(a, vec![s]);
    } else {
        attacker(&mut cs, x, B);
        let b = put(
            g,
            B,
            &body(
                if c.id == 7518 { 5 } else { hp },
                if matches!(c.id, 11069 | 23295 | 44740 | 64928) {
                    1
                } else {
                    10
                },
            )
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build(),
        );
        cs.blockers.insert(x, vec![b]);
        if matches!(c.id, 36341 | 46472 | 50964 | 57055) {
            for _ in 0..2 {
                let a = put(g, A, &body(1, 1).subtypes(vec![Subtype::Merfolk]).build());
                attacker(&mut cs, a, B);
            }
        }
    }
    let mut q = damage(g, &cs);
    let n = match c.id {
        46472 | 57055 => 2,
        50964 => 0,
        _ => 1,
    };
    assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), n);
    check_and_apply_sbas(g, &mut q).unwrap();
    assert!(!g.battlefield.contains(&x));
    stack(g, &mut q);
    assert_eq!(g.stack.len(), n);
    if matches!(c.id, 11069 | 44740) {
        assert_eq!(
            g.stack[0].targets,
            vec![Target::Object(g.player(A).unwrap().graveyard[0])]
        );
    }
    while !g.stack.is_empty() {
        resolve_stack_entry_with(g, &mut Yes)
            .unwrap()
            .expect_complete();
    }
    let hand = match c.id {
        7518 => 8,
        46472 | 57055 => 2,
        11069 | 23295 | 36341 | 44740 => 1,
        _ => 0,
    };
    assert_eq!(g.player(A).unwrap().hand.len(), hand);
    if c.id == 10378 {
        assert_eq!(g.player(A).unwrap().life, 10);
    }
    if c.id == 64928 {
        assert_eq!(g.exile.len(), 1);
    }
}
fn marked(c: &Case) {
    let g = &mut game();
    if c.id == 31351 {
        g.player_mut(A).unwrap().life = 24;
        let s = put(g, A, &c.def);
        let mut cs = CombatState::default();
        attacker(&mut cs, s, B);
        let h = put(
            g,
            A,
            &body(2, 1)
                .with_ability(Ability::static_ability(StaticAbility::lifelink()))
                .build(),
        );
        attacker(&mut cs, h, B);
        refresh(g);
        let t = g.current_toughness(s).unwrap();
        let b = unit(g, B, t, 10);
        cs.blockers.insert(s, vec![b]);
        let mut q = damage(g, &cs);
        assert_eq!(g.damage_on(s), t as u32);
        assert!(g.player(A).unwrap().life > 25);
        check_and_apply_sbas(g, &mut q).unwrap();
        assert!(g.battlefield.contains(&s));
        return;
    }
    if c.id == 76805 {
        let _s = put(g, A, &c.def);
        let x = unit(g, A, 2, 8);
        let y = unit(g, A, 8, 2);
        let mut h = g.clone();
        h.turn.active_player = B;
        let trampler = put(
            &mut h,
            B,
            &body(10, 10)
                .with_ability(Ability::static_ability(StaticAbility::trample()))
                .build(),
        );
        let mut cs = CombatState::default();
        attacker(&mut cs, trampler, A);
        cs.blockers.insert(trampler, vec![x]);
        cs.blocked_attackers.insert(trampler);
        cs.block_declaration_complete = true;
        damage(&mut h, &cs);
        assert_eq!(h.damage_on(x), 2);
        assert_eq!(h.player(A).unwrap().life, 12);
        g.mark_damage(x, 2);
        g.mark_damage(y, 2);
        sba(g);
        assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&y));
        return;
    }
    if c.id == 76803 {
        put(g, A, &c.def);
        let x = unit(g, A, 0, 4);
        sba(g);
        assert!(g.battlefield.contains(&x));
        g.mark_damage(x, 1);
        sba(g);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    if matches!(c.id, 35746 | 37680 | 62485 | 63665 | 76806) {
        let x = put(g, A, &body(2, 5).color_indicator(ColorSet::WHITE).build());
        g.mark_damage(x, 4);
        sba(g);
        assert!(g.battlefield.contains(&x));
        if c.id == 62485 {
            let e = entry(g, &c.def, &[x], None);
            play(g, e);
        } else {
            put(g, A, &c.def);
        }
        sba(g);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    let s = put(g, A, &c.def);
    let (x, leave) = match c.id {
        21152 => (s, None),
        58068 | 58337 | 66905 => (
            put(
                g,
                B,
                &body(1, 2)
                    .with_ability(Ability::static_ability(StaticAbility::indestructible()))
                    .build(),
            ),
            None,
        ),
        1042 | 13202 | 29750 | 32837 => {
            let x = unit(g, A, 1, 2);
            attach(g, s, x);
            (x, Some(s))
        }
        10689 | 29349 | 30335 => {
            let d = subject(&json!({"route":"bonesplitter","faces":["Bonesplitter"]})).remove(0);
            let a = put(g, A, &d);
            attach(g, a, s);
            if c.id == 30335 {
                (unit(g, A, 1, 2), Some(a))
            } else {
                (s, Some(a))
            }
        }
        43505 => (s, Some(unit(g, A, 1, 2))),
        43912 => (unit(g, A, 2, 2), Some(s)),
        67692 => {
            let x = put(g, A, &body(1, 2).subtypes(vec![Subtype::Fungus]).build());
            g.add_counters(x, CounterType::Spore, 1).unwrap();
            (x, Some(s))
        }
        70225 => (s, Some(other(g, A, Enchantment))),
        _ => unreachable!(),
    };
    refresh(g);
    let n = g.current_toughness(x).unwrap();
    let mark = if matches!(c.id, 21152 | 29750 | 32837 | 58068 | 58337 | 66905) {
        n
    } else {
        n - 1
    };
    assert!(mark > 0);
    g.mark_damage(x, mark as u32);
    sba(g);
    assert!(g.battlefield.contains(&x));
    match c.id {
        1042 => {
            g.player_mut(A).unwrap().life = mark;
        }
        13202 | 58068 | 58337 | 66905 => {
            let e = activate(g, s, 0);
            play(g, e);
        }
        29750 => {
            let y = unit(g, A, 1, 2);
            attach(g, s, y);
        }
        21152 => {
            unit(g, B, 1, 1);
        }
        _ => {
            g.move_object_by_effect(leave.unwrap(), Zone::Exile)
                .unwrap();
        }
    }
    assert_eq!(g.damage_on(x), mark as u32);
    sba(g);
    assert!(
        !g.battlefield.contains(&x),
        "previously marked damage now lethal"
    );
}
fn excess(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        match c.id {
            69170 => {
                if alt {
                    let d =
                        subject(&json!({"route":"pestilent-spirit","faces":["Pestilent Spirit"]}))
                            .remove(0);
                    put(g, A, &d);
                }
                let x = unit(g, B, 2, 10);
                let n = g.battlefield.len();
                let e = entry(g, &c.def, &[x], None).with_x(1);
                play(g, e);
                assert_eq!(g.damage_on(x), 2);
                assert_eq!(g.battlefield.len(), n + usize::from(alt));
            }
            13150 => {
                let x = unit(g, A, 4, 5);
                let y = unit(g, B, 1, 4);
                if alt {
                    g.mark_damage(y, 2);
                }
                load(g, A, Zone::Library, 1);
                let e = entry(g, &c.def, &[x, y], None);
                play(g, e);
                assert_eq!(g.damage_on(y), if alt { 6 } else { 4 });
                assert_eq!(g.player(A).unwrap().library.is_empty(), alt);
            }
            659 | 8068 => {
                let (ty, counter) = if alt {
                    (Battle, CounterType::Defense)
                } else {
                    (Planeswalker, CounterType::Loyalty)
                };
                let d = CardDefinitionBuilder::new(CardId::new(), "Target")
                    .card_types(vec![ty])
                    .build();
                let x = put(g, B, &d);
                g.add_counters(x, counter, 3).unwrap();
                assert_eq!(g.counter_count(x, counter), 3);
                if c.id == 8068 {
                    let e = entry(g, &c.def, &[x], None);
                    play(g, e);
                    assert_eq!(g.counter_count(x, counter), 0);
                    assert_eq!(g.battlefield.len(), 3);
                } else {
                    let s = put(g, A, &c.def);
                    let d = CardDefinitionBuilder::new(CardId::new(), "Blast")
                        .card_types(vec![Instant])
                        .with_spell_effect(vec![Effect::deal_damage(
                            5,
                            ChooseSpec::SpecificObject(x),
                        )])
                        .build();
                    let e = entry(g, &d, &[], None);
                    play(g, e);
                    assert_eq!(g.counter_count(x, counter), 0);
                    let mut q = TriggerQueue::new();
                    try_drain_pending_trigger_events(g, &mut q).unwrap();
                    assert_eq!(
                        q.entries.iter().filter(|t| t.source == s).count(),
                        usize::from(!alt)
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
struct Fight;
impl ironsmith::DecisionMaker for Fight {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if c.options.len() == 2 {
            return vec![1];
        }
        ironsmith::DecisionMaker::decide_options(&mut First, g, c)
    }
    fn decide_targets(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        ironsmith::DecisionMaker::decide_targets(&mut First, g, c)
    }
}
fn fight(c: &Case) {
    let g = &mut game();
    if c.id == 73858 {
        let y = unit(g, B, 1, 1);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let sid = g.object(src).unwrap().stable_id;
        g.object_mut(src).unwrap().x_value = Some(5);
        play(g, StackEntry::new(src, A).with_x(5));
        let x = g.find_object_by_stable_id(sid).unwrap();
        assert_eq!(g.current_power(x), Some(5));
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(g, &mut q, &mut Fight).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
        resolve(g);
        assert_eq!(g.damage_on(y), 5);
        assert_eq!(g.damage_on(x), 1);
        assert_eq!(g.player(B).unwrap().life, 20);
        return;
    }
    let x = unit(g, A, 3, 9);
    let y = unit(g, B, 2, 9);
    if c.id == 57862 {
        let e = entry(g, &c.def, &[x], None);
        play(g, e);
        assert_eq!(g.current_power(x), Some(4));
        let mut e = activate(g, x, 0).with_targets(vec![Target::Object(y)]);
        let abilities = g.current_abilities(x).unwrap();
        let p = abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(&a.effects),
                _ => None,
            })
            .unwrap();
        let req = extract_target_requirements_from_program_with_modes(g, p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        for id in [x, y] {
            let mut h = g.clone();
            h.move_object_by_effect(id, Zone::Exile).unwrap();
            resolve(&mut h);
            assert_eq!(h.damage_on(if id == x { y } else { x }), 0);
        }
        resolve(g);
        assert_eq!(g.damage_on(y), 4);
        assert_eq!(g.damage_on(x), 2);
    } else {
        let f = subject(&json!({"route":"prey-upon","faces":["Prey Upon"]})).remove(0);
        let e = entry(g, &f, &[x, y], None);
        let t = e.object_id;
        g.push_to_stack(e);
        let z = unit(g, A, 1, 1);
        let cmd = entry(g, &c.def, &[t, z], Some(vec![0, 2]));
        play(g, cmd);
        assert_eq!(g.current_power(z), Some(2));
        resolve(g);
        assert_eq!(g.damage_on(y), 3);
        assert_eq!(g.damage_on(x), 2);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "exile" => exile(c),
        "loss" => loss(c),
        "gain" => gain(c),
        "pair" => pair(c),
        "impact" => impact(c),
        "marked" => marked(c),
        "contact" => contact(c),
        "excess" => excess(c),
        "fight" => fight(c),
        _ => unreachable!(),
    }
}
