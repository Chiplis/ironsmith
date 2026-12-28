//! Compare event and activation eligibility with and without the named permanent.
use super::*;
use ironsmith::{
    Ability,
    CardType::*,
    ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    PlayerFilter, StackEntry, StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until,
    compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    cost::TotalCost,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    effects::TurnFaceUpEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};
fn named(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let movement = ironsmith::effects::MoveToZoneEffect::new(
        ChooseSpec::SpecificObject(x),
        Zone::Battlefield,
        false,
    );
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![Effect::new(movement)]));
    resolve(g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn count(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn observer(g: &mut GameState, t: Trigger) -> ObjectId {
    put(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![Enchantment])
            .with_trigger(t, vec![Effect::gain_life(2)])
            .build(),
    )
}
fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn body(p: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .power_toughness(PowerToughness::fixed(p, 3))
}
fn flip_up(g: &mut GameState, x: ObjectId) {
    assert!(g.set_face_down(x));
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::new(TurnFaceUpEffect::new(ChooseSpec::Source))],
    ));
    resolve(g);
    assert!(!g.is_face_down(x));
}
fn entry(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        if active {
            put(&mut g, &c.def);
        }
        // The entry replacement applies once, regardless of the number of triggers.
        if matches!(c.id, 2524 | 16372 | 19430 | 70315) {
            let d = body(3)
                .supertypes(vec![Supertype::Legendary])
                .subtypes(vec![Subtype::Elemental])
                .with_ability(Ability::static_ability(
                    StaticAbility::choose_power_toughness_as_enters_or_turns_face_up(
                        vec![(1, 4), (2, 3)],
                        "Choose stats".into(),
                    ),
                ))
                .build();
            let x = put(&mut g, &d);
            flip_up(&mut g, x);
            assert_eq!(g.current_power(x), Some(1));
            assert_eq!(g.current_toughness(x), Some(4));
        }
        let d = body(1)
            .supertypes(vec![Supertype::Legendary])
            .subtypes(vec![Subtype::Bird, Subtype::Wizard, Subtype::Elemental])
            .with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(CounterType::PlusOnePlusOne, 1),
            ))
            .with_ability(Ability::static_ability(
                StaticAbility::enters_tapped_ability(),
            ))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(1)],
            )
            .build();
        let x = enter(&mut g, &d);
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
        assert!(g.is_tapped(x));
        let n = if !active {
            1
        } else if matches!(c.id, 31893 | 31901 | 31902 | 69219) {
            0
        } else {
            2
        };
        assert_eq!(
            count(&drain(&mut g), x),
            n,
            "independent ETB trigger, active={active}"
        );
    }
}
fn suppress(c: &Case) {
    for active in [false, true] {
        for creature in [false, true] {
            let mut g = game();
            let watch = observer(
                &mut g,
                Trigger::enters_battlefield(
                    if c.id == 31906 {
                        ObjectFilter::permanent()
                    } else {
                        ObjectFilter::artifact()
                    },
                    None,
                ),
            );
            if active {
                if c.id == 68876 {
                    let guard = observer(
                        &mut g,
                        Trigger::enters_battlefield(ObjectFilter::creature(), None),
                    );
                    enter(&mut g, &c.def);
                    assert_eq!(count(&drain(&mut g), guard), 0);
                } else {
                    put(&mut g, &c.def);
                }
            }
            let b = if creature {
                body(2)
            } else {
                CardDefinitionBuilder::new(CardId::new(), "Other").card_types(vec![Artifact])
            };
            let d = b
                .with_ability(Ability::static_ability(
                    StaticAbility::enters_tapped_ability(),
                ))
                .with_trigger(
                    Trigger::this_enters_battlefield(),
                    vec![Effect::gain_life(1)],
                )
                .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(1)])
                .build();
            let x = enter(&mut g, &d);
            assert!(g.is_tapped(x));
            let n = usize::from(!(active && creature));
            let q = drain(&mut g);
            assert_eq!(
                (count(&q, x), count(&q, watch)),
                (n, n),
                "active={active}, creature={creature}"
            );
            if c.id == 31897 && creature {
                let w = observer(&mut g, Trigger::dies(ObjectFilter::creature()));
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                let q = drain(&mut g);
                assert_eq!(count(&q, w), n);
                assert_eq!(q.entries.len(), 2 * n);
            }
        }
    }
}
fn animate(c: &Case) {
    for animate in [false, true] {
        let mut g = game();
        put(&mut g, &c.def);
        let (n, t) = match c.id {
            17931 => ("Opalescence", Enchantment),
            2200 => ("Ashaya, Soul of the Wild", Creature),
            _ => ("March of the Machines", Artifact),
        };
        if animate {
            put(&mut g, &named(n));
        }
        let w = observer(
            &mut g,
            Trigger::enters_battlefield(ObjectFilter::permanent(), None),
        );
        let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .mana_cost(ManaCost::from_generic(3))
            .card_types(vec![t])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let x = enter(&mut g, &d);
        g.refresh_continuous_state().unwrap();
        let land = c.id == 2200;
        assert_eq!(
            g.current_card_types(x)
                .unwrap()
                .contains(&if land { Land } else { Creature }),
            animate
        );
        assert_eq!(
            count(&drain(&mut g), w),
            if !animate {
                1
            } else if land {
                2
            } else {
                0
            }
        );
    }
}
fn death(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        if active {
            put(&mut g, &c.def);
        }
        let d = body(3).build();
        let x = if c.id == 31898 {
            let x = put(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![Land])
                    .power_toughness(PowerToughness::fixed(2, 3))
                    .build(),
            );
            modify(&mut g, x, Modification::AddCardTypes(vec![Creature]));
            assert!(g.current_is_creature(x));
            x
        } else {
            put(&mut g, &d)
        };
        let death = observer(
            &mut g,
            Trigger::dies(if c.id == 31900 {
                ObjectFilter::artifact()
            } else {
                ObjectFilter::creature()
            }),
        );
        let leaves = observer(
            &mut g,
            Trigger::leaves_battlefield(ObjectFilter::creature()),
        );
        let sac = observer(
            &mut g,
            Trigger::player_sacrifices(PlayerFilter::You, ObjectFilter::creature()),
        );
        let mut exile = g.clone();
        exile.move_object_by_effect(x, Zone::Exile).unwrap();
        let q = drain(&mut exile);
        assert_eq!(
            (count(&q, death), count(&q, leaves), count(&q, sac)),
            (0, 1, 0)
        );
        g.push_to_stack(StackEntry::ability(x, A, vec![Effect::sacrifice_source()]));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        let q = drain(&mut g);
        assert_eq!(count(&q, sac), 1, "sacrifice trigger");
        let n = if !active {
            1
        } else if matches!(c.id, 18603 | 66279) {
            2
        } else {
            0
        };
        assert_eq!(count(&q, death), n, "death trigger");
        if c.id == 31896 {
            assert_eq!(count(&q, leaves), n, "leaves trigger");
        }
    }
}
fn change(c: &Case) {
    for initial in [false, true] {
        let mut g = game();
        put(&mut g, &c.def);
        let mut d = body(if initial { 2 } else { 3 });
        if initial {
            d = d.supertypes(vec![Supertype::Legendary]);
        } else {
            d = d.color_indicator(ColorSet::BLUE);
        }
        let flip = c.scenario == "flip";
        let d = d
            .with_trigger(
                if flip {
                    Trigger::this_is_turned_face_up()
                } else {
                    Trigger::this_enters_battlefield()
                },
                vec![Effect::gain_life(1)],
            )
            .build();
        let (x, mut q) = if flip {
            let x = put(&mut g, &d);
            flip_up(&mut g, x);
            let q = drain(&mut g);
            (x, q)
        } else {
            let x = enter(&mut g, &d);
            (x, drain(&mut g))
        };
        q.entries.retain(|e| e.source == x);
        let n = 1 + usize::from(initial);
        assert_eq!(q.entries.len(), n);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if !flip {
            let m = match c.id {
                2529 if initial => Modification::RemoveSupertypes(vec![Supertype::Legendary]),
                2529 => Modification::AddSupertypes(vec![Supertype::Legendary]),
                16379 => Modification::ModifyPowerToughness {
                    power: if initial { 1 } else { -1 },
                    toughness: 0,
                },
                19438 => Modification::SetColors(if initial {
                    ColorSet::BLUE
                } else {
                    ColorSet::COLORLESS
                }),
                _ => unreachable!(),
            };
            modify(&mut g, x, m);
            match c.id {
                2529 => assert_eq!(
                    g.current_supertypes(x)
                        .unwrap()
                        .contains(&Supertype::Legendary),
                    !initial
                ),
                16379 => assert_eq!(g.current_power(x), Some(if initial { 3 } else { 2 })),
                _ => assert_eq!(g.current_colors(x) == Some(ColorSet::COLORLESS), !initial),
            }
        }
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g);
        }
        assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
    }
}
fn throne(c: &Case) {
    struct Pick(usize);
    impl DecisionMaker for Pick {
        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            let t = Target::Player(if self.0 % 2 == 0 { A } else { B });
            self.0 += 1;
            assert!(ctx.requirements[0].legal_targets.contains(&t));
            vec![t]
        }
    }
    struct No;
    impl DecisionMaker for No {}
    for n in 0..=3 {
        let mut g = game();
        for _ in 0..n {
            let src = put(&mut g, &c.def);
            g.set_chosen_creature_type(src, Subtype::Wizard);
        }
        let d = body(2)
            .subtypes(vec![Subtype::Wizard])
            .with_targeted_etb(
                ChooseSpec::target_player(),
                vec![
                    Effect::gain_life_target(1),
                    Effect::may(vec![Effect::gain_life(3)]),
                ],
            )
            .build();
        let x = enter(&mut g, &d);
        let mut q = drain(&mut g);
        q.entries.retain(|e| e.source == x);
        assert_eq!(q.entries.len(), n + 1);
        let mut dm = Pick(0);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), n + 1);
        let a = g
            .stack
            .iter()
            .filter(|e| e.targets == vec![Target::Player(A)])
            .count();
        let b = g
            .stack
            .iter()
            .filter(|e| e.targets == vec![Target::Player(B)])
            .count();
        assert_eq!((a, b), (1 + n / 2, (n + 1) / 2));
        resolve(&mut g);
        for _ in 0..n {
            resolve_stack_entry_with(&mut g, &mut No)
                .unwrap()
                .expect_complete();
        }
        assert_eq!(g.player(A).unwrap().life, 23 + a as i32);
        assert_eq!(g.player(B).unwrap().life, 20 + b as i32);
    }
}
fn options(g: &GameState, x: ObjectId) -> (bool, bool) {
    let list = compute_legal_actions(g, A).unwrap();
    (
        list.iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)),
        list.iter()
            .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x)),
    )
}
fn lock(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let by_name = matches!(c.id, 48941 | 49224 | 49227 | 49228 | 60811 | 73640);
        let src = if active {
            let id = g.create_object_from_definition(
                &c.def,
                if c.id == 39096 { B } else { A },
                Zone::Battlefield,
            );
            if by_name {
                g.set_chosen_named_option(id, "Witness".into());
            }
            Some(id)
        } else {
            None
        };
        let d = body(2)
            .with_activated(TotalCost::free(), vec![Effect::gain_life(1)])
            .with_ability(Ability::mana(
                TotalCost::from_costs(vec![Cost::tap()]),
                vec![ManaSymbol::Green],
            ))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(2)],
            )
            .flying()
            .build();
        let x = enter(&mut g, &d);
        g.remove_summoning_sickness(x);
        let mut q = drain(&mut g);
        assert_eq!(count(&q, x), 1);
        q.entries.retain(|e| e.source == x);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 22);
        assert!(g.object_has_ability(x, &StaticAbility::flying()));
        let mana = matches!(c.id, 49224 | 49227 | 49228 | 60811 | 64230);
        assert_eq!(
            options(&g, x),
            (!active, !active || mana),
            "active={active}"
        );
        if let Some(id) = src {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(options(&g, x), (true, true), "restriction removed");
        }
    }
}
fn zone(c: &Case) {
    let by_name = matches!(c.id, 48942 | 49225 | 60813);
    for zone in [Zone::Hand, Zone::Graveyard] {
        let artifact = matches!(c.id, 36068 | 45902);
        let n = if !artifact {
            "Viscera Dragger"
        } else if zone == Zone::Hand {
            "Glassdust Hulk"
        } else {
            "Scrapwork Mutt"
        };
        let d = named(n);
        let mut g = game();
        let x = g.create_object_from_definition(&d, A, zone);
        super::myriad::fund(
            &mut g,
            if artifact {
                if zone == Zone::Hand { "w" } else { "1r" }
            } else {
                "2b"
            },
        );
        assert!(options(&g, x).0, "unrestricted {zone:?} {n}");
        let s = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        if by_name {
            g.set_chosen_named_option(s, n.to_string());
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(options(&g, x).0, !by_name, "restricted {zone:?} {n}");
        if !by_name {
            let probe = body(2)
                .with_activated(TotalCost::free(), vec![Effect::gain_life(1)])
                .with_trigger(
                    Trigger::this_enters_battlefield(),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let t = enter(&mut g, &probe);
            assert_eq!(count(&drain(&mut g), t), 1);
            assert!(!options(&g, t).0, "battlefield restriction");
        }
    }
}
fn animate_lock(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    let x = put(&mut g, &named("Mutavault"));
    g.remove_summoning_sickness(x);
    super::myriad::fund(&mut g, "2");
    assert_eq!(options(&g, x), (true, true));
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .unwrap();
    super::myriad::act(&mut g, A, a, &mut First).unwrap();
    resolve(&mut g);
    g.refresh_continuous_state().unwrap();
    assert!(g.current_is_creature(x));
    assert_eq!(options(&g, x), (false, false));
    g.move_object_by_effect(s, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(options(&g, x), (true, true));
}
fn sac_lock(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Device")
        .card_types(vec![Artifact])
        .with_activated(
            TotalCost::from_cost(Cost::sacrifice(ObjectFilter::creature())),
            vec![Effect::gain_life(1)],
        )
        .build();
    let x = put(&mut g, &d);
    assert!(!options(&g, x).0);
    let s = put(&mut g, &c.def);
    g.refresh_continuous_state().unwrap();
    assert!(g.current_is_creature(s));
    assert!(!options(&g, x).0);
    g.move_object_by_effect(s, Zone::Exile).unwrap();
    creature(&mut g, "Other", 2, 2);
    g.refresh_continuous_state().unwrap();
    assert!(options(&g, x).0);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entry" => entry(c),
        "suppress" => suppress(c),
        "animate" => animate(c),
        "death" => death(c),
        "flip" | "change" => change(c),
        "throne" => throne(c),
        "lock" => lock(c),
        "zone" => zone(c),
        "animate_lock" => animate_lock(c),
        "sac_lock" => sac_lock(c),
        _ => panic!(),
    }
}
