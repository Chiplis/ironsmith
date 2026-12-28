//! Test conditional abilities before their event, after announcement and at resolution.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AttackTarget, AttackerDeclaration, ColorSet, CombatState, Comparison, Effect, LegalAction,
    ObjectFilter, StackEntry, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations, apply_state_based_actions, check_triggers,
    combat_state::declare_blockers,
    decision::SelectFirstDecisionMaker as First,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn piece(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Marker").card_types(vec![t]);
    if t == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    g.create_object_from_definition(&b.build(), p, z)
}
fn sample(g: &mut GameState, p: PlayerId, z: Zone, name: &str) -> ObjectId {
    let route = name.to_lowercase().replace(' ', "-");
    let d = subject(&json!({"route":route,"faces":[name]}));
    g.create_object_from_definition(&d[0], p, z)
}
fn fill(g: &mut GameState, z: Zone, n: usize) {
    for _ in 0..n {
        piece(g, A, z, CardType::Creature);
    }
}
fn start(c: &Case, z: Zone) -> (GameState, ObjectId) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let x = g.create_object_from_definition(&c.def, A, z);
    (g, x)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn put(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, yes: bool) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), usize::from(yes), "wrong trigger count");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), usize::from(yes), "wrong stack size");
}
fn step(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn hit(g: &GameState, x: ObjectId) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(B),
            1,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn gone(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
}
fn enter(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, BF).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn entry(c: &Case) {
    for tenth in [false, true] {
        let mut g = game();
        let (power, key) = match c.id {
            19022 => (5, None),
            51435 => (0, Some(K::Vigilance)),
            59866 => (0, Some(K::Flying)),
            60130 => (0, Some(K::Hexproof)),
            60526 | 61726 | 65996 => (3, None),
            62992 => (0, Some(K::DoubleStrike)),
            _ => unreachable!(),
        };
        let filter = if let Some(k) = key {
            ObjectFilter::creature().with_static_ability(k)
        } else {
            ObjectFilter::creature().with_power(Comparison::Equal(power))
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::enters_battlefield(filter, None),
                vec![Effect::gain_life(1)],
            )
            .build();
        let w = g.create_object_from_definition(&d, A, BF);
        let x = if matches!(c.id, 51435 | 65996) {
            let s = g.create_object_from_definition(&c.def, A, BF);
            let sub = if c.id == 51435 {
                Subtype::Elf
            } else {
                Subtype::Saproling
            };
            if c.id == 51435 {
                g.set_chosen_creature_type(s, sub);
            }
            let d = CardDefinitionBuilder::new(CardId::new(), "Incoming")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![sub])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            g.create_object_from_definition(&d, A, Hand)
        } else {
            g.create_object_from_definition(&c.def, A, Hand)
        };
        let n = 8 + usize::from(tenth) - g.battlefield.len();
        fill(&mut g, BF, n);
        g.refresh_continuous_state().unwrap();
        assert!(!g.has_citys_blessing(A));
        let y = enter(&mut g, x);
        let q = pending(&mut g);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.has_citys_blessing(A), tenth);
        if let Some(k) = key {
            assert_eq!(g.current_has_static_ability_id(y, k), tenth);
        } else {
            assert_eq!(g.current_power(y) == Some(power), tenth);
        }
        put(&mut g, q, w, tenth);
    }
}
fn blocked(c: &Case) {
    let (mut g, s) = start(c, BF);
    let b = piece(&mut g, B, BF, CardType::Creature);
    let grave = matches!(c.id, 10530 | 45337);
    if grave {
        fill(&mut g, GY, 6);
    }
    let _ = attack(&mut g, &[s]);
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    declare_blockers(&g, &mut combat, vec![(b, s)]).unwrap();
    g.combat = Some(combat);
    if grave {
        fill(&mut g, GY, 1);
    } else {
        g.grant_citys_blessing(A);
    }
    g.refresh_continuous_state().unwrap();
    assert!(!ironsmith::can_block(
        g.object(s).unwrap(),
        g.object(b).unwrap(),
        &g
    ));
    apply_state_based_actions(&mut g).unwrap();
    assert_eq!(g.combat.as_ref().unwrap().blockers.get(&s), Some(&vec![b]));
}
fn ascend(c: &Case) {
    for timing in 0..3 {
        let (mut g, s) = start(c, BF);
        for p in [A, B] {
            piece(&mut g, p, Library, CardType::Creature);
        }
        if timing == 2 {
            g.grant_citys_blessing(A);
        }
        let q = match c.id {
            15748 => hit(&g, s),
            53409 => attack(&mut g, &[s]),
            41335 => {
                let y = creature(&mut g, "Departing", 1, 1);
                g.move_object_by_effect(y, GY).unwrap();
                pending(&mut g)
            }
            _ => step(&mut g, false),
        };
        let yes = timing == 2 || c.id == 37725;
        put(&mut g, q, s, yes);
        if timing == 1 {
            g.grant_citys_blessing(A);
        }
        if yes {
            resolve(&mut g);
        }
        match c.id {
            53409 | 41335 => assert_eq!(g.counter_count(s, PLUS), u32::from(yes)),
            37725 => {
                assert_eq!(hand(&g, A), 1);
                assert_eq!(hand(&g, B), usize::from(timing == 0));
            }
            _ => assert_eq!(hand(&g, A), usize::from(yes)),
        }
    }
}
fn tokens(c: &Case) {
    for n in [8usize, 9] {
        let (mut g, s) = start(c, BF);
        fill(&mut g, BF, n - 1);
        g.refresh_continuous_state().unwrap();
        assert!(!g.has_citys_blessing(A));
        if c.id == 46341 {
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(1)]));
            resolve(&mut g);
            let _ = pending(&mut g);
            let q = step(&mut g, true);
            put(&mut g, q, s, true);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), if n == 9 { 11 } else { 9 });
        } else {
            let q = attack(&mut g, &[s]);
            put(&mut g, q, s, true);
            fund(&mut g, "1r");
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), n + 1);
            g.combat = None;
            let mut q = step(&mut g, true);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            if c.id == 68617 && n == 8 {
                g.grant_citys_blessing(A);
            }
            resolve(&mut g);
            assert_eq!(
                g.battlefield.len(),
                n + usize::from(n == 9 || c.id == 68617)
            );
        }
        assert_eq!(g.has_citys_blessing(A), n == 9 || c.id == 68617);
    }
}
fn types(g: &mut GameState) {
    for ty in [CardType::Creature, CardType::Artifact, CardType::Land] {
        piece(g, A, GY, ty);
    }
}
fn delirium(c: &Case) {
    for mode in 0..4 {
        let (mut g, s) = start(c, BF);
        let victim = piece(&mut g, B, BF, CardType::Creature);
        let z = if c.id == 37075 { Hand } else { GY };
        if matches!(c.id, 37075 | 66199) {
            fill(&mut g, z, 6);
        } else {
            types(&mut g);
        }
        let fourth = piece(
            &mut g,
            A,
            z,
            if mode == 0 && c.id != 37075 && c.id != 66199 {
                CardType::Land
            } else {
                CardType::Enchantment
            },
        );
        if mode == 0 && matches!(c.id, 37075 | 66199) {
            gone(&mut g, fourth);
        }
        let q = match c.id {
            2260 | 37075 => hit(&g, s),
            4431 => step(&mut g, true),
            _ => attack(&mut g, &[s]),
        };
        put(&mut g, q, s, mode != 0);
        if mode == 1 || mode == 2 {
            gone(&mut g, fourth);
        }
        if mode == 0 || mode == 2 {
            piece(&mut g, A, z, CardType::Instant);
        }
        if mode != 0 {
            resolve(&mut g);
        }
        let ok = mode >= 2;
        match c.id {
            2260 => assert_eq!(!g.battlefield.contains(&victim), ok),
            4431 => assert_eq!(
                g.current_name(s).as_deref(),
                Some(c.faces[usize::from(ok)].card.name.as_str())
            ),
            37075 => assert_eq!(g.player(A).unwrap().life, if ok { 27 } else { 20 }),
            32920 => assert_eq!(g.battlefield.len(), 2 + usize::from(ok)),
            66199 => assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                if mode == 0 { 7 } else { 6 }
            ),
            _ => unreachable!(),
        }
    }
}
fn activate(c: &Case) {
    let (mut g, s) = start(c, BF);
    types(&mut g);
    creature(&mut g, "Cost", 2, 2);
    fund(
        &mut g,
        match c.id {
            36818 => "2b",
            62272 => "1b",
            _ => "",
        },
    );
    let action = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
    };
    assert!(action(&g).is_none());
    let x = piece(&mut g, A, GY, CardType::Enchantment);
    let a = action(&g).unwrap();
    let p = g.current_power(s).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    gone(&mut g, x);
    resolve(&mut g);
    if c.id == 36818 {
        assert_eq!(
            g.current_name(s).as_deref(),
            Some(c.faces[1].card.name.as_str())
        );
    } else {
        assert_eq!(
            g.current_power(s),
            Some(p + if c.id == 52493 { 2 } else { 1 })
        );
    }
}
fn instead(c: &Case) {
    for mode in 0..3 {
        let (mut g, s) = start(c, Zone::Stack);
        let sand = c.id == 64637;
        let kill = c.id == 68859;
        if sand {
            fill(&mut g, GY, 6);
        } else {
            types(&mut g);
        }
        let x = if kill || sand {
            piece(&mut g, B, BF, CardType::Creature)
        } else if c.id == 69597 {
            sample(&mut g, A, Library, "Glacial Fortress")
        } else {
            piece(&mut g, A, Library, CardType::Creature)
        };
        let key = g.object(x).unwrap().stable_id;
        if kill {
            let walker = piece(&mut g, B, BF, CardType::Planeswalker);
            g.add_counters(walker, CounterType::Loyalty, 4).unwrap();
        }
        let before = (mode == 1).then(|| piece(&mut g, A, GY, CardType::Enchantment));
        let mut e = StackEntry::new(s, A);
        if kill {
            e = e.with_targets(vec![Target::Player(B)]);
        }
        g.push_to_stack(e);
        if let Some(y) = before {
            gone(&mut g, y);
        }
        if mode == 2 {
            piece(&mut g, A, GY, CardType::Enchantment);
        }
        resolve(&mut g);
        if sand {
            assert_eq!(g.damage_on(x), if mode == 2 { 5 } else { 0 });
        } else if kill {
            assert_eq!(
                g.player(B).unwrap().graveyard.len(),
                1 + usize::from(mode == 2)
            );
        } else {
            assert_eq!(hand(&g, A), usize::from(mode == 2));
            let y = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(y).unwrap().zone,
                if mode == 2 { Hand } else { Library }
            );
        }
    }
}
fn hybrid(c: &Case) {
    for other in [None, Some(CardType::Creature), Some(CardType::Planeswalker)] {
        let (mut g, s) = start(c, Zone::Stack);
        types(&mut g);
        piece(&mut g, A, GY, CardType::Enchantment);
        let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
            .card_types(vec![CardType::Creature, CardType::Planeswalker])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let y = g.create_object_from_definition(&d, B, BF);
        g.add_counters(y, CounterType::Loyalty, 3).unwrap();
        if let Some(t) = other {
            let x = piece(&mut g, B, BF, t);
            if t == CardType::Planeswalker {
                g.add_counters(x, CounterType::Loyalty, 3).unwrap();
            }
        }
        g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(B)]));
        resolve(&mut g);
        assert_eq!(
            g.player(B).unwrap().graveyard.len(),
            1 + usize::from(other.is_some()),
            "double-typed permanent plus {other:?}"
        );
    }
}
fn upkeep(c: &Case) {
    if c.id == 15142 || c.id == 42362 {
        for n in [0, 2, 7] {
            let (mut g, s) = start(c, BF);
            fill(&mut g, Library, 9);
            if c.id == 42362 {
                fill(&mut g, Hand, n);
            }
            let q = step(&mut g, false);
            put(&mut g, q, s, true);
            if c.id == 15142 {
                fill(&mut g, Hand, n);
                resolve(&mut g);
                assert_eq!(hand(&g, A), 7);
            }
        }
        return;
    }
    for color in if c.id == 7245 {
        vec![ColorSet::BLACK, ColorSet::GREEN]
    } else {
        vec![ColorSet::BLUE]
    } {
        for mode in 0..3 {
            let (mut g, s) = start(c, BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Color")
                .card_types(vec![CardType::Enchantment])
                .color_indicator(color)
                .build();
            let x = g.create_object_from_definition(&d, A, BF);
            if mode == 0 {
                gone(&mut g, x);
            }
            let q = step(&mut g, false);
            put(&mut g, q, s, mode != 0);
            if mode == 1 {
                gone(&mut g, x);
            }
            let n = g.battlefield.len();
            if mode != 0 {
                resolve(&mut g);
            }
            if c.id == 7245 {
                assert_eq!(g.counter_count(s, PLUS), u32::from(mode == 2));
            } else {
                assert_eq!(g.battlefield.len(), n + usize::from(mode == 2));
            }
        }
    }
}
fn lands(c: &Case) {
    for mode in 0..3 {
        let (mut g, s) = start(c, if c.id == 37221 { Hand } else { BF });
        let search = matches!(c.id, 37221 | 37960);
        let name = if c.id == 54683 { "Forest" } else { "Mountain" };
        let y = creature(&mut g, "Marker", 1, 2);
        let (s, q, loss) = if search {
            let x = sample(&mut g, B, BF, "Mountain");
            sample(&mut g, A, Library, "Plains");
            if mode == 0 {
                gone(&mut g, x);
            }
            if c.id == 37221 {
                let s = enter(&mut g, s);
                (s, pending(&mut g), x)
            } else {
                (s, step(&mut g, false), x)
            }
        } else {
            let x = sample(&mut g, A, BF, name);
            for _ in 0..if mode == 0 { 3 } else { 4 } {
                sample(&mut g, A, BF, name);
            }
            let next = sample(&mut g, A, Hand, name);
            enter(&mut g, next);
            (s, pending(&mut g), x)
        };
        put(&mut g, q, s, mode != 0);
        if mode == 1 {
            gone(&mut g, loss);
        }
        let n = g.battlefield.len();
        if mode != 0 {
            resolve(&mut g);
        }
        match c.id {
            37221 => assert_eq!(g.battlefield.len(), n + usize::from(mode == 2)),
            37960 => assert_eq!(hand(&g, A), usize::from(mode == 2)),
            54683 => assert_eq!(g.current_power(y), Some(if mode == 2 { 4 } else { 1 })),
            71955 => assert_eq!(
                g.player(A).unwrap().life + g.player(B).unwrap().life - g.damage_on(y) as i32,
                if mode == 2 { 37 } else { 40 }
            ),
            _ => unreachable!(),
        }
    }
}
fn hedge(c: &Case) {
    let names = match c.id {
        18865 => ["Mountain", "Plains"],
        29449 => ["Plains", "Swamp"],
        29548 => ["Swamp", "Forest"],
        45703 => ["Island", "Mountain"],
        57524 => ["Forest", "Island"],
        _ => unreachable!(),
    };
    for name in names {
        for mode in 0..3 {
            let (mut g, s) = start(c, Hand);
            let x = sample(&mut g, A, BF, name);
            if mode != 0 {
                sample(&mut g, A, BF, name);
            }
            let y = piece(&mut g, A, BF, CardType::Creature);
            if c.id == 57524 {
                g.tap(y);
            }
            let artifact = piece(&mut g, A, BF, CardType::Artifact);
            let enchantment = piece(&mut g, A, BF, CardType::Enchantment);
            piece(&mut g, A, GY, CardType::Creature);
            for p in [A, B] {
                piece(&mut g, p, Hand, CardType::Creature);
            }
            let s = enter(&mut g, s);
            let q = pending(&mut g);
            put(&mut g, q, s, mode != 0);
            if mode == 1 {
                gone(&mut g, x);
            }
            let n = g.battlefield.len();
            let tapped = g.battlefield.iter().filter(|&&i| g.is_tapped(i)).count();
            if mode != 0 {
                resolve(&mut g);
            }
            let ok = mode == 2;
            match (c.id, name) {
                (18865, _) => assert_eq!(
                    !g.battlefield.contains(&if name == "Mountain" {
                        artifact
                    } else {
                        enchantment
                    }),
                    ok
                ),
                (29449, "Plains") => assert_eq!(g.battlefield.len(), n + usize::from(ok)),
                (29449, _) => assert_eq!(
                    g.counter_count(y, CounterType::MinusOneMinusOne)
                        + g.counter_count(s, CounterType::MinusOneMinusOne),
                    u32::from(ok)
                ),
                (29548, "Swamp") => assert_eq!(hand(&g, A) + hand(&g, B), 2 - usize::from(ok)),
                (29548, _) => assert_eq!(g.player(A).unwrap().library.len(), usize::from(ok)),
                (45703, "Island") => assert_eq!(
                    g.battlefield.iter().filter(|&&i| g.is_tapped(i)).count(),
                    tapped + if ok { 2 } else { 0 }
                ),
                (45703, _) => assert_eq!(
                    g.player(A).unwrap().life + g.player(B).unwrap().life,
                    if ok { 38 } else { 40 }
                ),
                (57524, "Forest") => {
                    assert_eq!(g.player(A).unwrap().life, if ok { 23 } else { 20 })
                }
                (57524, _) => assert_eq!(!g.battlefield.contains(&y), ok),
                _ => unreachable!(),
            }
        }
    }
}
fn conditional(c: &Case) {
    if c.id == 40215 {
        let (mut g, s) = start(c, BF);
        let y = g.create_object_from_definition(&c.def, A, BF);
        let mut q = attack(&mut g, &[s, y]);
        assert_eq!(q.entries.len(), 2);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), 3);
        resolve(&mut g);
        assert_eq!(g.battlefield.len(), 3);
        return;
    }
    for mode in 0..3 {
        let (mut g, s) = start(
            c,
            if matches!(c.id, 53830 | 57321) {
                Hand
            } else {
                BF
            },
        );
        let ok = mode == 2;
        let (s, q, x) = match c.id {
            53830 | 57321 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Color")
                    .card_types(vec![CardType::Enchantment])
                    .color_indicator(if c.id == 53830 {
                        ColorSet::GREEN
                    } else {
                        ColorSet::BLUE
                    })
                    .build();
                let neutral = piece(&mut g, A, BF, CardType::Artifact);
                let x = g.create_object_from_definition(&d, A, BF);
                piece(&mut g, A, Library, CardType::Creature);
                if mode == 0 {
                    gone(&mut g, x);
                }
                let s = enter(&mut g, s);
                let q = pending(&mut g);
                if c.id == 57321 && mode != 0 {
                    put(&mut g, q, s, true);
                    assert_eq!(
                        g.stack.last().unwrap().targets,
                        vec![Target::Object(neutral)]
                    );
                    if mode == 1 {
                        gone(&mut g, x);
                    }
                    resolve(&mut g);
                    assert_eq!(g.battlefield.contains(&neutral), !ok);
                    continue;
                }
                (s, q, x)
            }
            17786 | 30400 => {
                let x = creature(&mut g, "Host", if mode == 0 { 3 } else { 4 }, 5);
                let q = if c.id == 30400 {
                    attack(&mut g, &[s])
                } else {
                    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                    step(&mut g, true)
                };
                (s, q, x)
            }
            59061 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Incoming")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(if mode == 0 { 2 } else { 1 }, 1))
                    .build();
                // Resolve the incoming spell through normal entry so intervening-if
                // evaluation receives the completed destination snapshot.
                let h = g.create_object_from_definition(&d, A, Zone::Stack);
                let stable = g.object(h).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(h, A));
                resolve(&mut g);
                let x = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.battlefield.contains(&x));
                (s, pending(&mut g), x)
            }
            75690 => {
                if mode == 0 {
                    creature(&mut g, "Creature", 2, 2);
                }
                (s, step(&mut g, true), s)
            }
            _ => unreachable!(),
        };
        put(&mut g, q, s, mode != 0);
        if mode == 1 {
            match c.id {
                75690 => {
                    creature(&mut g, "Creature", 2, 2);
                }
                59061 => {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                17786 => {
                    g.add_counters(x, CounterType::MinusOneMinusOne, 1).unwrap();
                }

                _ => gone(&mut g, x),
            }
        }
        let n = g.battlefield.len();
        if mode != 0 {
            resolve(&mut g);
        }
        match c.id {
            53830 => assert_eq!(hand(&g, A), usize::from(ok)),
            57321 => assert_eq!(g.battlefield.len(), n - usize::from(ok)),
            17786 | 75690 => assert_eq!(!g.battlefield.contains(&s), ok),
            30400 => assert_eq!(g.current_power(s), Some(if ok { 3 } else { 2 })),
            59061 => assert_eq!(g.counter_count(x, PLUS), mode),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entry" => entry(c),
        "blocked" => blocked(c),
        "ascend" => ascend(c),
        "ocelot" | "summon" => tokens(c),
        "delirium" => delirium(c),
        "activate" => activate(c),
        "instead" => instead(c),
        "sacrifice" => hybrid(c),
        "upkeep" => upkeep(c),
        "land" => lands(c),
        "hedge" => hedge(c),
        "if" => conditional(c),
        "colors" => {
            let (mut g, s) = start(c, BF);
            fill(&mut g, GY, 6);
            assert_eq!(g.current_colors(s), Some(ColorSet::WHITE));
            let x = piece(&mut g, A, GY, CardType::Creature);
            assert_eq!(g.current_colors(s), Some(ColorSet::BLACK));
            gone(&mut g, x);
            assert_eq!(g.current_colors(s), Some(ColorSet::WHITE));
        }
        _ => unreachable!(),
    }
}
