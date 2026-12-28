//! Thresholds and power/toughness layers use the compiled subject. Resolve
//! isolated activations without testing mana payment or trigger generation.
use super::*;
use ironsmith::{
    AbilityKind, EffectContext, StackEntry, StaticAbility, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    effects::{PutCountersEffect, ResolvedTarget, execute_effect},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
};

fn apply(g: &mut GameState, obj: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(obj), m).until(Until::EndOfTurn),
    );
}
fn set(g: &mut GameState, obj: ObjectId, p: i32, t: i32) {
    apply(
        g,
        obj,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn check(g: &GameState, obj: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.calculated_power(obj), g.calculated_toughness(obj)),
        (Some(p), Some(t))
    );
}

fn adjust(g: &mut GameState, obj: ObjectId, counter: CounterType, n: u32) {
    let old = g.counter_count(obj, counter);
    if n > old {
        g.add_counters(obj, counter, n - old).unwrap();
    }
    if n < old {
        g.remove_counters(obj, counter, old - n, None, Some(A))
            .unwrap();
    }
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.counter_count(obj, counter), n);
}

fn up(g: &mut GameState, obj: ObjectId) {
    let before = g.counter_count(obj, CounterType::Level);
    let abilities = g.current_abilities(obj).unwrap();
    let put = abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(a) => a.effects.flattened_default_effects().iter().find(|e| {
                e.downcast_ref::<PutCountersEffect>()
                    .is_some_and(|p| p.counter_type == CounterType::Level)
            }),
            _ => None,
        })
        .expect("level up must still be available");
    execute_effect(g, put, &mut EffectContext::new_default(obj, A)).unwrap();
    assert_eq!(g.counter_count(obj, CounterType::Level), before + 1);
}

fn levels(c: &Case, key: &str, mode: &str, nums: &[&str]) {
    let mut g = game();
    let a: Vec<i32> = nums.iter().map(|n| n.parse().unwrap()).collect();
    let first = a[2] as u32;
    let top = a[5] as u32;
    let teacher = key == "teacher";
    let obj = if teacher {
        let student = super::subject(
            &serde_json::json!({"route":"student-of-warfare","faces":["Student of Warfare"]}),
        )
        .remove(0);
        g.create_object_from_definition(&student, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    check(&g, obj, a[0], a[1]);
    assert_eq!(g.counter_count(obj, CounterType::Level), 0);
    apply(
        &mut g,
        obj,
        Modification::AddAbility(StaticAbility::haste()),
    );
    if mode == "set" {
        set(&mut g, obj, 11, 12);
    }
    if mode == "boost" {
        apply(&mut g, obj, Modification::SwitchPowerToughness);
        apply(
            &mut g,
            obj,
            Modification::ModifyPowerToughness {
                power: 3,
                toughness: 1,
            },
        );
        adjust(&mut g, obj, CounterType::PlusOnePlusOne, 2);
    }
    if teacher {
        let bystander = creature(&mut g, "Bystander", 2, 2);
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let ability = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t),
                _ => None,
            })
            .unwrap();
        let mut ctx = EffectContext::new_default(source, A);
        for e in ability.effects.flattened_default_effects() {
            execute_effect(&mut g, e, &mut ctx).unwrap();
        }
        assert_eq!(g.counter_count(obj, CounterType::Level), 2);
        assert_eq!(g.counter_count(bystander, CounterType::Level), 0);
    }
    for (n, p, t) in [
        (first, a[3], a[4]),
        (top, a[6], a[7]),
        (top + 1, a[6], a[7]),
        (top - 1, a[3], a[4]),
        (first - 1, a[0], a[1]),
        (0, a[0], a[1]),
    ] {
        adjust(&mut g, obj, CounterType::Level, n);
        match mode {
            "set" => check(&g, obj, 11, 12),
            "boost" => check(&g, obj, t + 3, p + 5),
            _ => check(&g, obj, p, t),
        }
        assert!(g.object_has_ability(obj, &StaticAbility::haste()));
        // Resolve one level-up on a fork, including at maximum level.
        let mut fork = g.clone();
        up(&mut fork, obj);
        if mode == "set" {
            check(&fork, obj, 11, 12);
        }
        if mode == "boost" {
            apply(
                &mut fork,
                obj,
                Modification::ModifyPowerToughness {
                    power: 0,
                    toughness: 2,
                },
            );
            let i = if n + 1 >= top {
                6
            } else if n + 1 >= first {
                3
            } else {
                0
            };
            check(&fork, obj, a[i + 1] + 5, a[i] + 5);
        }
    }
}

