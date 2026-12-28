//! Resolve announced spells and abilities with different subsets of targets.
//! Shroud keeps an illegal permanent observable throughout resolution.
use super::*;
use CardType::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus, Stun};
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, EffectContext, EffectExecutor, ManaCost, ManaSymbol, Modification, StackEntry,
    StaticAbility, Subtype, Supertype, Target, Until,
    continuous::EffectTarget,
    decision::SelectFirstDecisionMaker as First,
    effects::ApplyContinuousEffect,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        resolve_stack_entry_with, validate_stack_entry_targets,
    },
    object::AttachmentTarget,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body(p: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::Black,
            ManaSymbol::Red,
        ]))
        .subtypes(vec![Subtype::Beast])
        .power_toughness(PowerToughness::fixed(p, 7))
        .build()
}
fn cards(g: &mut GameState, p: PlayerId) {
    let d = body(1);
    for _ in 0..7 {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn shroud(g: &mut GameState, id: ObjectId) {
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn protect(g: &mut GameState) {
    g.create_object_from_definition(&real("Leyline of Sanctity"), B, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
}
struct Choose(Vec<Target>);
impl ironsmith::DecisionMaker for Choose {
    fn decide_targets(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        assert!(
            self.0
                .iter()
                .all(|t| ctx.requirements.iter().any(|r| r.legal_targets.contains(t)))
        );
        self.0.clone()
    }
}
fn bind(c: &Case, g: &mut GameState, t: Vec<Target>) -> ObjectId {
    let spell = c.def.spell_effect.is_some();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else if c.id == 69739 {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    let x = match c.id {
        23721 | 23724 => Some(10),
        48560 | 63647 => Some(2),
        _ => None,
    };
    if let Some(n) = x {
        g.object_mut(id).unwrap().x_value = Some(n);
    }
    let (mut e, p) = if let Some(p) = &c.def.spell_effect {
        (StackEntry::new(id, A), p)
    } else {
        let mut choices = c.def.abilities.iter().enumerate().filter_map(|(i, a)| {
            let p = match &a.kind {
                AbilityKind::Triggered(a) => &a.effects,
                AbilityKind::Activated(a) => &a.effects,
                _ => return None,
            };
            let r = reqs(g, p, A, Some(id), None);
            if r.is_empty() || build_target_assignments(&r, &t, 0).is_err() {
                return None;
            }
            Some((
                StackEntry::ability(id, A, p.clone()).with_ability_index(i),
                p,
            ))
        });
        let chosen = choices.next().expect("matching ability");
        assert!(choices.next().is_none());
        chosen
    };
    let r = reqs(g, p, A, Some(id), None);
    e.target_assignments = build_target_assignments(&r, &t, 0).unwrap();
    if matches!(c.id, 761 | 30812 | 73145) {
        let mut dup = t.clone();
        dup[1] = dup[0];
        assert!(build_target_assignments(&r, &dup, 0).is_err());
        assert!(build_target_assignments(&r, &t[1..], 0).is_err());
    }
    if matches!(
        c.id,
        25384 | 28878 | 33472 | 61826 | 62865 | 14578 | 31777 | 24961
    ) {
        assert!(build_target_assignments(&r, &t[..1], 0).is_err());
    }
    e.targets = t;
    e.x_value = x;
    g.push_to_stack(e);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
    id
}
fn finish(g: &mut GameState, bad: bool) {
    assert_eq!(
        validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2,
        bad,
        "all targets illegal"
    );
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    assert!(g.stack.is_empty());
    g.refresh_continuous_state().unwrap();
}
fn board(c: &Case) {
    let n = match c.id {
        761 | 30812 => 6,
        18047 | 32796 | 57779 | 76047 | 75184 | 9700 | 73145 => 3,
        _ => 2,
    };
    let mut g = game();
    cards(&mut g, A);
    let blocker = creature(&mut g, "Attacker", 3, 9);
    let mut d = body(2);
    if c.id == 38115 {
        d = real("Forest");
    }
    if c.id == 48560 {
        d = real("Bonesplitter");
    }
    let mut ids = vec![];
    let mut gear = vec![];
    for i in 0..n {
        let owner = if i == 0 && matches!(c.id, 892 | 9700 | 59684 | 21790 | 55171) {
            A
        } else {
            B
        };
        let id = g.create_object_from_definition(&d, owner, Zone::Battlefield);
        if c.id == 64848 {
            g.tap(id);
        }
        if c.id == 25367 {
            let eq =
                g.create_object_from_definition(&real("Bonesplitter"), owner, Zone::Battlefield);
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(id)));
            gear.push(eq);
        }
        ids.push(id);
    }
    let grave = if matches!(c.id, 23721 | 23724) {
        let id = g.create_object_from_definition(&body(2), A, Zone::Graveyard);
        Some(g.object(id).unwrap().stable_id)
    } else {
        None
    };
    if matches!(c.id, 23724 | 48675 | 65299) {
        let mut no = g.clone();
        bind(c, &mut no, vec![]);
        finish(&mut no, false);
        match c.id {
            23724 => assert!(
                no.player(A)
                    .unwrap()
                    .graveyard
                    .iter()
                    .all(|&x| !no.current_card_types(x).unwrap().contains(&Creature))
            ),
            48675 => assert_eq!(no.player(A).unwrap().hand.len(), 1),
            _ => assert_eq!(no.player(A).unwrap().life, 22),
        }
    }
    if matches!(c.id, 12537 | 41049) {
        let mut same = g.clone();
        bind(c, &mut same, vec![O(ids[0]); 2]);
        finish(&mut same, false);
        assert_eq!(
            same.calculated_power(ids[0]),
            Some(if c.id == 12537 { 4 } else { 5 })
        );
        assert_eq!(
            same.calculated_toughness(ids[0]),
            Some(if c.id == 12537 { 9 } else { 10 })
        );
    }
    let targets = ids.iter().copied().map(O).collect::<Vec<_>>();
    if c.id == 9700 {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(ironsmith::Step::Upkeep);
        let mut q = ironsmith::TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 1);
        ironsmith::game_loop::put_triggers_on_stack_with_dm(
            &mut g,
            &mut q,
            &mut Choose(targets.clone()),
        )
        .unwrap();
        assert_eq!(g.stack[0].object_id, src);
        assert_eq!(g.stack[0].targets, targets);
        assert!(ids.iter().all(|x| g.battlefield.contains(x)));
    } else {
        bind(c, &mut g, targets);
    }
    if c.id == 55171 {
        let mut tr = g.clone();
        tr.set_current_controller(ids[1], A).unwrap();
        assert!(ids.iter().all(|&id| tr.current_controller(id) == Some(A)));
        finish(&mut tr, true);
        assert!(ids.iter().all(|x| tr.battlefield.contains(x)));
    }
    let all = (1usize << n) - 1;
    for mask in 0..=all {
        if n > 3 && !matches!(mask, 0 | 1 | 21 | 62 | 63) {
            continue;
        }
        let mut tr = g.clone();
        for (i, &x) in ids.iter().enumerate() {
            if mask & (1 << i) != 0 {
                shroud(&mut tr, x);
            }
        }
        finish(&mut tr, mask == all);
        let resolved = mask != all;
        if matches!(c.id, 75184 | 9700) {
            assert_eq!(
                ids.iter().filter(|x| !tr.battlefield.contains(*x)).count(),
                usize::from(resolved),
                "destruction count with illegal-target mask {mask}"
            );
        }
        if let Some(k) = grave {
            let now = tr.find_object_by_stable_id(k).unwrap();
            assert_eq!(tr.battlefield.contains(&now), resolved);
        }
        match c.id {
            38115 => assert_eq!(tr.damage_on(blocker), if resolved { 4 } else { 0 }),
            9276 | 48675 | 54063 => {
                assert_eq!(tr.player(A).unwrap().hand.len(), usize::from(resolved))
            }
            65299 => assert_eq!(tr.player(A).unwrap().life, if resolved { 22 } else { 20 }),
            48560 => assert_eq!(
                tr.battlefield
                    .iter()
                    .filter(|&&x| tr.current_has_subtype(x, Subtype::Pest))
                    .count(),
                if resolved { 4 } else { 0 }
            ),
            75073 => assert_eq!(
                ids.iter().map(|&x| tr.counter_count(x, Stun)).sum::<u32>(),
                if resolved { 2 } else { 0 }
            ),
            _ => {}
        }
        for (i, &x) in ids.iter().enumerate() {
            let ok = mask & (1 << i) == 0;
            let power = |n: i32| assert_eq!(tr.calculated_power(x), Some(if ok { n } else { 2 }));
            let toughness =
                |n: i32| assert_eq!(tr.calculated_toughness(x), Some(if ok { n } else { 7 }));
            match c.id {
                761 | 892 | 55171 | 9276 | 30812 | 73145 | 38115 | 48560 | 23721 | 23724 => {
                    let key = g.object(x).unwrap().stable_id;
                    let after = tr.find_object_by_stable_id(key).unwrap();
                    let dest = if !ok {
                        Zone::Battlefield
                    } else if matches!(c.id, 761 | 892 | 55171 | 9276) {
                        Zone::Hand
                    } else {
                        Zone::Graveyard
                    };
                    assert_eq!(tr.object(after).unwrap().zone, dest);
                }
                75184 | 9700 => {
                    if !ok {
                        assert!(tr.battlefield.contains(&x));
                    }
                }
                18047 | 23198 | 25367 | 54063 | 75073 => {
                    assert_eq!(tr.is_tapped(x), ok);
                    if c.id == 25367 {
                        assert_eq!(tr.object(gear[i]).unwrap().attached_to.is_none(), ok);
                    }
                    if c.id == 54063 {
                        assert_eq!(tr.counter_count(x, Stun), u32::from(ok));
                    }
                    if c.id == 75073 && !ok {
                        assert_eq!(tr.counter_count(x, Stun), 0);
                    }
                }
                12537 | 32796 | 69559 | 21790 => {
                    let amount = match c.id {
                        32796 => i as u32 + 1,
                        21790 => 3,
                        _ => 1,
                    };
                    assert_eq!(tr.counter_count(x, Plus), if ok { amount } else { 0 });
                }
                38327 | 59684 => {
                    let delta = if i == 0 { 1 } else { -1 };
                    power(2 + delta);
                    toughness(7 + delta);
                }
                41049 => {
                    power(if i == 0 { 5 } else { 2 });
                    toughness(if i == 0 { 7 } else { 10 });
                }
                48675 => {
                    power(3);
                    toughness(3);
                    assert_eq!(
                        tr.current_has_subtype(x, Subtype::Illusion),
                        ok,
                        "Illusion subtype on target {i} with illegal-target mask {mask}"
                    );
                }
                49971 | 64848 => {
                    power(4);
                    toughness(9);
                    if c.id == 64848 {
                        assert_ne!(tr.is_tapped(x), ok);
                    } else {
                        assert_eq!(tr.object_has_ability(x, &StaticAbility::trample()), ok);
                    }
                }
                65299 => {
                    power(3);
                    toughness(9);
                }
                57779 => assert_eq!(tr.damage_on(x), if ok { i as u32 + 2 } else { 0 }),
                61203 | 76047 => {
                    assert_eq!(tr.damage_on(x), u32::from(ok));
                    assert_eq!(
                        ironsmith::can_block(
                            tr.object(blocker).unwrap(),
                            tr.object(x).unwrap(),
                            &tr
                        ),
                        !ok
                    );
                }
                _ => unreachable!(),
            }
        }
    }
}
fn mixed(c: &Case) {
    let mut g = game();
    let (first, last) = match c.id {
        62865 => (Artifact, Enchantment),
        33472 => (Land, Creature),
        _ => (Creature, Land),
    };
    if c.id == 25384 {
        g.player_mut(A).unwrap().life -= 3;
    }
    let mut d = body(2);
    d.card.card_types = vec![first];
    let a = g.create_object_from_definition(&d, B, Zone::Battlefield);
    d.card.card_types = vec![last];
    let b = g.create_object_from_definition(&d, B, Zone::Battlefield);
    if matches!(c.id, 25384 | 28878 | 62865) {
        let mut same = game();
        d.card.card_types.push(first);
        let x = same.create_object_from_definition(&d, B, Zone::Battlefield);
        bind(c, &mut same, vec![O(x), O(x)]);
        finish(&mut same, false);
        assert!(!same.battlefield.contains(&x));
    }
    let keys = [a, b].map(|x| g.object(x).unwrap().stable_id);
    bind(c, &mut g, vec![O(a), O(b)]);
    for mask in 0..4 {
        let mut tr = g.clone();
        if mask & 1 != 0 {
            shroud(&mut tr, a);
        }
        if mask & 2 != 0 {
            shroud(&mut tr, b);
        }
        finish(&mut tr, mask == 3);
        for (i, k) in keys.iter().enumerate() {
            let x = tr.find_object_by_stable_id(*k).unwrap();
            let legal = mask & (1 << i) == 0;
            if i == 1 && c.id == 33472 {
                assert_eq!(tr.damage_on(x), if legal { 13 } else { 0 });
            } else {
                assert_eq!(
                    tr.object(x).unwrap().zone,
                    if !legal {
                        Zone::Battlefield
                    } else if c.id == 28878 {
                        Zone::Exile
                    } else {
                        Zone::Graveyard
                    }
                );
            }
        }
    }
}
fn grave(c: &Case) {
    let draw = matches!(c.id, 24665 | 24774 | 25051 | 28465 | 28468 | 71752);
    let shuffle = matches!(c.id, 57743 | 70154);
    let mut g = game();
    cards(&mut g, A);
    let mut d = body(2);
    if c.id == 25051 {
        d.card.card_types.push(Artifact);
    }
    let ids = [0, 1].map(|_| g.create_object_from_definition(&d, A, Zone::Graveyard));
    let keys = ids.map(|x| g.object(x).unwrap().stable_id);
    for n in [0, 2] {
        if n == 0 && c.id == 46780 {
            continue;
        }
        let mut base = g.clone();
        let src = bind(c, &mut base, ids[..n].iter().copied().map(O).collect());
        let key = base.object(src).unwrap().stable_id;
        for mask in 0..1usize << n {
            let mut tr = base.clone();
            let lost = n > 0 && mask == 3;
            for (i, &x) in ids.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    tr.move_object_by_effect(x, Zone::Exile).unwrap();
                }
            }
            finish(&mut tr, lost);
            let count = n - mask.count_ones() as usize;
            let spell = tr.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                tr.object(spell).unwrap().zone,
                if lost {
                    Zone::Graveyard
                } else {
                    match c.id {
                        57743 => Zone::Library,
                        57368 | 57369 | 73425 | 46780 => Zone::Exile,
                        _ => Zone::Graveyard,
                    }
                }
            );
            if draw || n == 2 {
                let hand = if lost || shuffle {
                    0
                } else if c.id == 71752 {
                    count + 1
                } else if draw {
                    1
                } else if c.id == 46780 {
                    usize::from(mask & 1 == 0)
                } else {
                    count
                };
                assert_eq!(tr.player(A).unwrap().hand.len(), hand);
            }
            if c.id == 30140 {
                assert_eq!(tr.player(B).unwrap().life, if lost { 20 } else { 18 });
            }
            if matches!(c.id, 30140 | 70154) {
                assert_eq!(tr.player(A).unwrap().life, if lost { 20 } else { 22 });
            }
            for (i, &k) in keys[..n].iter().enumerate() {
                let now = tr.find_object_by_stable_id(k).unwrap();
                let zone = tr.object(now).unwrap().zone;
                if mask & (1 << i) != 0 {
                    assert_eq!(zone, Zone::Exile);
                } else if shuffle || (i == 1 && c.id == 46780) {
                    assert_eq!(zone, Zone::Library);
                } else if draw && c.id != 71752 && count > 1 {
                    assert!(matches!(zone, Zone::Library | Zone::Hand));
                } else {
                    assert_eq!(zone, Zone::Hand);
                }
            }
        }
    }
}
fn linked(c: &Case) {
    let mut g = game();
    let card = g.create_object_from_definition(&body(3), A, Zone::Graveyard);
    let key = g.object(card).unwrap().stable_id;
    let victim = g.create_object_from_definition(&body(5), B, Zone::Battlefield);
    let id = bind(c, &mut g, vec![O(card), O(victim)]);
    let spell = g.object(id).unwrap().stable_id;
    for mask in 0..4 {
        let mut tr = g.clone();
        if mask & 1 != 0 {
            tr.move_object_by_effect(card, Zone::Exile).unwrap();
        }
        if mask & 2 != 0 {
            shroud(&mut tr, victim);
        }
        finish(&mut tr, mask == 3);
        let zone = tr
            .object(tr.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone;
        assert_eq!(
            zone,
            if mask & 1 != 0 {
                Zone::Exile
            } else if matches!(c.id, 15720 | 15721) {
                Zone::Library
            } else {
                Zone::Hand
            }
        );
        if c.id == 24961 {
            assert_eq!(
                tr.calculated_power(victim),
                Some(if mask == 0 { -2 } else { 5 })
            );
        } else {
            let amount = if matches!(c.id, 15720 | 15721 | 43621) {
                3
            } else {
                2
            };
            assert_eq!(tr.damage_on(victim), if mask == 0 { amount } else { 0 });
        }
        if matches!(c.id, 72580..=72582) {
            assert_eq!(
                tr.object(tr.find_object_by_stable_id(spell).unwrap())
                    .unwrap()
                    .zone,
                if mask == 3 {
                    Zone::Graveyard
                } else {
                    Zone::Exile
                }
            );
        }
    }
}
fn pair(c: &Case) {
    let mut g = game();
    let move_counter = matches!(c.id, 6384 | 12433 | 15092 | 22893 | 38297 | 44937);
    let many = matches!(c.id, 25122 | 65301);
    let a = g.create_object_from_definition(&body(2), A, Zone::Battlefield);
    let b = g.create_object_from_definition(
        &body(3),
        if move_counter { A } else { B },
        Zone::Battlefield,
    );
    let mut t = vec![O(a)];
    let mut legend = body(4);
    legend.card.supertypes.push(Supertype::Legendary);
    let extra = g.create_object_from_definition(&legend, A, Zone::Battlefield);
    if many {
        t.push(O(extra));
    }
    t.push(O(b));
    if move_counter {
        g.add_counters(a, Plus, 1).unwrap();
    }
    if c.id == 47444 {
        let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        super::myriad::fund(&mut g, "1ggg");
        let act = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..}if *spell_id==hand))
            .expect("Outmuscle with both legal targets");
        super::myriad::act(&mut g, A, act, &mut Choose(t.clone())).unwrap();
        assert_eq!(g.stack[0].targets, t);
    } else {
        bind(c, &mut g, t);
    }
    if c.id == 6384 {
        let mut tr = g.clone();
        tr.set_current_controller(b, B).unwrap();
        resolve_stack_entry_with(&mut tr, &mut First)
            .unwrap()
            .expect_complete();
        assert_eq!(
            (tr.counter_count(a, Plus), tr.counter_count(b, Plus)),
            (1, 0)
        );
    }
    let all = if many { 7 } else { 3 };
    for mask in 0..=all {
        let mut tr = g.clone();
        let x = mask & 1 == 0;
        let y = mask & 2 == 0;
        let z = mask & 4 == 0;
        if !x {
            shroud(&mut tr, a);
        }
        if !y {
            shroud(&mut tr, b);
        }
        if !z {
            shroud(&mut tr, extra);
        }
        finish(&mut tr, mask == all);
        if move_counter {
            assert_eq!(
                (tr.counter_count(a, Plus), tr.counter_count(b, Plus)),
                if x && y { (0, 1) } else { (1, 0) }
            );
        } else {
            let growth = u32::from(c.id == 47444 && x);
            let boost = u32::from(c.id == 65301);
            let amount = if !y {
                0
            } else if many {
                u32::from(x) * (2 + boost) + u32::from(z) * (4 + boost)
            } else if !x {
                0
            } else if c.id == 49538 {
                4
            } else {
                2 + growth
            };
            assert_eq!(tr.damage_on(b), amount);
            assert_eq!(
                tr.damage_on(a),
                if x && y && matches!(c.id, 3581 | 13159 | 47444 | 69739) {
                    3
                } else {
                    0
                }
            );
            assert_eq!(tr.counter_count(a, Plus), growth);
            if c.id == 47444 {
                assert_eq!(
                    tr.object_has_ability(a, &StaticAbility::indestructible()),
                    x
                );
            }
            if c.id == 65301 {
                assert_eq!(tr.calculated_power(a), Some(if x { 3 } else { 2 }));
                assert_eq!(tr.calculated_power(extra), Some(if z { 5 } else { 4 }));
            }
        }
    }
}
fn player(c: &Case) {
    let mut g = game();
    cards(&mut g, A);
    cards(&mut g, B);
    let id = g.create_object_from_definition(&body(2), B, Zone::Battlefield);
    let (first, hit, life) = match c.id {
        9084 | 50790 => (true, 3, 3),
        14578 => (false, 2, 2),
        31777 => (false, 3, 2),
        57125 => (true, 1, 1),
        20919 => (false, 4, 0),
        33329 | 33331 => (true, 5, -5),
        _ => unreachable!(),
    };
    let targets = if first {
        vec![P(B), O(id)]
    } else {
        vec![O(id), P(B)]
    };
    bind(c, &mut g, targets);
    for mask in 0..4 {
        let mut tr = g.clone();
        if mask & 1 != 0 {
            shroud(&mut tr, id);
        }
        if mask & 2 != 0 {
            protect(&mut tr);
        }
        finish(&mut tr, mask == 3);
        assert_eq!(tr.damage_on(id), if mask & 1 == 0 { hit } else { 0 });
        assert_eq!(
            tr.player(B).unwrap().life,
            if mask & 2 == 0 { 20 - life } else { 20 }
        );
        let draw = match c.id {
            14578 => 1,
            33329 | 33331 => 5,
            _ => 0,
        };
        assert_eq!(
            tr.player(A).unwrap().hand.len(),
            if mask == 3 { 0 } else { draw }
        );
        if c.id == 20919 {
            assert_eq!(
                tr.player(A).unwrap().life,
                if mask & 1 == 0 { 24 } else { 20 }
            );
            assert_eq!(
                tr.player(B).unwrap().graveyard.len(),
                if mask & 2 == 0 { 4 } else { 0 }
            );
            let army = tr
                .battlefield
                .iter()
                .copied()
                .find(|&x| tr.current_has_subtype(x, Subtype::Army));
            assert_eq!(
                army.map(|x| tr.counter_count(x, Plus)),
                if mask == 3 { None } else { Some(4) }
            );
        }
    }
}
fn shuffle(c: &Case) {
    let exile = c.id == 63647;
    for n in [0usize, 2] {
        if n == 0 && exile {
            continue;
        }
        let mut g = game();
        cards(&mut g, A);
        cards(&mut g, B);
        let ids = [0, 1].map(|_| g.create_object_from_definition(&body(1), B, Zone::Graveyard));
        let keys = ids.map(|x| g.object(x).unwrap().stable_id);
        let t = std::iter::once(P(B))
            .chain(ids[..n].iter().copied().map(O))
            .collect();
        bind(c, &mut g, t);
        for bad_player in [false, true] {
            for mask in 0usize..(1 << n) {
                let mut tr = g.clone();
                if bad_player {
                    protect(&mut tr);
                }
                for (j, &x) in ids[..n].iter().enumerate() {
                    if mask & (1 << j) != 0 {
                        tr.move_object_by_effect(x, Zone::Hand).unwrap();
                    }
                }
                let old = tr.player(B).unwrap().library.to_vec();
                let reverse = old.iter().rev().copied().collect::<Vec<_>>();
                let count = n - mask.count_ones() as usize;
                if count == 0 && !exile {
                    tr.queue_transcript_library_shuffle_order(B, old.clone(), reverse.clone());
                }
                finish(&mut tr, bad_player && count == 0);
                if exile {
                    assert_eq!(tr.player(A).unwrap().life, 20 + count as i32);
                    assert_eq!(
                        tr.player(B).unwrap().life,
                        if bad_player { 20 } else { 20 - count as i32 }
                    );
                } else if bad_player {
                    assert_eq!(tr.player(B).unwrap().library, old);
                } else if count == 0 {
                    assert_eq!(tr.player(B).unwrap().library, reverse);
                }
                for (j, &k) in keys[..n].iter().enumerate() {
                    let now = tr.find_object_by_stable_id(k).unwrap();
                    assert_eq!(
                        tr.object(now).unwrap().zone,
                        if mask & (1 << j) != 0 {
                            Zone::Hand
                        } else if exile {
                            Zone::Exile
                        } else if bad_player {
                            Zone::Graveyard
                        } else {
                            Zone::Library
                        }
                    );
                }
            }
        }
    }
}
fn beetle(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = creature(&mut g, "First", 2, 4);
    g.add_counters(x, Minus, 1).unwrap();
    let y = g.create_object_from_definition(&body(4), B, Zone::Battlefield);
    let mut combat = ironsmith::CombatState::default();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(ironsmith::Step::DeclareAttackers);
    g.remove_summoning_sickness(src);
    let mut q = ironsmith::TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        &mut g,
        &mut combat,
        &mut q,
        &[ironsmith::AttackerDeclaration {
            creature: src,
            target: ironsmith::AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    assert_eq!(q.entries.len(), 1);
    struct Both([ObjectId; 2]);
    impl ironsmith::DecisionMaker for Both {
        fn decide_targets(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            self.0.map(O).to_vec()
        }
    }
    ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both([x, y])).unwrap();
    assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
    for mask in 0..4 {
        let mut tr = g.clone();
        if mask & 1 != 0 {
            shroud(&mut tr, x);
        }
        if mask & 2 != 0 {
            shroud(&mut tr, y);
        }
        finish(&mut tr, mask == 3);
        assert_eq!(tr.counter_count(x, Minus), u32::from(mask & 1 != 0));
        assert_eq!(tr.counter_count(y, Minus), u32::from(mask & 2 == 0));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "board" if c.id == 16010 => beetle(c),
        "board" => board(c),
        "mixed" => mixed(c),
        "grave" => grave(c),
        "link" => linked(c),
        "pair" => pair(c),
        "player" => player(c),
        "shuffle" => shuffle(c),
        _ => unreachable!(),
    }
}
