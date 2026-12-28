//! Resolve named damage replacement effects, then inspect both final damage
//! and combat records. Lifelink distinguishes redirection from new damage.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DamageEventTarget, DecisionMaker, Effect, EffectContext,
    EffectExecutor, ManaCost, ManaSymbol, StackEntry, StaticAbility, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::DealDamageEffect,
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
struct Pick(Option<ObjectId>, bool);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.0
            && c.candidates.iter().any(|v| v.legal && v.id == x)
        {
            self.1 = true;
            return vec![x];
        }
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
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
fn unit(g: &mut GameState, t: i32) -> ObjectId {
    put(g, A, &body(0, t).build())
}
fn dealer(g: &mut GameState, p: i32) -> ObjectId {
    put(g, B, &body(p, 20).lifelink().build())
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
fn gone(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    refresh(g);
}
fn play(g: &mut GameState, mut e: StackEntry, pick: Option<ObjectId>) -> bool {
    if e.targets.len() > 1 {
        let program = e
            .ability_effects
            .as_ref()
            .cloned()
            .or_else(|| g.object(e.object_id).unwrap().spell_effect_owned())
            .unwrap();
        let req = extract_target_requirements_from_program_with_modes(
            g,
            &program,
            e.controller,
            Some(e.object_id),
            None,
        );
        if req.len() > 1 {
            e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        }
    }
    let mut dm = Pick(pick, false);
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    refresh(g);
    dm.1
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> StackEntry {
    StackEntry::new(g.create_object_from_definition(d, p, Zone::Stack), p).with_targets(targets)
}
fn ability(g: &GameState, x: ObjectId, trig: bool, targets: Vec<Target>) -> StackEntry {
    let (i, e) = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trig => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trig => Some((i, t.effects.clone())),
            _ => None,
        })
        .expect("ability");
    StackEntry::ability(x, A, e)
        .with_ability_index(i)
        .with_targets(targets)
}
fn hit(g: &mut GameState, s: ObjectId, to: Option<ObjectId>, n: i32) {
    let recipient = to
        .map(ChooseSpec::SpecificObject)
        .unwrap_or(ChooseSpec::SpecificPlayer(A));
    let p = g.current_controller(s).unwrap();
    DealDamageEffect::new(n, recipient)
        .execute(
            g,
            &mut EffectContext::new_default(s, p).with_decision_maker(&mut First),
        )
        .unwrap();
}
fn combat(g: &mut GameState, xs: &[(ObjectId, Option<ObjectId>)]) -> CombatState {
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    let mut cs = CombatState::default();
    for &(x, b) in xs {
        cs.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        if let Some(t) = b {
            cs.blockers.insert(x, vec![t]);
            cs.blocked_attackers.insert(x);
        }
    }
    cs.block_declaration_complete = true;
    g.combat = Some(cs.clone());
    refresh(g);
    cs
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn install(g: &mut GameState, c: &Case, x: ObjectId) -> Option<ObjectId> {
    match c.id {
        26733..=26738 => {
            let e = spell(g, &c.def, A, vec![]);
            play(g, e, Some(x));
            None
        }
        3764 | 3766 | 3770 | 3772 => {
            let s = put(g, A, &c.def);
            let e = ability(g, s, true, vec![]);
            let picked = play(g, e, Some(x));
            if c.id == 3772 {
                assert!(picked);
            }
            Some(s)
        }
        56384..=56388 => {
            let s = put(g, A, &c.def);
            attach(g, s, x);
            let e = ability(g, s, true, vec![]);
            play(g, e, None);
            Some(s)
        }
        48040..=48042 => {
            let s = put(g, A, &c.def);
            attach(g, s, x);
            Some(s)
        }
        _ => unreachable!(),
    }
}
fn global(c: &Case) {
    let g = &mut game();
    let d = dealer(g, 6);
    if c.id == 26737 {
        let e = spell(g, &c.def, A, vec![]);
        play(g, e, None);
        let x = unit(g, 8);
        hit(g, d, None, 2);
        hit(g, d, Some(x), 3);
        assert_eq!(life(g, A), 18);
        assert_eq!(g.damage_on(x), 3);
        return;
    }
    if c.id == 48042 {
        put(g, A, &c.def);
        hit(g, d, None, 2);
        assert_eq!(life(g, A), 18);
    }
    let direct = matches!(c.id, 47860 | 50561 | 50565);
    let x = if direct {
        put(g, A, &c.def)
    } else {
        unit(g, if matches!(c.id, 26738 | 56386) { 1 } else { 15 })
    };
    let y = unit(g, 12);
    let creature_only = matches!(c.id, 3764 | 3766 | 3770 | 3772);
    if matches!(c.id, 26734 | 56387) {
        hit(g, d, None, 2);
        hit(g, d, Some(y), 3);
    }
    if !direct {
        let aura = install(g, c, x);
        if c.id == 56384 {
            gone(g, aura.unwrap());
        }
    }
    if c.id == 3764 {
        g.set_current_controller(x, B).unwrap();
    }
    if c.id == 50565 {
        g.set_monarch(Some(B)).unwrap();
    }
    if matches!(c.id, 26735 | 3766 | 56384) {
        for remove in [true, false] {
            if c.id == 3766 && !remove {
                continue;
            }
            let mut h = g.clone();
            if remove {
                gone(&mut h, x);
            } else {
                change(&mut h, x, Modification::SetCardTypes(vec![Artifact]));
            }
            hit(&mut h, d, Some(y), 3);
            assert_eq!(h.damage_on(y), 3, "invalid destination");
        }
    }
    let start = if matches!(c.id, 26734 | 56387 | 48042) {
        18
    } else {
        20
    };
    assert_eq!(life(g, A), start);
    assert_eq!(g.damage_on(x), 0);
    let dl = life(g, B);
    let cs = combat(g, &[(d, creature_only.then_some(y))]);
    let ev = execute_combat_damage_step(g, &cs, false);
    assert_eq!(g.damage_on(x), 6, "combat recipient");
    assert_eq!(life(g, A), start);
    assert_eq!(life(g, B), dl + 6);
    assert!(
        ev.iter()
            .any(|e| e.source == d && e.target == DamageEventTarget::Object(x) && e.amount == 6),
        "source and combat kind"
    );
    let old = if matches!(c.id, 26734 | 56387) { 3 } else { 0 };
    assert_eq!(g.damage_on(y), old);
    if !matches!(c.id, 26738 | 56386) {
        let scoped = matches!(c.id, 48041 | 48042 | 50561 | 50565);
        hit(g, d, Some(y), 2);
        assert_eq!(g.damage_on(y), old + if scoped { 2 } else { 0 });
        assert_eq!(g.damage_on(x), if scoped { 6 } else { 8 });
    }
}
fn overlap(c: &Case) {
    let g = &mut game();
    let d = dealer(g, 6);
    if c.id == 41098 {
        change(g, d, Modification::AddCardTypes(vec![Artifact]));
    }
    let mut recipients = vec![];
    for _ in 0..2 {
        let x = if matches!(c.id, 2177 | 41098 | 50564 | 72809) {
            put(g, A, &c.def)
        } else {
            let t = unit(g, 15);
            install(g, c, t);
            t
        };
        recipients.push(x);
    }
    let cs = combat(g, &[(d, None)]);
    execute_combat_damage_step(g, &cs, false);
    assert_eq!(life(g, A), 20);
    let mut amounts = recipients
        .iter()
        .map(|&i| g.damage_on(i))
        .collect::<Vec<_>>();
    amounts.sort();
    assert_eq!(amounts, vec![0, 6]);
    assert_eq!(life(g, B), 26);
}
fn point(c: &Case) {
    let g = &mut game();
    let d = dealer(g, 4);
    let mut x = unit(g, 12);
    let mut y = unit(g, 10);
    let mut src = None;
    let player = matches!(c.id, 45826 | 45828);
    let e = match c.id {
        36076 | 42716 | 47466 => {
            x = put(g, A, &c.def);
            let entry = ability(g, x, c.id == 36076, vec![Target::Object(y)]);
            if c.id == 36076 {
                entry.with_triggering_event(ironsmith::TriggerEvent::new_with_provenance(
                    ironsmith::events::TurnedFaceUpEvent::new(x, A)
                        .with_snapshot(ironsmith::UnifiedObjectSnapshot::from_object_id(g, x)),
                    Default::default(),
                ))
            } else {
                entry
            }
        }
        41095..=41097 => {
            if c.id == 41095 {
                y = x;
            }
            let e = spell(g, &c.def, A, vec![Target::Object(y)]);
            play(g, e, None);
            ability(g, y, false, vec![Target::Object(x)])
        }
        45826 | 45828 => {
            let s = put(g, A, &c.def);
            ability(g, s, false, vec![Target::Object(y)])
        }
        52319 | 52320 => {
            let s = put(g, A, &c.def);
            src = Some(s);
            ability(g, s, false, vec![Target::Object(x), Target::Object(y)])
        }
        58599 => spell(g, &c.def, A, vec![Target::Object(y)]).with_x(2),
        _ => {
            if matches!(c.id, 9887 | 9888) {
                g.create_object_from_definition(&body(1, 1).build(), A, Zone::Library);
            }
            let e = spell(g, &c.def, A, vec![Target::Object(x), Target::Object(y)]);
            if matches!(c.id, 9764 | 9765) {
                e.with_x(2)
            } else {
                e
            }
        }
    };
    let choose = matches!(c.id, 37409..=37414 | 45826 | 45828 | 58599);
    let picked = play(g, e, choose.then_some(d));
    if choose {
        assert!(picked, "source must be chosen on resolution");
    }
    if matches!(c.id, 9887 | 9888) {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    if let Some(s) = src {
        gone(g, s);
    }
    let original = (!player).then_some(x);
    if matches!(c.id, 9764 | 9888 | 52319) {
        let mut h = g.clone();
        let tag = h.object(x).unwrap().stable_id;
        gone(&mut h, x);
        let ex = h.find_object_by_stable_id(tag).unwrap();
        let back = h.move_object_by_effect(ex, Zone::Battlefield).unwrap();
        hit(&mut h, d, Some(back), 3);
        assert_eq!(h.damage_on(back), 3);
        assert_eq!(h.damage_on(y), 0);
    }
    if matches!(
        c.id,
        9765 | 9888 | 36076 | 37409 | 37412 | 41096 | 41097 | 42716 | 45828 | 47466 | 52319 | 58599
    ) {
        for left in [false, true] {
            let mut h = g.clone();
            if left {
                gone(&mut h, y);
            } else {
                change(&mut h, y, Modification::SetCardTypes(vec![Artifact]));
            }
            hit(&mut h, d, original, 3);
            if player {
                assert_eq!(life(&h, A), 17);
            } else {
                assert_eq!(h.damage_on(x), 3);
            }
            if c.id == 41097 && !left {
                change(&mut h, y, Modification::SetCardTypes(vec![Creature]));
                hit(&mut h, d, original, 2);
                assert_eq!(h.damage_on(y), 1);
            }
        }
    }
    if c.id == 52320 {
        hit(g, d, original, 2);
        assert_eq!(g.damage_on(y), 2);
        let d2 = dealer(g, 4);
        hit(g, d2, original, 3);
        assert_eq!(g.damage_on(y), 3);
        assert_eq!(g.damage_on(x), 2);
        return;
    }
    hit(g, d, original, 4);
    let diverted = match c.id {
        9764 | 9765 | 58599 => 2,
        9887 | 9888 | 41095..=41097 | 47466 => 1,
        52319 => 3,
        _ => 4,
    };
    assert_eq!(life(g, B), 24, "original dealer still has lifelink");
    if x == y {
        assert_eq!(g.damage_on(x), 4);
        return;
    }
    assert_eq!(g.damage_on(y), diverted);
    if player {
        assert_eq!(life(g, A), 20);
    } else {
        assert_eq!(g.damage_on(x), 4 - diverted);
    }
}
fn combat_case(c: &Case) {
    let g = &mut game();
    let d = dealer(g, 4);
    let s = put(g, A, &c.def);
    let y = unit(g, 10);
    match c.id {
        27089 | 42717 | 47465 => {
            let z = dealer(g, 3);
            let a = ability(g, s, false, vec![Target::Object(y)]);
            play(g, a, None);
            let mut cs = combat(
                g,
                &[
                    (d, Some(s)),
                    (z, if c.id == 27089 { None } else { Some(s) }),
                ],
            );
            if c.id == 47465 {
                cs = CombatState::default();
                g.turn.active_player = A;
                cs.attackers.push(AttackerInfo {
                    creature: s,
                    target: AttackTarget::Player(B),
                });
                cs.blockers.insert(s, vec![d, z]);
                cs.blocked_attackers.insert(s);
                cs.block_declaration_complete = true;
                g.combat = Some(cs.clone());
            }
            execute_combat_damage_step(g, &cs, false);
            let amount = if c.id == 47465 { 1 } else { 7 };
            assert_eq!(g.damage_on(y), amount);
            assert_eq!(g.damage_on(s), 7 - amount);
            assert_eq!(life(g, A), 20);
            hit(g, d, Some(s), 1);
            assert_eq!(g.damage_on(s), 8 - amount);
        }
        37101 => {
            let e = ability(g, s, false, vec![]);
            play(g, e, None);
            let cs = combat(g, &[(d, None)]);
            let mut h = g.clone();
            gone(&mut h, s);
            execute_combat_damage_step(&mut h, &cs, false);
            assert_eq!(life(&h, A), 16);
            execute_combat_damage_step(g, &cs, false);
            assert_eq!(g.damage_on(s), 4);
            assert_eq!(life(g, A), 20);
        }
        58571 => {
            let e = ability(g, s, false, vec![Target::Object(d)]);
            let valid = |g: &GameState| {
                extract_target_requirements_from_program_with_modes(
                    g,
                    e.ability_effects.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                )[0]
                .legal_targets
                .contains(&Target::Object(d))
            };
            assert!(!valid(g));
            let cs = combat(g, &[(d, None)]);
            assert!(valid(g));
            play(g, e, None);
            hit(g, d, None, 1);
            assert_eq!(g.damage_on(s), 1);
            execute_combat_damage_step(g, &cs, false);
            assert_eq!(g.damage_on(s), 5);
            assert_eq!(life(g, A), 20);
        }
        70162 | 70163 => {
            let z = dealer(g, 1);
            combat(g, &[(d, None), (z, None)]);
            let e = spell(g, &c.def, A, vec![Target::Object(z)]);
            play(g, e, None);
            if c.id == 70163 {
                gone(g, z);
            }
            let cs = combat(g, &[(d, None)]);
            execute_combat_damage_step(g, &cs, false);
            assert_eq!(life(g, A), if c.id == 70162 { 20 } else { 16 });
            if c.id == 70162 {
                assert_eq!(g.damage_on(z), 4);
            }
        }
        72807 => {
            let z = dealer(g, 1);
            let cs = combat(g, &[(d, None), (z, Some(s))]);
            execute_combat_damage_step(g, &cs, false);
            assert_eq!(life(g, A), 20);
            assert_eq!(g.damage_on(s), 5);
        }
        72808 => {
            change(g, d, Modification::AddAbility(StaticAbility::trample()));
            let b = unit(g, 1);
            let cs = combat(g, &[(d, Some(b))]);
            execute_combat_damage_step(g, &cs, false);
            assert_eq!(life(g, A), 17);
            assert_eq!(g.damage_on(s), 0);
        }
        74241 => {
            let fire = put(g, B, &named("slith-firewalker", "Slith Firewalker"));
            attach(g, s, y);
            let cs = combat(g, &[(fire, Some(y))]);
            let mut e = ability(g, s, false, vec![Target::Player(B)]);
            let req = extract_target_requirements_from_program_with_modes(
                g,
                e.ability_effects.as_ref().unwrap(),
                A,
                Some(s),
                None,
            );
            e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
            play(g, e, None);
            let events = execute_combat_damage_step(g, &cs, false);
            assert_eq!(life(g, B), 19);
            assert!(
                events
                    .iter()
                    .any(|e| e.source == fire && e.target == DamageEventTarget::Player(B))
            );
            let mut q = TriggerQueue::new();
            queue_combat_damage_triggers(g, &events, &mut q);
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            resolve_stack_entry_with(g, &mut First)
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(fire, CounterType::PlusOnePlusOne), 1);
        }
        _ => unreachable!(),
    }
}
fn reflected(c: &Case) {
    let g = &mut game();
    let d = dealer(g, 3);
    if matches!(c.id, 59345..=59347) {
        let y = unit(g, 10);
        let z = unit(g, 10);
        // Go through stack resolution so the damage event reaches turn history.
        // Protection from black would invalidate Simulacrum's only target.
        play(
            g,
            StackEntry::ability(
                d,
                B,
                vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
            ),
            None,
        );
        play(
            g,
            StackEntry::ability(z, A, vec![Effect::lose_life(2)]),
            None,
        );
        assert_eq!(life(g, A), 15);
        assert_eq!(
            g.turn_store.turn_history.total_damage_to_player(A),
            3,
            "damage history excludes loss of life"
        );
        let e = spell(g, &c.def, A, vec![Target::Object(y)]);
        let spell_id = e.object_id;
        play(g, e, None);
        assert_eq!(life(g, A), 18);
        assert_eq!(life(g, B), 23);
        assert_eq!(g.damage_on(y), 3);
        assert!(g.creature_was_damaged_by_source_this_turn(y, spell_id));
        assert!(!g.creature_was_damaged_by_source_this_turn(y, d));
        return;
    }
    let y = if c.id == 12468 {
        d
    } else {
        put(g, B, &body(0, 10).build())
    };
    let token = put(
        g,
        A,
        &body(0, 10)
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White; 3]))
            .build(),
    );
    let e = match c.id {
        // The program declares the rider (any target) before the creature it protects.
        424 => spell(g, &c.def, A, vec![Target::Object(y), Target::Object(token)]),
        12468 => spell(g, &c.def, A, vec![]),
        72545 => {
            let s = put(g, A, &c.def);
            ability(g, s, false, vec![Target::Player(B)]).with_x(3)
        }
        17563 => spell(g, &c.def, A, vec![Target::Object(y)]).with_x(3),
        _ => spell(g, &c.def, A, vec![Target::Object(y)]),
    };
    play(g, e, (c.id == 52822).then_some(d));
    let cs = combat(g, &[(d, (c.id == 424).then_some(token))]);
    let events = execute_combat_damage_step(g, &cs, false);
    assert_eq!(life(g, A), 20);
    assert_eq!(g.damage_on(token), 0);
    assert_eq!(
        life(g, B),
        if c.id == 72545 { 17 } else { 20 },
        "prevented lifelink cannot carry over to new damage"
    );
    if c.id != 72545 {
        assert_eq!(g.damage_on(y), 3);
        assert!(
            !events
                .iter()
                .any(|e| e.source == d && e.target == DamageEventTarget::Object(y))
        );
    }
}
fn diverted(c: &Case) {
    let g = &mut game();
    let y = unit(g, 10);
    let x = unit(g, 10);
    let e = spell(
        g,
        &named("gideon-s-sacrifice", "Gideon's Sacrifice"),
        A,
        vec![],
    );
    play(g, e, Some(y));
    let mut check = g.clone();
    let d = dealer(&mut check, 3);
    hit(&mut check, d, Some(x), 3);
    assert_eq!(check.damage_on(y), 3, "control damage must redirect");
    let mut e = spell(g, &c.def, B, vec![Target::Object(x)]);
    if c.id == 38097 {
        e = e.with_x(3);
    }
    play(g, e, None);
    if c.id == 38097 {
        assert_eq!(g.damage_on(x), 3);
        assert_eq!(g.damage_on(y), 0);
        let e = spell(g, &c.def, B, vec![Target::Player(A)]).with_x(3);
        play(g, e, None);
        assert_eq!(g.damage_on(y), 3);
        assert_eq!(life(g, A), 20);
        return;
    }
    assert_eq!(g.damage_on(x), 0);
    assert_eq!(g.damage_on(y), if c.id == 2533 { 3 } else { 2 });
    for t in [x, y] {
        let sid = g.object(t).unwrap().stable_id;
        play(
            g,
            StackEntry::ability(t, A, vec![Effect::sacrifice_source()]),
            None,
        );
        let now = g.find_object_by_stable_id(sid).unwrap();
        assert_eq!(
            g.object(now).unwrap().zone,
            if t == y { Zone::Exile } else { Zone::Graveyard }
        );
    }
}
fn divide(c: &Case) {
    let g = &mut game();
    let x = unit(g, 7);
    let y = unit(g, 7);
    let z = put(
        g,
        B,
        &body(0, 7)
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build(),
    );
    let quake = named("earthquake", "Earthquake");
    let e = spell(g, &quake, B, vec![]).with_x(1);
    let source = e.object_id;
    g.push_to_stack(e);
    let mut e = spell(g, &c.def, A, vec![Target::Object(z)]);
    if c.id == 58600 {
        e = e.with_x(2);
    }
    assert!(play(g, e, Some(source)));
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    assert_eq!(g.damage_on(z), 2);
    assert_eq!(
        g.damage_on(x) + g.damage_on(y) + (20 - life(g, A)) as u32,
        1
    );
    assert_eq!(life(g, B), 19);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "global" => global(c),
        "overlap" => overlap(c),
        "point" => point(c),
        "combat" => combat_case(c),
        "new" => reflected(c),
        "diverted" => diverted(c),
        "divide" => divide(c),
        _ => unreachable!(),
    }
}