fn station(c: &Case, steps: &[&str]) {
    let mut g = game();
    let obj = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ally = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    let ours = g.create_object_from_definition(&ally, A, Zone::Battlefield);
    let theirs = g.create_object_from_definition(&ally, B, Zone::Battlefield);
    // Station rows may be represented by an always-present ability with a
    // threshold condition. Measure activation and triggering at each count.
    g.remove_summoning_sickness(obj);
    g.untap(obj);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ironsmith::ManaSymbol::White, 4);
    for step in steps.chunks_exact(2) {
        let threshold: u32 = step[0].parse().unwrap();
        let read = |g: &GameState| -> usize {
            match step[1] {
                "fly" => usize::from(g.object_has_ability(obj, &StaticAbility::flying())),
                "fleet" => usize::from(g.object_has_ability(ours, &StaticAbility::flying())),
                "boost" => usize::try_from(g.calculated_power(ours).unwrap()).unwrap(),
                "active" => {
                    let index = c
                        .def
                        .abilities
                        .iter()
                        .rposition(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .expect("station row activation");
                    usize::from(ironsmith::compute_legal_actions(g, A).unwrap().contains(
                        &ironsmith::LegalAction::ActivateAbility {
                            source: obj,
                            ability_index: index,
                        },
                    ))
                }
                "trigger" => {
                    use ironsmith::events::{
                        BeginningOfCombatEvent, DamageEvent, DamageTarget, EventCause,
                    };
                    let event = if c.name == "D-7 Battle Cruiser" {
                        ironsmith::TriggerEvent::new_with_provenance(
                            BeginningOfCombatEvent::new(A),
                            Default::default(),
                        )
                    } else {
                        ironsmith::TriggerEvent::new_with_provenance(
                            DamageEvent::with_cause(
                                obj,
                                DamageTarget::Player(B),
                                2,
                                true,
                                EventCause::combat_damage(obj),
                            ),
                            Default::default(),
                        )
                    };
                    ironsmith::check_triggers(g, &event)
                        .into_iter()
                        .filter(|t| t.source == obj)
                        .count()
                }
                _ => panic!("unrecognized station ability"),
            }
        };
        adjust(&mut g, obj, CounterType::Charge, threshold - 1);
        let before = read(&g);
        if matches!(step[1], "fly" | "fleet" | "active" | "trigger") {
            assert_eq!(before, 0);
        }
        for n in [threshold, threshold + 1, threshold - 1] {
            adjust(&mut g, obj, CounterType::Charge, n);
            let gain = if n < threshold {
                0
            } else if step[1] == "boost" {
                3
            } else {
                1
            };
            assert_eq!(
                read(&g),
                before + gain,
                "{} {} at {n} counters",
                c.name,
                step[1]
            );
            check(&g, theirs, 1, 2);
            assert!(!g.object_has_ability(theirs, &StaticAbility::flying()));
        }
    }
}

