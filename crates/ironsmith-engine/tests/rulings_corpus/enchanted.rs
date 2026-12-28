//! Compare current characteristics at each rules checkpoint.
use super::Case;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, ManaCost, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Supertype, Target,
    TriggerQueue, Until, apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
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
use CardType::{Artifact, Creature, Enchantment, Land};
use Subtype::*;
use Zone::Battlefield as BF;
fn aura(g: &mut GameState, c: &Case, x: ObjectId) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    attach(g, s, x);
    s
}
fn leave(g: &mut GameState, s: ObjectId) {
    g.move_object_by_effect(s, Zone::Graveyard).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn host(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Host")
        .card_types(vec![Creature])
        .subtypes(vec![Elf, Wizard])
        .color_indicator(ColorSet::RED)
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    g.create_object_from_definition(&d, p, BF)
}
fn actions(g: &mut GameState, p: PlayerId, s: ObjectId) -> Vec<LegalAction> {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        .collect()
}
fn activate(g: &mut GameState, p: PlayerId, s: ObjectId) {
    let mut a = actions(g, p, s);
    assert_eq!(a.len(), 1);
    super::myriad::act(g, p, a.remove(0), &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn authority(c: &Case) {
    let mut g = game();
    let k = c.id;
    let x = if matches!(k, 49661 | 24695) {
        real(&mut g, "Forest", B, BF)
    } else {
        host(&mut g, B)
    };
    g.remove_summoning_sickness(x);
    creature(&mut g, "Sacrifice", 1, 3);
    let s = aura(&mut g, c, x);
    let granted = c.scenario == "grant";
    let (who, other, source, unused) = if granted { (B, A, x, s) } else { (A, B, s, x) };
    if matches!(k, 59372 | 59407) {
        g.tap(x);
    }
    let (mana, amt) = match k {
        1202 | 1203 | 18328 | 62554 => (ManaSymbol::Blue, 6),
        9266 | 13213 | 59009 => (ManaSymbol::White, 5),
        43304 | 43761 | 49661 => (ManaSymbol::Black, 4),
        56756 => (ManaSymbol::Red, 1),
        12602 | 31268 | 39957 | 59372 | 59407 | 9022 => (ManaSymbol::Colorless, 7),
        _ => (ManaSymbol::Colorless, 0),
    };
    for p in [A, B] {
        if amt > 0 {
            g.player_mut(p).unwrap().mana_pool.add(mana, amt);
        }
    }
    assert_eq!(g.current_controller(s), Some(A));
    assert_eq!(g.current_controller(x), Some(B));
    assert!(actions(&mut g, other, source).is_empty());
    assert!(actions(&mut g, A, unused).is_empty() && actions(&mut g, B, unused).is_empty());
    if k == 31268 {
        // The granted activation has sorcery timing. Both players have seven
        // mana, so control and the turn window are independently observable.
        assert!(actions(&mut g, who, source).is_empty());
        g.turn.active_player = who;
        assert!(actions(&mut g, other, source).is_empty());
    }
    let a = actions(&mut g, who, source);
    assert_eq!(a.len(), if k == 57232 { 2 } else { 1 });
    if k == 6205 {
        let LegalAction::ActivateAbility { ability_index, .. } = a[0] else {
            unreachable!()
        };
        let first = g
            .current_abilities(s)
            .unwrap()
            .iter()
            .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .unwrap();
        assert_eq!(ability_index, first);
        g.set_current_controller(x, A).unwrap();
        assert_eq!(actions(&mut g, A, s).len(), 2);
    }
    if matches!(k, 1202 | 9266) {
        for z in [Zone::Hand, Zone::Graveyard, Zone::Exile] {
            let mut clone = g.clone();
            let id = clone.move_object_by_effect(s, z).unwrap();
            assert!(actions(&mut clone, A, id).is_empty());
        }
        activate(&mut g, A, s);
        let exile = g.move_object_by_effect(s, Zone::Exile).unwrap();
        resolve(&mut g);
        assert!(g.exile.contains(&exile));
    }
    if matches!(k, 49958 | 59372 | 59407 | 12602 | 56756) {
        activate(&mut g, B, x);
        resolve(&mut g);
        match k {
            49958 => {
                let token = *g.battlefield.last().unwrap();
                assert!(g.current_has_subtype(token, Warrior));
                assert_eq!(g.current_controller(token), Some(B));
            }
            59372 | 59407 => {
                assert!(!g.is_tapped(x));
                assert_eq!(
                    g.counter_count(x, CounterType::MinusOneMinusOne),
                    u32::from(k == 59407)
                );
            }
            12602 => {
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(B).unwrap().life, 22);
            }
            _ => assert_eq!(pt(&g, x), (5, 7)),
        }
    }
}
fn moving(c: &Case) {
    let k = c.id;
    for gone in [false, true] {
        let mut g = game();
        let x = host(&mut g, A);
        let y = host(&mut g, B);
        let s = aura(&mut g, c, x);
        match k {
            8492 => {
                assert_eq!(pt(&g, x), (4, 7));
                activate(&mut g, A, s);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(pt(&g, x), (3, 6));
                resolve(&mut g);
                assert_eq!(pt(&g, x), (6, 9));
                clear(&mut g);
                assert_eq!(pt(&g, x), (3, 6));
            }
            56755 => {
                super::myriad::fund(&mut g, "r");
                activate(&mut g, A, x);
                if gone {
                    leave(&mut g, s);
                } else {
                    attach(&mut g, s, y);
                }
                resolve(&mut g);
                assert_eq!(pt(&g, x), (4, 6));
                clear(&mut g);
                assert_eq!(pt(&g, x), (3, 6));
            }
            19858 => {
                g.remove_summoning_sickness(x);
                activate(&mut g, A, x);
                g.add_counters(x, PLUS, 2).unwrap();
                if gone {
                    leave(&mut g, x);
                }
                let before = g.battlefield.len();
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), before + 5);
            }
            69244 => {
                use_it(&mut g, s, false, 0, vec![]);
                if gone {
                    leave(&mut g, s);
                } else {
                    attach(&mut g, s, y);
                }
                assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
                assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 0);
            }
            _ => {
                let e = ability(&g, s, false, 0);
                g.push_to_stack(e);
                if gone {
                    leave(&mut g, s);
                } else {
                    attach(&mut g, s, y);
                }
                resolve(&mut g);
                if k == 58637 {
                    assert_eq!(
                        pt(&g, if gone { x } else { y }),
                        if gone { (4, 6) } else { (6, 8) }
                    );
                    assert_eq!(pt(&g, if gone { y } else { x }), (3, 6));
                } else {
                    assert_eq!(g.battlefield.contains(&x), !gone);
                    assert_eq!(g.battlefield.contains(&y), gone);
                    assert_eq!(g.exile.len(), 1);
                }
            }
        }
    }
}
fn entering(c: &Case) {
    let k = c.id;
    let mut g = game();
    let x = host(&mut g, A);
    let y = host(&mut g, B);
    if k == 6350 {
        g.tap(x);
    }
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let key = g.object(s).unwrap().stable_id;
    g.object_mut(s).unwrap().ensure_aura_cast_spell_effect();
    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
    resolve(&mut g);
    let s = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(
        g.object(s).unwrap().attached_to,
        Some(AttachmentTarget::Object(x))
    );
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    stack(&mut g, q, s, true);
    if k == 55570 {
        let a = real(&mut g, "Pacifism", A, BF);
        attach(&mut g, a, y);
        let b = real(&mut g, "Pacifism", B, BF);
        attach(&mut g, b, x);
        let l = real(&mut g, "Forest", A, BF);
        let z = real(&mut g, "Wild Growth", A, BF);
        attach(&mut g, z, l);
        for _ in 0..4 {
            real(&mut g, "Forest", A, Zone::Library);
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
    } else if matches!(k, 6349..=6351) {
        g.add_counters(x, PLUS, 2).unwrap();
        if k == 6349 {
            leave(&mut g, s);
            leave(&mut g, x);
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 15);
        if k != 6349 {
            assert!(g.is_tapped(x));
        }
    } else {
        leave(&mut g, s);
        let a = if k == 3928 {
            StaticAbility::first_strike()
        } else {
            StaticAbility::hexproof()
        };
        assert!(!g.object_has_ability(x, &a));
        resolve(&mut g);
        assert!(g.object_has_ability(x, &a));
        clear(&mut g);
        assert!(!g.object_has_ability(x, &a));
    }
}
fn stats(c: &Case) {
    let k = c.id;
    let mut g = game();
    let x = host(&mut g, A);
    if matches!(k, 1652 | 1768 | 4290) {
        let s = aura(&mut g, c, x);
        let bonus = match k {
            1652 => 1,
            4290 => 2,
            _ => 0,
        };
        assert_eq!(pt(&g, x), (3 + bonus, 6 + bonus));
        match k {
            1652 => {
                real(&mut g, "Ornithopter", B, BF);
                real(&mut g, "Ornithopter", A, BF);
                assert_eq!(pt(&g, x), (5, 8));
            }
            1768 => {
                host(&mut g, B);
                host(&mut g, A);
                creature(&mut g, "Other", 1, 3);
                assert_eq!(pt(&g, x), (7, 10));
            }
            _ => {
                let y = real(&mut g, "Pacifism", B, BF);
                attach(&mut g, y, x);
                assert_eq!(pt(&g, x), (7, 10));
            }
        }
        leave(&mut g, s);
        assert_eq!(pt(&g, x), (3, 6));
        return;
    }
    set(&mut g, x, 8, 9);
    pump(&mut g, x, 1, 2);
    g.add_counters(x, PLUS, 1).unwrap();
    change(&mut g, x, Modification::SwitchPowerToughness);
    if k == 14699 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
    } else {
        aura(&mut g, c, x);
    }
    let (p, t) = match k {
        14699 | 36529 => (3, 3),
        53580 => (0, 1),
        62497 => (0, 2),
        _ => (1, 1),
    };
    assert_eq!(pt(&g, x), (t + 3, p + 2));
    pump(&mut g, x, 1, 2);
    g.add_counters(x, PLUS, 1).unwrap();
    assert_eq!(pt(&g, x), (t + 6, p + 4));
}
fn colors(c: &Case) {
    let mut g = game();
    let k = c.id;
    let x = host(&mut g, A);
    let y = host(&mut g, A);
    let z = host(&mut g, B);
    let s = aura(&mut g, c, x);
    match k {
        20292 => {
            for o in [x, y, z] {
                assert_eq!(g.object_has_ability(o, &StaticAbility::haste()), o != z);
            }
            leave(&mut g, s);
            assert!(!g.object_has_ability(y, &StaticAbility::haste()));
        }
        3475 => {
            assert!(!g.object_has_ability(x, &StaticAbility::double_strike()));
            change(&mut g, x, Modification::AddCardTypes(vec![Enchantment]));
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
            clear(&mut g);
            assert!(!g.object_has_ability(x, &StaticAbility::double_strike()));
        }
        _ => {
            assert_eq!(pt(&g, x), (4, 7));
            assert!(!g.object_has_ability(x, &StaticAbility::lifelink()));
            change(
                &mut g,
                x,
                Modification::SetColors(ColorSet::WHITE.union(ColorSet::RED)),
            );
            assert_eq!(pt(&g, x), (5, 8));
            assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
            change(&mut g, x, Modification::SetColors(ColorSet::GREEN));
            assert_eq!(pt(&g, x), (3, 6));
            assert!(!g.object_has_ability(x, &StaticAbility::lifelink()));
        }
    }
}
fn color(c: &Case) {
    let k = c.id;
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![Artifact, Enchantment, Creature])
        .subtypes(vec![Vehicle, Shrine, Elf, Wizard])
        .supertypes(vec![Supertype::Legendary, Supertype::Snow])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::Red,
            ManaSymbol::White,
        ]))
        .power_toughness(PowerToughness::fixed(4, 5))
        .build();
    let x = g.create_object_from_definition(&d, A, BF);
    if k == 60729 {
        change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
    }
    let before = ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), &g);
    assert!(g.current_has_subtype(x, Vehicle) && g.current_has_subtype(x, Shrine));
    if k == 53243 {
        set(&mut g, x, 6, 8);
        change(&mut g, x, Modification::SetSubtypes(vec![Goblin]));
        change(
            &mut g,
            x,
            Modification::SetCardTypes(vec![Creature, Artifact]),
        );
    }
    let s = aura(&mut g, c, x);
    assert!(
        g.current_has_supertype(x, Supertype::Legendary)
            && g.current_has_supertype(x, Supertype::Snow)
    );
    assert!(!g.current_has_subtype(x, Elf) && !g.current_has_subtype(x, Wizard));
    // Check the named ruling's characteristics before subtype interactions.
    let keeps_other_types = matches!(k, 22245 | 32201);
    if matches!(k, 42401 | 63653 | 60729) {
        let after = ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), &g);
        assert_eq!(g.current_name(x).as_deref(), Some("Relic"));
        assert_eq!(after.mana_value(), before.mana_value());
        assert_eq!(after.mana_cost, before.mana_cost);
        assert_eq!(
            g.current_colors(x),
            Some(if k == 42401 {
                ColorSet::RED.union(ColorSet::WHITE)
            } else {
                ColorSet::COLORLESS
            })
        );
        assert!(!g.current_has_card_type(x, Creature));
        assert!(!g.current_has_card_type(x, Enchantment));
        assert!(g.current_has_card_type(x, if k == 60729 { Land } else { Artifact }));
        assert!(g.current_has_subtype(
            x,
            match k {
                42401 => Treasure,
                63653 => Food,
                _ => Forest,
            }
        ));
        assert_ne!(
            g.object(x).unwrap().kind,
            ironsmith::object::ObjectKind::Token
        );
        if k == 60729 {
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            assert_eq!(mana(&g, x), vec![(1, 1, 0)]);
        }
    } else if k == 46865 {
        assert!(g.current_has_card_type(x, Enchantment));
        assert!(!g.current_has_card_type(x, Artifact));
        assert!(!g.current_has_card_type(x, Creature));
    } else {
        let (sub, col) = match k {
            2024 | 2029 | 25175 => (Frog, ColorSet::BLUE),
            15457 => (Insect, ColorSet::RED.union(ColorSet::WHITE)),
            19330 => (Skeleton, ColorSet::BLACK),
            22245 => (Dragon, ColorSet::BLACK),
            32201 => (Fish, ColorSet::BLUE),
            36533 => (Elk, ColorSet::GREEN),
            53243 | 53244 => (Coward, ColorSet::RED.union(ColorSet::WHITE)),
            _ => (Citizen, ColorSet::GREEN.union(ColorSet::WHITE)),
        };
        assert!(g.current_has_subtype(x, sub));
        assert_eq!(g.current_colors(x), Some(col));
        assert_eq!(
            g.current_has_card_type(x, Artifact),
            k == 15457 || keeps_other_types
        );
        assert_eq!(g.current_has_card_type(x, Enchantment), keeps_other_types);
        if k == 53243 {
            assert_eq!(pt(&g, x), (0, 1));
            assert!(!g.current_has_subtype(x, Goblin));
            set(&mut g, x, 5, 6);
            change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![Creature, Artifact]),
            );
            change(&mut g, x, Modification::SetSubtypes(vec![Bird]));
            assert!(g.current_has_subtype(x, Bird) && g.current_has_card_type(x, Artifact));
            assert_eq!(pt(&g, x), (5, 6));
        }
    }
    assert_eq!(
        g.current_has_subtype(x, Vehicle),
        k == 15457 || keeps_other_types,
        "artifact subtype after applying the Aura"
    );
    assert_eq!(
        g.current_has_subtype(x, Shrine),
        k == 46865 || keeps_other_types
    );
    leave(&mut g, s);
    if k != 53243 {
        assert!(g.current_has_subtype(x, Elf) && g.current_has_subtype(x, Vehicle));
    }
}
fn later(c: &Case) {
    let mut g = game();
    let x = real(&mut g, "Galerider Sliver", A, BF);
    let y = host(&mut g, A);
    change(&mut g, y, Modification::AddSubtypes(vec![Sliver]));
    let flying = StaticAbility::flying();
    assert!(g.object_has_ability(x, &flying) && g.object_has_ability(y, &flying));
    let s = aura(&mut g, c, x);
    assert!(!g.object_has_ability(x, &flying));
    let only = matches!(c.id, 59751 | 68599);
    let still_grants = g.object_has_ability(y, &flying);
    change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
    assert!(
        g.object_has_ability(x, &flying),
        "a later flying grant must apply"
    );
    assert_eq!(
        still_grants, only,
        "does Galerider still grant flying to the other Sliver?"
    );
    leave(&mut g, s);
    assert!(g.object_has_ability(y, &flying));
}
fn sba(g: &mut GameState) {
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn temporary(c: &Case) {
    let mut g = game();
    let k = c.id;
    let d = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
        .card_types(vec![Artifact])
        .subtypes(vec![Vehicle])
        .power_toughness(PowerToughness::fixed(5, 7))
        .build();
    let x = g.create_object_from_definition(&d, A, BF);
    change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
    assert_eq!(pt(&g, x), (5, 7));
    let s = aura(&mut g, c, x);
    sba(&mut g);
    assert!(g.battlefield.contains(&s));
    if k == 4633 {
        assert_eq!(pt(&g, x), (1, 1));
    }
    clear(&mut g);
    sba(&mut g);
    assert_eq!(g.battlefield.contains(&s), k != 22244);
    assert_eq!(g.current_is_creature(x), k == 2023);
    match k {
        2023 => {
            assert_eq!(pt(&g, x), (1, 1));
            assert!(g.current_has_subtype(x, Frog));
            assert_eq!(g.current_colors(x), Some(ColorSet::BLUE));
        }
        4633 => {
            change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
            assert_eq!(pt(&g, x), (1, 1));
        }
        46863 => assert!(g.current_has_card_type(x, Enchantment)),
        _ => assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .iter()
                .any(|&id| g.current_name(id).as_deref() == Some(c.name.as_str()))
        ),
    }
}
fn mana(g: &GameState, x: ObjectId) -> Vec<(u32, u64, u64)> {
    let mut out = vec![];
    for a in ironsmith::compute_legal_actions(g, A).unwrap() {
        if let LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } = a
        {
            if source == x {
                let mut tr = g.clone();
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut tr,
                    A,
                    x,
                    ability_index,
                    &mut SelectFirstDecisionMaker,
                )
                .unwrap();
                let p = &tr.player(A).unwrap().mana_pool;
                out.push((p.total(), p.green, p.colorless));
            }
        }
    }
    out
}
fn land(c: &Case) {
    let mut g = game();
    let k = c.id;
    let x = if k == 44608 {
        let x = host(&mut g, A);
        change(&mut g, x, Modification::AddCardTypes(vec![Land]));
        g.remove_summoning_sickness(x);
        x
    } else {
        real(&mut g, if k == 32610 { "Plains" } else { "Forest" }, A, BF)
    };
    let before = g.current_subtypes(x);
    let old = mana(&g, x);
    let s = aura(&mut g, c, x);
    assert_eq!(g.current_subtypes(x), before);
    let got = mana(&g, x);
    match k {
        32610 => {
            assert_eq!(old, vec![(1, 0, 0)]);
            assert_eq!(got, vec![(1, 0, 1)]);
        }
        44608 => {
            assert_eq!(pt(&g, x), (5, 8));
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].0, 2);
        }
        27351 => {
            assert!(g.current_has_supertype(x, Supertype::Snow));
            assert!(g.current_has_supertype(x, Supertype::Basic));
            assert!(g.current_has_subtype(x, Forest));
        }
        _ => {
            assert_eq!(got.len(), old.len() + 1);
            assert!(got.contains(&(1, 1, 0)));
            assert!(got.iter().all(|v| v.0 == 1));
        }
    }
    leave(&mut g, s);
    assert_eq!(mana(&g, x), old);
}
fn fall(c: &Case) {
    let mut g = game();
    let k = c.id;
    let x = if matches!(k, 13410 | 4623) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Outpost")
            .card_types(vec![Land])
            .subtypes(vec![if k == 13410 { Plains } else { Mountain }])
            .build();
        g.create_object_from_definition(&d, A, BF)
    } else {
        host(&mut g, A)
    };
    let s = aura(&mut g, c, x);
    let key = g.object(s).unwrap().stable_id;
    sba(&mut g);
    assert!(g.battlefield.contains(&s));
    change(
        &mut g,
        x,
        match k {
            9445 | 13183 => Modification::SetColors(ColorSet::BLACK),
            13410 | 4623 => Modification::SetSubtypes(vec![Island]),
            69537 => Modification::AddAbility(StaticAbility::flying()),
            72838 => Modification::ChangeController(B),
            _ => unreachable!(),
        },
    );
    let before = (
        g.current_card_types(x),
        g.current_subtypes(x),
        g.current_toughness(x),
    );
    sba(&mut g);
    let now = g.find_object_by_stable_id(key).unwrap();
    assert!(g.player(A).unwrap().graveyard.contains(&now));
    assert!(
        g.battlefield.contains(&x),
        "lost host during SBA; before {before:?}"
    );
}
fn end(c: &Case) {
    if c.id == 2782 {
        let mut g = game();
        let x = host(&mut g, A);
        let _ = attack(&mut g, &[x]);
        let s = aura(&mut g, c, x);
        sba(&mut g);
        assert!(g.battlefield.contains(&s));
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|v| v.creature == x)
        );
        return;
    }
    for p in [A, B] {
        for high in [false, true] {
            let mut g = game();
            let x = host(&mut g, A);
            let s = aura(&mut g, c, x);
            if high {
                pump(&mut g, x, 1, 0);
            }
            g.turn.active_player = p;
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, s, high);
            if high {
                let mut low = g.clone();
                pump(&mut low, x, -1, 0);
                resolve(&mut low);
                assert!(low.battlefield.contains(&s));
                resolve(&mut g);
                assert!(!g.battlefield.contains(&s));
            } else {
                pump(&mut g, x, 1, 0);
                assert!(g.stack.is_empty());
                assert!(g.battlefield.contains(&s));
            }
        }
    }
}
fn triggered(c: &Case) {
    let k = c.id;
    for variant in [false, true] {
        let mut g = game();
        let x = host(&mut g, A);
        let s = aura(&mut g, c, x);
        g.set_current_controller(x, B).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(s), Some(A));
        let mut q = TriggerQueue::new();
        if matches!(k, 12423 | 60388 | 60389) {
            real(&mut g, "Forest", B, Zone::Library);
            let event = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    x,
                    DamageTarget::Player(A),
                    3,
                    variant,
                    if variant {
                        EventCause::combat_damage(x)
                    } else {
                        EventCause::effect()
                    },
                ),
                Default::default(),
            );
            for t in check_triggers(&g, &event) {
                q.add(t);
            }
        } else {
            g.turn.active_player = if variant { B } else { A };
            g.turn.phase = if k == 10198 {
                Phase::Ending
            } else {
                Phase::Beginning
            };
            g.turn.step = Some(if k == 10198 { Step::End } else { Step::Upkeep });
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        }
        let want = variant || matches!(k, 60388 | 60389 | 72694);
        stack(&mut g, q, x, want);
        if want {
            assert_eq!(g.stack[0].controller, B);
            let before = g.battlefield.len();
            resolve(&mut g);
            match k {
                12423 | 60388 | 60389 => {
                    assert_eq!(g.player(B).unwrap().hand.len(), 1);
                    assert!(g.player(A).unwrap().hand.is_empty());
                }
                49105 => {
                    assert_eq!(g.player(B).unwrap().life, 19);
                    assert_eq!(g.player(A).unwrap().life, 20);
                }
                _ => {
                    assert_eq!(g.battlefield.len(), before + 1);
                    let token = *g.battlefield.last().unwrap();
                    assert_eq!(g.current_controller(token), Some(B));
                    assert!(
                        g.current_has_subtype(token, if k == 72694 { Saproling } else { Human })
                    );
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "owner" | "grant" => authority(c),
        "entry" => entering(c),
        "move" => moving(c),
        "stats" => stats(c),
        "color" => color(c),
        "colors" => colors(c),
        "later" => later(c),
        "temp" => temporary(c),
        "land" => land(c),
        "fall" => fall(c),
        "end" => end(c),
        "trigger" => triggered(c),
        _ => unreachable!(),
    }
}
