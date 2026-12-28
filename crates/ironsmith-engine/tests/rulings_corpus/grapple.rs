//! Participant legality and attribution for noncombat damage.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ColorSet, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, ManaSymbol, Modification, OptionalCostsPaid, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::EffectTarget,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::ApplyContinuousEffect,
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};

fn body(name: &str, p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn attacker(combat: &mut CombatState, id: ObjectId, defender: PlayerId) {
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(defender),
    });
}
fn shroud(g: &mut GameState, id: ObjectId) {
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(Option<ObjectId>, bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1 && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.map(Target::Object).into_iter().collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(1)
            .map(|x| x.id)
            .collect()
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick(None, yes))
        .unwrap()
        .expect_complete();
}
fn queue(g: &mut GameState, q: &mut TriggerQueue, y: Option<ObjectId>) {
    put_triggers_on_stack_with_dm(g, q, &mut Pick(y, true)).unwrap();
}
fn drain(g: &mut GameState, y: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    queue(g, &mut q, y)
}
fn etb(g: &mut GameState, src: ObjectId, y: Option<ObjectId>) {
    // ETB matchers observe the completed zone change, not a prospective
    // EnterBattlefieldEvent used by the replacement engine.
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1, "expected one entry trigger");
    queue(g, &mut q, y);
}
fn add(g: &mut GameState, x: ObjectId, n: u32) {
    g.add_counters(x, PLUS, n).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn victim(g: &mut GameState) -> ObjectId {
    g.create_object_from_definition(
        &body("Victim", 1, 22)
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build(),
        B,
        Zone::Battlefield,
    )
}
fn exile(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, a: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn activate(g: &mut GameState, s: ObjectId, index: usize, targets: Vec<Target>) {
    let (i, prog, choices) = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects.clone(), t.choices.clone())),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    let mut entry = StackEntry::ability(s, A, prog)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_source_snapshot(ironsmith::UnifiedObjectSnapshot::from_object(o, g))
        .with_targets(targets);
    // Bind each explicit target slot before changing its legality. Arena
    // delegates the second choice to the only opponent in this game.
    if entry.targets.len() == 2
        || matches!(
            o.name.as_str(),
            "Asmoranomardicadaistinaculdacar" | "Faunsbane Troll"
        )
    {
        let arena = matches!(o.name.as_str(), "Arena" | "Magus of the Arena");
        assert_eq!(choices.len(), entry.targets.len());
        for (idx, mut spec) in choices.into_iter().enumerate() {
            if arena && idx == 1 {
                spec = ironsmith::ChooseSpec::target(ironsmith::ChooseSpec::Object(
                    ironsmith::ObjectFilter::creature()
                        .controlled_by(ironsmith::PlayerFilter::Specific(B)),
                ));
            }
            let legal = ironsmith::compute_legal_targets(g, &spec, A, Some(s));
            assert!(
                legal.contains(&entry.targets[idx]),
                "initial target {idx} is legal"
            );
            entry
                .target_assignments
                .push(ironsmith::game_state::TargetAssignment {
                    spec,
                    range: idx..idx + 1,
                });
        }
    }
    g.push_to_stack(entry);
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: &[ObjectId]) {
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(src),
        None,
    );
    let mut e =
        StackEntry::new(src, A).with_targets(targets.iter().copied().map(Target::Object).collect());
    e.target_assignments =
        build_target_assignments(&req, &e.targets, 0).expect("legal spell targets");
    g.push_to_stack(e);
}
fn enter(c: &Case) {
    let n = c.name.as_str();
    let aura = matches!(n, "Cartouche of Strength" | "Warbriar Blessing");
    let optional = matches!(
        n,
        "Affectionate Indrik"
            | "Atzocan Archer"
            | "Cartouche of Strength"
            | "Foe-Razer Regent"
            | "Kraul Harpooner"
            | "Somberwald Stag"
    );
    let wolf = n.starts_with("Tolsimir");
    for mode in 0..6 {
        if mode == 3 && !optional
            || mode == 4 && !aura
            || mode == 5 && !wolf && n != "Kraul Harpooner"
        {
            continue;
        }
        let g = &mut game();
        let y = victim(g);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(src).unwrap().stable_id;
        let mut entry = StackEntry::new(src, A);
        if c.id == 66134 {
            let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(src).unwrap().optional_costs_paid = paid.clone();
            entry = entry.with_optional_costs_paid(paid);
        }
        let host = aura.then(|| creature(g, "Host", 3, 9));
        if let Some(x) = host {
            entry = entry.with_targets(vec![Target::Object(x)]);
        }
        g.push_to_stack(entry);
        resolve(g, true);
        let src = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&src));
        if let Some(x) = host {
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
        let x = host.unwrap_or(src);
        if n == "Kraul Harpooner" {
            g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        }
        if c.id == 24592 {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            assert!(q.entries.is_empty());
        }
        let target = (mode != 5).then_some(y);
        etb(g, src, target);
        let x = if wolf {
            resolve(g, true);
            drain(g, target);
            *g.battlefield
                .iter()
                .find(|&&id| id != y && id != src)
                .unwrap()
        } else {
            x
        };
        assert_eq!(g.stack.len(), 1);
        if c.id == 2636 {
            resolve(g, true);
            assert_eq!(g.damage_on(x), 1);
            let z = victim(g);
            drain(g, Some(z));
            assert_eq!(g.stack.len(), 1);
            match mode {
                1 => shroud(g, z),
                2 => exile(g, x),
                _ => (),
            }
            resolve(g, true);
            assert_eq!(g.damage_on(z), if mode == 0 { 10 } else { 0 });
            continue;
        }
        assert_eq!(
            g.stack[0].targets,
            target.map(Target::Object).into_iter().collect::<Vec<_>>()
        );
        match mode {
            1 if c.id == 62258 => exile(g, y),
            1 => shroud(g, y),
            2 => exile(g, x),
            4 => exile(g, src),
            _ => (),
        }
        let fight = mode == 0 || mode == 4;
        let p = if mode == 2 {
            0
        } else {
            g.calculated_power(x).unwrap()
        };
        resolve(g, mode != 3);
        if wolf {
            assert_eq!(g.player(A).unwrap().life, if mode == 1 { 20 } else { 23 });
        }
        let bonus = if n == "Kraul Harpooner" && mode != 1 {
            1
        } else {
            0
        };
        assert_eq!(
            g.damage_on(y),
            if fight { (p + bonus) as u32 } else { 0 },
            "outgoing mode {mode}"
        );
        if mode != 2 {
            assert_eq!(g.damage_on(x), fight as u32);
            assert_eq!(g.calculated_power(x), Some(p + bonus));
        }
        assert_eq!(g.player(B).unwrap().life, 20);
        if c.id == 2635 && mode == 0 {
            let z = victim(g);
            drain(g, Some(z));
            assert_eq!(g.stack.len(), 1);
            resolve(g, true);
            assert_eq!(g.damage_on(z), 10);
            assert_eq!(g.damage_on(x), 2);
        }
        if c.id == 24592 && mode == 0 {
            // The fight triggers the Regent immediately. Resolving that
            // trigger schedules the counter placement for the next end step.
            drain(g, None);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, src);
            resolve(g, true);
            drain(g, None);
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(x, PLUS), 0);
            g.turn.turn_number += 1;
            g.turn.active_player = B;
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            queue(g, &mut q, None);
            assert_eq!(g.stack.len(), 1);
            resolve(g, true);
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
    }
}
fn power(c: &Case) {
    let n = c.name.as_str();
    let burn = n == "Burning Anger";
    let sacrifice = matches!(c.id, 30237 | 30502);
    for gone in [false, true] {
        if sacrifice && !gone {
            continue;
        }
        let g = &mut game();
        let y = victim(g);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = if burn {
            let x = creature(g, "Witness", 2, 6);
            attach(g, src, x);
            x
        } else {
            src
        };
        let player = matches!(c.id, 38249 | 30502);
        if sacrifice {
            add(g, x, 1);
        }
        activate(
            g,
            x,
            usize::from(c.id == 38249),
            vec![if player {
                Target::Player(B)
            } else {
                Target::Object(y)
            }],
        );
        if !sacrifice {
            add(g, x, 2);
        }
        let p = g.calculated_power(x).unwrap();
        if gone {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        resolve(g, true);
        assert_eq!(g.player(B).unwrap().life, 20 - if player { p } else { 0 });
        assert_eq!(g.damage_on(y), if player { 0 } else { p as u32 });
    }
}
fn exchange(c: &Case) {
    let aura = c.name == "Predatory Urge";
    for mode in 0..5 {
        if mode == 3 && !aura || mode == 4 && !matches!(c.id, 49925 | 69339) {
            continue;
        }
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = if aura {
            let x = creature(g, "Host", 2, 10);
            attach(g, src, x);
            x
        } else {
            src
        };
        let y = if mode == 4 {
            x
        } else if mode == 0 && c.id == 72470 {
            g.create_object_from_definition(&body("Equal", 4, 4).build(), B, Zone::Battlefield)
        } else {
            victim(g)
        };
        if c.id == 18992 {
            let mut state = CombatState::default();
            attacker(&mut state, y, A);
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.combat = Some(state);
        }
        activate(g, x, 0, vec![Target::Object(y)]);
        if c.id == 72470 && mode == 0 {
            resolve(g, true);
            assert!(g.damage_on(x) >= 4 && g.damage_on(y) >= 4);
            let mut q = TriggerQueue::new();
            check_and_apply_sbas(g, &mut q).unwrap();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            queue(g, &mut q, None);
            assert_eq!(g.stack.len(), 1);
            resolve(g, true);
            continue;
        }
        add(g, x, 1);
        let p = g.calculated_power(x).unwrap() as u32;
        match mode {
            1 => exile(g, x),
            2 => shroud(g, y),
            3 => {
                let z = creature(g, "Replacement", 7, 7);
                attach(g, src, z);
            }
            _ => (),
        }
        resolve(g, true);
        if mode == 4 {
            assert_eq!(g.damage_on(x), 2 * p);
            continue;
        }
        assert_eq!(
            g.damage_on(y),
            if mode == 2 || mode == 1 && c.id == 18992 {
                0
            } else {
                p
            },
            "damage mode {mode}"
        );
        if mode != 1 {
            assert_eq!(g.damage_on(x), if mode == 2 { 0 } else { 1 })
        }
    }
}
fn two(c: &Case) {
    let arena = matches!(c.id, 3363 | 3364 | 40365 | 40367);
    for mode in 0..5 {
        if mode == 4 && !matches!(c.id, 17825 | 40367) {
            continue;
        }
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = creature(g, "Fighter", 2, 8);
        let y = victim(g);
        if mode == 4 && arena {
            g.tap(x);
            g.tap(y);
        }
        activate(
            g,
            src,
            usize::from(matches!(c.id, 17815 | 17825 | 17826 | 73436)),
            vec![Target::Object(x), Target::Object(y)],
        );
        add(g, x, 2);
        if mode & 1 != 0 {
            if c.id == 40365 {
                exile(g, x);
            } else {
                shroud(g, x)
            }
        }
        if mode & 2 != 0 {
            if c.id == 40365 {
                exile(g, y);
            } else {
                shroud(g, y)
            }
        }
        if mode == 4 && !arena {
            exile(g, src);
        }
        if c.id == 73436 {
            g.refresh_continuous_state().unwrap();
            let (valid, _, none) =
                ironsmith::game_loop::validate_stack_entry_targets(g, &g.stack[0]).unwrap();
            assert_eq!(
                valid.len(),
                2 - usize::from(mode & 1 != 0) - usize::from(mode & 2 != 0)
            );
            assert_eq!(none, mode == 3);
        }
        resolve(g, true);
        let fight = mode == 0 || mode == 4;
        if arena {
            assert_eq!(g.is_tapped(x), mode & 1 == 0);
            assert_eq!(g.is_tapped(y), mode & 2 == 0);
        }
        assert_eq!(
            g.damage_on(y),
            if fight {
                4 + u32::from(matches!(c.id, 17825 | 17826) && mode == 0)
            } else {
                0
            },
            "damage in target-loss mode {mode}"
        );
        assert_eq!(
            g.damage_on(x),
            u32::from(fight && c.id != 73436),
            "source damage in target-loss mode {mode}"
        );
    }
}
fn etb_power(c: &Case) {
    let n = c.name.as_str();
    for mode in 0..4 {
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = body("Witness", 3, 7)
            .color_indicator(ColorSet::BLACK)
            .with_ability(Ability::static_ability(StaticAbility::lifelink()))
            .build();
        let x = g.create_object_from_definition(
            &d,
            A,
            if n == "Flayer of the Hatebound" {
                Zone::Graveyard
            } else {
                Zone::Hand
            },
        );
        let mut defense = body("Victim", 1, 12);
        if mode >= 2 {
            defense = defense.protection_from(if mode == 2 {
                ColorSet::BLACK
            } else {
                ColorSet::RED
            });
        }
        let y = g.create_object_from_definition(&defense.build(), B, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();

        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 3);
        let key = g.object(x).unwrap().stable_id;
        let m = g
            .move_object_with_etb_processing_with_dm(x, Zone::Battlefield, &mut Pick(None, true))
            .unwrap();
        assert!(!m.pending && m.programs.is_empty());
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&x));
        // Protection is checked while assembling the trigger's legal
        // target list, not just by the generic "can't target" store.
        struct ChooseVictim(ObjectId, bool);
        impl DecisionMaker for ChooseVictim {
            fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                let legal = &c.requirements[0].legal_targets;
                assert_eq!(legal.contains(&Target::Object(self.0)), !self.1);
                assert!(legal.contains(&Target::Player(B)));
                vec![if self.1 {
                    Target::Player(B)
                } else {
                    Target::Object(self.0)
                }]
            }
        }
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1, "expected one entry trigger");
        put_triggers_on_stack_with_dm(g, &mut q, &mut ChooseVictim(y, mode == 3)).unwrap();
        if mode == 3 {
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            continue;
        }
        assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
        add(g, x, 2);
        assert_eq!(g.calculated_power(x), Some(5));
        if mode == 1 {
            exile(g, x);
        }
        resolve(g, true);
        let amount = if mode == 2 { 0 } else { 5 };
        assert_eq!(g.damage_on(y), amount, "mode {mode}");
        assert_eq!(g.player(A).unwrap().life, 20 + amount as i32);
    }
}
fn sweep(c: &Case) {
    for valid in [true, false] {
        let g = &mut game();
        let d = body("Source", 3, 9)
            .color_indicator(ColorSet::WHITE)
            .with_ability(Ability::static_ability(StaticAbility::lifelink()))
            .build();
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let y = g.create_object_from_definition(
            &body("Red protection", 1, 9)
                .protection_from(ColorSet::RED)
                .build(),
            B,
            Zone::Battlefield,
        );
        let z = g.create_object_from_definition(
            &body("White protection", 1, 9)
                .protection_from(ColorSet::WHITE)
                .build(),
            B,
            Zone::Battlefield,
        );
        let w = creature(g, "Ally", 1, 9);
        spell(g, &c.def, &[x]);
        add(g, x, 2);
        if !valid {
            shroud(g, x);
        }
        resolve(g, true);
        let hit = if valid { 5 } else { 0 };
        let opponent = if c.name == "Chandra's Ignition" {
            hit
        } else {
            0
        };
        assert_eq!(
            (
                g.damage_on(x),
                g.damage_on(w),
                g.damage_on(y),
                g.damage_on(z)
            ),
            (0, hit, hit, 0)
        );
        assert_eq!(g.player(B).unwrap().life, 20 - opponent as i32);
        assert_eq!(g.player(A).unwrap().life, 20 + (2 * hit + opponent) as i32);
    }
}
fn alpha(c: &Case) {
    let g = &mut game();
    let mut source =
        body("Source", 3, 9).with_ability(Ability::static_ability(StaticAbility::lifelink()));
    if c.id == 1759 {
        source = source.with_ability(Ability::static_ability(StaticAbility::deathtouch()));
    }
    if matches!(c.id, 1761 | 1764) {
        source = source.with_ability(Ability::static_ability(StaticAbility::wither()));
    }
    let x = g.create_object_from_definition(&source.build(), B, Zone::Battlefield);
    let ys = [4, 5].map(|p| {
        g.create_object_from_definition(
            &body("Peer", p, if c.id == 1764 { 3 } else { 8 }).build(),
            B,
            Zone::Battlefield,
        )
    });
    let z = creature(g, "Control", 1, 9);
    spell(g, &c.def, &[x]);
    resolve(g, true);
    let shrink = matches!(c.id, 1761 | 1764);
    assert_eq!(g.player(B).unwrap().life, 26);
    assert_eq!(g.damage_on(x), if shrink { 3 } else { 9 });
    assert_eq!(g.damage_on(z), 0);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert_eq!(
        g.turn_store
            .turn_history
            .total_noncombat_damage_dealt_by_sources_controlled_by(&[B], None),
        if shrink { 9 } else { 15 }
    );
    for y in ys {
        assert_eq!(g.damage_on(y), if shrink { 0 } else { 3 });
        assert_eq!(
            g.counter_count(y, CounterType::MinusOneMinusOne),
            if shrink { 3 } else { 0 }
        );
    }
    if c.id == 1759 {
        check_and_apply_sbas(g, &mut q).unwrap();
        assert!(ys.into_iter().all(|y| !g.battlefield.contains(&y)));
    }
}
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn thick(c: &Case) {
    let g = &mut game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = body("Witness", 2, 7)
        .with_ability(Ability::static_ability(StaticAbility::defender()))
        .with_ability(Ability::static_ability(StaticAbility::vigilance()))
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let y = victim(g);
    match c.id {
        6337 | 74042 => {
            activate(g, src, 0, vec![Target::Object(x)]);
            resolve(g, true)
        }
        2920 => (),
        _ => attach(g, src, x),
    }
    let (p, t) = match c.id {
        26071 | 69672 => (2, 9),
        60612 => (3, 8),
        _ => (2, 7),
    };
    assert_eq!(g.calculated_power(x), Some(p));
    spell(g, &named("pit-fight", "Pit Fight"), &[x, y]);
    resolve(g, true);
    assert_eq!(g.damage_on(y), p as u32);
    assert_eq!(g.damage_on(x), 1);
    let mut state = CombatState::default();
    if c.id == 2920 {
        g.remove_summoning_sickness(x);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.refresh_continuous_state().unwrap();
        ironsmith::apply_attacker_declarations(
            g,
            &mut state,
            &mut TriggerQueue::new(),
            &[ironsmith::AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
    } else {
        attacker(&mut state, x, B);
    }
    g.combat = Some(state.clone());
    let mut h = g.clone();
    execute_combat_damage_step(g, &state, false);
    assert_eq!(g.player(B).unwrap().life, 20 - t);
    if c.id == 2920 {
        exile(&mut h, src);
        let state = h.combat.clone().unwrap();
        assert_eq!(state.attackers[0].creature, x);
        execute_combat_damage_step(&mut h, &state, false);
        assert_eq!(h.player(B).unwrap().life, 18);
    }
}
fn solo(c: &Case) {
    for mode in 0..3 {
        let g = &mut game();
        let d = body("Source", 3, 8)
            .with_ability(Ability::static_ability(StaticAbility::trample()))
            .with_ability(Ability::static_ability(StaticAbility::deathtouch()))
            .build();
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let y = victim(g);
        spell(g, if c.id == 24383 { &c.faces[1] } else { &c.def }, &[x, y]);
        add(g, x, 2);
        match mode {
            1 => shroud(g, x),
            2 => shroud(g, y),
            _ => (),
        }
        resolve(g, true);
        let ram = c.name == "Ram Through";
        assert_eq!(
            g.damage_on(y),
            if mode != 0 {
                0
            } else if ram {
                1
            } else {
                5
            }
        );
        assert_eq!(g.damage_on(x), 0);
        assert_eq!(
            g.player(B).unwrap().life,
            if ram && mode == 0 { 16 } else { 20 }
        );
        if c.id == 75439 {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_subtypes(id).unwrap().contains(&Subtype::Elf))
                    .count(),
                if mode == 0 { 4 } else { 0 }
            );
        }
    }
}
fn team(c: &Case) {
    for invalid in 0..3 {
        let g = &mut game();
        let x = creature(g, "First", 2, 7);
        let d = body("Second", 4, 6)
            .supertypes(vec![Supertype::Legendary])
            .build();
        let z = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let y = victim(g);
        let aura = if c.id == 28218 {
            let s = g.create_object_from_definition(
                &named("frog-tongue", "Frog Tongue"),
                A,
                Zone::Battlefield,
            );
            attach(g, s, x);
            Some(s)
        } else {
            None
        };
        spell(g, &c.def, &[x, z, y]);
        if invalid == 1 {
            if let Some(s) = aura {
                exile(g, s)
            } else {
                shroud(g, x);
            }
        } else if invalid == 2 {
            shroud(g, z);
        }
        resolve(g, true);
        let b = i32::from(c.id == 65300);
        assert_eq!(
            g.calculated_power(x),
            Some(2 + if invalid == 1 { 0 } else { b })
        );
        assert_eq!(
            g.calculated_power(z),
            Some(4 + if invalid == 2 { 0 } else { b })
        );
        let expected = match invalid {
            1 => 4 + b,
            2 => 2 + b,
            _ => 6 + 2 * b,
        };
        assert_eq!(g.damage_on(y), expected as u32);
    }
}
fn later(c: &Case) {
    for invalid in [false, true] {
        let g = &mut game();
        let y = victim(g);
        let stable = g.object(y).unwrap().stable_id;
        let x = if matches!(c.id, 23007 | 23008 | 41353) {
            let mut x = g.create_object_from_definition(
                &c.def,
                A,
                if c.id == 41353 {
                    Zone::Stack
                } else {
                    Zone::Battlefield
                },
            );
            if c.id == 41353 {
                x = g.move_object_by_effect(x, Zone::Battlefield).unwrap();
                add(g, x, 3);
                etb(g, x, Some(y));
            } else {
                activate(g, x, 0, vec![Target::Object(y)]);
            }
            x
        } else {
            let x = creature(g, "Fighter", 3, 9);
            if c.id == 68661 {
                spell(g, &c.def, &[y, x]);
            } else {
                spell(g, &c.def, &[x, y]);
            }
            x
        };
        let p = g.calculated_power(x).unwrap();
        if invalid && c.id != 41353 {
            if c.id == 68661 {
                shroud(g, y);
            } else {
                exile(g, x);
            }
        }
        resolve(g, true);
        assert_eq!(
            g.damage_on(y),
            if invalid && c.id != 41353 {
                0
            } else {
                p as u32
            }
        );
        if invalid && c.id == 41353 {
            exile(g, x);
        }
        let s = creature(g, "Destroyer", 1, 1);
        g.push_to_stack(StackEntry::ability(
            s,
            A,
            vec![Effect::destroy(ironsmith::ChooseSpec::SpecificObject(y))],
        ));
        resolve(g, true);
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(id).unwrap().zone,
            if c.id == 68661 {
                Zone::Graveyard
            } else {
                Zone::Exile
            }
        );
        if c.id == 68661 {
            drain(g, None);
            assert_eq!(g.stack.len(), usize::from(!invalid));
            if !invalid {
                resolve(g, true);
            }
            assert_eq!(g.player(A).unwrap().life, if invalid { 20 } else { 23 });
        }
    }
}
fn attack(c: &Case) {
    let mage = c.name == "Mage Slayer";
    let tarrasque = c.name == "The Tarrasque";
    for mode in 0..3 {
        if mode == 1 && mage || mode == 2 && tarrasque {
            continue;
        }
        let g = &mut game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = if mage {
            let x = creature(g, "Armed", 3, 6);
            attach(g, src, x);
            x
        } else {
            src
        };
        let y = if tarrasque {
            g.create_object_from_definition(&body("Blocker", 1, 3).build(), B, Zone::Battlefield)
        } else {
            victim(g)
        };
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(x);
        let mut state = CombatState::default();
        let mut q = TriggerQueue::new();
        g.refresh_continuous_state().unwrap();
        ironsmith::apply_attacker_declarations(
            g,
            &mut state,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(state.clone());
        queue(g, &mut q, if mage { None } else { Some(y) });
        assert_eq!(g.stack.len(), 1);
        add(g, x, 1);
        let p = g.calculated_power(x).unwrap();
        match mode {
            1 => shroud(g, y),
            2 if mage => exile(g, src),
            2 => exile(g, x),
            _ => (),
        }
        resolve(g, !tarrasque);
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        if mage {
            assert_eq!(g.player(B).unwrap().life, 20 - p);
            if mode == 0 {
                execute_combat_damage_step(g, &state, false);
                assert_eq!(g.player(B).unwrap().life, 20 - 2 * p);
            }
            continue;
        }
        assert_eq!(g.damage_on(y), if mode == 1 { 0 } else { p as u32 });
        if mode != 2 {
            assert_eq!(g.damage_on(x), u32::from(mode == 0));
        }
        if tarrasque {
            check_and_apply_sbas(g, &mut q).unwrap();
            assert_eq!(g.battlefield.contains(&y), mode != 0);
        }
    }
}
fn reflex(c: &Case) {
    let back = c.name == "Back for More";
    let halana = c.name == "Halana, Kessig Ranger";
    for invalid in [false, true] {
        let g = &mut game();
        let y = victim(g);
        let mut d = body("Late fighter", 3, 8);
        if back {
            d = d.with_etb(vec![Effect::gain_life(3)]);
        }
        let id = g.create_object_from_definition(
            &d.build(),
            A,
            if back {
                Zone::Graveyard
            } else if halana {
                Zone::Hand
            } else {
                Zone::Library
            },
        );
        let key = g.object(id).unwrap().stable_id;
        if back {
            spell(g, &c.def, &[id]);
            assert_eq!(g.stack[0].targets, vec![Target::Object(id)]);
        } else {
            if halana {
                let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                g.player_mut(A)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 2);
                g.move_object_by_effect(id, Zone::Battlefield).unwrap();
                etb(g, src, None);
            } else {
                spell(g, &c.def, &[]);
            }
            assert!(g.stack[0].targets.is_empty());
        }
        resolve(g, true);
        drain(g, Some(y));
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&x));
        assert_eq!(g.stack.len(), if back { 2 } else { 1 });
        assert!(g.stack.iter().any(|e| e.targets == vec![Target::Object(y)]));
        add(g, x, 2);
        if invalid {
            if back { shroud(g, y) } else { exile(g, x) }
        }
        while !g.stack.is_empty() {
            resolve(g, true);
        }
        assert_eq!(g.damage_on(y), if invalid && back { 0 } else { 5 });
        if back {
            assert_eq!(g.damage_on(x), u32::from(!invalid));
            assert_eq!(g.player(A).unwrap().life, 23);
        }
    }
}
fn predation(c: &Case) {
    let g = &mut game();
    let ys = [1, 2].map(|p| {
        g.create_object_from_definition(&body("Defender", p, 8).build(), B, Zone::Battlefield)
    });
    if c.id == 22311 {
        g.create_object_from_definition(
            &named("doubling-season", "Doubling Season"),
            A,
            Zone::Battlefield,
        );
    }
    if c.id == 22312 {
        g.create_object_from_definition(&named("soul-warden", "Soul Warden"), A, Zone::Battlefield);
    }
    spell(g, &c.def, &[]);
    resolve(g, true);
    assert_eq!(ys.map(|x| g.damage_on(x)), [4, 4]);
    let mut damage = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_subtypes(id).unwrap().contains(&Subtype::Beast))
        .map(|id| g.damage_on(id))
        .collect::<Vec<_>>();
    damage.sort();
    assert_eq!(
        damage,
        if c.id == 22311 {
            vec![0, 0, 1, 2]
        } else {
            vec![1, 2]
        }
    );
    if c.id == 22312 {
        assert_eq!(g.player(A).unwrap().life, 20);
        drain(g, None);
        assert_eq!(g.stack.len(), 2);
        resolve(g, true);
        resolve(g, true);
        assert_eq!(g.player(A).unwrap().life, 22);
    }
}
fn seen(c: &Case) {
    let boxing = c.id == 8136;
    for control in [false, true] {
        let g = &mut game();
        let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = creature(g, "Participant", 2, if control && boxing { 1 } else { 6 });
        let y = victim(g);
        if control && !boxing {
            let mut state = CombatState::default();
            attacker(&mut state, x, B);
            execute_combat_damage_step(g, &state, false);
            assert_eq!(g.player(B).unwrap().life, 18);
        } else {
            spell(g, &named("pit-fight", "Pit Fight"), &[x, y]);
            resolve(g, true);
            assert_eq!(g.damage_on(y), 2);
        }
        let mut q = TriggerQueue::new();
        check_and_apply_sbas(g, &mut q).unwrap();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        if boxing {
            assert_eq!(g.battlefield.contains(&x), !control);
            let offered = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .any(
                    |a| matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if source==s),
                );
            assert_eq!(offered, !control);
        } else {
            assert_eq!(
                q.entries.iter().filter(|e| e.source == s).count(),
                usize::from(!control)
            );
        }
    }
}
fn hit_self(c: &Case) {
    let g = &mut game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let y = g.create_object_from_definition(
        &body("Witness", 1, 12)
            .with_ability(Ability::static_ability(StaticAbility::deathtouch()))
            .with_ability(Ability::static_ability(StaticAbility::lifelink()))
            .build(),
        B,
        Zone::Battlefield,
    );
    activate(g, s, 0, vec![Target::Object(y)]);
    resolve(g, true);
    assert_eq!(g.damage_on(y), 6);
    assert_eq!(g.player(B).unwrap().life, 26);
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
    assert!(!g.battlefield.contains(&y));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "enter" => enter(c),
        "etbPower" => etb_power(c),
        "power" => power(c),
        "exchange" => exchange(c),
        "two" => two(c),
        "sweep" => sweep(c),
        "thick" => thick(c),
        "solo" => solo(c),
        "alpha" => alpha(c),
        "later" => later(c),
        "team" => team(c),
        "attack" => attack(c),
        "predation" => predation(c),
        "reflex" => reflex(c),
        "seen" => seen(c),
        "self" => hit_self(c),
        _ => unreachable!(),
    }
}