fn cast(g: &mut GameState, d: &CardDefinition, target: ObjectId) {
    // Give cantrips a card to draw.
    g.create_object_from_definition(d, A, Zone::Library);
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    let mut e = StackEntry::new(id, A);
    e.targets = vec![Target::Object(target)];
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn switch(c: &Case, mode: &str, which: &str, index: Option<&str>) {
    let mut g = game();
    let source = if which == "spell" {
        None
    } else {
        Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield))
    };
    let obj = if which == "self" {
        source.unwrap()
    } else {
        creature(&mut g, "Subject", 1, 2)
    };
    set(&mut g, obj, 1, 2);
    let change = |g: &mut GameState| {
        if let Some(source) = source {
            let a = c
                .def
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a),
                    _ => None,
                })
                .nth(index.unwrap().parse().unwrap())
                .unwrap();
            let mut ctx = EffectContext::new_default(source, A);
            if which == "target" {
                ctx = ctx.with_targets(vec![ResolvedTarget::Object(obj)]);
            }
            for effect in a.effects.flattened_default_effects() {
                execute_effect(g, effect, &mut ctx).unwrap();
            }
        } else {
            cast(g, &c.def, obj);
        }
    };
    check(&g, obj, 1, 2);
    let mut q = TriggerQueue::new();
    if mode == "lethal" {
        g.mark_damage(obj, 1);
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        assert!(g.battlefield.contains(&obj));
    }
    change(&mut g);
    check(&g, obj, 2, 1);
    match mode {
        "twice" => {
            change(&mut g);
            check(&g, obj, 1, 2);
        }
        "last" => {
            apply(
                &mut g,
                obj,
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 0,
                },
            );
            check(&g, obj, 2, 3);
        }
        "lethal" => {
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&obj));
        }
        _ => unreachable!(),
    }
}

pub(super) fn run(c: &Case) {
    let args: Vec<_> = c.scenario.split(':').collect();
    match args.as_slice() {
        [key @ ("level" | "teacher"), mode, nums @ ..] => levels(c, key, mode, nums),
        ["station", steps @ ..] => station(c, steps),
        ["switch", mode, which, ..] => switch(c, mode, which, args.get(3).copied()),
        ["living", p, t] => {
            for active in [A, B] {
                let mut g = game();
                g.turn.active_player = active;
                let x = g.create_object_from_definition(&c.faces[1], A, Zone::Battlefield);
                assert_eq!(g.current_is_creature(x), active == A);
                if active == A {
                    check(&g, x, p.parse().unwrap(), t.parse().unwrap());
                }
            }
        }
        ["anthem"] => {
            let mut g = game();
            let ally = creature(&mut g, "Nonleveler", 2, 3);
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for (n, p) in [(0, 2), (1, 4), (8, 4), (0, 2)] {
                adjust(&mut g, ally, CounterType::Level, n);
                check(&g, ally, p, p + 1);
            }
            g.move_object_by_effect(src, Zone::Exile).unwrap();
            adjust(&mut g, ally, CounterType::Level, 1);
            check(&g, ally, 2, 3);
        }
        ["spell", mode, p, t] => {
            let mut g = game();
            let obj = creature(&mut g, "Recipient", 2, 3);
            let other = creature(&mut g, "Bystander", 2, 3);
            set(&mut g, obj, 9, 10);
            apply(
                &mut g,
                obj,
                Modification::AddAbility(StaticAbility::haste()),
            );
            apply(
                &mut g,
                obj,
                Modification::ModifyPowerToughness {
                    power: 3,
                    toughness: 1,
                },
            );
            adjust(&mut g, obj, CounterType::PlusOnePlusOne, 2);
            check(&g, obj, 14, 13);
            cast(&mut g, &c.def, obj);
            check(&g, other, 2, 3);
            let (p, t) = (p.parse::<i32>().unwrap(), t.parse::<i32>().unwrap());
            check(&g, obj, p + 5, t + 3);
            if *mode == "gain" {
                assert!(!g.object_has_ability(obj, &StaticAbility::haste()));
                apply(
                    &mut g,
                    obj,
                    Modification::AddAbility(StaticAbility::haste()),
                );
                assert!(g.object_has_ability(obj, &StaticAbility::haste()));
            }
            apply(&mut g, obj, Modification::SwitchPowerToughness);
            check(&g, obj, t + 3, p + 5);
            set(&mut g, obj, 7, 8);
            check(&g, obj, 11, 12);
        }
        _ => panic!("unknown scenario {}", c.scenario),
    }
}
