//! CR 608.2b. Compare resolution with a legal target, after a response,
//! and (where permitted) with no targets announced at all.
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, DecisionMaker, StackEntry, StaticAbility, Subtype, Target,
    decisions::context::{BooleanContext, SelectObjectsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with, validate_stack_entry_targets as validate,
    },
};
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.id)
            .collect()
    }
}
fn fixture(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(vec![t]);
    if t == Creature {
        d = d
            .power_toughness(PowerToughness::fixed(2, 7))
            .subtypes(vec![Subtype::Goblin, Subtype::Human]);
    }
    g.create_object_from_definition(&d.build(), p, z)
}
fn named(g: &mut GameState, p: PlayerId, z: Zone, name: &str) -> ObjectId {
    let d = subject(&json!({"route":name.to_ascii_lowercase().replace(' ',"-"),"faces":[name]}))
        .remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn sample(g: &GameState, src: ObjectId) -> Vec<i64> {
    let mut out = vec![i64::from(g.can_prevent_damage())];
    for p in [A, B] {
        let pl = g.player(p).unwrap();
        out.extend([
            i64::from(pl.life),
            pl.hand.len() as i64,
            pl.library.len() as i64,
            pl.mana_pool.total() as i64,
            i64::from(g.can_gain_life(p)),
        ]);
    }
    out.push(g.battlefield.len() as i64);
    for &x in g.battlefield.iter() {
        out.extend([
            g.damage_on(x) as i64,
            g.calculated_power(x).unwrap_or_default() as i64,
            g.is_tapped(x) as i64,
            g.can_block(x) as i64,
        ]);
    }
    if g.battlefield.contains(&src) {
        for counter in [
            CounterType::PlusOnePlusOne,
            CounterType::Charge,
            CounterType::Oil,
        ] {
            out.push(g.counter_count(src, counter) as i64);
        }
        for a in [StaticAbility::haste(), StaticAbility::indestructible()] {
            out.push(g.object_has_ability(src, &a) as i64);
        }
    }
    out
}
fn attempt(c: &Case, k: usize, omit: bool) {
    let mut g = game();
    for p in [A, B] {
        for pos in 0..7 {
            if pos == 0 && c.id == 50310 && p == A {
                named(&mut g, p, Zone::Library, "Forest");
            } else {
                fixture(&mut g, p, Zone::Library, Land);
            }
        }
        for _ in 0..3 {
            fixture(&mut g, p, Zone::Hand, Instant);
        }
    }
    let ally = fixture(&mut g, A, Zone::Battlefield, Creature);
    let enemy = fixture(&mut g, B, Zone::Battlefield, Creature);
    let grave = fixture(&mut g, A, Zone::Graveyard, Creature);
    let grave_sid = g.object(grave).unwrap().stable_id;
    let peer = if c.id == 50751 {
        Some(fixture(&mut g, B, Zone::Battlefield, Creature))
    } else {
        None
    };
    if c.id == 12704 {
        for _ in 0..3 {
            fixture(&mut g, A, Zone::Battlefield, Artifact);
        }
    }
    if c.id == 72975 {
        named(&mut g, A, Zone::Battlefield, "Savannah Lions");
    }
    let targets = if omit {
        vec![]
    } else {
        match c.scenario.as_str() {
            "player" if c.id == 48192 => vec![P(B), O(enemy)],
            "player" => vec![P(B)],
            "artifact" => vec![O(fixture(&mut g, B, Zone::Battlefield, Artifact))],
            "body" => vec![O(if matches!(c.id, 24946 | 37301 | 39257 | 75635) {
                ally
            } else {
                enemy
            })],
            "grave" => match c.id {
                15957 => vec![O(fixture(
                    &mut g,
                    A,
                    Zone::Graveyard,
                    [Land, Instant, Creature][k],
                ))],
                13197 => vec![O(fixture(&mut g, A, Zone::Graveyard, Artifact))],
                69621 => vec![O(fixture(&mut g, A, Zone::Graveyard, Instant))],
                54799 | 50767 => vec![O(grave), O(fixture(&mut g, A, Zone::Graveyard, Creature))],
                _ => vec![O(grave)],
            },
            "mixed" if c.id == 3720 => {
                let id = named(&mut g, B, Zone::Stack, "Shock");
                g.push_to_stack(StackEntry::new(id, B).with_targets(vec![P(A)]));
                vec![O(id)]
            }
            "mixed" => vec![O([ally, enemy, grave][k])],
            _ => unreachable!(),
        }
    };
    if c.id == 24471 {
        g.add_counters(enemy, CounterType::Stun, 1);
    }
    let spell = c.def.spell_effect.is_some();
    let zone = if spell {
        Zone::Stack
    } else if matches!(c.id, 32441 | 37300 | 39257 | 48192 | 61919) {
        Zone::Graveyard
    } else {
        Zone::Battlefield
    };
    let src = g.create_object_from_definition(&c.def, A, zone);
    let sid = g.object(src).unwrap().stable_id;
    let (mut e, program) = if spell {
        (StackEntry::new(src, A), c.def.spell_effect.clone().unwrap())
    } else {
        let mut programs = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Triggered(t) => Some((i, t.effects.clone())),
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            });
        let (idx, p) = if matches!(c.id, 13197 | 15957 | 34790 | 64676) {
            programs.nth(k)
        } else {
            programs.last()
        }
        .unwrap();
        (
            StackEntry::ability(src, A, p.clone()).with_ability_index(idx),
            p,
        )
    };
    if c.id == 60423 {
        e = e.with_triggering_event(ironsmith::TriggerEvent::new_with_provenance(
            ironsmith::events::MutatedEvent::new(src, A),
            Default::default(),
        ));
    }
    e.chosen_modes = match c.id {
        3720 => Some(vec![0, 1]),
        47290 => Some(vec![k]),
        8019 | 32596 | 64050 | 66217 | 66220 => Some(vec![0]),
        12900 | 53473 | 66215 => Some(vec![1]),
        27374 | 30717 => Some(vec![2]),
        _ => None,
    };
    if matches!(c.id, 6539 | 7825 | 36760 | 69553) {
        let x = if c.id == 6539 { 5 } else { 2 };
        e = e.with_x(x);
        g.object_mut(src).unwrap().x_value = Some(x);
    }
    g.refresh_continuous_state().unwrap();
    let req = requirements(&g, &program, A, Some(src), e.chosen_modes.as_deref());
    e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap_or_else(|err| {
        panic!("legal selection failed {err:?}, omit={omit}, targets={targets:?}, req={req:?}")
    });
    e.targets = targets.clone();
    g.push_to_stack(e);
    assert!(
        !validate(&g, g.stack.last().unwrap()).unwrap().2,
        "legal before response"
    );
    if !omit {
        let mut h = g.clone();
        for &t in &targets {
            match t {
                P(p) => {
                    named(&mut h, p, Zone::Battlefield, "Leyline of Sanctity");
                }
                O(x) if c.id == 36760 => {
                    h.add_counters(x, CounterType::PlusOnePlusOne, 1);
                    assert_eq!(h.calculated_power(x), Some(3));
                }
                O(x) => {
                    if c.id == 3720 {
                        let top = h.pop_from_stack().unwrap();
                        assert_eq!(h.pop_from_stack().unwrap().object_id, x);
                        h.push_to_stack(top);
                    }
                    h.move_object_by_effect(x, Zone::Exile).unwrap();
                }
            }
        }
        h.refresh_continuous_state().unwrap();
        assert!(
            validate(&h, h.stack.last().unwrap()).unwrap().2,
            "all targets invalid"
        );
        let before = sample(&h, src);
        resolve_stack_entry_with(&mut h, &mut Yes)
            .unwrap()
            .expect_complete();
        h.refresh_continuous_state().unwrap();
        assert_eq!(
            sample(&h, src),
            before,
            "secondary effects after all targets illegal"
        );
        if spell {
            assert!(
                h.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&h.find_object_by_stable_id(sid).unwrap())
            );
        }
    }

    let before = sample(&g, src);
    resolve_stack_entry_with(&mut g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    let a = g.player(A).unwrap();
    let b = g.player(B).unwrap();
    let draws = 7i32 - a.library.len() as i32;
    let tokens = g
        .battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .count();
    match c.id {
        3383 => assert_eq!(b.library.len(), 5),
        3534 => assert_eq!(g.counter_count(src, CounterType::Oil), 1),
        3720 | 69553 | 75635 => {
            assert_eq!(draws, 2);
            assert_eq!(a.hand.len(), 4);
        }
        6539 => assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(grave_sid).unwrap())
        ),
        7071 | 28314 | 65418 => assert_eq!(a.life, 21),
        7825 => assert_eq!((b.life, g.damage_on(enemy)), (18, 2)),
        8019 => assert_eq!(draws, 3),
        12704 => {
            assert_eq!(b.life, 16);
            assert!(g.can_block(ally));
            assert!(!g.can_block(enemy))
        }
        12900 | 14005 | 27374 | 30717 | 34790 | 39257 | 49449 | 61919 | 64676 | 66220 | 67968
        | 70233 => assert_eq!(draws, 1),
        13197 => assert_eq!(g.counter_count(src, CounterType::Charge), 1),
        14220 => assert_eq!((a.life, b.life, draws), (25, 15, 3)),
        15876 | 26845 | 41720 | 52105 | 54326 | 56437 | 64050 | 69621 => assert_eq!(tokens, 1),
        15957 => match k {
            0 => assert_eq!(a.mana_pool.total(), 1),
            1 => assert_eq!(b.life, 18),
            _ => assert_eq!(a.life, 22),
        },
        21410 => assert_eq!((a.life, b.life), (22, 18)),
        24471 => assert!(!g.battlefield.contains(&src)),
        24946 | 55319 => assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1),
        32441 => assert_eq!((b.life, b.hand.len()), (17, 2)),
        32596 => assert_eq!(tokens, 2),
        32607 => assert!(!g.can_prevent_damage()),
        36760 => assert!(!g.battlefield.contains(&enemy)),
        37300 => assert_eq!((a.hand.len(), a.library.len()), (4, 7)),
        37301 => assert!(g.object_has_ability(src, &StaticAbility::indestructible())),
        47290 => assert_ne!(sample(&g, src), before),
        48192 => assert_eq!((a.life, b.life, draws), (22, 18, 2)),
        49856 | 50767 | 66217 => assert_eq!(a.life, 22),
        50310 => assert_eq!(a.library.len(), 6),
        50751 => assert_eq!(g.calculated_power(peer.unwrap()), Some(0)),
        53473 | 54799 => assert_eq!(a.life, 23),
        59376 => assert!(g.battlefield.is_empty() && b.library.len() == if omit { 7 } else { 4 }),
        59720 => assert!(!g.can_gain_life(A) && !g.can_prevent_damage()),
        60227 => assert_eq!(b.life, 17),
        60423 => assert_eq!(a.life, 24),
        60859 => assert_eq!((a.life, b.life), (30, 10)),
        66215 => assert_eq!((draws, b.library.len()), (2, 6)),
        66412 => assert_eq!((draws, b.library.len()), (3, 4)),
        72975 => assert!(a.hand.contains(&g.find_object_by_stable_id(sid).unwrap())),
        74334 => assert!(g.object_has_ability(src, &StaticAbility::haste())),
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    for k in 0..if matches!(c.id, 15957 | 47290) { 3 } else { 1 } {
        attempt(c, k, false);
    }
    if matches!(
        c.id,
        6539 | 12900
            | 30717
            | 32607
            | 37300
            | 39257
            | 49856
            | 50310
            | 50767
            | 52105
            | 54799
            | 59376
            | 69621
            | 75635
    ) {
        attempt(c, 0, true);
    }
}
