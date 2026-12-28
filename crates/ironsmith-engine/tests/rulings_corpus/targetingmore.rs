//! Resolve the same announced targets for each subset still legal. Shroud
//! keeps the objects in play so side effects and damage can be inspected.
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, DecisionMaker, ManaCost, StackEntry, StaticAbility, Subtype, Target, TriggerQueue,
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets as validate,
    },
    game_state::TargetDistribution,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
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
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn card(g: &mut GameState, t: CardType, p: PlayerId, z: Zone) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(2));
    if t == Creature {
        d = d
            .power_toughness(PowerToughness::fixed(3, 8))
            .subtypes(vec![Subtype::Werewolf]);
    }
    g.create_object_from_definition(&d.build(), p, z)
}
fn hide(g: &mut GameState, t: Target) {
    match t {
        P(p) => {
            g.create_object_from_definition(&real("Leyline of Sanctity"), p, BF);
        }
        O(x) if g.battlefield.contains(&x) => {
            let s = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    s,
                    A,
                    EffectTarget::Specific(x),
                    Modification::AddAbility(StaticAbility::shroud()),
                )
                .until(Until::EndOfTurn),
            );
        }
        O(x) => {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
    }
    g.refresh_continuous_state().unwrap();
}
fn draw_pile(g: &mut GameState) {
    for p in [A, B] {
        for _ in 0..5 {
            card(g, Instant, p, Zone::Library);
        }
    }
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .count()
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn combat(g: &mut GameState, b: ObjectId) {
    g.turn.phase = Phase::Combat;
    let mut state = ironsmith::CombatState::default();
    state.attackers.push(ironsmith::AttackerInfo {
        creature: b,
        target: ironsmith::AttackTarget::Player(A),
    });
    g.combat = Some(state);
}
fn stage(g: &mut GameState, c: &Case, ts: Vec<Target>, modes: &[usize]) -> ObjectId {
    let d = if matches!(c.id, 5829 | 13758 | 21951 | 33398) {
        &c.faces[1]
    } else {
        &c.def
    };
    let spell = d.spell_effect.is_some();
    let s = g.create_object_from_definition(d, A, if spell { Zone::Stack } else { BF });
    let (mut e, p) = if spell {
        (StackEntry::new(s, A), d.spell_effect.clone().unwrap())
    } else {
        let activated = !matches!(c.id, 4685 | 18405 | 61235 | 31934 | 31939);
        let mut it = d
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) if activated => Some((i, a.effects.clone())),
                AbilityKind::Triggered(a) if !activated => Some((i, a.effects.clone())),
                _ => None,
            });
        let (i, p) = if matches!(c.id, 18653 | 25462 | 41380 | 64293) {
            it.next_back()
        } else {
            it.next()
        }
        .unwrap();
        (
            StackEntry::ability(s, A, p.clone()).with_ability_index(i),
            p,
        )
    };
    if !modes.is_empty() {
        e.chosen_modes = Some(modes.to_vec());
    }
    if matches!(c.id, 12447 | 23635 | 33233 | 33256 | 47205 | 63290) {
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
        e = e.with_optional_costs_paid(paid);
    }
    let x = match c.id {
        5100 | 52722 => 5,
        4293 | 44384 => 4,
        3032 | 10911 | 11270 | 12447 | 21951 | 37476 | 63290 => 3,
        23894 => 1,
        _ => 0,
    };
    if x > 0 {
        g.object_mut(s).unwrap().x_value = Some(x);
        e = e.with_x(x);
    }
    let r = requirements(g, &p, A, Some(s), e.chosen_modes.as_deref());
    if matches!(c.id, 5829 | 33398 | 28383 | 40449) {
        for t in &ts {
            assert!(
                build_target_assignments(&r, &[*t], 0).is_err(),
                "requires both targets"
            );
        }
    }
    if c.id == 11720 {
        assert!(build_target_assignments(&r, &ts[1..], 0).is_err());
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).expect("announced targets");
    let total = match c.id {
        4293 | 44384 => 4,
        23635 => 10,
        64838 => 2,
        _ => 0,
    };
    if total > 0 {
        e.target_distributions.push(TargetDistribution {
            spec: r[0].spec.clone(),
            range: 0..2,
            allocations: vec![(ts[0], 1), (ts[1], total - 1)],
        });
    }
    e.targets = ts;
    g.push_to_stack(e);
    s
}
fn single(c: &Case) {
    let mut g = game();
    draw_pile(&mut g);
    let x = match c.id {
        4271 => card(&mut g, Enchantment, B, BF),
        10243 => {
            g.turn.phase = Phase::Combat;
            card(&mut g, Creature, A, Zone::Hand);
            card(&mut g, Creature, A, GY)
        }
        10483 | 13968 | 18653 | 43586 | 44716 => card(&mut g, Creature, A, GY),
        61235 => g.create_object_from_definition(&real("Eldrazi Mimic"), A, GY),
        25462 | 41380 | 3730 | 4888 => card(&mut g, Creature, A, BF),
        _ => card(&mut g, Creature, B, BF),
    };
    let witness = if c.id == 38373 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        g.create_token_object_from_definition(&d, B, BF)
    } else {
        card(&mut g, Creature, B, BF)
    };
    if c.id == 69468 {
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::indestructible()),
        );
    }
    if matches!(c.id, 61235 | 4888) {
        let mut empty = g.clone();
        stage(&mut empty, c, vec![], &[]);
        solve(&mut empty);
        if c.id == 61235 {
            assert_eq!(tokens(&empty), 2);
        } else {
            assert_eq!(hand(&empty, A), 1);
        }
    }
    let src = stage(
        &mut g,
        c,
        vec![O(x)],
        match c.id {
            18405 => &[1],
            55152 => &[0],
            _ => &[],
        },
    );
    if matches!(c.id, 4888 | 18653 | 25462 | 41380 | 64293) {
        g.move_object_by_effect(src, GY).unwrap();
    }
    for lost in [false, true] {
        let mut h = g.clone();
        if lost {
            hide(&mut h, O(x));
        }
        assert_eq!(validate(&h, h.stack.last().unwrap()).unwrap().2, lost);
        solve(&mut h);
        let n = u32::from(!lost);
        match c.id {
            3730 => {
                for id in [src, x] {
                    assert_eq!(h.counter_count(id, PLUS), n);
                    assert_eq!(h.counter_count(id, CounterType::Lifelink), n);
                }
            }
            4271 => {
                assert_eq!(h.battlefield.contains(&x), lost);
                assert_eq!(hand(&h, A), n as usize);
            }
            4888 => {
                assert_eq!(h.counter_count(x, PLUS), n);
                assert_eq!(hand(&h, A), n as usize);
            }
            5100 => assert_eq!(h.damage_on(x), 5 * n),
            8705 => {
                assert_eq!(h.damage_on(x), 5 * n);
                assert_eq!(h.turn_store.turn_history.cards_drawn_by_player(A) as u32, n);
                assert_eq!(hand(&h, A), 0);
            }
            10243 => {
                assert_eq!(h.battlefield.len(), 1 + 2 * n as usize);
                assert_eq!(hand(&h, A), usize::from(lost));
            }
            10483 | 44716 | 69468 => {
                assert_eq!(tokens(&h), n as usize);
                if c.id == 69468 {
                    assert!(h.battlefield.contains(&x));
                }
            }
            11270 => {
                assert_eq!(h.damage_on(x), 3 * n);
                assert_eq!(tokens(&h), n as usize);
            }
            13758 => assert_eq!([x, witness].map(|i| h.damage_on(i)), [3 * n; 2]),
            13968 => assert_eq!(h.player(A).unwrap().life, 20 + n as i32),
            15858 => assert_eq!(tokens(&h), 2 * n as usize),
            18405 | 47089 => {
                assert_eq!(h.damage_on(x), 2 * n);
                assert_eq!(
                    h.player(A).unwrap().life,
                    20 + (if c.id == 18405 { 2 } else { -3 }) * n as i32
                );
            }
            18653 => assert_eq!(hand(&h, A), 2 * n as usize),
            25462 => {
                assert_eq!(h.counter_count(x, CounterType::Oil), 2 * n);
                assert_eq!(hand(&h, A), n as usize);
            }
            38373 => {
                assert_eq!(h.battlefield.contains(&witness), lost);
                assert_eq!(h.battlefield.contains(&x), lost);
            }
            41380 => {
                assert_eq!(h.current_power(x), Some(3 + 3 * n as i32));
                assert_eq!(hand(&h, A), n as usize);
            }
            43586 => assert_eq!(tokens(&h), 8 * n as usize),
            55152 => {
                assert_eq!(hand(&h, B), 3 * n as usize);
                assert_eq!(h.current_controller(x), Some(if lost { B } else { A }));
            }
            61235 => {
                assert_eq!(hand(&h, A), n as usize);
                assert_eq!(tokens(&h), 2 * n as usize);
            }
            64293 => assert_eq!((hand(&h, A), hand(&h, B)), (n as usize, n as usize)),
            _ => unreachable!(),
        }
    }
}
fn pair(c: &Case) {
    let mut g = game();
    draw_pile(&mut g);
    let a = card(&mut g, Creature, A, BF);
    let b = card(&mut g, Creature, B, BF);
    let art = card(&mut g, Artifact, A, BF);
    let grave = card(&mut g, Creature, A, GY);
    let mut modes = vec![];
    let mut ts = vec![O(a), O(b)];
    match c.id {
        3855 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Water")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Elemental])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            modes = vec![0, 1];
            ts = vec![O(g.create_object_from_definition(&d, A, BF)), P(B)];
        }
        4685 => {
            modes = vec![1];
            ts[0] = O(g.create_object_from_definition(&real("Grizzly Bears"), A, BF));
        }
        5829 => ts = vec![O(card(&mut g, Land, B, BF)), P(B)],
        8585 => {
            modes = vec![1, 2];
            ts = vec![P(B), O(a)];
        }
        10911 => ts = vec![P(B), O(a)],
        11720 => {
            creature(&mut g, "Large", 6, 6);
            ts = vec![O(b), O(grave)];
        }
        18836 => {
            creature(&mut g, "Large", 6, 6);
            creature(&mut g, "Small", 1, 1);
        }
        21951 | 33398 => ts[1] = P(B),
        27759 => ts = vec![O(art), O(card(&mut g, Artifact, A, GY))],
        28383 | 28384 => ts = vec![O(grave), P(B)],
        29054 => {
            modes = vec![1, 2];
            ts = vec![P(B), O(art)];
        }
        33233 => {
            modes = vec![0, 1];
            ts[1] = P(B);
        }
        33256 => {
            modes = vec![0, 2];
            ts[0] = P(B);
            for _ in 0..2 {
                card(&mut g, Instant, B, Zone::Hand);
            }
        }
        37476 => {
            modes = vec![0, 2];
            ts[0] = P(B);
        }
        40449 => {
            modes = vec![0];
            g.tap(a);
            ts[1] = P(B);
            let mut h = g.clone();
            stage(&mut h, c, vec![], &[1]);
            solve(&mut h);
            assert_eq!((hand(&h, A), tokens(&h)), (2, 1));
        }
        47205 => ts[0] = O(art),
        50224 => {
            modes = vec![0, 2];
            ts[1] = P(B);
        }
        51127 => modes = vec![0, 2],
        52722 => ts = vec![O(art), O(card(&mut g, Artifact, B, BF))],
        53058 => {
            modes = vec![0, 1];
            ts = vec![O(grave), O(card(&mut g, Artifact, A, GY))];
        }
        55153 => {
            modes = vec![1];
            ts = vec![P(B), O(a)];
        }
        58772 => {
            ts = vec![
                O(card(&mut g, Instant, A, GY)),
                O(card(&mut g, Sorcery, A, GY)),
            ]
        }
        59273 => {
            modes = vec![0, 2];
            ts[1] = P(B);
        }
        61743 => combat(&mut g, b),
        64744 => {
            modes = vec![2, 3];
            ts[0] = P(B);
        }
        64838 => ts[1] = O(card(&mut g, Creature, A, BF)),
        68659 => ts.reverse(),
        70018 => {
            modes = vec![1, 2];
            ts[0] = O(grave);
        }
        75672 => {
            modes = vec![2, 3];
            ts[1] = P(B);
        }
        _ => {}
    }
    let src = stage(&mut g, c, ts.clone(), &modes);
    let k = g.object(src).unwrap().stable_id;
    let id = |i: usize| match ts[i] {
        O(x) => x,
        _ => panic!(),
    };
    for mask in 0..4 {
        let mut h = g.clone();
        let (u, v) = (mask & 1 == 0, mask & 2 == 0);
        for (i, &t) in ts.iter().enumerate() {
            if mask & (1 << i) != 0 {
                hide(&mut h, t);
            }
        }
        assert_eq!(
            validate(&h, h.stack.last().unwrap()).unwrap().2,
            mask == 3,
            "mask {mask}"
        );
        solve(&mut h);
        let (x, y) = (u as u32, v as u32);
        let (p, q) = (u as usize, v as usize);
        let live = |s| h.battlefield.contains(&s);
        let damage = || [h.damage_on(a), h.damage_on(b)];
        match c.id {
            3855 => assert_eq!((tokens(&h), hand(&h, B)), (p, 2 * q)),
            4293 | 23635 | 44384 => {
                assert_eq!(damage(), [x, if c.id == 23635 { 9 * y } else { 3 * y }]);
                if c.id == 4293 {
                    assert_eq!([h.is_tapped(a), h.is_tapped(b)], [u, v]);
                }
            }
            4685 => assert_eq!(
                [h.damage_on(id(0)), h.damage_on(b)],
                if u && v { [3, 2] } else { [0, 0] }
            ),
            5829 => assert_eq!(
                (live(id(0)), h.player(B).unwrap().life),
                (!u, 20 - 2 * y as i32)
            ),
            8585 => assert_eq!(
                (tokens(&h), h.current_power(a)),
                (p, Some(3 + 3 * y as i32))
            ),
            10911 => assert_eq!((hand(&h, B), h.damage_on(a)), (3 * p, 3 * y)),
            11720 => assert_eq!(
                (h.current_power(b), hand(&h, A)),
                (Some(3 - 3 * x as i32), q)
            ),
            12447 => assert_eq!(damage(), [3 * x, 3 * y]),
            18836 => {
                assert_eq!(h.counter_count(a, PLUS), x);
                assert_eq!(damage(), if u && v { [3, 4] } else { [0, 0] });
            }
            21951 => assert_eq!((h.damage_on(a), hand(&h, B)), (3 * x, 3 * q)),
            23894 => assert_eq!(damage(), [x * (1 - y), y * (1 - x)]),
            27759 => {
                assert_eq!(live(art), !(u && v));
                assert_eq!(h.battlefield.len(), 4);
            }
            28383 | 28384 | 70018 => assert_eq!((hand(&h, A), live(b)), (p, !v)),
            29054 => assert_eq!((h.current_power(b), live(art)), (Some(3 + x as i32), !v)),
            33233 => assert_eq!(
                (h.counter_count(a, PLUS), h.player(B).unwrap().life),
                (2 * x, 20 + 3 * y as i32)
            ),
            33256 => assert_eq!((hand(&h, B), live(b)), (2 - 2 * p, !v)),
            33398 => assert_eq!(
                (h.damage_on(a), h.player(B).unwrap().life),
                (2 * x, 20 - 2 * y as i32)
            ),
            37476 => assert_eq!((tokens(&h), live(b)), (3 * p, !v)),
            40449 => assert_eq!((h.is_tapped(a), hand(&h, B)), (!u, 2 * q)),
            47205 => assert_eq!((live(art), h.damage_on(b)), (!u, 2 * x * y)),
            50224 => assert_eq!((h.damage_on(a), tokens(&h)), (2 * x, q)),
            51127 => assert_eq!((hand(&h, A), h.counter_count(b, PLUS)), (p, 2 * y)),
            52722 => {
                assert_eq!([live(id(0)), live(id(1))], [!u, !v]);
                assert_eq!(tokens(&h), p + q);
            }
            53058 => assert_eq!(hand(&h, A), p + q),
            55153 => {
                assert_eq!(h.current_controller(a), Some(if u && v { B } else { A }));
                assert_eq!(hand(&h, A), 3 * p * q);
            }
            58772 => {
                let z = h
                    .object(h.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone;
                assert_eq!(z, if mask == 3 { GY } else { Zone::Exile });
                assert_eq!(hand(&h, A), (p + q).saturating_sub(1));
                assert_eq!(h.player(A).unwrap().graveyard.len(), 2);
            }
            59273 => {
                assert_eq!(h.current_power(a), Some(3 + 3 * x as i32));
                assert_eq!((hand(&h, B), h.player(B).unwrap().life), (q, 20 - y as i32));
            }
            61743 => assert_eq!(h.damage_on(b), 3 * x * y),
            63290 => assert_eq!([a, b].map(|id| h.counter_count(id, PLUS)), [3 * x, 3 * y]),
            64744 => assert_eq!(
                (
                    hand(&h, B),
                    h.is_tapped(b),
                    h.counter_count(b, CounterType::Stun)
                ),
                (p, v, y)
            ),
            64838 => {
                for (i, legal) in [u, v].into_iter().enumerate() {
                    assert_eq!(h.counter_count(id(i), PLUS), legal as u32);
                    assert_eq!(
                        h.object_has_ability(id(i), &StaticAbility::trample()),
                        legal
                    );
                }
            }
            68659 => assert_eq!(damage(), [3 * x * y, 3 * x * y]),
            // The life gain does not target. It applies whenever the spell resolves,
            // including when the opponent becomes illegal but the creature remains legal.
            75672 => assert_eq!(
                (
                    h.current_power(a),
                    h.player(A).unwrap().life,
                    h.player(B).unwrap().life
                ),
                (
                    Some(3 - 3 * x as i32),
                    20 + 2 * i32::from(u || v),
                    20 - 2 * y as i32
                )
            ),
            _ => unreachable!(),
        }
    }
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn restrict(c: &Case) {
    for changed in [false, true] {
        let mut g = game();
        let a = card(&mut g, Creature, A, BF);
        let b = card(
            &mut g,
            if c.id == 14256 { Artifact } else { Creature },
            B,
            BF,
        );
        match c.id {
            31934 | 31939 => {
                let multi = c.id == 31934 && changed;
                let d = real(if multi {
                    "Send to Sleep"
                } else {
                    "Giant Growth"
                });
                let id = g.create_object_from_definition(&d, B, Zone::Stack);
                let p = d.spell_effect.as_ref().unwrap();
                let r = requirements(&g, p, B, Some(id), None);
                let mut e = StackEntry::new(id, B);
                e.targets = if multi { vec![O(a), O(b)] } else { vec![O(a)] };
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                if multi {
                    hide(&mut g, O(b));
                    let src = g.create_object_from_definition(&c.def, A, BF);
                    let effects = c
                        .def
                        .abilities
                        .iter()
                        .find_map(|a| match &a.kind {
                            AbilityKind::Triggered(t) => Some(t.effects.clone()),
                            _ => None,
                        })
                        .unwrap();
                    let r = requirements(&g, &effects, A, Some(src), None);
                    assert!(!r[0].legal_targets.contains(&O(id)));
                    continue;
                }
                let src = stage(&mut g, c, vec![O(id)], &[]);
                if changed {
                    hide(&mut g, O(src));
                }
                solve(&mut g);
                assert_eq!(g.stack[0].targets, vec![O(if changed { a } else { src })]);
            }
            20963 | 60002 => {
                if c.id == 20963 {
                    g.tap(b);
                }
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.object_mut(id).unwrap().ensure_aura_cast_spell_effect();
                let p = g.object(id).unwrap().spell_effect_owned().unwrap();
                let r = requirements(&g, &p, A, Some(id), None);
                if c.id == 20963 {
                    assert!(!r[0].legal_targets.contains(&O(a)));
                }
                let mut e = StackEntry::new(id, A).with_targets(vec![O(b)]);
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                if changed {
                    if c.id == 20963 {
                        g.untap(b);
                    } else {
                        hide(&mut g, O(b));
                    }
                }
                solve(&mut g);
                trigger(&mut g);
                if c.id == 20963 {
                    assert_eq!(g.current_controller(b), Some(A));
                } else {
                    assert_eq!(g.stack.len(), usize::from(!changed));
                    if !changed {
                        solve(&mut g);
                    }
                    assert_eq!(tokens(&g), usize::from(!changed));
                    assert_eq!(g.is_tapped(b), !changed);
                }
            }
            51703 => {
                if changed {
                    hide(&mut g, P(B));
                }
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, A));
                solve(&mut g);
                trigger(&mut g);
                assert_eq!(g.stack.len(), usize::from(!changed));
                if !changed {
                    solve(&mut g);
                }
                assert_eq!(g.player(B).unwrap().life, if changed { 20 } else { 18 });
            }
            75104 => {
                let s = g.create_object_from_definition(&c.def, A, BF);
                g.add_counters(s, CounterType::MinusOneMinusOne, 1).unwrap();
                super::myriad::fund(&mut g, "g");
                if changed {
                    card(&mut g, Artifact, B, BF);
                }
                assert_eq!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if *source==s)),changed);
            }
            59395 => {
                let ids = [0, 1, 2].map(|_| card(&mut g, Creature, A, GY));
                stage(&mut g, c, ids.map(O).to_vec(), &[]);
                let n = if changed { 1 } else { 2 };
                for &id in &ids[n..] {
                    hide(&mut g, O(id));
                }
                solve(&mut g);
                assert_eq!(g.battlefield.len(), 2 + n);
                assert!(g.player(A).unwrap().library.is_empty());
            }
            55167 | 55169 | 71901 | 71902 => {
                let ts = if c.id == 71901 {
                    vec![O(a)]
                } else {
                    vec![O(a), O(b)]
                };
                stage(&mut g, c, ts, &[]);
                if changed {
                    if c.id < 71901 {
                        change(&mut g, b, Modification::ChangeController(A));
                        assert_eq!(g.current_controller(a), g.current_controller(b));
                    } else {
                        g.add_counters(a, PLUS, 1).unwrap();
                        assert_ne!(g.current_toughness(a), g.current_toughness(b));
                    }
                }
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&a), changed && c.id != 71901);
                assert_eq!(g.battlefield.contains(&b), changed || c.id == 71901);
                if c.id < 71901 {
                    assert_eq!(
                        (hand(&g, A), hand(&g, B)),
                        if changed { (0, 0) } else { (1, 1) }
                    );
                }
            }
            _ => {
                if c.id == 55061 {
                    g.tap(b);
                }
                if c.id == 3032 {
                    combat(&mut g, b);
                }
                stage(&mut g, c, vec![O(b)], &[]);
                if changed {
                    match c.id {
                        3032 => g.combat = None,
                        4827 => {
                            g.tap(b);
                        }
                        55061 => g.untap(b),
                        14256 => change(&mut g, b, Modification::AddCardTypes(vec![Creature])),
                        _ => change(&mut g, b, Modification::AddCardTypes(vec![Artifact])),
                    }
                }
                assert_eq!(validate(&g, &g.stack[0]).unwrap().2, changed);
                solve(&mut g);
                match c.id {
                    3032 => assert_eq!(g.damage_on(b), if changed { 0 } else { 3 }),
                    4827 => assert_eq!(g.player(B).unwrap().life, if changed { 20 } else { 17 }),
                    _ => assert_eq!(g.battlefield.contains(&b), changed),
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "single" => single(c),
        "pair" => pair(c),
        "restrict" => restrict(c),
        _ => unreachable!(),
    }
}
