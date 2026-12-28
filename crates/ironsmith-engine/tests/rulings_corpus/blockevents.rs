//! Real blocker declarations followed by the same simultaneous block events
//! used by the combat loop. Keep a fresh declaration as the negative control
//! when characteristics change after a legal block.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ColorSet, CombatState, DecisionMaker, Effect, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    combat_state::{declare_blockers, get_blockers, is_blocked, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    game_loop::{
        check_and_apply_sbas, execute_combat_damage_step, put_triggers_on_stack_with_dm,
        queue_block_declaration_events, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId, a: i32, b: i32) -> ObjectId {
    put(g, p, &body(a, b).build())
}
fn load(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1, 1).build(), p, z);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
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
fn grant(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    change(g, x, Modification::AddAbility(a));
}
fn attackers(g: &mut GameState, xs: &[ObjectId]) {
    let mut cs = CombatState::default();
    for &x in xs {
        cs.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat = Some(cs);
    refresh(g);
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
fn check(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    refresh(g);
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn finish(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        resolve(g);
    }
}
fn activate(g: &mut GameState, s: ObjectId, i: usize, x: Option<ObjectId>) {
    let (k, e) = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) => Some((i, x.effects.clone())),
            _ => None,
        })
        .nth(i)
        .unwrap();
    let p = g.current_controller(s).unwrap();
    play(
        g,
        StackEntry::ability(s, p, e)
            .with_ability_index(k)
            .with_targets(x.map(Target::Object).into_iter().collect()),
    );
}
fn spell(
    g: &mut GameState,
    d: &CardDefinition,
    p: PlayerId,
    x: Option<ObjectId>,
    m: Option<usize>,
) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p)
        .with_targets(x.map(Target::Object).into_iter().collect())
        .with_chosen_modes(m.map(|k| vec![k]));
    if d.card.name == "Choking Vines" {
        e = e.with_x(1);
    }
    play(g, e);
}
fn damage(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let cs = g.combat.clone().unwrap();
    let events = execute_combat_damage_step(g, &cs, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    q
}
fn end(g: &mut GameState) {
    g.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    finish(g, q);
}
fn empty_block(g: &mut GameState, x: ObjectId) {
    check(g);
    let cs = g.combat.as_ref().unwrap();
    assert!(g.battlefield.contains(&x), "attacker mistakenly removed");
    assert!(is_blocked(cs, x), "attacker lost blocked state");
    assert!(get_blockers(cs, x).is_empty());
    damage(g, false);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert_eq!(g.damage_on(x), 0);
}
fn attack(c: &Case) {
    for second in [false, true] {
        let g = &mut game();
        let s = if c.id == 5308 {
            unit(g, A, 3, 6)
        } else {
            put(g, A, &c.def)
        };
        let x = match c.id {
            27846 | 33003 | 42601..=42603 | 69205 => {
                let t = unit(g, A, 2, 6);
                attach(g, s, t);
                t
            }
            60689 => unit(g, A, 2, 6),
            59311 if second => {
                let t = unit(g, A, 2, 6);
                grant(g, t, StaticAbility::lifelink());
                attach(g, s, t);
                t
            }
            _ => s,
        };
        if c.id == 59311 && x == s {
            grant(g, s, StaticAbility::lifelink());
        }
        if c.id == 33003 {
            load(g, A, Zone::Library, 8);
        }
        if c.id == 26649 {
            for p in [A, B] {
                put(g, p, &named("island", "Island"));
            }
        }
        if c.id == 5308 && !second {
            spell(g, &c.def, A, Some(x), None);
        }
        let mut pairs = Vec::new();
        let n = if second { 2 } else { 1 };
        for _ in 0..n {
            let hp = match c.id {
                407 => 2,
                32969 => 3,
                37310 => 1,
                _ => 8,
            };
            let b = unit(g, B, 2, hp);
            if matches!(c.id, 42601 | 42603) {
                grant(g, b, StaticAbility::deathtouch());
            }
            if c.id == 32969 {
                grant(g, b, StaticAbility::first_strike());
            }
            if c.id == 26649 {
                play(
                    g,
                    StackEntry::ability(
                        s,
                        A,
                        vec![Effect::deal_damage(
                            1,
                            ironsmith::ChooseSpec::SpecificObject(b),
                        )],
                    ),
                );
            }
            pairs.push((b, x));
        }
        attackers(g, &[x]);
        let p = g.current_power(x).unwrap();
        let q = blocks(g, &pairs);
        let count = match c.id {
            407 | 408 | 3888 | 20829 | 20832 | 26649 | 28340 | 28343 | 32969 | 32970 | 33003
            | 37309 | 37310 | 42601 | 42603 | 60695 | 72930 => n,
            42602 => 0,
            5308 if second => 0,
            _ => 1,
        };
        assert_eq!(q.entries.len(), count, "block triggers");
        finish(g, q);
        if c.id == 5308 && second {
            spell(g, &c.def, A, Some(x), None);
        }
        match c.id {
            407 | 28340 | 32969 | 37310 | 42601 | 42603 => empty_block(g, x),
            408 | 3888 | 32970 | 37309 | 60695 => {
                for &(b, _) in &pairs {
                    assert_eq!(
                        g.damage_on(b),
                        match c.id {
                            408 => 2,
                            32970 => 3,
                            _ => 1,
                        }
                    );
                }
            }
            5089 | 49300 => {
                for &(b, _) in &pairs {
                    assert_eq!(g.current_power(b), Some(1));
                    assert_eq!(g.current_toughness(b), Some(7));
                }
                damage(g, false);
                assert_eq!(g.damage_on(x), n as u32);
            }
            5308 => {
                assert!(g.object_has_ability(x, &StaticAbility::trample()));
                assert_eq!(g.current_power(x), Some(p + i32::from(!second)));
            }
            18640 => {
                assert_eq!(g.current_power(x), Some(p + 2));
                let q = blocks_again(g, x, pairs[0].0);
                finish(g, q);
                assert_eq!(g.current_power(x), Some(p + 4));
            }
            20829 | 20832 => {
                assert_eq!(g.player(A).unwrap().life, 20 + 8 * n as i32);
                empty_block(g, x);
            }
            21308 => assert_eq!(g.current_power(x), Some(p + 5)),
            26649 => assert_eq!(g.current_power(x), Some(p + 2 * n as i32)),
            27846 => {}
            28343 => assert_eq!(g.exile.len(), n),
            32185 | 59949 => assert_eq!(g.current_power(x), Some(p + 2)),
            33003 => assert_eq!(g.player(A).unwrap().hand.len(), n * 2),
            42602 => {
                grant(g, pairs[0].0, StaticAbility::deathtouch());
                let mut later = TriggerQueue::new();
                try_drain_pending_trigger_events(g, &mut later).unwrap();
                assert!(later.entries.is_empty());
                assert!(g.battlefield.contains(&pairs[0].0));
            }
            51713 | 59311 | 69205 => {
                assert_eq!(g.player(B).unwrap().life, 19);
                if c.id == 59311 {
                    assert_eq!(g.player(A).unwrap().life, 21);
                }
            }
            60689 => assert_eq!(g.current_power(x), Some(p + 1)),
            72930 => assert_eq!(g.player(B).unwrap().life, 20 - 5 * n as i32),
            _ => unreachable!(),
        }
    }
}
fn blocks_again(g: &mut GameState, x: ObjectId, b: ObjectId) -> TriggerQueue {
    attackers(g, &[x]);
    blocks(g, &[(b, x)])
}
fn defend(c: &Case) {
    for many in [false, true] {
        let g = &mut game();
        let owner = if c.id == 39932 || c.id == 9835 && many {
            A
        } else {
            B
        };
        let s = put(g, owner, &c.def);
        let b = match c.id {
            9835 | 9836 | 45669 => unit(g, B, 2, 6),
            19384 | 23023 | 39932 | 39933 => {
                let b = unit(g, B, 2, 6);
                attach(g, s, b);
                b
            }
            _ => s,
        };
        if c.id == 8618 {
            put(g, B, &named("noble-stand", "Noble Stand"));
        }
        if c.id == 39340 {
            load(g, B, Zone::Library, 3);
        }
        if c.id == 19044 {
            g.add_counters(b, CounterType::MinusOneMinusOne, 2).unwrap();
        }
        if matches!(c.id, 20973 | 20974) {
            g.set_monarch(Some(B)).unwrap();
        }
        let n = if c.id == 43757 {
            3
        } else if many && !matches!(c.id, 19044 | 19045 | 25323 | 39800) {
            2
        } else {
            1
        };
        if n > 1 && !matches!(c.id, 19384 | 20973 | 20974 | 37909 | 43757) {
            grant(g, b, StaticAbility::can_block_any_number());
        }
        let mut pairs = vec![];
        refresh(g);
        let p = g.current_power(b).unwrap();
        let t = g.current_toughness(b).unwrap();
        for _ in 0..n {
            let mut d = body(
                if c.id == 25323 { t } else { 1 },
                if c.id == 20974 { 1 } else { 10 },
            )
            .color_indicator(ColorSet::BLACK);
            if matches!(c.id, 25323 | 25324 | 22309) {
                d = d.with_ability(Ability::static_ability(StaticAbility::flying()));
            }
            let a = put(g, A, &d.build());
            pairs.push((b, a));
        }
        let xs: Vec<_> = pairs.iter().map(|&(_, x)| x).collect();
        let x = xs[0];
        attackers(g, &xs);
        if c.id == 43757 {
            for _ in 0..2 {
                assert!(
                    declare_blockers(g, &mut g.combat.clone().unwrap(), pairs.clone()).is_err()
                );
                activate(g, s, 0, None);
            }
        }
        let q = blocks(g, &pairs);
        let count = match c.id {
            8618 => n + 1,
            8620 | 22309 | 25324 | 41525 => n,
            19384 | 20973 | 20974 | 43757 => 0,
            37909 => usize::from(n >= 2),
            _ => 1,
        };
        assert_eq!(q.entries.len(), count, "trigger multiplicity");
        if c.id == 39800 && many {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        finish(g, q);
        match c.id {
            8618 | 8620 => {
                for a in xs {
                    assert_eq!(get_blockers(g.combat.as_ref().unwrap(), a).len(), 2);
                }
                if c.id == 8618 {
                    assert_eq!(g.player(B).unwrap().life, 22);
                }
            }
            9835 | 9836 => assert_eq!(g.player(B).unwrap().life, 19),
            19044 => empty_block(g, x),
            19045 => {
                assert_eq!(g.current_power(s), Some(p - 1));
                damage(g, false);
                assert_eq!(g.damage_on(x), (p - 1) as u32);
            }
            19384 | 20973 | 20974 | 43757 => {
                if c.id == 19384 {
                    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                }
                if c.id == 20973 {
                    g.set_monarch(Some(A)).unwrap();
                }
                refresh(g);
                for &a in &xs {
                    assert_eq!(get_blockers(g.combat.as_ref().unwrap(), a), &[b]);
                }
                damage(g, false);
                assert_eq!(g.damage_on(b), n as u32);
                if c.id == 20974 {
                    assert_eq!(xs.iter().map(|&a| g.damage_on(a)).sum::<u32>(), p as u32);
                }
            }
            22309 => assert_eq!(g.current_power(s), Some(p + 3 * n as i32)),
            23023 | 50008 => assert_eq!(g.player(B).unwrap().life, 23),
            25323 => {
                damage(g, false);
                check(g);
                assert!(!g.battlefield.contains(&s));
                end(g);
                assert!(!g.battlefield.contains(&s));
            }
            25324 => {
                assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
                end(g);
                assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), n as u32);
            }
            37909 => assert_eq!(
                g.object_has_ability(s, &StaticAbility::first_strike()),
                n >= 2
            ),
            39340 => assert_eq!(g.player(B).unwrap().graveyard.len(), 1),
            39800 => assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&s)),
            39932 | 39933 => {
                assert_eq!(g.player(owner).unwrap().life, 24);
                assert_eq!(g.player(if owner == A { B } else { A }).unwrap().life, 20);
            }
            41525 => assert_eq!(g.player(A).unwrap().life, 20 - p * n as i32),
            45669 => assert_eq!(g.player(B).unwrap().life, 22),
            52077 => {
                assert_eq!(g.current_power(s), Some(p + 1));
                assert_eq!(g.current_toughness(s), Some(t + 2));
            }
            57740 => {
                assert_eq!(g.current_power(s), Some(1));
                assert_eq!(
                    xs.iter()
                        .filter(|&&a| g.current_power(a) == Some(p))
                        .count(),
                    1
                );
            }
            58479 => assert_eq!(g.player(B).unwrap().counter_count(CounterType::Energy), 1),
            64453 => assert_eq!(g.current_toughness(s), Some(t + 2)),
            _ => unreachable!(),
        }
    }
}
fn delayed(c: &Case) {
    let g = &mut game();
    let s = put(g, A, &c.def);
    let x = unit(g, B, if c.id == 3610 { 2 } else { 1 }, 9);
    let y = unit(g, B, 1, 9);
    attackers(g, &[s]);
    let mut pairs = vec![(x, s)];
    if c.id == 3609 {
        pairs.push((y, s));
    }
    let q = blocks(g, &pairs);
    assert_eq!(q.entries.len(), if c.id == 3610 { 0 } else { pairs.len() });
    if c.id == 28117 {
        change(g, x, Modification::SetColors(ColorSet::BLACK));
        g.move_object_by_effect(s, Zone::Graveyard).unwrap();
    } else {
        change(
            g,
            x,
            Modification::ModifyPowerToughness {
                power: if c.id == 3610 { -1 } else { 2 },
                toughness: 0,
            },
        );
    }
    finish(g, q);
    let affected = if c.id == 28117 { x } else { s };
    assert!(g.battlefield.contains(&affected));
    end(g);
    assert_eq!(g.battlefield.contains(&affected), c.id == 3610);
}
fn late(c: &Case) {
    let g = &mut game();
    if c.id == 6912 {
        load(g, A, Zone::Library, 1);
    }
    let defending = matches!(c.id, 15015 | 34447 | 42302 | 46653 | 53005 | 69383 | 72185);
    let source = matches!(
        c.id,
        1530 | 8507 | 20695 | 35100 | 35258 | 36105 | 36618 | 36622 | 48984 | 61130 | 74930
    );
    let spell_card = matches!(c.id, 6912 | 38158 | 47129 | 71642 | 76490);
    let s = if spell_card {
        None
    } else {
        Some(put(g, if defending { B } else { A }, &c.def))
    };
    let x = if defending || source || spell_card {
        unit(g, A, if c.id == 34447 { 1 } else { 3 }, 10)
    } else {
        s.unwrap()
    };
    let b = if defending {
        s.unwrap()
    } else {
        unit(g, B, if c.id == 31666 { 7 } else { 3 }, 12)
    };
    if c.id == 11378 {
        grant(g, b, StaticAbility::flying());
    }
    if c.id == 76012 {
        put(g, B, &named("forest", "Forest"));
    }
    if c.id == 69015 {
        load(g, A, Zone::Library, 3);
    }
    let leave = match c.id {
        29408 => Some(unit(g, A, 1, 1)),
        42302 | 46653 => {
            let y = unit(g, B, 1, 1);
            change(
                g,
                y,
                Modification::AddSubtypes(vec![if c.id == 42302 {
                    Subtype::Vampire
                } else {
                    Subtype::Goblin
                }]),
            );
            Some(y)
        }
        53005 => {
            load(g, A, Zone::Graveyard, 8);
            Some(g.player(A).unwrap().graveyard[0])
        }
        72185 => {
            load(g, B, Zone::Hand, 4);
            Some(g.player(B).unwrap().hand[0])
        }
        69383 => {
            let y = put(g, B, &named("bonesplitter", "Bonesplitter"));
            attach(g, y, b);
            Some(y)
        }
        _ => None,
    };
    let mut xs = vec![x];
    if c.id == 29408 {
        xs.push(leave.unwrap());
    }
    attackers(g, &xs);
    let _ = blocks(g, &[(b, x)]);
    if let Some(y) = leave {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    } else {
        match c.id {
            1530 | 8507 | 61130 => activate(g, s.unwrap(), 0, Some(b)),
            20695 | 48984 => activate(g, s.unwrap(), 1, Some(b)),
            6912 => spell(g, &c.def, A, Some(b), None),
            11202 | 11378 | 25312 | 28787 | 37729 | 38259 | 39388 | 59417 | 76012 => {
                activate(g, x, 0, None)
            }
            15015 => change(
                g,
                x,
                Modification::ModifyPowerToughness {
                    power: -2,
                    toughness: 0,
                },
            ),
            27300 | 31666 => change(
                g,
                b,
                Modification::ModifyPowerToughness {
                    power: -5,
                    toughness: 0,
                },
            ),
            27946 => change(
                g,
                b,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 0,
                },
            ),
            32177 => {
                g.add_counters(x, CounterType::Oil, 4).unwrap();
            }
            34447 => change(
                g,
                x,
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 0,
                },
            ),
            35100 | 35258 => activate(g, s.unwrap(), 1, Some(x)),
            36105 | 36618 | 36622 | 74930 => activate(g, s.unwrap(), 0, Some(x)),
            37479 => activate(g, x, 0, Some(b)),
            38158 => {
                let aura = put(g, A, &c.def);
                attach(g, aura, b);
            }
            47129 => spell(g, &c.faces[1], A, None, None),
            56814 => {
                put(g, B, &named("bonesplitter", "Bonesplitter"));
            }
            63714 => {
                put(g, A, &named("mountain", "Mountain"));
            }
            65807 => {
                let aura = put(g, A, &named("holy-strength", "Holy Strength"));
                attach(g, aura, b);
            }
            69015 => play(g, StackEntry::ability(x, A, vec![Effect::draw(2)])),
            71642 | 76490 => spell(
                g,
                &c.def,
                A,
                Some(b),
                Some(if c.id == 71642 { 2 } else { 0 }),
            ),
            _ => unreachable!(),
        }
    }
    refresh(g);
    let cs = g.combat.as_ref().unwrap();
    assert!(is_blocked(cs, x));
    assert_eq!(get_blockers(cs, x), &[b]);
    assert!(is_blocking(cs, b));
    let mut fresh = g.clone();
    attackers(&mut fresh, &[x]);
    let mut newcs = fresh.combat.clone().unwrap();
    assert!(
        declare_blockers(&fresh, &mut newcs, vec![(b, x)]).is_err(),
        "same block must be illegal if the effect precedes declaration"
    );
    damage(g, false);
    assert!(g.damage_on(b) > 0, "existing blocker takes damage");
    if c.id == 6912 {
        let g = &mut game();
        let x = unit(g, A, 2, 4);
        let b = unit(g, B, 1, 1);
        load(g, A, Zone::Library, 1);
        blocks_again(g, x, b);
        spell(g, &c.def, A, Some(b), None);
        empty_block(g, x);
    }
}
fn added(c: &Case) {
    for by in [false, true] {
        for prior in [false, true] {
            if prior && !matches!(c.id, 24260 | 24261) {
                continue;
            }
            let g = &mut game();
            let d = if by {
                named("acolyte-of-the-inferno", "Acolyte of the Inferno")
            } else {
                named("slashing-tiger", "Slashing Tiger")
            };
            let x = put(g, A, &d);
            let b = unit(g, B, 1, 9);
            let observer = put(g, B, &named("noble-stand", "Noble Stand"));
            if c.id == 11297 || c.id == 24260 && !prior {
                grant(g, x, StaticAbility::flying());
            }
            attackers(g, &[x]);
            let pairs = if prior { vec![(b, x)] } else { vec![] };
            let _ = blocks(g, &pairs);
            if c.id == 69511 {
                let s = put(g, B, &c.def);
                activate(g, s, 0, Some(x));
            } else {
                if matches!(c.id, 24260 | 24261) {
                    load(g, B, Zone::Library, 2);
                }
                spell(g, &c.def, B, Some(x), None);
            }
            let cs = g.combat.as_ref().unwrap();
            assert!(is_blocked(cs, x));
            let material = matches!(c.id, 24260 | 24261);
            assert_eq!(
                get_blockers(cs, x).len(),
                usize::from(material) + usize::from(prior)
            );
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|t| t.source == observer).count(),
                0,
                "a creature entering blocking was never declared"
            );
            assert_eq!(
                q.entries.iter().filter(|t| t.source == x).count(),
                usize::from(if by { material } else { !prior }),
                "becomes blocked versus blocked by a creature"
            );
        }
    }
}
fn fire(c: &Case) {
    let g = &mut game();
    let s = put(g, A, &c.def);
    let x = unit(g, A, 5, 8);
    grant(g, x, StaticAbility::double_strike());
    grant(g, x, StaticAbility::trample());
    let b = unit(g, B, 1, 2);
    blocks_again(g, x, b);
    for first in [true, false] {
        let q = damage(g, first);
        assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), 1);
        if first {
            assert_eq!(g.damage_on(b), 2);
            assert_eq!(g.player(B).unwrap().life, 17);
        } else {
            assert_eq!(g.player(B).unwrap().life, 12);
        }
        finish(g, q);
        check(g);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "attack" => attack(c),
        "defend" => defend(c),
        "delayed" => delayed(c),
        "late" => late(c),
        "added" => added(c),
        "fire" => fire(c),
        _ => unreachable!(),
    }
}
