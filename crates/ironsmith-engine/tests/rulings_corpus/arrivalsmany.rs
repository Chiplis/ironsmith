//! A single zone-change instruction puts the entire group onto the battlefield.
//! Compare triggers that see the new group with replacements that use prior state.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand};
use ironsmith::{
    ChooseSpec, Effect, ManaCost, ObjectFilter, StackEntry, Subtype, Supertype, TriggerQueue,
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Newcomer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
fn named(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn move_all(g: &mut GameState, from: Zone, to: Zone) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::All(ObjectFilter::default().in_zone(from)),
            to,
            false,
        )],
    ));
    resolve(g);
}
fn batch(g: &mut GameState, defs: &[(&CardDefinition, PlayerId)], from: Zone) -> Vec<ObjectId> {
    let keys = defs
        .iter()
        .map(|&(d, p)| {
            let id = g.create_object_from_definition(d, p, from);
            g.object(id).unwrap().stable_id
        })
        .collect::<Vec<_>>();
    move_all(g, from, BF);
    keys.iter()
        .zip(defs)
        .map(|(&key, &(_, p))| {
            let x = g.find_object_by_stable_id(key).expect("missing card");
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.current_controller(x), Some(p));
            x
        })
        .collect()
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, BF)
}
fn pair(
    g: &mut GameState,
    c: &Case,
    d: &CardDefinition,
    p: PlayerId,
    rev: bool,
) -> (ObjectId, ObjectId) {
    let mut v = [(&c.def, A), (d, p)];
    if rev {
        v.reverse();
    }
    let mut ids = batch(g, &v, Hand);
    if rev {
        ids.reverse();
    }
    (ids[0], ids[1])
}
fn witness(c: &Case) -> CardDefinition {
    use Subtype::*;
    let mut b = body(
        if matches!(c.id, 25959 | 47848 | 60094) {
            5
        } else {
            2
        },
        6,
    );
    b = match c.id {
        2506 => b.subtypes(vec![Vampire]),
        2823 | 51095 => b.subtypes(vec![Cat]),
        7393 | 38059 => b.subtypes(vec![Dragon]),
        19213 => b.subtypes(vec![Ally]),
        20204 | 31043 | 40751 => b.subtypes(vec![Elf]),
        32703 => b.subtypes(vec![Wizard]),
        37767 | 66395 => b.subtypes(vec![Human]),
        44673 => b.subtypes(vec![Spirit]),
        72043 | 72044 => b.subtypes(vec![Rabbit]),
        74667 | 26311 => b.subtypes(vec![Zombie]),
        75859 => b.subtypes(vec![Beast]),
        75464 => b.defender(),
        19575 => b.card_types(vec![CardType::Enchantment]),
        27269 | 60188 | 64258 => b.card_types(vec![CardType::Artifact]),
        29751 => b
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Equipment]),
        38375 => b.supertypes(vec![Supertype::Legendary]),
        _ => b,
    };
    b.build()
}
fn watchers(c: &Case) {
    let d = witness(c);
    for n in [1usize, 3] {
        let mut g = game();
        let foe = add(&mut g, &body(2, 7).build(), B);
        if c.id == 47848 {
            g.create_object_from_definition(&body(1, 2).build(), A, GY);
        }
        if c.id == 51095 {
            add(&mut g, &named("Sol Ring"), B);
        }
        if c.id == 29751 {
            creature(&mut g, "Carrier", 2, 3);
        }
        for _ in 0..5 {
            g.create_object_from_definition(&d, if c.id == 1836 { B } else { A }, Zone::Library);
        }
        let mut ds = vec![(&d, A); n];
        let ix = if n == 1 { 0 } else { n };
        ds.insert(ix, (&c.def, A));
        let mut ids = batch(&mut g, &ds, Hand);
        let x = ids.remove(ix);
        let q = queue(&mut g);
        let total = match c.scenario.as_str() {
            "once" => 1,
            "including" => n + 1,
            _ => n,
        };
        assert_eq!(
            count(&q, x),
            total,
            "subject trigger count for {n} other entries"
        );
        match c.id {
            39137 | 60094 | 64258 | 19575 | 31043 | 40751 | 32703 | 29751 | 51095 => continue,
            60188 => {
                move_all(&mut g, BF, GY);
                assert_eq!(count(&queue(&mut g), x), n);
                continue;
            }
            _ => {}
        }
        let old = g.current_power(x);
        let before = g.battlefield.len();
        stack(&mut g, q, x, total);
        assert_eq!(g.stack.len(), total);
        for _ in 0..total {
            resolve(&mut g);
        }
        match c.id {
            1836 => assert_eq!(g.player(B).unwrap().graveyard.len(), n),
            1950 => {
                for y in ids {
                    assert_eq!(g.current_power(y), Some(4));
                }
                assert_eq!(g.current_power(x), old.map(|p| p + 2));
            }
            2506 => {
                assert_eq!(g.battlefield.len(), before + 1);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&i| g.current_has_subtype(i, Subtype::Blood))
                );
            }
            2823 | 38059 => assert_eq!(g.battlefield.len(), before + total),
            5767 | 28770 => assert_eq!(g.current_power(x), old.map(|p| p + n as i32)),
            7393 => assert_eq!(g.player(A).unwrap().life, 20 + 3 * total as i32),
            15626 | 15661 | 19664 | 31137 | 49140 => {
                assert_eq!(g.player(A).unwrap().life, 20 + total as i32)
            }
            20204 | 37767 | 38375 | 59849 | 72043 => assert_eq!(g.counter_count(x, PLUS), n as u32),
            25959 | 75859 => assert_eq!(g.player(A).unwrap().hand.len(), n),
            26176 | 32527 => assert_eq!(g.player(B).unwrap().life, 20 - n as i32),
            27269 => assert!(g.current_is_creature(x)),
            30184 => assert_eq!(g.player(A).unwrap().life, 20 + 2 * n as i32),
            43119 => {
                assert!(!g.battlefield.contains(&x));
                assert_eq!(
                    g.player(A).unwrap().life + g.player(B).unwrap().life,
                    40 - 3 * n as i32
                );
            }
            44673 => assert!(g.is_tapped(foe)),
            47072 => assert_eq!(g.current_power(foe), Some(2 - n as i32)),
            47578 => assert_eq!(g.counter_count(x, CounterType::Quest), total as u32),
            47848 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            53116 => assert_eq!(g.current_name(x).as_deref(), Some("Newcomer")),
            72044 => assert_eq!(g.player(A).unwrap().library.len(), 5),
            74667 => {
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
            }
            75464 => assert_eq!(g.battlefield.len(), before + 1 + 2 * n),
            _ => unreachable!(),
        }
    }
}
fn trigger_group(c: &Case) {
    let mut g = game();
    let d = witness(c);
    match c.scenario.as_str() {
        "modes" => {
            let x = add(&mut g, &c.def, A);
            batch(&mut g, &[(&d, A); 4], Hand);
            let q = queue(&mut g);
            stack(&mut g, q, x, 4);
            assert_eq!(g.stack.len(), 3);
            let mut modes = g
                .stack
                .iter()
                .map(|e| {
                    let v = e.chosen_modes.as_ref().unwrap();
                    assert_eq!(v.len(), 1);
                    v[0]
                })
                .collect::<Vec<_>>();
            modes.sort();
            assert_eq!(modes, vec![0, 1, 2]);
        }
        "ritual" => {
            let ids = batch(&mut g, &[(&c.def, A); 3], Hand);
            let q = queue(&mut g);
            for x in ids {
                assert_eq!(count(&q, x), 2);
            }
        }
        "allies" => {
            let (x, y) = pair(&mut g, c, &d, A, false);
            let q = queue(&mut g);
            stack(&mut g, q, x, 2);
            resolve(&mut g);
            resolve(&mut g);
            for z in [x, y] {
                assert_eq!(g.counter_count(z, PLUS), 1);
            }
        }
        "geralf" => {
            let s = add(&mut g, &c.def, A);
            let first = batch(&mut g, &[(&d, A)], Hand)[0];
            let q = queue(&mut g);
            stack(&mut g, q, s, 1);
            resolve(&mut g);
            assert_eq!(g.counter_count(first, PLUS), 0);
            let ids = batch(&mut g, &[(&d, A); 2], Hand);
            let q = queue(&mut g);
            stack(&mut g, q, s, 2);
            resolve(&mut g);
            resolve(&mut g);
            for x in ids {
                assert_eq!(g.counter_count(x, PLUS), 2);
            }
        }
        "sac" => {
            let s = add(&mut g, &c.def, A);
            let ids = batch(&mut g, &[(&d, A); 2], Hand);
            let q = queue(&mut g);
            stack(&mut g, q, s, 2);
            resolve(&mut g);
            assert!(!g.battlefield.contains(&s));
            resolve(&mut g);
            if c.id == 28392 {
                assert_eq!(ids.iter().filter(|i| g.battlefield.contains(i)).count(), 1);
            } else {
                let mut hits = ids.into_iter().map(|i| g.damage_on(i)).collect::<Vec<_>>();
                hits.sort();
                assert_eq!(hits, vec![0, 4]);
            }
        }
        _ => unreachable!(),
    }
}
fn doubles(c: &Case) {
    for present in [false, true] {
        let mut g = game();
        let mut observer = body(1, 1);
        let filter = match c.id {
            2198 => ObjectFilter::land(),
            36149 => {
                observer = observer.subtypes(vec![Subtype::Ally]);
                ObjectFilter::creature().with_subtype(Subtype::Ally)
            }
            _ => ObjectFilter::creature(),
        };
        let w = add(
            &mut g,
            &observer
                .with_trigger(
                    Trigger::enters_battlefield(filter, None),
                    vec![Effect::gain_life(1)],
                )
                .build(),
            if c.id == 19911 { B } else { A },
        );
        let d = if c.id == 2198 {
            named("Forest")
        } else {
            body(1, 2).subtypes(vec![Subtype::Ally]).build()
        };
        let mut v = vec![(&d, A)];
        if present {
            v.push((&c.def, A));
        }
        batch(&mut g, &v, Hand);
        let expected = if !present {
            1
        } else {
            match c.id {
                2198 => 2,
                36149 => 4,
                _ => 0,
            }
        };
        assert_eq!(count(&queue(&mut g), w), expected);
    }
}
fn lands(c: &Case) {
    for n in [1usize, 2] {
        let mut g = game();
        let p = if matches!(c.id, 70079 | 12798) { B } else { A };
        let d = named(match c.id {
            54682 => "Forest",
            71954 => "Mountain",
            _ => "Island",
        });
        let prior = match c.id {
            54682 | 71954 => 4,
            65451 => 5,
            _ => 0,
        };
        for _ in 0..prior {
            add(&mut g, &d, A);
        }
        creature(&mut g, "Recipient", 2, 5);
        let mut v = vec![(&d, p); n];
        if c.id == 43709 {
            v.push((&c.def, A));
        }
        let src = (c.id != 43709).then(|| add(&mut g, &c.def, A));
        let ids = batch(&mut g, &v, Hand);
        let s = src.unwrap_or_else(|| ids[n]);
        let expected = if n == 2 || c.id == 43709 { n } else { 0 };
        let q = queue(&mut g);
        assert_eq!(count(&q, s), expected);
        if matches!(c.id, 70079 | 43709) {
            stack(&mut g, q, s, expected);
            for _ in 0..expected {
                resolve(&mut g);
            }
            if c.id == 70079 {
                assert_eq!(g.player(B).unwrap().life, 20 - 3 * expected as i32);
            } else {
                assert_eq!(g.counter_count(s, PLUS), 1 << n);
            }
        }
    }
}
fn pump(g: &mut GameState, x: ObjectId, power: i32, toughness: i32) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            A,
            EffectTarget::Specific(x),
            Modification::ModifyPowerToughness { power, toughness },
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn comparisons(c: &Case) {
    let mut base = game();
    let s = add(&mut base, &c.def, A);
    let rookie = c.id == 58265;
    if !rookie {
        base.add_counters(s, CounterType::Oil, 2).unwrap();
    }
    assert_eq!(base.current_power(s), Some(2));
    assert_eq!(base.current_toughness(s), Some(2));
    if c.id == 21804 {
        pump(&mut base, s, 1, 0);
    }
    let cases = match c.id {
        21800 => vec![(1, 1, false), (3, 3, true)],
        21803 => vec![(1, 3, true), (3, 1, true)],
        21804 => vec![(3, 2, false), (2, 3, true), (4, 1, true), (3, 1, false)],
        21805 => vec![(1, 1, false), (2, 2, false), (3, 1, true), (1, 3, true)],
        _ => vec![(3, 3, true)],
    };
    for (p, t, yes) in cases {
        let mut g = base.clone();
        let d = if c.id == 21800 {
            named(if p == 1 {
                "Arcbound Worker"
            } else {
                "Arcbound Bruiser"
            })
        } else {
            body(p, t).build()
        };
        let n = if matches!(c.id, 21801 | 58265) { 2 } else { 1 };
        let xs = batch(&mut g, &vec![(&d, A); n], Hand);
        assert_eq!(g.current_power(xs[0]), Some(p));
        assert_eq!(g.current_toughness(xs[0]), Some(t));
        if c.id == 21800 {
            assert_eq!(g.counter_count(xs[0], PLUS), p as u32);
        }
        let q = queue(&mut g);
        stack(&mut g, q, s, if yes { n } else { 0 });
        if !yes {
            continue;
        }
        if c.id == 21803 {
            pump(&mut g, xs[0], t - p, p - t);
        }
        for _ in 0..n {
            resolve(&mut g);
            assert_eq!(
                g.counter_count(s, if rookie { PLUS } else { CounterType::Oil }),
                if rookie { 1 } else { 3 }
            );
            if rookie {
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.current_has_subtype(i, Subtype::Clue))
                        .count(),
                    1
                );
            }
        }
    }
}
fn prior(c: &Case) {
    for reverse in [false, true] {
        let mut g = game();
        if c.id == 17205 {
            let d = body(2, 2).subtypes(vec![Subtype::Zombie]).build();
            let mut v = vec![(&c.def, A), (&d, A), (&d, A)];
            if reverse {
                v.reverse();
            }
            let xs = batch(&mut g, &v, GY);
            assert_eq!(g.counter_count(xs[if reverse { 2 } else { 0 }], PLUS), 3);
            continue;
        }
        let old = creature(&mut g, "Earlier", 2, 4);
        let d = match c.id {
            3747 | 4502 => {
                g.add_counters(old, PLUS, 2).unwrap();
                named("Arcbound Bruiser")
            }
            3749 => body(7, 8).mana_cost(ManaCost::from_generic(5)).build(),
            _ => body(7, 8).build(),
        };
        let (s, y) = pair(&mut g, c, &d, A, reverse);
        let expected = match c.id {
            3747 | 50132 | 58449 => 2,
            3749 => 0,
            69313 => 4,
            _ => 1,
        };
        assert_eq!(g.counter_count(s, PLUS), expected);
        if c.id == 3747 || c.id == 4502 {
            assert_eq!(g.counter_count(y, PLUS), 3);
        }
        let next = batch(&mut g, &[(&c.def, A)], Hand)[0];
        assert!(
            g.counter_count(next, PLUS) > expected,
            "entry must count earlier permanents"
        );
    }
}
fn extra(c: &Case) {
    for rev in [false, true] {
        let mut g = game();
        match c.id {
            6360 => {
                batch(&mut g, &[(&named("Forest"), A)], Hand);
            }
            26355 => {
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(src, B, vec![Effect::lose_life(1)]));
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 19);
            }
            28148 => {
                let x = creature(&mut g, "Departing", 2, 2);
                g.move_object_by_effect(x, GY).unwrap();
            }
            _ => {}
        }
        let _ = queue(&mut g);
        let d = match c.id {
            60605 => named("Arcbound Worker"),
            6704 => body(3, 3)
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .build(),
            _ => body(2, 4)
                .subtypes(vec![match c.id {
                    8246 => Subtype::Warrior,
                    18269 => Subtype::Dragon,
                    46887 => Subtype::Rogue,
                    55532 => Subtype::Wizard,
                    _ => Subtype::Beast,
                }])
                .build(),
        };
        let (s, y) = pair(&mut g, c, &d, A, rev);
        assert_eq!(g.counter_count(y, PLUS), u32::from(c.id == 60605));
        let next = batch(&mut g, &[(&d, A)], Hand)[0];
        let expected = match c.id {
            3732 => g.current_toughness(s).unwrap() as u32,
            14596 => 2,
            60605 => 0,
            _ => 1,
        };
        assert_eq!(
            g.counter_count(next, PLUS),
            expected,
            "later arrivals must see the source"
        );
    }
}
fn tapped(c: &Case) {
    for reverse in [false, true] {
        let mut g = game();
        let land = matches!(c.id, 3114 | 61464 | 67608);
        let p = if land { A } else { B };
        let d = if land {
            named("Tranquil Cove")
        } else if matches!(c.id, 15488 | 40678) {
            named("Sol Ring")
        } else if c.id == 66400 && reverse {
            CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
                .card_types(vec![CardType::Land])
                .build()
        } else {
            body(2, 2).build()
        };
        let (x, y) = pair(&mut g, c, &d, p, reverse);
        assert_eq!(g.is_tapped(y), land);
        assert!(!g.is_tapped(x));
        let z = if land {
            // Avoid a second independent replacement from the land itself.
            // This instruction already puts it onto the battlefield tapped.
            let d = CardDefinitionBuilder::new(CardId::new(), "Plain land")
                .card_types(vec![CardType::Land])
                .build();
            let id = g.create_object_from_definition(&d, p, Hand);
            let stable = g.object(id).unwrap().stable_id;
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::SpecificObject(id),
                    BF,
                    true,
                )],
            ));
            resolve(&mut g);
            let id = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&id));
            id
        } else {
            batch(&mut g, &[(&d, p)], Hand)[0]
        };
        assert_eq!(g.is_tapped(z), !land, "subsequent entry control");
    }
}
fn replacement(c: &Case) {
    for rev in [false, true] {
        let mut g = game();
        let d = body(2, 2).build();
        match c.id {
            13118 => {
                let (_, x) = pair(&mut g, c, &d, A, rev);
                assert!(g.battlefield.contains(&x));
                let z = g.create_object_from_definition(&d, A, Hand);
                let key = g.object(z).unwrap().stable_id;
                move_all(&mut g, Hand, BF);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
            }
            34669 => {
                let old = add(&mut g, &d, A);
                let (_, x) = pair(&mut g, c, &d, A, rev);
                assert!(g.is_face_down(old));
                assert!(!g.is_face_down(x));
            }
            6362 => {
                let (x, y) = pair(&mut g, c, &named("Jace Beleren"), A, rev);
                assert_eq!(g.counter_count(y, CounterType::Loyalty), 3);
                assert_eq!(g.counter_count(x, PLUS), 0);
                let q = queue(&mut g);
                stack(&mut g, q, x, 1);
                resolve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), 3);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "others" | "including" | "once" => watchers(c),
        "modes" | "ritual" | "allies" | "sac" | "geralf" => trigger_group(c),
        "double" => doubles(c),
        "land" => lands(c),
        "comparison" => comparisons(c),
        "prior" => prior(c),
        "extra" => extra(c),
        "tapped" => tapped(c),
        "priest" | "ixidron" | "hydra" => replacement(c),
        _ => unreachable!(),
    }
}
