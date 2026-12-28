//! Collision tests for timestamp order, characteristic layers and ability loss.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ColorSet, DecisionMaker, LegalAction, StackEntry, StaticAbility, Subtype,
    Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decisions::context::BooleanContext,
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    object::AttachmentTarget,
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
fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d =
        subject(&json!({"route":n.to_lowercase().replace(",", "").replace(' ',"-"),"faces":[n]}))
            .remove(0);
    g.create_object_from_definition(&d, p, z)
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
fn give(g: &mut GameState, x: ObjectId) {
    assert!(!g.object_has_ability(x, &StaticAbility::reach()));
    change(g, x, Modification::AddAbility(StaticAbility::reach()));
    assert!(g.object_has_ability(x, &StaticAbility::reach()));
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(
        if matches!(c.id, 27543 | 27544 | 33946) {
            c.faces.last().unwrap()
        } else {
            &c.def
        },
        A,
        Zone::Battlefield,
    )
}
fn spell(g: &mut GameState, c: &Case, t: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A).with_targets(t);
    if c.id == 23701 {
        e.chosen_modes = Some(vec![0])
    }
    g.push_to_stack(e);
    resolve(g)
}
fn collision(c: &Case) {
    let mut g = game();
    let x = match c.id {
        7550 | 7551 | 8237 | 11379..=11382 | 13935 | 25524 | 41013 | 42500 | 70208 | 70209 => {
            put(&mut g, c)
        }
        4771..=4773 | 40411 | 40412 | 74282..=74284 => body(&mut g, B),
        _ => body(&mut g, A),
    };
    if matches!(c.id, 3256 | 3257) {
        let a = real(&mut g, "Pacifism", A, Zone::Battlefield);
        attach(&mut g, a, x)
    }
    if c.id == 74283 {
        // Gained static abilities must also be lost.
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::lifelink()),
        );
    }
    set(&mut g, x, 12, 14);
    pump(&mut g, x, 2, 3);
    g.add_counters(x, PLUS, 1).unwrap();
    change(&mut g, x, Modification::SwitchPowerToughness);
    assert_eq!(pt(&g, x), (18, 15));
    let target = vec![Target::Object(x)];
    let (p, t) = match c.id {
        3256 | 3257 | 27827 | 27828 | 40411 | 40412 => {
            put(&mut g, c);
            g.refresh_continuous_state().unwrap();
            match c.id {
                3256 | 3257 => (4, 4),
                40411 | 40412 => (12, 1),
                _ => (1, 1),
            }
        }
        25524 => {
            g.tap(x);
            g.refresh_continuous_state().unwrap();
            (12, 14)
        }
        18249
        | 18250
        | 18252
        | 48673
        | 48674
        | 49607
        | 49608
        | 56475..=56477
        | 70105
        | 70107
        | 70115 => {
            if c.id == 18250 {
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::vigilance()),
                )
            }
            if c.id == 48673 || c.id == 48674 {
                real(&mut g, "Forest", A, Zone::Library);
            }
            spell(
                &mut g,
                c,
                if matches!(c.id, 49607 | 49608) {
                    vec![Target::Player(A)]
                } else {
                    target
                },
            );
            match c.id {
                18249 | 18250 | 18252 => (4, 4),
                48673 | 48674 => (3, 3),
                49607 | 49608 => (1, 1),
                56475..=56477 => (6, 4),
                _ => (0, 1),
            }
        }
        7550 | 7551 | 8237 | 11379..=11382 | 13935 | 41013 | 42500 | 70208 | 70209 => {
            use_it(&mut g, x, c.id == 42500, usize::from(c.id == 13935), vec![]);
            match c.id {
                7550 | 7551 => (4, 4),
                8237 => (10, 10),
                13935 => (8, 14),
                41013 => (3, 3),
                42500 => (4, 2),
                70208 | 70209 => (4, 14),
                _ => (1, 1),
            }
        }
        _ => {
            let s = put(&mut g, c);
            match c.id {
                1700..=1702 => {
                    use_it(&mut g, s, false, 0, vec![]);
                    (5, 5)
                }
                26808 | 26810 => {
                    use_it(&mut g, s, false, 0, target);
                    (7, 7)
                }
                46748 => {
                    use_it(&mut g, s, false, 0, target);
                    (3, 3)
                }
                35416 | 35417 => {
                    for _ in 0..6 {
                        real(&mut g, "Forest", A, Zone::Hand);
                    }
                    use_it(&mut g, s, false, 0, vec![]);
                    (6, 6)
                }
                28457 => {
                    // Trigger 0 is haunt, trigger 1 is the entry/haunted death effect.
                    use_it(&mut g, s, true, 1, vec![]);
                    (1, 1)
                }
                25695..=25697 => {
                    pump(&mut g, s, 3, 4);
                    let expected = pt(&g, s);
                    use_it(&mut g, s, true, 0, target);
                    pump(&mut g, s, 5, 1);
                    expected
                }
                74282..=74284 => {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(ironsmith::Step::DeclareAttackers);
                    g.remove_summoning_sickness(s);
                    let mut combat = ironsmith::CombatState::default();
                    ironsmith::combat_state::declare_attackers(
                        &mut g,
                        &mut combat,
                        vec![(s, ironsmith::AttackTarget::Player(B))],
                    )
                    .unwrap();
                    g.combat = Some(combat);
                    let mut entry = ability(&g, s, true, 0).with_targets(target);
                    entry.defending_player = Some(B);
                    g.push_to_stack(entry);
                    resolve(&mut g);
                    (0, 1)
                }
                _ => {
                    use_it(&mut g, s, true, 0, target);
                    match c.id {
                        4771..=4773 => (2, 2),
                        27543 | 27544 => (5, 5),
                        64833 => (2, 14),
                        71075 => (4, 4),
                        _ => unreachable!(),
                    }
                }
            }
        }
    };
    assert_eq!(
        pt(&g, x),
        (t + 4, p + 3),
        "earlier setter, pump, counter and switch"
    );
    pump(&mut g, x, 1, 4);
    assert_eq!(pt(&g, x), (t + 8, p + 4), "later pump");
    match c.id {
        1702 | 27827 | 56477 => assert!(g.object_has_ability(x, &StaticAbility::haste())),
        4771 | 18252 | 70107 | 74283 => {
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
            if c.id == 74283 {
                assert!(!g.object_has_ability(x, &StaticAbility::lifelink()));
            }
            give(&mut g, x)
        }
        11379 | 11382 => {
            assert!(g.current_has_subtype(x, Subtype::Human));
            assert!(
                !g.current_has_subtype(x, Subtype::Elder)
                    && !g.current_has_subtype(x, Subtype::Dragon)
            );
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            assert_eq!(g.object(x).unwrap().name.as_str(), c.name.as_str());
            give(&mut g, x)
        }
        18249 => {
            assert!(
                g.current_has_subtype(x, Subtype::Dragon)
                    && !g.current_has_subtype(x, Subtype::Elf)
            );
            assert!(g.current_has_card_type(x, CardType::Artifact));
            assert_eq!(
                g.current_colors(x),
                Some(ColorSet::RED.union(ColorSet::BLUE))
            );
        }
        18250 => assert!(!g.object_has_ability(x, &StaticAbility::vigilance())),
        7550 | 56476 => {
            assert!(g.current_has_subtype(
                x,
                if c.id == 7550 {
                    Subtype::Dragon
                } else {
                    Subtype::Wurm
                }
            ));
            if c.id == 56476 {
                assert_eq!(g.current_colors(x), Some(ColorSet::GREEN));
                change(&mut g, x, Modification::SetColors(ColorSet::WHITE));
                assert_eq!(g.current_colors(x), Some(ColorSet::WHITE));
            }
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Cat]));
            assert!(g.current_has_subtype(x, Subtype::Cat));
        }
        49607 => {
            let y = body(&mut g, A);
            assert_eq!(pt(&g, y), (4, 6));
            assert!(g.object_has_ability(y, &StaticAbility::haste()));
        }
        _ => {}
    }
    set(&mut g, x, 7, 11);
    assert_eq!(pt(&g, x), (19, 11), "later setter");
}
fn opal(c: &Case) {
    let orders: &[&str] = match c.id {
        31757 | 46944 => &["OOH", "OHO", "HOO"],
        46943 => &["OO"],
        _ => &["OHW", "HOW"],
    };
    for order in orders {
        let mut g = game();
        let mut cards = vec![];
        for k in order.chars() {
            let name = match k {
                'O' => "Opalescence",
                'H' => "Humility",
                _ => "Worship",
            };
            let id = if c.name == name {
                put(&mut g, c)
            } else {
                real(&mut g, name, A, Zone::Battlefield)
            };
            g.refresh_continuous_state().unwrap();
            if k == 'O' && cards.is_empty() {
                assert!(!g.current_is_creature(id));
            }
            cards.push(id);
        }
        for (i, x) in cards.into_iter().enumerate() {
            if order.contains('W') && order.as_bytes()[i] == b'O' {
                // A singleton Opalescence animates only other enchantments.
                assert!(!g.current_is_creature(x));
                assert!(!g.current_abilities(x).unwrap().is_empty());
                continue;
            }
            assert!(
                g.current_is_creature(x) && g.current_has_card_type(x, CardType::Enchantment),
                "{order} #{i}"
            );
            let p = match *order {
                "OOH" | "OHW" => 1,
                "OHO" if i == 2 => 1,
                _ => 4,
            };
            assert_eq!(pt(&g, x), (p, p), "{order} #{i}");
            if order.contains('H') {
                assert!(g.current_abilities(x).unwrap().is_empty(), "{order} #{i}");
            }
        }
    }
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==id))
}
fn activate(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn enter(g: &mut GameState, id: ObjectId) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(id, Zone::Battlefield, &mut Yes)
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn splendor(c: &Case) {
    for curse in [false, true] {
        let mut g = game();
        if curse {
            let s = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            g.refresh_continuous_state().unwrap();
        }
        match c.id {
            47603 | 47611 => {
                let name = if c.id == 47603 {
                    "Prophetic Prism"
                } else {
                    "Elvish Visionary"
                };
                let x = real(&mut g, name, A, Zone::Hand);
                let x = g.move_object_by_effect(x, Zone::Battlefield).unwrap();
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(
                    q.entries.iter().any(|e| e.source == x),
                    !curse || c.id == 47603
                );
                if c.id == 47611 {
                    let y = real(&mut g, "Arcbound Worker", A, Zone::Hand);
                    let y = enter(&mut g, y);
                    assert_eq!(g.counter_count(y, PLUS), u32::from(!curse));
                }
            }
            47607 => {
                let x = real(&mut g, "Riddleform", A, Zone::Battlefield);
                assert!(!g.current_is_creature(x));
                use_it(&mut g, x, true, 0, vec![]);
                assert!(g.current_is_creature(x));
                assert!(g.object_has_ability(x, &StaticAbility::flying()));
                assert_eq!(pt(&g, x), (3, 3));
            }
            _ => {
                let elf = real(&mut g, "Llanowar Elves", A, Zone::Battlefield);
                g.remove_summoning_sickness(elf);
                let rock = real(&mut g, "Mind Stone", A, Zone::Battlefield);
                let walker = real(&mut g, "Teferi, Time Raveler", A, Zone::Hand);
                let walker = g.move_object_by_effect(walker, Zone::Battlefield).unwrap();
                g.player_mut(A)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 1);
                assert_eq!(mana(&g, elf), !curse);
                assert!(mana(&g, rock));
                assert_eq!(activate(&g, rock), !curse);
                assert!(activate(&g, walker));
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "set" => return collision(c),
        "opalescence" => return opal(c),
        "splendor" => return splendor(c),
        _ => {}
    }
    let mut g = game();
    match c.id {
        141 | 142 | 23701 | 33946 => {
            let x = body(&mut g, A);
            if c.id == 23701 {
                spell(&mut g, c, vec![])
            } else {
                let s = put(&mut g, c);
                use_it(&mut g, s, true, 0, vec![Target::Object(x)]);
                if c.id == 142 {
                    g.move_object_by_effect(s, Zone::Exile).unwrap();
                    clear(&mut g);
                }
            }
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
            give(&mut g, x);
        }
        45911 => {
            let x = put(&mut g, c);
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Colorless, 2);
            assert!(activate(&g, x));
            use_it(&mut g, x, false, 0, vec![]);
            assert!(!activate(&g, x));
            clear(&mut g);
            assert!(activate(&g, x));
        }
        5922 | 5924 => {
            let x = real(&mut g, "Worship", A, Zone::Battlefield);
            let s = put(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert_eq!(pt(&g, x), (4, 4));
            if c.id == 5924 {
                change(&mut g, s, Modification::RemoveAllAbilities);
                assert!(g.current_abilities(s).unwrap().is_empty());
                assert_eq!(pt(&g, x), (4, 4));
                assert!(g.object_has_ability(x, &StaticAbility::haste()));
            } else {
                g.add_counters(x, PLUS, 2).unwrap();
                for p in [B, A] {
                    g.turn.active_player = p;
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_is_creature(x), p == A);
                    assert_eq!(g.counter_count(x, PLUS), 2);
                    if p == A {
                        assert_eq!(pt(&g, x), (6, 6));
                    }
                }
            }
        }
        7106 | 7108 | 7110 => {
            let x = real(&mut g, "Urborg, Tomb of Yawgmoth", A, Zone::Battlefield);
            let land = real(&mut g, "Forest", A, Zone::Battlefield);
            let hand = real(&mut g, "Urborg, Tomb of Yawgmoth", A, Zone::Hand);
            let n = g.current_abilities(hand).unwrap().len();
            assert!(n > 0);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::vigilance()),
            );
            put(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_abilities(hand).unwrap().len(), n);
            assert!(!g.object_has_ability(x, &StaticAbility::vigilance()));
            assert!(g.current_has_subtype(land, Subtype::Swamp));
            give(&mut g, x);
        }
        27826 => {
            let x = put(&mut g, c);
            let y = put(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert_eq!(pt(&g, x), (1, 1));
            assert_eq!(pt(&g, y), (1, 1));
        }
        28198 => {
            let s = put(&mut g, c);
            let x = body(&mut g, A);
            change(&mut g, s, Modification::RemoveAllAbilities);
            assert!(g.current_abilities(s).unwrap().is_empty());
            assert!(
                g.current_has_subtype(x, Subtype::Juggernaut)
                    && g.current_has_subtype(x, Subtype::Elf)
            );
            assert_eq!(pt(&g, x), (5, 3));
        }
        31758 => {
            let x = real(&mut g, "Forest", A, Zone::Battlefield);
            change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![CardType::Land, CardType::Creature]),
            );
            set(&mut g, x, 3, 3);
            g.remove_summoning_sickness(x);
            assert!(mana(&g, x));
            put(&mut g, c);
            g.refresh_continuous_state().unwrap();
            assert!(!mana(&g, x));
            assert_eq!(pt(&g, x), (1, 1));
        }
        61190 | 61195 => {
            if c.id == 61195 {
                put(&mut g, c);
            }
            let x = real(&mut g, "Teferi, Time Raveler", A, Zone::Hand);
            let x = enter(&mut g, x);
            if c.id == 61190 {
                assert!(g.current_abilities(x).unwrap().len() >= 3);
                put(&mut g, c);
            }
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.counter_count(x, CounterType::Loyalty), 4);
            assert!(g.current_is_creature(x));
            assert_eq!(pt(&g, x), (4, 4));
            assert!(g.current_abilities(x).unwrap().is_empty());
            give(&mut g, x);
        }
        63135 => {
            let x = real(&mut g, "Forest", A, Zone::Battlefield);
            let s = put(&mut g, c);
            change(&mut g, s, Modification::RemoveAllAbilities);
            let y = real(&mut g, "Plains", A, Zone::Battlefield);
            for z in [x, y] {
                assert!(g.current_has_subtype(z, Subtype::Island));
                assert!(mana(&g, z));
            }
        }
        74728 => {
            for first in [false, true] {
                let mut g = game();
                let x = put(&mut g, c);
                let k = CounterType::Named("phyresis".into());
                if first {
                    g.add_counters(x, k.clone(), 4).unwrap();
                }
                change(&mut g, x, Modification::RemoveAllAbilities);
                if !first {
                    g.add_counters(x, k, 4).unwrap();
                }
                g.refresh_continuous_state().unwrap();
                assert!(g.current_is_creature(x) && g.current_has_subtype(x, Subtype::Phyrexian));
                assert!(
                    g.current_has_subtype(x, Subtype::Vehicle)
                        && g.current_has_card_type(x, CardType::Artifact)
                );
                assert!(g.current_abilities(x).unwrap().is_empty());
            }
        }
        _ => unreachable!(),
    }
}
