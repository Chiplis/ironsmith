//! Exercise binding at announcement. Distinguish a list following one
//! occurrence of "target" from two independent instructions, and check
//! the results of the latter when the same recipient is selected twice.
use super::*;
use CardType::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus};
use ManaSymbol::{Black, Blue, Generic, Green, Red, White};
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, DecisionMaker, ManaCost, ManaSymbol, StackEntry, Subtype, Target,
    decision::{SelectFirstDecisionMaker as First, TargetRequirement},
    decisions::context::BooleanContext,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        resolve_stack_entry_with, validate_stack_entry_targets,
    },
};
fn sample(ty: CardType, mana: Vec<ManaSymbol>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Candidate")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_symbols(mana));
    if ty == Creature {
        b = b
            .power_toughness(PowerToughness::fixed(5, 16))
            .subtypes(vec![Subtype::Merfolk]);
    }
    b.build()
}
fn unit(g: &mut GameState, p: PlayerId, ty: CardType) -> ObjectId {
    g.create_object_from_definition(&sample(ty, vec![Blue]), p, Zone::Battlefield)
}
struct Probe {
    e: StackEntry,
    r: Vec<TargetRequirement>,
}
impl Probe {
    fn new(c: &Case, g: &mut GameState, x: Option<u32>) -> Self {
        let d = if matches!(c.id, 28858 | 1062 | 1063) {
            &c.faces[0]
        } else {
            &c.def
        };
        let zone = if d.spell_effect.is_some() {
            Zone::Stack
        } else if matches!(c.id, 22437 | 23881) {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let id = g.create_object_from_definition(d, A, zone);
        let o = g.object_mut(id).unwrap();
        o.x_value = x;
        if c.id == 9603 {
            for m in [Green, Black, Black, Green] {
                o.mana_spent_to_cast.add(m, 1);
            }
        }
        if c.id == 50241 {
            for m in [White, Green] {
                o.mana_spent_to_cast.add(m, 1);
            }
        }
        let modes = matches!(c.id, 3656 | 75543 | 18669 | 63153).then(|| vec![0, 1]);
        let mut probes = vec![];
        if let Some(p) = &d.spell_effect {
            probes.push((
                StackEntry::new(id, A),
                reqs(g, p, A, Some(id), modes.as_deref()),
            ));
        } else {
            for (i, ability) in d.abilities.iter().enumerate() {
                let p = match &ability.kind {
                    AbilityKind::Activated(a) => &a.effects,
                    AbilityKind::Triggered(t) => &t.effects,
                    _ => continue,
                };
                let r = reqs(g, p, A, Some(id), modes.as_deref());
                if !r.is_empty() {
                    probes.push((
                        StackEntry::ability(id, A, p.clone()).with_ability_index(i),
                        r,
                    ));
                }
            }
        }
        let (mut e, r) = if c.id == 55039 {
            probes.remove(1)
        } else {
            assert_eq!(probes.len(), 1);
            probes.remove(0)
        };
        assert!(!r.is_empty());
        e.chosen_modes = modes;
        e.x_value = x;
        Self { e, r }
    }
    fn attempt(&self, t: &[Target]) -> Option<StackEntry> {
        let mut e = self.e.clone();
        e.targets = t.to_vec();
        e.target_assignments = build_target_assignments(&self.r, t, 0).ok()?;
        Some(e)
    }
    fn yes(&self, t: &[Target]) -> StackEntry {
        self.attempt(t)
            .unwrap_or_else(|| panic!("expected legal targets {t:?}"))
    }
    fn no(&self, t: &[Target]) {
        assert!(
            self.attempt(t).is_none(),
            "accepted forbidden targets {t:?}"
        );
    }
    fn play(&self, g: &mut GameState, t: &[Target]) {
        g.push_to_stack(self.yes(t));
        assert!(
            !validate_stack_entry_targets(g, g.stack.last().unwrap())
                .unwrap()
                .2
        );
        finish(g)
    }
}
fn finish(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn distinct(c: &Case) {
    let mut g = game();
    let ty = match c.id {
        3413 | 51658 | 57003 => Land,
        33458 | 51408 => Artifact,
        48275 => Enchantment,
        _ => Creature,
    };
    let n = if matches!(
        c.id,
        7436 | 7437 | 12752 | 18304 | 32795 | 32797 | 35053 | 52475
    ) {
        3
    } else {
        2
    };
    let optional = matches!(
        c.id,
        58 | 5463
            | 7436
            | 7437
            | 18304
            | 18798
            | 23232
            | 23881
            | 26917
            | 28858
            | 35053
            | 44387
            | 51814
            | 52475
            | 54231
            | 55039
            | 64851
            | 69560
            | 73113
            | 73714
    );
    let ids = (0..n)
        .map(|i| {
            unit(
                &mut g,
                if matches!(c.id, 7436 | 7437) && i == 0 {
                    B
                } else {
                    A
                },
                ty,
            )
        })
        .collect::<Vec<_>>();
    let x = (c.id == 35053).then_some(3);
    let probe = Probe::new(c, &mut g, x);
    let t = ids.iter().copied().map(O).collect::<Vec<_>>();
    probe.yes(&t);
    if !optional {
        probe.no(&t[..n - 1]);
    } else {
        probe.yes(&t[..1]);
    }
    if matches!(c.id, 7436 | 7437) {
        probe.no(&[]);
        probe.no(&[t[1]]);
        probe.yes(&t[..2]);
    }
    for i in 1..n {
        for j in 0..i {
            let mut dup = t.clone();
            dup[i] = dup[j];
            probe.no(&dup);
        }
    }
    if matches!(c.id, 5463 | 23232) {
        probe.no(&[O(probe.e.object_id)]);
    }
    if c.id == 15093 {
        for alt in [[O(probe.e.object_id), t[0]], [t[0], O(probe.e.object_id)]] {
            probe.yes(&alt);
        }
    }
    if matches!(
        c.id,
        32795
            | 32797
            | 12752
            | 7436
            | 7437
            | 58
            | 18798
            | 26917
            | 69560
            | 35053
            | 44387
            | 73714
            | 23881
            | 54231
            | 5463
            | 23232
            | 73113
            | 52475
            | 28858
            | 55039
            | 64851
            | 18304
    ) {
        let mut order = ids.clone();
        if matches!(c.id, 32797 | 32795 | 12752) {
            order.reverse();
        }
        if c.id == 64851 {
            for &id in &ids {
                g.tap(id);
            }
        }
        probe.play(&mut g, &order.iter().copied().map(O).collect::<Vec<_>>());
        for (i, &id) in order.iter().enumerate() {
            match c.id {
                32795 | 32797 => assert_eq!(
                    g.counter_count(id, if c.id == 32795 { Minus } else { Plus }),
                    i as u32 + 1
                ),
                7436 | 7437 => assert_eq!(g.calculated_power(id), Some(2 + i as i32)),
                58 | 44387 | 64851 => {
                    assert_eq!(g.calculated_power(id), Some(if c.id == 58 { 6 } else { 7 }));
                    if c.id == 64851 {
                        assert!(!g.is_tapped(id));
                    }
                }
                12752 | 18798 | 35053 | 73714 | 23881 | 55039 | 18304 => assert_eq!(
                    g.damage_on(id),
                    match c.id {
                        12752 => i as u32 + 1,
                        35053 | 23881 => 3,
                        73714 => 6,
                        18304 =>
                            if i == 0 {
                                4
                            } else {
                                3
                            },
                        _ => 1,
                    }
                ),
                _ => assert_eq!(
                    g.counter_count(id, if c.id == 28858 { Minus } else { Plus }),
                    1
                ),
            }
        }
    }
    if c.id == 57003 {
        for n in 1..=2 {
            let mut tr = game();
            for _ in 0..n {
                unit(&mut tr, A, Land);
            }
            let card = tr.create_object_from_definition(&c.def, A, Zone::Hand);
            tr.move_object_by_effect(card, Zone::Battlefield).unwrap();
            let mut q = ironsmith::TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut tr, &mut q).unwrap();
            assert_eq!(q.entries.len(), 1);
            ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut tr, &mut q, &mut First)
                .unwrap();
            assert_eq!(tr.stack.len(), usize::from(n == 2));
            if n == 2 {
                finish(&mut tr);
            }
            assert_eq!(tr.player(A).unwrap().hand.len(), if n == 2 { 2 } else { 0 });
        }
    }
}
struct Decline;
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
}
fn repeat(c: &Case) {
    for same in [false, true] {
        let mut g = game();
        let d = sample(Creature, vec![Green]);
        let x = if c.id == 12710 {
            g.create_token_object_from_definition(&d, A, Zone::Battlefield)
        } else {
            unit(&mut g, A, Creature)
        };
        let y = if c.id == 12710 {
            g.create_token_object_from_definition(&d, A, Zone::Battlefield)
        } else {
            unit(&mut g, A, Creature)
        };
        let b = if same { x } else { y };
        let probe = Probe::new(c, &mut g, None);
        let triple = matches!(c.id, 8129 | 57370);
        let ts = if triple {
            vec![O(x), O(b), O(b)]
        } else {
            vec![O(x), O(b)]
        };
        if c.id == 9603 {
            probe.no(&[O(x)]);
            let mut no = g.clone();
            no.push_to_stack(probe.yes(&ts));
            resolve_stack_entry_with(&mut no, &mut Decline)
                .unwrap()
                .expect_complete();
            assert_eq!(no.calculated_power(x), Some(5));
            assert_eq!(no.calculated_power(y), Some(5));
        }
        if c.id == 12710 {
            let plain = unit(&mut g, A, Creature);
            let check = Probe::new(c, &mut g, None);
            check.no(&[O(plain), O(plain)]);
            check.yes(&[O(plain), O(y)]);
        }
        probe.play(&mut g, &ts);
        match c.id {
            1201 => {
                assert_eq!(g.calculated_power(x), Some(2));
                assert_eq!(g.calculated_toughness(b), Some(13));
            }
            3656 | 75543 => {
                assert!(g.is_tapped(x));
                if c.id == 3656 {
                    assert_eq!(g.calculated_toughness(b), Some(12));
                } else {
                    assert_eq!(g.damage_on(b), 2);
                }
            }
            8129 | 57370 => {
                let delta = if c.id == 8129 { 3 } else { 1 };
                assert_eq!(
                    g.calculated_power(x),
                    Some(5 + delta * if same { 3 } else { 1 })
                );
                assert_eq!(
                    g.calculated_power(y),
                    Some(5 + if same { 0 } else { 2 * delta })
                );
            }
            9603 => {
                assert_eq!(g.calculated_power(x), Some(if same { 5 } else { 2 }));
                assert_eq!(g.calculated_power(y), Some(if same { 5 } else { 8 }));
            }
            12710 => {
                assert_eq!(g.damage_on(x), if same { 8 } else { 6 });
                assert_eq!(g.damage_on(y), if same { 0 } else { 2 });
            }
            54351 => assert_eq!(g.counter_count(x, Plus), if same { 2 } else { 1 }),
            4741 => assert!(g.stack.is_empty()),
            _ => unreachable!(),
        }
    }
}
fn players(c: &Case) {
    let mut g = game();
    let first = unit(&mut g, A, Creature);
    unit(&mut g, B, Creature);
    unit(&mut g, B, Creature);
    for p in [A, B] {
        for _ in 0..6 {
            g.create_object_from_definition(&sample(Artifact, vec![White]), p, Zone::Library);
        }
    }
    if c.id == 18669 {
        g.set_commander(first);
    }
    let test = Probe::new(c, &mut g, (c.id == 18669).then_some(1));
    test.no(&[P(A)]);
    for p in [A, B] {
        for q in [A, B] {
            let ts = [P(p), P(q)];
            if p == q && c.id != 18669 {
                test.no(&ts);
                continue;
            }
            let mut tr = g.clone();
            test.play(&mut tr, &ts);
            match c.id {
                18669 => {
                    let top = *g.player(p).unwrap().library.last().unwrap();
                    // Moving from library to hand creates a new object. Follow
                    // the card itself to distinguish draw-then-mill from the reverse.
                    let key = g.object(top).unwrap().stable_id;
                    let drawn = tr.find_object_by_stable_id(key).unwrap();
                    assert!(tr.player(p).unwrap().hand.contains(&drawn));
                    // Drown itself goes to A's graveyard after the mill.
                    // Follow the two expected library cards across zone changes.
                    let milled: Vec<_> = g.player(q).unwrap().library.iter().rev()
                        .skip(usize::from(p == q)).take(2)
                        .map(|&id| g.object(id).unwrap().stable_id).collect();
                    assert_eq!(milled.len(), 2);
                    for key in milled {
                        let id = tr.find_object_by_stable_id(key).unwrap();
                        assert!(tr.player(q).unwrap().graveyard.contains(&id));
                    }
                    assert_eq!(tr.player(q).unwrap().graveyard.len(), 2 + usize::from(q == A));
                }
                6373 => assert_eq!(tr.player(A).unwrap().hand.len(), 3),
                _ => {
                    for p in [A, B] {
                        assert_eq!(tr.player(p).unwrap().hand.len(), 1);
                    }
                }
            }
        }
    }
}
fn restricted(c: &Case) {
    let mut g = game();
    if c.id == 15733 {
        for (a, b, die) in [
            (vec![], vec![], true),
            (vec![Red, Blue], vec![Blue, Red], true),
            (vec![Red], vec![Red, Blue], false),
            (vec![Red], vec![Blue], false),
        ] {
            let mut tr = g.clone();
            let ids = [a, b].map(|m| {
                tr.create_object_from_definition(&sample(Creature, m), B, Zone::Battlefield)
            });
            let black = tr.create_object_from_definition(
                &sample(Creature, vec![Black]),
                B,
                Zone::Battlefield,
            );
            let test = Probe::new(c, &mut tr, None);
            test.no(&[O(black), O(ids[0])]);
            test.play(&mut tr, &ids.map(O));
            for id in ids {
                assert_ne!(tr.battlefield.contains(&id), die);
            }
        }
        return;
    }
    let x = unit(&mut g, A, Creature);
    let y = unit(&mut g, A, Creature);
    let z = unit(&mut g, B, Creature);
    let gear = unit(&mut g, A, Artifact);
    let test = Probe::new(c, &mut g, None);
    match c.id {
        7062 | 17816 | 23341 => {
            test.no(&[O(x)]);
            test.no(&[O(x), O(x)]);
            for other in [y, z] {
                let mut tr = g.clone();
                test.play(&mut tr, &[O(x), O(other)]);
                if c.id == 23341 {
                    assert_eq!(tr.counter_count(x, Plus), 1);
                } else {
                    assert_eq!(tr.damage_on(x), 5);
                    assert_eq!(tr.damage_on(other), 5);
                }
            }
        }
        10953 => {
            test.yes(&[O(x), O(z)]);
            test.no(&[O(x), O(y)]);
            test.no(&[O(z), O(x), O(y)]);
        }
        14104 => {
            test.yes(&[O(z), O(y)]);
            test.no(&[O(z)]);
            test.no(&[O(x), O(y)]);
            test.no(&[O(y), O(z)]);
        }
        26531 => {
            let ids = [gear, x];
            let keys = ids.map(|id| g.object(id).unwrap().stable_id);
            test.no(&[O(gear), O(z)]);
            test.play(&mut g, &ids.map(O));
            for (old, key) in ids.into_iter().zip(keys) {
                let now = g.find_object_by_stable_id(key).unwrap();
                assert_ne!(old, now);
                assert!(g.battlefield.contains(&now));
            }
        }
        57126 => {
            test.yes(&[P(B), O(z)]);
            test.yes(&[P(A), O(y)]);
            test.no(&[P(B)]);
            test.no(&[P(B), O(x)]);
        }
        _ => unreachable!(),
    }
}
fn cards(c: &Case) {
    let mut g = game();
    let ty = if c.id == 61431 { Instant } else { Creature };
    let d = sample(ty, vec![Blue, White]);
    let [x, y, z] = [A, A, B].map(|p| g.create_object_from_definition(&d, p, Zone::Graveyard));
    let victim = unit(&mut g, B, Creature);
    let test = Probe::new(c, &mut g, None);
    match c.id {
        1649 => {
            // The ruling asks whether *two different* multicolored cards
            // are assignable to different colors.
            test.play(&mut g, &[O(x), O(y)]);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        22437 => {
            for other in [y, z] {
                let mut tr = g.clone();
                test.play(&mut tr, &[O(x), O(other)]);
                for id in [x, other] {
                    let now = tr
                        .find_object_by_stable_id(g.object(id).unwrap().stable_id)
                        .unwrap();
                    assert_eq!(tr.object(now).unwrap().zone, Zone::Exile);
                }
            }
        }
        15722 => {
            test.yes(&[O(x), O(victim)]);
            test.no(&[O(victim)]);
            test.no(&[O(x)]);
            test.no(&[O(z), O(victim)]);
        }
        61431 => {
            test.yes(&[O(x), O(z)]);
            test.no(&[O(x), O(y)]);
            test.no(&[O(z)]);
            test.no(&[O(x)]);
        }
        72965 => {
            test.yes(&[O(x), O(y)]);
            test.no(&[O(x), O(x)]);
            test.no(&[O(x)]);
            test.no(&[O(x), O(z)]);
        }
        _ => unreachable!(),
    }
}
fn x_cases(c: &Case) {
    let mut g = game();
    if matches!(c.id, 1062 | 1063) {
        let mut tr = |v| {
            g.create_object_from_definition(&sample(Creature, vec![Generic(v)]), A, Zone::Graveyard)
        };
        let ids = [0, 1, 2, 3, 4, 0, 2].map(&mut tr);
        let x = if c.id == 1063 { 0u32 } else { 3 };
        let mut base = g.clone();
        let probe = Probe::new(c, &mut base, Some(x));
        let ts = ids.map(O);
        let n = x as usize + 1;
        let mut positive = base.clone();
        probe.play(&mut positive, &ts[..n]);
        assert_eq!(positive.battlefield.len(), n);
        probe.no(&ts[..n + 1]);
        probe.no(&[ts[0], ts[5]]);
        probe.no(&[ts[n]]);
        if x == 3 {
            probe.no(&[ts[2], ts[6]]);
        }
    } else {
        let ids = [A, B, A].map(|p| unit(&mut g, p, Creature));
        let test = Probe::new(c, &mut g, Some(2));
        let ts = ids.map(O);
        test.no(&[ts[0], ts[0]]);
        test.no(&[P(B), P(B)]);
        test.no(&ts[..1]);
        test.no(&ts);
        test.play(&mut g, &ts[..2]);
        assert_eq!(g.damage_on(ids[0]), if c.id == 24005 { 2 } else { 4 });
        assert_eq!(g.damage_on(ids[0]), g.damage_on(ids[1]));
    }
}
fn names(c: &Case) {
    let mut g = game();
    let d = sample(Creature, vec![White]);
    let protected = CardDefinitionBuilder::new(CardId::new(), "Candidate")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .hexproof()
        .build();
    let a = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let b = g.create_object_from_definition(&protected, B, Zone::Battlefield);
    let other = creature(&mut g, "Different", 2, 2);
    let mine = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let test = Probe::new(c, &mut g, None);
    test.no(&[O(b)]);
    test.no(&[O(a), O(b)]);
    test.play(&mut g, &[O(a)]);
    assert!(g.battlefield.contains(&other));
    assert_eq!(g.battlefield.contains(&mine), matches!(c.id, 16027 | 16611));
    for id in [a, b] {
        assert!(!g.battlefield.contains(&id));
    }
}
fn mv(c: &Case) {
    let mut g = game();
    let ty = if c.id == 56811 { Artifact } else { Creature };
    let zone = if matches!(c.id, 53158 | 56811) {
        Zone::Graveyard
    } else {
        Zone::Battlefield
    };
    let [a, b, z] =
        [1, 2, 3].map(|v| g.create_object_from_definition(&sample(ty, vec![Generic(v)]), A, zone));
    let op = g.create_object_from_definition(
        &sample(ty, vec![Generic(if c.id == 50757 { 2 } else { 1 })]),
        B,
        zone,
    );
    let test = Probe::new(
        c,
        &mut g,
        match c.id {
            50241 => Some(1),
            56811 => Some(3),
            _ => None,
        },
    );
    match c.id {
        14488 | 14490 => {
            test.no(&[O(b)]);
            test.yes(&[O(op)]);
            for lower in [false, true] {
                let mut tr = g.clone();
                tr.push_to_stack(test.yes(&[O(a)]));
                if lower {
                    tr.create_object_from_definition(
                        &sample(Artifact, vec![Generic(0)]),
                        B,
                        Zone::Battlefield,
                    );
                }
                assert_eq!(
                    validate_stack_entry_targets(&tr, &tr.stack[0]).unwrap().2,
                    lower
                );
                finish(&mut tr);
                assert_eq!(tr.battlefield.contains(&a), lower);
                assert!(tr.battlefield.contains(&op));
            }
        }
        50241 => {
            for id in [b, z] {
                let mut tr = g.clone();
                test.play(&mut tr, &[O(id)]);
                assert_eq!(tr.battlefield.contains(&id), id == z);
            }
        }
        50757 => {
            test.no(&[O(a), O(op)]);
            test.yes(&[O(b), O(op)]);
            test.yes(&[O(z), O(op)]);
        }
        53158 | 56811 => {
            test.yes(&[O(a)]);
            test.yes(&[O(b)]);
            test.no(&[O(z)]);
            test.no(&[O(op)]);
        }
        _ => unreachable!(),
    }
}
fn same(c: &Case) {
    let mut g = game();
    let ty = if c.id == 63153 { Creature } else { Land };
    let [a, b] = [ty, ty].map(|ty| unit(&mut g, A, ty));
    let test = Probe::new(c, &mut g, None);
    for second in [a, b] {
        let mut tr = g.clone();
        test.play(&mut tr, &[O(a), O(second)]);
        if c.id == 63153 {
            assert_eq!(tr.calculated_power(second), Some(1));
            if second == b {
                assert_eq!(tr.calculated_power(a), Some(7));
            }
        } else {
            let n = if c.id == 13797 { 3 } else { 1 };
            assert_eq!(
                tr.counter_count(a, Plus),
                if second == a { 2 * n } else { n }
            );
            assert_eq!(tr.counter_count(b, Plus), if second == b { n } else { 0 });
        }
    }
}
fn count(c: &Case) {
    let mut g = game();
    if c.id == 71735 {
        let ids = [Creature, Artifact]
            .map(|ty| g.create_object_from_definition(&sample(ty, vec![Blue]), A, Zone::Graveyard));
        let test = Probe::new(c, &mut g, None);
        test.no(&ids.map(O));
        test.no(&[O(ids[1])]);
        test.play(&mut g, &[O(ids[0])]);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.player(A).unwrap().life, 22);
    } else {
        let ids = [A, B].map(|p| {
            let id =
                g.create_object_from_definition(&sample(Creature, vec![White]), p, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, p));
            id
        });
        let test = Probe::new(c, &mut g, None);
        for n in 0..=2 {
            let mut tr = g.clone();
            test.play(&mut tr, &ids.map(O)[..n]);
            assert_eq!(tr.stack.len(), 2 - n);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "distinct" => distinct(c),
        "repeat" => repeat(c),
        "restricted" => restricted(c),
        "players" => players(c),
        "names" => names(c),
        "mv" => mv(c),
        "same" => same(c),
        "cards" => cards(c),
        "x" => x_cases(c),
        "counts" => count(c),
        _ => unreachable!(),
    }
}
