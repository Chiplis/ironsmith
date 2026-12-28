//! Inspect real card target requirements before adding late candidates. Resolve
//! the whole printed program in one call, checking choices and final locations.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ColorSet, CombatState, DecisionMaker, ManaCost,
    StackEntry, Target,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with,
    },
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
struct Pick<'a> {
    order: &'a [ObjectId],
    no: bool,
    seen: Vec<PlayerId>,
}
impl DecisionMaker for Pick<'_> {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        panic!("unexpected target during resolution")
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.seen.push(c.player);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.id)
            .collect();
        ids.sort_by_key(|x| self.order.iter().position(|i| i == x).unwrap_or(usize::MAX));
        let desired = ids.iter().filter(|id| self.order.contains(id)).count();
        let n = if self.no {
            c.min
        } else if self.order.is_empty() {
            c.max.unwrap_or(ids.len())
        } else {
            desired.max(c.min)
        };
        ids.truncate(n.min(c.max.unwrap_or(ids.len())));
        ids
    }
}
fn resolve(g: &mut GameState, order: &[ObjectId], no: bool) -> Vec<PlayerId> {
    let mut dm = Pick {
        order,
        no,
        seen: vec![],
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    dm.seen
}
fn body(n: &str, p: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, 12))
        .mana_cost(ManaCost::from_generic(p as u32))
}
fn protected(g: &mut GameState, p: PlayerId, power: i32) -> ObjectId {
    g.create_object_from_definition(
        &body("Shielded", power)
            .hexproof()
            .shroud()
            .protection_from(ColorSet::WHITE)
            .protection_from(ColorSet::BLACK)
            .protection_from(ColorSet::GREEN)
            .build(),
        p,
        BF,
    )
}
fn start(g: &mut GameState, c: &Case, index: usize, t: Option<Target>) -> ObjectId {
    let face = match c.id {
        57509 | 57510 | 57512 => Some("Deadly Vanity"),
        22770 => Some("Away"),
        51624 => Some("Riches"),
        _ => None,
    };
    let d = if let Some(n) = face {
        c.faces.iter().find(|d| d.card.name == n).unwrap()
    } else {
        &c.def
    };
    let spell = d.spell_effect.is_some();
    let src = g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else if matches!(c.id, 30041 | 30042) {
            GY
        } else {
            BF
        },
    );
    let program = if let Some(p) = &d.spell_effect {
        p.clone()
    } else {
        let v: Vec<_> = d
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                AbilityKind::Activated(t) => Some(t.effects.clone()),
                _ => None,
            })
            .collect();
        if index == usize::MAX {
            v.last().unwrap().clone()
        } else {
            v[index].clone()
        }
    };
    let modes = (c.id == 17895).then_some(vec![0]);
    let req = requirements(g, &program, A, Some(src), modes.as_deref());
    assert_eq!(
        req.len(),
        usize::from(t.is_some()),
        "unexpected target count"
    );
    let mut entry = if spell {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, program)
    };
    if let Some(t) = t {
        assert!(req[0].legal_targets.contains(&t));
        entry.target_assignments = build_target_assignments(&req, &[t], 0).unwrap();
        entry.targets = vec![t];
    }
    if c.id == 38133 {
        g.object_mut(src).unwrap().x_value = Some(3);
        entry = entry.with_x(3);
    }
    g.push_to_stack(entry.with_chosen_modes(modes));
    src
}
fn bounce(c: &Case) {
    let mut g = game();
    let src = if c.id == 22435 {
        // Use the real entry event so "sacrifice it" can resolve its referent.
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let sid = g.object(spell).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(spell, A));
        resolve(&mut g, &[], false);
        let mut q = ironsmith::TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(
            &mut g,
            &mut q,
            &mut ironsmith::decision::SelectFirstDecisionMaker,
        )
        .unwrap();
        assert_eq!(g.stack.len(), 1);
        g.find_object_by_stable_id(sid).unwrap()
    } else {
        start(&mut g, c, if c.id == 6222 { 1 } else { 0 }, None)
    };
    if matches!(c.id, 62306 | 62308) {
        let other = start(&mut g, c, 0, None);
        resolve(&mut g, &[src], false);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        resolve(&mut g, &[other], false);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        assert!(g.battlefield.is_empty());
        return;
    }
    if matches!(c.id, 1956 | 63076) {
        resolve(&mut g, &[], false);
        assert_eq!(g.battlefield.contains(&src), c.id == 1956);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id == 63076));
        return;
    }
    let old = creature(&mut g, "Other", 2, 3);
    let x = protected(&mut g, A, 3);
    if matches!(c.id, 6222 | 39790 | 65947 | 22435) {
        let mut h = g.clone();
        resolve(&mut h, &[], true);
        assert!(h.battlefield.contains(&x) && h.battlefield.contains(&old));
        assert_eq!(h.battlefield.contains(&src), c.id != 22435);
        assert!(h.player(A).unwrap().hand.is_empty());
    }
    let extra = c.id == 63077;
    let order = if extra { vec![x, old] } else { vec![x] };
    let seen = resolve(&mut g, &order, false);
    assert!(seen.contains(&A));
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.player(A).unwrap().hand.len(), order.len());
    assert_eq!(g.battlefield.contains(&old), !extra && c.id != 68647);
    if c.id == 68647 {
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2)
    } else {
        assert!(g.battlefield.contains(&src))
    }
}
fn least(c: &Case) {
    for n in 0..=if matches!(c.id, 18648 | 49690) { 2 } else { 0 } {
        let mut g = game();
        let big = creature(&mut g, "Big", 4, 5);
        let a = g.create_object_from_definition(
            &if n > 0 {
                body("A", 1).indestructible()
            } else {
                body("A", 1)
            }
            .build(),
            A,
            BF,
        );
        start(&mut g, c, 0, None);
        let b = if n == 2 {
            g.create_object_from_definition(&body("B", 1).indestructible().build(), B, BF)
        } else {
            protected(&mut g, B, 1)
        };
        resolve(&mut g, &[if n == 1 { a } else { b }], false);
        assert!(g.battlefield.contains(&a) && g.battlefield.contains(&big));
        assert_eq!(g.battlefield.contains(&b), n == 2);
    }
}
fn sweep(c: &Case) {
    let mut g = game();
    let fell = matches!(c.id, 23297 | 23299);
    let a = if c.id == 10439 {
        g.create_object_from_definition(&body("Durable", 2).indestructible().build(), A, BF)
    } else {
        creature(&mut g, "First", 2, 3)
    };
    start(&mut g, c, 0, fell.then_some(Target::Object(a)));
    if fell {
        g.add_counters(a, CounterType::PlusOnePlusOne, 1);
    }
    let x = protected(&mut g, B, if fell { 4 } else { 2 });
    let y = creature(&mut g, "Other", 3, 3);
    let judgment = matches!(c.id, 10439 | 10440);
    if c.id == 18896 {
        let mut h = g.clone();
        resolve(&mut h, &[], true);
        assert!(h.battlefield.is_empty());
    }
    if matches!(c.id, 57509 | 57510 | 57512) {
        let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
            .card_types(vec![CardType::Planeswalker])
            .loyalty(5)
            .hexproof()
            .build();
        let w = g.create_object_from_definition(&walker, B, BF);
        let mut h = g.clone();
        resolve(&mut h, &[w], false);
        assert!(h.battlefield.contains(&w));
        assert_eq!(h.battlefield.len(), 1);
    }
    resolve(&mut g, &[x, y], false);
    assert_eq!(g.battlefield.contains(&x), !fell);
    assert_eq!(g.battlefield.contains(&a), fell || c.id == 10439);
    assert_eq!(g.battlefield.contains(&y), fell || judgment);
    assert_eq!(
        g.battlefield.len(),
        if fell || judgment {
            2 + usize::from(c.id == 10439)
        } else {
            1
        }
    );
}
fn random(c: &Case) {
    let feng = matches!(c.id, 30041 | 30042);
    let devils = matches!(c.id, 11025 | 11026);
    let lottery = matches!(c.id, 67302 | 67303);
    let mut g = game();
    let d = if devils {
        CardDefinitionBuilder::new(CardId::new(), "Instant")
            .card_types(vec![CardType::Instant])
            .build()
    } else {
        body("Creature", 2).build()
    };
    let zone = if feng || devils { GY } else { BF };
    let x = g.create_object_from_definition(&d, A, zone);
    start(&mut g, c, if feng { usize::MAX } else { 0 }, None);
    let y = if zone == GY {
        g.create_object_from_definition(&d, A, GY)
    } else {
        protected(&mut g, B, 3)
    };
    if lottery {
        g.tap(y);
    }
    let key = g.object(y).unwrap().stable_id;
    let mut seen = [false; 2];
    for i in 1..=24 {
        let mut h = g.clone();
        h.set_random_seed(i);
        resolve(&mut h, &[], false);
        let id = h.find_object_by_stable_id(key).unwrap();
        let late = if zone == GY {
            assert_eq!(h.player(A).unwrap().hand.len(), 1);
            h.player(A).unwrap().hand.contains(&id)
        } else {
            assert_eq!(h.battlefield.len(), 1);
            assert_ne!(h.battlefield.contains(&x), h.battlefield.contains(&y));
            let saved = h.battlefield.contains(&y);
            if saved && lottery {
                assert!(!h.is_tapped(y));
                assert_eq!(h.current_controller(y), Some(A));
                assert!(h.current_has_static_ability_id(
                    y,
                    ironsmith::static_abilities::StaticAbilityId::Haste
                ));
            }
            saved
        };
        seen[usize::from(late)] = true;
        if seen == [true, true] {
            break;
        }
    }
    assert_eq!(seen, [true, true], "both candidates should be eligible");
}
fn player(c: &Case) {
    let mut g = game();
    let balance = c.id == 4936;
    let rich = c.id == 51624;
    let collapse = c.id == 63434;
    let settle = matches!(c.id, 57875 | 57878);
    let doom = c.id == 13806;
    let combat = matches!(c.id, 10433 | 20990 | 26744) || settle;
    if combat {
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::DeclareAttackers);
    }
    if balance {
        creature(&mut g, "Alice", 1, 1);
    }
    let a = g.create_object_from_definition(&body("Ordinary", 1).build(), B, BF);
    let attacking = if combat {
        let x = protected(&mut g, B, 3);
        g.remove_summoning_sickness(x);
        g.tap(x);
        let mut state = CombatState::default();
        state.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        g.mark_creature_attacked_this_turn(x);
        if c.id == 20990 {
            g.remove_summoning_sickness(a);
            g.tap(a);
            state.attackers.push(AttackerInfo {
                creature: a,
                target: AttackTarget::Player(A),
            });
            g.mark_creature_attacked_this_turn(a);
        }
        g.combat = Some(state);
        Some(x)
    } else {
        None
    };
    start(
        &mut g,
        c,
        0,
        (!(balance || rich || doom)).then_some(Target::Player(B)),
    );
    if collapse {
        for t in [CardType::Artifact, CardType::Land] {
            g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Protected")
                    .card_types(vec![t])
                    .hexproof()
                    .build(),
                B,
                BF,
            );
        }
        resolve(&mut g, &[], false);
        assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
        assert_eq!(g.player(B).unwrap().life, 18);
        assert!(g.battlefield.contains(&a));
        return;
    }
    let x = attacking.unwrap_or_else(|| protected(&mut g, B, 3));
    let y = if c.id == 15707 {
        Some(protected(&mut g, B, 2))
    } else {
        None
    };
    let mut choose = vec![if balance { a } else { x }];
    choose.extend(y);
    let seen = resolve(&mut g, &choose, false);
    if matches!(c.id, 17895 | 20990 | 22770 | 51624) {
        assert!(seen.contains(&B), "opponent must choose");
    }
    assert!(g.battlefield.contains(&a));
    if rich {
        assert_eq!(g.current_controller(x), Some(A));
        assert_eq!(g.current_controller(a), Some(B));
    } else {
        assert!(!g.battlefield.contains(&x));
        if settle || c.id == 17895 {
            assert_eq!(g.exile.len(), 1);
        } else {
            assert_eq!(
                g.player(B).unwrap().graveyard.len(),
                1 + usize::from(y.is_some())
            );
        }
    }
    if c.id == 20990 {
        assert_eq!(g.battlefield.len(), 13);
    }
    if doom {
        assert_eq!(g.player(B).unwrap().life, 18);
    }
}
fn damage(c: &Case) {
    for last in if c.id == 2430 {
        vec![false, true]
    } else {
        vec![true]
    } {
        let mut g = game();
        let ally = creature(&mut g, "Ally", 2, 12);
        let x =
            g.create_object_from_definition(&body("Enemy", 2).hexproof().shroud().build(), B, BF);
        let amount = match c.id {
            38133 => 3,
            10856 => 6,
            2430 if last => 2,
            2430 => 1,
            _ => 10,
        };
        let walker = if c.id == 10794 {
            Some(
                g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Walker")
                        .card_types(vec![CardType::Planeswalker])
                        .loyalty(15)
                        .hexproof()
                        .build(),
                    B,
                    BF,
                ),
            )
        } else {
            None
        };
        start(
            &mut g,
            c,
            if last { usize::MAX } else { 0 },
            Some(Target::Player(B)),
        );
        let shield = if c.id == 38133 {
            Some(protected(&mut g, B, 5))
        } else {
            None
        };
        resolve(&mut g, &[], false);
        assert_eq!(g.player(B).unwrap().life, 20 - amount);
        assert_eq!(g.damage_on(ally), 0);
        if let Some(w) = walker {
            assert_eq!(g.counter_count(w, CounterType::Loyalty), 5);
        }
        if let Some(z) = shield {
            assert_eq!(g.damage_on(z), 0);
        }
        if c.id == 2430 && last {
            assert!(!g.battlefield.contains(&x));
        } else {
            assert_eq!(g.damage_on(x), amount as u32);
        }
    }
}
fn grave(c: &Case) {
    let mut g = game();
    start(&mut g, c, if c.id == 39026 { 1 } else { 0 }, None);
    let land = CardDefinitionBuilder::new(CardId::new(), "Island")
        .card_types(vec![CardType::Land])
        .build();
    let instant = CardDefinitionBuilder::new(CardId::new(), "Instant")
        .card_types(vec![CardType::Instant])
        .build();
    let card = body("Fresh", 1).build();
    if matches!(c.id, 7122 | 14305 | 16687 | 19542 | 19543 | 29083) {
        if c.id == 14305 {
            let mut h = g.clone();
            let x = h.create_object_from_definition(&card, A, GY);
            resolve(&mut h, &[], false);
            assert!(!h.player(A).unwrap().graveyard.contains(&x));
            assert_eq!(h.battlefield.len(), 2);
            assert!(h.player(B).unwrap().graveyard.is_empty());
        }
        let a = g.create_object_from_definition(&card, A, GY);
        let other = if matches!(c.id, 16687 | 19542 | 19543) {
            body("Other", 1).build()
        } else {
            body("Other", 2).build()
        };
        let b = g.create_object_from_definition(&other, if c.id == 14305 { B } else { A }, GY);
        let key = g.object(b).unwrap().stable_id;
        let mut ids = vec![b];
        if !matches!(c.id, 16687 | 19543) {
            ids.push(a);
        }
        if c.id == 29083 {
            ids.push(g.create_object_from_definition(&body("Third", 3).build(), A, GY));
        }
        resolve(&mut g, &ids, false);
        let current = g.find_object_by_stable_id(key).unwrap();
        if c.id == 16687 {
            assert!(g.player(A).unwrap().hand.contains(&current));
        } else {
            assert!(g.battlefield.contains(&current));
        }
        assert_eq!(
            g.player(A).unwrap().graveyard.contains(&a),
            matches!(c.id, 16687 | 19543)
        );
        if c.id == 7122 {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        if c.id == 14305 {
            assert_eq!(g.current_controller(current), Some(B));
        }
        assert_eq!(
            g.battlefield.len(),
            match c.id {
                14305 | 29083 => 3,
                19542 => 2,
                _ => 1,
            }
        );
        return;
    }
    let count = match c.id {
        396 | 39026 | 22201 => 2,
        7724 | 63608 | 63609 => 4,
        _ => 3,
    };
    let both = matches!(c.id, 22201 | 7724);
    let sudden = matches!(c.id, 63608 | 63609);
    let cases = match c.id {
        63608 => vec![vec![&land], vec![&card]],
        63609 => vec![vec![&card, &land]],
        28315 => vec![vec![&card], vec![&land]],
        7724 => vec![vec![&instant, &instant]],
        22201 => vec![vec![&card], vec![]],
        _ => vec![vec![&card]],
    };
    for chosen in cases {
        let mut h = g.clone();
        let owner = if c.id == 22201 { B } else { A };
        let mut keys = vec![];
        for d in &chosen {
            let x = h.create_object_from_definition(d, owner, Zone::Library);
            keys.push(h.object(x).unwrap().stable_id);
        }
        for p in if both { vec![A, B] } else { vec![A] } {
            let filler = if sudden || c.id == 28315 || c.id == 396 {
                &instant
            } else {
                &land
            };
            for _ in h.player(p).unwrap().library.len()..count {
                h.create_object_from_definition(filler, p, Zone::Library);
            }
        }
        resolve(&mut h, &[], false);
        assert!(h.player(A).unwrap().library.is_empty());
        if both {
            assert!(h.player(B).unwrap().library.is_empty());
        }
        for key in keys {
            let x = h.find_object_by_stable_id(key).unwrap();
            if c.id == 22201 {
                assert!(h.battlefield.contains(&x));
                assert_eq!(h.current_controller(x), Some(A));
            } else {
                assert!(h.player(A).unwrap().hand.contains(&x));
            }
        }
        if c.id == 22201 {
            assert_eq!(h.battlefield.len(), chosen.len());
        } else {
            assert_eq!(h.player(A).unwrap().hand.len(), chosen.len());
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "bounce" => bounce(c),
        "least" => least(c),
        "sweep" => sweep(c),
        "random" => random(c),
        "player" => player(c),
        "damage" => damage(c),
        "grave" => grave(c),
        _ => unreachable!(),
    }
}
