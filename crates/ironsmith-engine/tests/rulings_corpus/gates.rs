use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, Effect, LegalAction, ObjectFilter, StackEntry, StaticAbility, Subtype,
    Supertype, Target, TriggerQueue, Until, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    effects::MoveToZoneEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};

fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn land(name: &str, types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Land])
        .subtypes(types)
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn enter(g: &mut GameState, d: &CardDefinition, all: bool) -> ObjectId {
    let old = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(old).unwrap().stable_id;
    let spec = if all {
        ChooseSpec::All(ObjectFilter::land().in_zone(Zone::Hand))
    } else {
        ChooseSpec::SpecificObject(old)
    };
    g.push_to_stack(StackEntry::ability(
        old,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            spec,
            Zone::Battlefield,
            false,
        ))],
    ));
    resolve(g);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn events(g: &mut GameState, src: ObjectId, n: usize) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|a| a.source == src);
    assert_eq!(q.entries.len(), n, "expected {n} triggers");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn mana(g: &GameState, x: ObjectId) -> Vec<usize> {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            matches!(&a.kind,AbilityKind::Activated(t) if t.is_mana_ability()).then_some(i)
        })
        .collect()
}
fn float(g: &mut GameState, x: ObjectId, n: u32) {
    let i = mana(g, x)[0];
    ironsmith::special_actions::perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
    assert!(g.is_tapped(x));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
}
fn landfall(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Target")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(6, 8))
            .build();
        let victim = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let l = land("Test land", vec![]);
        for _ in 0..4 {
            g.create_object_from_definition(&l, A, Zone::Library);
        }
        let targets = match c.name.as_str() {
            "Mysteries of the Deep" => vec![],
            "Rest for the Weary" => vec![Target::Player(B)],
            "Searing Blaze" => vec![Target::Player(B), Target::Object(victim)],
            _ => vec![Target::Object(victim)],
        };
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(targets));
        for _ in 0..n {
            let id = enter(&mut g, &l, false);
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        let bonus = if n == 0 { 2 } else { 4 };
        for late in [false, true] {
            if late {
                enter(&mut g, &l, false);
            }
            let life = g.player(B).unwrap().life;
            match c.name.as_str() {
                "Mysteries of the Deep" => {
                    assert_eq!(g.player(A).unwrap().hand.len(), if n == 0 { 2 } else { 3 })
                }
                "Rest for the Weary" => assert_eq!(life, 20 + bonus * 2),
                "Searing Blaze" => assert_eq!(
                    (life, g.damage_on(victim)),
                    (21 - bonus, (bonus - 1) as u32)
                ),
                _ => {
                    let delta = if c.name == "Groundswell" {
                        bonus
                    } else {
                        -bonus
                    };
                    assert_eq!(
                        (g.current_power(victim), g.current_toughness(victim)),
                        (Some(6 + delta), Some(8 + delta))
                    );
                }
            }
        }
    }
}
fn gate(c: &Case) {
    let mut g = game();
    let unit = creature(&mut g, "Witness", 1, 1);
    let (hold, gate) = if c.name == "Hold the Gates" {
        (
            c.def.clone(),
            fixture("azorius-guildgate", "Azorius Guildgate"),
        )
    } else {
        (fixture("hold-the-gates", "Hold the Gates"), c.def.clone())
    };
    put(&mut g, &hold);
    assert!(g.object_has_ability(unit, &StaticAbility::vigilance()));
    assert_eq!(g.current_toughness(unit), Some(1));
    let plain = enter(&mut g, &land("Unnamed", vec![Subtype::Gate]), false);
    assert!(!g.is_tapped(plain) && mana(&g, plain).is_empty());
    assert_eq!(g.current_toughness(unit), Some(2));
    let id = enter(&mut g, &gate, false);
    assert!(g.current_has_subtype(id, Subtype::Gate) && g.is_tapped(id));
    assert_eq!(g.current_toughness(unit), Some(3));
}
fn count(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def);
    let (ty, sign) = match c.name.as_str() {
        "Earth Servant" => (Subtype::Mountain, 1),
        "Armored Ascension" => (Subtype::Plains, 1),
        _ => (Subtype::Swamp, -1),
    };
    let x = if ty == Subtype::Mountain {
        id
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Opponent")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(5, 5))
            .build();
        let x = g.create_object_from_definition(&d, B, Zone::Battlefield);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
        x
    };
    let d = land("Typed nonbasic", vec![ty]);
    let base = if x == id { 4 } else { 5 };
    g.create_object_from_definition(&d, B, Zone::Battlefield);
    put(&mut g, &land(&format!("{ty:?}"), vec![]));
    let mut last = None;
    for n in [0, 1, 2, 1] {
        if n == 1 && last.is_some() {
            g.move_object_by_effect(last.unwrap(), Zone::Exile).unwrap();
        } else if n > 0 {
            last = Some(put(&mut g, &d));
        }
        assert_eq!(g.current_toughness(x), Some(base + sign * n));
        if id != x {
            assert_eq!(g.current_power(x), Some(base + sign * n));
        } else {
            assert_eq!(g.current_power(x), Some(4));
        }
    }
}
fn staff(c: &Case) {
    let mut g = game();
    let src = put(&mut g, &c.def);
    let ty = match c.name.split_whitespace().nth(3).unwrap() {
        "Wild" => Subtype::Forest,
        "Death" => Subtype::Swamp,
        "Mind" => Subtype::Island,
        "Flame" => Subtype::Mountain,
        "Sun" => Subtype::Plains,
        _ => unreachable!(),
    };
    let (route, name) = match ty {
        Subtype::Mountain | Subtype::Forest => ("gruul-guildgate", "Gruul Guildgate"),
        Subtype::Swamp => ("rakdos-guildgate", "Rakdos Guildgate"),
        _ => ("azorius-guildgate", "Azorius Guildgate"),
    };
    enter(&mut g, &fixture(route, name), false);
    events(&mut g, src, 0);
    enter(&mut g, &land("Unrelated name", vec![ty]), false);
    events(&mut g, src, 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 21);
}
fn tron(c: &Case) {
    let all = [
        ("urza-s-tower", "Urza's Tower", Subtype::Tower),
        (
            "urza-s-power-plant",
            "Urza's Power Plant",
            Subtype::PowerPlant,
        ),
        ("urza-s-mine", "Urza's Mine", Subtype::Mine),
    ];
    for (route, name, _) in all {
        if c.name != "Planar Nexus" && c.name != name {
            continue;
        }
        for active in [false, true] {
            let mut g = game();
            let id = if c.name == "Planar Nexus" {
                if active {
                    put(&mut g, &c.def);
                }
                put(&mut g, &fixture(route, name))
            } else {
                for (_, other, ty) in all {
                    if other != name {
                        put(
                            &mut g,
                            &if active {
                                land("Unrelated name", vec![Subtype::Urzas, ty])
                            } else {
                                land(other, vec![])
                            },
                        );
                    }
                }
                put(&mut g, &c.def)
            };
            float(
                &mut g,
                id,
                if !active {
                    1
                } else if name == "Urza's Tower" {
                    3
                } else {
                    2
                },
            );
        }
    }
}
fn types(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Historic landmark")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Legendary, Supertype::Snow])
        .subtypes(vec![Subtype::Gate])
        .build();
    let own = put(&mut g, &d);
    let theirs = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let out = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let guild = put(&mut g, &fixture("azorius-guildgate", "Azorius Guildgate"));
    let before = mana(&g, guild).len();
    let src = put(&mut g, &c.def);
    let all = match c.scenario.as_str() {
        "prismatic" => vec![
            Subtype::Island,
            Subtype::Plains,
            Subtype::Swamp,
            Subtype::Forest,
            Subtype::Mountain,
        ],
        "global" if c.name.starts_with("Urborg") => vec![Subtype::Swamp],
        "global" => vec![Subtype::Forest],
        _ if c.name == "Harbinger of the Seas" => vec![Subtype::Island],
        _ => vec![Subtype::Mountain],
    };
    let replace = matches!(c.scenario.as_str(), "replace" | "blank");
    if c.scenario == "blank" {
        let effect = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                effect,
                A,
                EffectTarget::Specific(src),
                Modification::RemoveAllAbilities,
            )
            .until(Until::EndOfTurn),
        );
        g.refresh_continuous_state().unwrap();
        assert!(g.current_abilities(src).unwrap().is_empty());
    }
    for &ty in &all {
        assert!(g.current_has_subtype(own, ty));
        assert_eq!(g.current_has_subtype(theirs, ty), c.scenario != "prismatic");
        assert!(!g.current_has_subtype(out, ty));
    }
    assert_eq!(g.object(own).unwrap().name, "Historic landmark");
    assert!(
        g.current_has_supertype(own, Supertype::Legendary)
            && g.current_has_supertype(own, Supertype::Snow)
    );
    assert!(!g.current_has_supertype(own, Supertype::Basic));
    assert_eq!(g.current_has_subtype(own, Subtype::Gate), !replace);
    assert_eq!(mana(&g, own).len(), all.len());
    assert_eq!(
        mana(&g, guild).len(),
        if replace { 1 } else { before + all.len() }
    );
    if c.scenario == "global" {
        assert!(g.current_has_subtype(src, all[0]));
        let old = g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert!(!g.current_has_subtype(old, all[0]) && !g.current_has_subtype(own, all[0]));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "landfall" => landfall(c),
        "gate" => gate(c),
        "count" => count(c),
        "staff" => staff(c),
        "tron" => tron(c),
        "replace" | "blank" | "prismatic" | "global" => types(c),
        "tap" => {
            let mut g = game();
            let src = put(&mut g, &c.def);
            let id = put(&mut g, &fixture("azorius-guildgate", "Azorius Guildgate"));
            let can = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==src))
            };
            assert!(can(&g));
            float(&mut g, id, 1);
            assert!(!can(&g));
        }
        "field" => {
            for (initial, batch, duplicate) in
                [(6, false, false), (5, true, false), (5, true, true)]
            {
                let mut g = game();
                for i in 0..initial {
                    put(&mut g, &land(&format!("Land {i}"), vec![]));
                }
                if batch {
                    g.create_object_from_definition(
                        &land(if duplicate { "Land 0" } else { "Other" }, vec![]),
                        A,
                        Zone::Hand,
                    );
                }
                let id = enter(&mut g, &c.def, batch);
                let n = if duplicate {
                    0
                } else if batch {
                    2
                } else {
                    1
                };
                events(&mut g, id, n);
                for _ in 0..n {
                    resolve(&mut g);
                }
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, Subtype::Zombie))
                        .count(),
                    n
                );
            }
        }
        "storage" => {
            let mut g = game();
            let id = put(&mut g, &c.def);
            g.object_mut(id)
                .unwrap()
                .add_counters(CounterType::Storage, 3);
            g.tap(id);
            assert_eq!(g.counter_count(id, CounterType::Storage), 3);
            let moon = put(&mut g, &fixture("blood-moon", "Blood Moon"));
            assert!(g.current_has_subtype(id, Subtype::Mountain));
            assert_eq!(g.counter_count(id, CounterType::Storage), 3);
            g.move_object_by_effect(moon, Zone::Exile).unwrap();
            assert!(!g.current_has_subtype(id, Subtype::Mountain));
            assert_eq!(g.counter_count(id, CounterType::Storage), 3);
        }
        "lair" | "float" => {
            let mut g = game();
            let id = enter(&mut g, &c.def, false);
            assert_eq!(g.current_subtypes(id).unwrap(), vec![Subtype::Lair]);
            assert!(!g.current_has_supertype(id, Supertype::Basic));
            if c.scenario == "float" {
                events(&mut g, id, 1);
                float(&mut g, id, 1);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&id));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
        }
        "tapped" | "trigger" => {
            for active in [false, true] {
                let mut g = game();
                if active {
                    put(&mut g, &c.def);
                }
                if c.scenario == "tapped" {
                    let id = enter(
                        &mut g,
                        &fixture("azorius-guildgate", "Azorius Guildgate"),
                        false,
                    );
                    assert_eq!(g.is_tapped(id), !active);
                } else {
                    let id = enter(
                        &mut g,
                        &fixture("radiant-fountain", "Radiant Fountain"),
                        false,
                    );
                    events(&mut g, id, usize::from(!active));
                    if !active {
                        resolve(&mut g);
                    }
                    assert_eq!(g.player(A).unwrap().life, if active { 20 } else { 22 });
                }
            }
        }
        "order" => {
            for first in [false, true] {
                let mut g = game();
                let id = put(&mut g, &land("Test land", vec![]));
                let m = fixture("magus-of-the-moon", "Magus of the Moon");
                if !first {
                    put(&mut g, &c.def);
                }
                let moon = put(&mut g, &m);
                if first {
                    put(&mut g, &c.def);
                }
                assert!(
                    g.current_has_subtype(id, Subtype::Mountain)
                        && !g.current_has_subtype(id, Subtype::Swamp)
                );
                g.move_object_by_effect(moon, Zone::Exile).unwrap();
                assert!(g.current_has_subtype(id, Subtype::Swamp));
            }
        }
        _ => unreachable!(),
    }
}
