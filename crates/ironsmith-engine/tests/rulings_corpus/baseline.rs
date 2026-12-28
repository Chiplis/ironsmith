//! Compare current characteristics at each rules checkpoint.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
    triggers::TriggerEvent,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn pump(g: &mut GameState, id: ObjectId, power: i32, toughness: i32) {
    change(
        g,
        id,
        Modification::ModifyPowerToughness { power, toughness },
    );
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn step(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, want: bool) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), usize::from(want));
    let n = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), n + usize::from(want));
}
fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d = subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(
        if c.id == 55042 {
            c.faces.last().unwrap()
        } else {
            &c.def
        },
        A,
        Zone::Battlefield,
    )
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![
            CardType::Artifact,
            CardType::Enchantment,
            CardType::Creature,
        ])
        .supertypes(vec![Supertype::Legendary])
        .subtypes(vec![Subtype::Elf])
        .color_indicator(ColorSet::RED)
        .power_toughness(PowerToughness::fixed(4, 6))
        .with_ability(Ability::static_ability(StaticAbility::haste()))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn use_it(g: &mut GameState, s: ObjectId, trig: bool, i: usize, t: Vec<Target>) {
    let e = ability(g, s, trig, i).with_targets(t);
    g.push_to_stack(e);
    resolve(g)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn clear(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.refresh_continuous_state().unwrap()
}
fn lookup(c: &Case) {
    for n in [1, 2] {
        let mut g = game();
        let s = put(&mut g, c);
        let host = if c.name == "Sword of the Squeak" {
            let h = creature(&mut g, "Holder", 4, 4);
            attach(&mut g, s, h);
            h
        } else {
            s
        };
        let before = pt(&g, host).0;
        let x = match c.scenario.as_str() {
            "cda" => {
                for _ in 0..n {
                    real(&mut g, "Boneyard Wurm", A, Zone::Graveyard);
                }
                real(&mut g, "Boneyard Wurm", A, Zone::Battlefield)
            }
            "bonus" => {
                for _ in 0..n {
                    real(&mut g, "Forest", A, Zone::Battlefield);
                }
                real(&mut g, "Flourishing Bloom-Kin", A, Zone::Battlefield)
            }
            _ => {
                let x = creature(&mut g, "Changed", 4, 4);
                set(&mut g, x, n, n);
                x
            }
        };
        assert_eq!(pt(&g, x), (n, n));
        let base = if c.scenario == "bonus" { 0 } else { n };
        let inc = if c.scenario == "bonus" || n == 2 {
            0
        } else {
            2
        };
        if inc > 0 {
            g.add_counters(x, PLUS, inc as u32).unwrap();
        }
        assert_eq!(pt(&g, x), (n + inc, n + inc));
        let extra = n + inc - base;
        match c.name.as_str() {
            "Sword of the Squeak" | "Zinnia, Valley's Voice" => {
                g.refresh_continuous_state().unwrap();
                let characteristics = g.calculated_characteristics(x).unwrap();
                assert_eq!(
                    (characteristics.base_power, characteristics.base_toughness),
                    (Some(base), Some(base)),
                    "layer 7 base of the counted creature"
                );
                assert_eq!(
                    pt(&g, host).0,
                    before + i32::from(base == 1),
                    "anthem count, base={base}, counters={inc}"
                )
            }
            "Baird, Argivian Recruiter" => {
                let count = g.battlefield.len();
                let q = step(&mut g, true);
                stack(&mut g, q, s, extra > 0);
                if extra > 0 {
                    resolve(&mut g);
                }
                assert_eq!(g.battlefield.len(), count + usize::from(extra > 0));
            }
            "Sovereign Okinec Ahau" => {
                let q = attack(&mut g, &[s]);
                stack(&mut g, q, s, true);
                resolve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), (inc + extra) as u32);
            }
            "Duskana, the Rage Mother" => {
                real(&mut g, "Forest", A, Zone::Library);
                use_it(&mut g, s, true, 0, vec![]);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(base == 2));
            }
            _ => {
                let primo = c.name == "Primo, the Unbounded";
                if primo {
                    g.add_counters(s, PLUS, 2).unwrap();
                }
                real(&mut g, "Forest", A, Zone::Library);
                let count = g.battlefield.len();
                let ev = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        x,
                        DamageTarget::Player(B),
                        (n + inc) as u32,
                        true,
                        EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in check_triggers(&g, &ev) {
                    q.add(t);
                }
                let yes = if primo { base == 0 } else { extra > 0 };
                stack(&mut g, q, s, yes);
                if yes {
                    resolve(&mut g);
                }
                if primo {
                    assert_eq!(g.battlefield.len(), count + usize::from(yes));
                    if yes {
                        assert_eq!(
                            g.counter_count(*g.battlefield.last().unwrap(), PLUS),
                            (n + inc) as u32
                        );
                    }
                } else {
                    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes));
                }
            }
        }
    }
}
fn remove(g: &mut GameState, c: &Case, x: ObjectId) {
    let s = put(g, c);
    match c.name.as_str() {
        "Immovable Rod" => {
            g.tap(s);
            use_it(g, s, false, 0, vec![Target::Object(x)])
        }
        "Merfolk Trickster" => use_it(g, s, true, 0, vec![Target::Object(x)]),
        _ => attach(g, s, x),
    }
}
fn lose(c: &Case) {
    if c.scenario == "early" {
        for n in ["Transguild Courier", "Changeling Outcast"] {
            let mut g = game();
            let x = real(&mut g, n, A, Zone::Battlefield);
            if n == "Changeling Outcast" {
                change(&mut g, x, Modification::SetColors(ColorSet::RED));
                assert!(g.current_has_subtype(x, Subtype::Elf));
            }
            let color = g.current_colors(x);
            assert_ne!(color, Some(ColorSet::COLORLESS));
            remove(&mut g, c, x);
            assert_eq!(g.current_colors(x), color);
            if n == "Changeling Outcast" {
                assert_eq!(g.current_has_subtype(x, Subtype::Elf), c.name != "Lignify");
            }
            assert!(g.current_abilities(x).unwrap().is_empty());
        }
    } else {
        for offset in [false, true] {
            let mut g = game();
            real(&mut g, "Boneyard Wurm", B, Zone::Graveyard);
            let x = real(
                &mut g,
                if offset { "Tarmogoyf" } else { "Boneyard Wurm" },
                B,
                Zone::Battlefield,
            );
            assert_eq!(pt(&g, x), (1, 1 + i32::from(offset)));
            if c.name == "Multiply by Zero" {
                if offset {
                    set(&mut g, x, 4, 5);
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                resolve(&mut g);
                assert_eq!(pt(&g, x), (i32::from(offset), i32::from(offset)));
                check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                assert_eq!(g.battlefield.contains(&x), offset);
            } else {
                if c.name == "Ray of Frost" {
                    change(&mut g, x, Modification::SetColors(ColorSet::RED));
                }
                remove(&mut g, c, x);
                assert_eq!(
                    pt(&g, x),
                    match c.name.as_str() {
                        "Darksteel Mutation" => (0, 1),
                        "Lignify" => (0, 4),
                        "Mystic Subdual" => (-2, i32::from(offset)),
                        _ => (0, i32::from(offset)),
                    }
                );
            }
        }
        if c.name == "Lignify" {
            let mut g = game();
            let x = real(&mut g, "Changeling Outcast", A, Zone::Battlefield);
            assert!(g.current_has_subtype(x, Subtype::Elf));
            remove(&mut g, c, x);
            assert!(!g.current_has_subtype(x, Subtype::Elf));
            assert!(g.current_has_subtype(x, Subtype::Treefolk));
        }
    }
}
fn setters(c: &Case) {
    use Target::{Object as O, Player as P};
    let k = c.id;
    let mut g = game();
    let p = if matches!(k,14646..=14650|41145..=41149|47605..=47609|49610..=49613) {
        B
    } else {
        A
    };
    let x = if k == 46580 {
        let x = real(&mut g, "Forest", A, Zone::Battlefield);
        change(
            &mut g,
            x,
            Modification::AddCardTypes(vec![CardType::Artifact]),
        );
        x
    } else {
        body(&mut g, p)
    };
    if k == 38945 {
        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Wizard]));
    }
    let mods = matches!(
        k,
        13979
            | 14647
            | 27068
            | 29906
            | 41146
            | 42535
            | 46562
            | 46576
            | 46604
            | 47605
            | 55042
            | 59569
            | 64827
            | 65368
            | 66345
            | 75297
            | 76075
    );
    let switch = matches!(k, 13979 | 14647 | 27068 | 59569 | 66345 | 75297 | 76075);
    if k != 46580 {
        set(&mut g, x, 6, 8);
        assert_eq!(pt(&g, x), (6, 8));
    }
    if mods {
        pump(&mut g, x, 1, 2);
        g.add_counters(x, PLUS, 1).unwrap();
        if switch {
            change(&mut g, x, Modification::SwitchPowerToughness);
        }
    }
    if k == 46575 || k == 41145 {
        g.mark_damage(x, 3);
        assert!(g.damage_on(x) < pt(&g, x).1 as u32);
    }
    let spell = matches!(k,40437|40438|41145..=41149|46562|46563|49610..=49613);
    let s = if spell {
        g.create_object_from_definition(&c.def, A, Zone::Stack)
    } else {
        put(&mut g, c)
    };
    let expected = match k {
        13979 | 13980 => {
            use_it(&mut g, s, false, 0, vec![O(x)]);
            (5, 5)
        }
        14646..=14650 => {
            use_it(&mut g, s, true, 0, vec![P(B)]);
            (1, 1)
        }
        15452..=15459 => {
            attach(&mut g, s, x);
            (0, 1)
        }
        27068 | 27069 | 65368 => {
            use_it(&mut g, s, true, 0, vec![O(x)]);
            (4, 4)
        }
        29906 | 29907 => (3, 3),
        32420 => {
            attach(&mut g, s, x);
            (0, 2)
        }
        38940..=38946 => {
            attach(&mut g, s, x);
            (0, 4)
        }
        40437 | 40438 => {
            real(&mut g, "Forest", A, Zone::Library);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)]));
            resolve(&mut g);
            (4, 4)
        }
        41145..=41149 | 49610..=49613 => {
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![P(B)]));
            resolve(&mut g);
            (1, 1)
        }
        42535 => {
            let e = ability(&g, s, false, 0).with_x(5);
            g.push_to_stack(e);
            resolve(&mut g);
            (5, 5)
        }
        46562 | 46563 => {
            g.push_to_stack(StackEntry::new(s, A));
            resolve(&mut g);
            (3, 3)
        }
        46575..=46583 => {
            use_it(&mut g, s, false, 1, vec![O(x)]);
            (3, 3)
        }
        46604 | 46609 => {
            use_it(&mut g, s, false, 2, vec![]);
            (10, 10)
        }
        47605..=47609 => {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
            (1, 1)
        }
        52296 => {
            attach(&mut g, s, x);
            (6, 8)
        }
        55042 => {
            use_it(&mut g, s, false, 0, vec![O(x)]);
            (0, 2)
        }
        59569..=59573 | 66345..=66351 => {
            let trig = k < 60000;
            use_it(&mut g, s, trig, usize::from(!trig), vec![O(x)]);
            (5, 5)
        }
        64827 => {
            use_it(&mut g, s, true, 0, vec![O(x)]);
            (2, 8)
        }
        75297..=75316 => {
            use_it(&mut g, s, false, 0, vec![O(x)]);
            (0, 3)
        }
        76075 => {
            attach(&mut g, s, x);
            (7, 7)
        }
        _ => unreachable!(),
    };
    g.refresh_continuous_state().unwrap();
    if mods {
        let (a, b) = expected;
        let pair = |a, b| if switch { (b, a) } else { (a, b) };
        assert_eq!(pt(&g, x), pair(a + 2, b + 3));
        pump(&mut g, x, 2, 1);
        g.add_counters(x, PLUS, 1).unwrap();
        assert_eq!(pt(&g, x), pair(a + 5, b + 5));
        return;
    }
    assert_eq!(pt(&g, x), expected);
    match k {
        14648 | 15452 | 46579 | 47608 | 49610 | 52296 | 75299 => {
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
            if k == 15452 {
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            }
            change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
        }
        14649 | 41148 | 46609 => {
            let y = body(&mut g, p);
            assert_eq!(pt(&g, y), (4, 6));
        }
        14650 | 46580 | 46583 => {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            clear(&mut g);
            assert_eq!(pt(&g, x), expected);
            if k == 46580 {
                assert!(g.current_has_subtype(x, Subtype::Elk));
                assert_eq!(g.current_colors(x), Some(ColorSet::GREEN));
            }
        }
        38940 => {
            pump(&mut g, x, 3, 3);
            assert_eq!(pt(&g, x), (3, 7));
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            assert_eq!(pt(&g, x), (9, 11));
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
        }
        38945 => {
            assert!(!g.current_has_subtype(x, Subtype::Wizard));
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Goblin]));
            assert!(g.current_has_subtype(x, Subtype::Goblin));
        }
        38946 => assert!(!g.object_has_ability(x, &StaticAbility::haste())),
        41145 | 46575 => {
            check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(!g.battlefield.contains(&x));
        }
        15453 => assert_eq!(g.current_colors(x), Some(ColorSet::RED)),
        15459 | 46581 | 49613 => {
            let (sub, col) = match k {
                15459 => (Subtype::Insect, ColorSet::RED),
                46581 => (Subtype::Elk, ColorSet::GREEN),
                _ => (Subtype::Frog, ColorSet::BLUE),
            };
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            assert!(g.current_has_subtype(x, sub));
            assert!(!g.current_has_subtype(x, Subtype::Elf));
            assert_eq!(g.current_colors(x), Some(col));
            assert_eq!(g.current_has_card_type(x, CardType::Artifact), k != 46581);
            assert_eq!(
                g.current_has_card_type(x, CardType::Enchantment),
                k == 49613
            );
        }
        40438 | 59572 | 66351 => {
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            assert_eq!(g.current_colors(x), Some(ColorSet::RED));
        }
        59573 => {
            assert!(g.current_has_subtype(x, Subtype::Elf));
            assert!(g.current_has_card_type(x, CardType::Enchantment));
            assert!(g.current_has_supertype(x, Supertype::Legendary));
        }
        _ => {
            set(&mut g, x, 9, 10);
            assert_eq!(pt(&g, x), (9, 10));
        }
    }
}
fn swap(c: &Case) {
    use ironsmith::game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
    };
    for removed in [None, Some(0), Some(1)] {
        let mut g = game();
        let s = put(&mut g, c);
        let a = creature(&mut g, "Gift", 6, 6);
        let b = body(&mut g, B);
        set(&mut g, b, 2, 2);
        let mut e =
            ability(&g, s, false, 2).with_targets(vec![Target::Object(a), Target::Object(b)]);
        let r = reqs(&g, e.ability_effects.as_ref().unwrap(), A, Some(s), None);
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        if let Some(i) = removed {
            g.move_object_by_effect([a, b][i], Zone::Exile).unwrap();
        }
        resolve(&mut g);
        if removed.is_none() {
            assert_eq!(g.current_controller(a), Some(B));
            assert_eq!(g.current_controller(b), Some(A));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            clear(&mut g);
            assert_eq!(pt(&g, b).0, 4);
            assert_eq!(g.current_controller(a), Some(B));
            assert_eq!(g.current_controller(b), Some(A));
        } else if removed == Some(0) {
            assert_eq!(g.current_controller(b), Some(B));
        } else {
            assert_eq!(g.current_controller(a), Some(A));
        }
    }
}
fn own(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c);
    let y = creature(&mut g, "Other", 5, 6);
    if c.scenario == "boast" {
        let _ = attack(&mut g, &[s]);
        let e = ability(&g, s, false, 0);
        g.push_to_stack(e);
        if c.id == 3574 {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        } else if c.id == 3573 {
            pump(&mut g, y, -8, 0);
        } else {
            pump(&mut g, y, 2, 0);
        }
        if c.id == 3568 {
            pump(&mut g, s, 2, 0);
            g.add_counters(s, PLUS, 1).unwrap();
        }
        resolve(&mut g);
        let want = match c.id {
            3574 => 1,
            3573 => -2,
            3568 => 11,
            _ => 8,
        };
        assert_eq!(pt(&g, s).0, want);
        if c.id != 3574 {
            pump(&mut g, y, 4, 0);
            assert_eq!(pt(&g, s).0, want);
        }
        if c.id == 3568 {
            pump(&mut g, s, 2, 0);
            g.add_counters(s, PLUS, 1).unwrap();
            assert_eq!(pt(&g, s).0, want + 3);
        }
    } else {
        if matches!(c.id, 23777 | 23778) {
            change(
                &mut g,
                s,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
        }
        set(&mut g, s, 7, 8);
        pump(&mut g, s, 1, 2);
        g.add_counters(s, PLUS, 1).unwrap();
        let flip = matches!(c.id, 54161 | 23777);
        if flip {
            change(&mut g, s, Modification::SwitchPowerToughness);
        }
        let pair = |a, b| if flip { (b, a) } else { (a, b) };
        let (a, b) = match c.id {
            3751 | 3759 => {
                use_it(&mut g, s, false, 0, vec![]);
                assert_eq!(pt(&g, s), (4, 6));
                set(&mut g, s, 6, 7);
                assert_eq!(pt(&g, s), (8, 10));
                use_it(&mut g, s, false, 1, vec![]);
                (4, 4)
            }
            23777 | 23778 => {
                use_it(&mut g, s, false, 1, vec![]);
                (4, 4)
            }
            54161 | 54162 => {
                use_it(&mut g, s, false, 0, vec![Target::Object(y)]);
                (5, 8)
            }
            _ => {
                use_it(&mut g, s, true, 0, vec![]);
                (5, 5)
            }
        };
        assert_eq!(pt(&g, s), pair(a + 2, b + 3));
        pump(&mut g, s, 3, 1);
        g.add_counters(s, PLUS, 1).unwrap();
        assert_eq!(pt(&g, s), pair(a + 6, b + 5));
        set(&mut g, s, 8, 9);
        assert_eq!(pt(&g, s), pair(14, 14));
    }
}
fn other(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c);
    if c.id == 61656 {
        assert_eq!(pt(&g, s), (-1, -1));
        g.add_counters(s, PLUS, 5).unwrap();
        assert_eq!(pt(&g, s), (4, 4));
    } else if c.id == 25414 {
        let x = creature(&mut g, "Friend", 1, 1);
        g.add_counters(x, PLUS, 3).unwrap();
        assert_eq!(pt(&g, s), (3, 3));
        g.add_counters(s, PLUS, 2).unwrap();
        assert_eq!(pt(&g, s), (7, 7));
    } else {
        let tox = c.id == 69331;
        if tox {
            real(&mut g, "Sludge Monster", A, Zone::Battlefield);
        }
        let x = body(&mut g, B);
        assert_eq!(pt(&g, x), (4, 6));
        g.add_counters(x, CounterType::Slime, 1).unwrap();
        assert_eq!(pt(&g, x), if tox { (1, 1) } else { (2, 2) });
        assert!(!g.object_has_ability(x, &StaticAbility::haste()));
        if tox {
            g.add_counters(x, CounterType::Slime, 1).unwrap();
            assert_eq!(pt(&g, x), (0, 0));
        } else {
            g.add_counters(x, PLUS, 1).unwrap();
            assert_eq!(pt(&g, x), (3, 3));
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Horror]));
            assert_eq!(pt(&g, x), (5, 7));
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cda" | "printed" | "bonus" => lookup(c),
        "early" | "lose" => lose(c),
        "set" => setters(c),
        "exchange" => swap(c),
        "boast" | "self" => own(c),
        "slime" | "counters" => other(c),
        _ => unreachable!(),
    }
}
