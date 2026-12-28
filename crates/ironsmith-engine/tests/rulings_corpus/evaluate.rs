//! Contrast continuously evaluated characteristics with effects fixed on resolution.
use super::*;
use ironsmith::{
    AbilityKind, Effect, ManaCost, ManaSymbol, StackEntry, Subtype, Supertype, Target, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::resolve_stack_entry_with,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn resource(g: &mut GameState, mode: &str, n: i32, owner: PlayerId) -> ObjectId {
    use CardType::*;
    use ManaSymbol as M;
    use Subtype as S;
    let mut types = vec![Creature];
    let mut sub = vec![];
    let mut zone = Zone::Battlefield;
    let mut cost = ManaCost::from_generic(if n == 1 { 3 } else { 7 });
    match mode {
        "names" | "lands" | "counters" | "dead_lands" | "domain" | "islands" | "forests"
        | "swamps" => {
            types = vec![Land];
            cost = ManaCost::new();
            match mode {
                "dead_lands" => zone = Zone::Graveyard,
                "domain" => sub.push(if n == 1 { S::Island } else { S::Mountain }),
                "islands" => sub.push(S::Island),
                "forests" => sub.push(S::Forest),
                "swamps" => sub.push(S::Swamp),
                _ => (),
            }
        }
        "snow" | "creatures" | "colorless" | "max_creature" | "nonwall" => (),
        "elves" => {
            sub.push(S::Elf);
            if n == 2 {
                zone = Zone::Graveyard
            }
        }
        "party" => sub.push(if n == 1 { S::Wizard } else { S::Rogue }),
        "soldiers" => sub.push(S::Soldier),
        "rats" => sub.push(S::Rat),
        "knights" => sub.push(S::Knight),
        "zombies" => sub.push(S::Zombie),
        "wall" => sub.push(S::Wall),
        "fungi" => sub.push(if n == 1 { S::Saproling } else { S::Fungus }),
        "artifacts" | "max_artifact" => types = vec![Artifact],
        "both" => types = vec![Artifact, Enchantment],
        "robots" => types.push(Artifact),
        "dead" | "all_dead" => zone = Zone::Graveyard,
        "spells" => {
            zone = Zone::Graveyard;
            types = vec![if n == 1 { Instant } else { Sorcery }]
        }
        "hand" => zone = Zone::Hand,
        "draws" => zone = Zone::Library,
        "red" | "blue" | "white" | "green" | "black" | "chroma" | "colors" => {
            if mode == "chroma" {
                zone = Zone::Graveyard
            }
            types = vec![Enchantment];
            cost = ManaCost::from_symbols(vec![match mode {
                "red" => M::Red,
                "blue" => M::Blue,
                "white" => M::White,
                "green" => M::Green,
                "colors" => {
                    if n == 1 {
                        M::Blue
                    } else {
                        M::Green
                    }
                }
                _ => M::Black,
            }]);
        }
        _ => panic!("{mode}"),
    }
    let mut b = CardDefinitionBuilder::new(CardId::new(), if n == 1 { "First" } else { "Second" })
        .mana_cost(cost)
        .subtypes(sub);
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(4, 9))
    }
    if mode == "snow" {
        b = b.supertypes(vec![Supertype::Snow])
    }
    let id = g.create_object_from_definition(&b.card_types(types).build(), owner, zone);
    if mode == "counters" {
        g.add_counters(id, PLUS, 1);
    }
    if mode == "draws" {
        let src = g.new_object_id();
        g.push_to_stack(StackEntry::ability(src, owner, vec![Effect::draw(1)]));
        resolve(g);
    }
    id
}
fn expected(mode: &str, zone: Zone, n: i32) -> i32 {
    let field = i32::from(zone == Zone::Battlefield);
    let grave = i32::from(zone == Zone::Graveyard);
    match mode {
        "life" => 10 + n,
        "sky" => n,
        "red" | "blue" | "white" | "green" | "black" => n + 2 * field,
        "all_dead" | "dead" => n + grave,
        "chroma" => n + 3 * grave,
        "hand" => n + i32::from(zone == Zone::Hand),
        "elves" => n + field + grave,
        "max_creature" => {
            if n == 1 {
                3
            } else {
                7
            }
        }
        "max_artifact" => {
            if n == 1 {
                3 + 2 * field
            } else {
                7
            }
        }
        "snow" | "party" | "soldiers" | "artifacts" | "robots" | "both" | "creatures"
        | "colors" | "fungi" | "colorless" | "knights" | "nonwall" | "rats" => n + field,
        _ => n,
    }
}
fn stat(pattern: &str, x: i32) -> i32 {
    match pattern {
        "*" => x,
        "1+*" => x + 1,
        n => n.parse().unwrap(),
    }
}
fn zones(c: &Case, mode: &str, p: &str, t: &str) {
    for z in [
        Zone::Hand,
        Zone::Graveyard,
        Zone::Library,
        Zone::Exile,
        Zone::Command,
        Zone::Stack,
        Zone::Battlefield,
    ] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, z);
        if z == Zone::Stack {
            g.push_to_stack(StackEntry::new(id, A));
        }
        if z == Zone::Battlefield && matches!(c.id, 8848 | 17704 | 60328) {
            let src = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    src,
                    A,
                    EffectTarget::Specific(id),
                    Modification::AddCardTypes(vec![CardType::Creature]),
                )
                .until(Until::EndOfTurn),
            );
        }
        if !matches!(mode, "life" | "sky" | "all_dead") {
            resource(&mut g, mode, 1, B);
        }
        if mode == "nonwall" {
            resource(&mut g, "wall", 1, A);
        }
        for n in 1..=2 {
            match mode {
                "life" | "sky" => {
                    g.player_mut(A).unwrap().life = 10 + n;
                    g.player_mut(B).unwrap().life = 20 - n;
                }
                "all_dead" if n == 2 => {
                    resource(&mut g, mode, n, B);
                }
                _ => {
                    resource(&mut g, mode, n, A);
                }
            }
            if n == 2 && matches!(mode, "domain" | "names" | "colors") {
                resource(&mut g, mode, 1, A);
            }
            g.refresh_continuous_state().unwrap();
            let x = expected(mode, z, n);
            assert_eq!(
                (g.current_power(id), g.current_toughness(id)),
                (Some(stat(p, x)), Some(stat(t, x))),
                "{mode} {z:?} count {n}"
            );
        }
    }
}

fn queue(c: &Case, mode: &str, g: &mut GameState, t: Option<Target>) -> ObjectId {
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if mode == "spell" {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if matches!(c.id, 55079 | 70232) {
        // Attack abilities read the triggering combat event. Put the actual
        // ability on the stack before varying the other creatures' power.
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::DeclareAttackers);
        g.remove_summoning_sickness(src);
        g.refresh_continuous_state().unwrap();
        let mut combat = ironsmith::CombatState::default();
        let mut q = ironsmith::TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            g,
            &mut combat,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: src,
                target: ironsmith::AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, src);
        return src;
    }
    let entry = if mode == "spell" {
        StackEntry::new(src, A)
    } else {
        let mut abilities = c.def.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Triggered(a) if mode == "trigger" => Some(a.effects.clone()),
            AbilityKind::Activated(a) if mode == "activate" => Some(a.effects.clone()),
            _ => None,
        });
        let effects = match c.id {
            39019 | 39025 => abilities.nth(1),
            _ if mode == "activate" => abilities.last(),
            _ => abilities.next(),
        }
        .unwrap();
        StackEntry::ability(src, A, effects)
    };
    g.push_to_stack(entry.with_targets(t.into_iter().collect()));
    src
}

fn stats(g: &GameState, id: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(p), Some(t))
    );
}

fn greatest(c: &Case, mode: &str) {
    for n in [0, 6] {
        let mut g = game();
        resource(&mut g, "creatures", 1, B);
        let src = queue(
            c,
            mode,
            &mut g,
            (c.id == 21411).then_some(Target::Player(B)),
        );
        if n > 0 {
            creature(&mut g, "Late arrival", n, n + 2);
        }
        let before = g.battlefield.clone();
        resolve(&mut g);
        let new: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|x| !before.contains(x))
            .collect();
        for after in [false, true] {
            if after {
                creature(&mut g, "Still larger", 11, 12);
                g.refresh_continuous_state().unwrap();
            }
            match c.id {
                21411 => assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (20 + n, 20 - n)
                ),
                70232 => stats(&g, src, 2 + n, 2 + n),
                55079 => stats(&g, src, n, 4),
                70582 => {
                    let x = n.max(3);
                    stats(&g, src, 3 + x, 3 + x);
                }
                _ => {
                    assert_eq!(new.len(), 1);
                    let x = if c.id == 36777 && n != 0 { n + 2 } else { n };
                    stats(&g, new[0], x, x);
                }
            }
        }
        if n == 0 && !new.is_empty() {
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut ironsmith::TriggerQueue::new())
                .unwrap();
            assert!(!g.battlefield.contains(&new[0]));
        }
    }
    if c.id == 70232 {
        let mut g = game();
        let src = queue(c, mode, &mut g, None);
        let other = creature(&mut g, "Negative", -2, 3);
        stats(&g, src, 2, 2);
        stats(&g, other, -2, 3);
        resolve(&mut g);
        assert_eq!(
            (g.current_power(src), g.current_toughness(src)),
            (Some(2), Some(2)),
            "negative greatest power must give X = 0"
        );
    }
}

fn resolution(c: &Case, mode: &str) {
    let mut g = game();
    let owner = if matches!(c.id, 6850 | 68186 | 24553) {
        B
    } else {
        A
    };
    let t = resource(&mut g, "creatures", 1, owner);
    let targeted = matches!(
        c.id,
        3925 | 6850
            | 13050
            | 23454
            | 24553
            | 39019
            | 39025
            | 44479
            | 45288
            | 45972
            | 46882
            | 55269
            | 67768
            | 68186
            | 69683
    );
    let src = queue(c, mode, &mut g, targeted.then_some(Target::Object(t)));
    // Modify the input between announcement and resolution and again afterward.
    let key = match c.id {
        3925 | 37124 | 45972 => "green",
        6850 => "black",
        68186 => "blue",
        12822 | 15736 => "snow",
        13050 => "swamps",
        23454 | 39025 => "dead",
        24553 | 35419 | 45288 => "hand",
        39019 => "zombies",
        30785 | 47375 => "source",
        44479 | 46882 | 55269 | 67768 => "target",
        43549 | 47629 | 69683 | 10565 => "creatures",
        _ => panic!("{}", c.id),
    };
    if c.id == 30785 {
        let count = g.counter_count(src, PLUS);
        if count == 0 {
            g.add_counters(src, PLUS, 4);
        }
        assert_eq!(g.counter_count(src, PLUS), 4);
    }
    let add = |g: &mut GameState, n| match key {
        "source" => {
            g.add_counters(src, PLUS, 1);
        }
        "target" => {
            g.add_counters(t, PLUS, 1);
        }
        _ => {
            // Devotion is measured on the ability controller, not the victim.
            resource(
                g,
                key,
                n,
                if matches!(c.id, 6850 | 68186) {
                    A
                } else {
                    owner
                },
            );
        }
    };
    add(&mut g, 1);
    add(&mut g, 2);
    let before = g.battlefield.clone();
    resolve(&mut g);
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|x| !before.contains(x))
        .collect();
    for later in [0, 1] {
        if later == 1 {
            add(&mut g, 3);
            g.refresh_continuous_state().unwrap();
        }
        match c.id {
            3925 | 37124 => stats(&g, t, 6, 11),
            6850 => stats(&g, t, 0, 5),
            68186 => stats(&g, t, 1, 9),
            45972 => stats(&g, t, 7, 9),
            12822 => stats(&g, src, 7, 7),
            15736 | 23454 | 39019 | 39025 | 45288 => stats(&g, t, 2, 7),
            24553 => stats(&g, t, -1, 4),
            35419 => stats(&g, t, 2, 2),
            43549 | 69683 => stats(&g, t, 8, 13),
            47629 => {
                assert_eq!(tokens.len(), 1);
                stats(&g, tokens[0], 4, 4);
            }
            10565 => assert_eq!(g.damage_on(t), 3),
            13050 => {
                assert_eq!(g.damage_on(t), 2);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            30785 => stats(&g, src, 12 + later, 12 + later),
            47375 => {
                stats(&g, src, 6 + later, 8 + later);
                assert_eq!(g.counter_count(t, PLUS), 3);
            }
            44479 | 67768 => {
                stats(&g, t, 12 + later, 17 + later);
                if c.id == 67768 {
                    assert_eq!(g.counter_count(t, PLUS) as i32, 8 + later);
                }
            }
            46882 | 55269 => stats(&g, t, 12 + later, 11 + later),
            _ => unreachable!(),
        }
    }
}

pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["zones", mode, p, t] => zones(c, mode, p, t),
        ["resolution", mode]
            if matches!(c.id, 21411 | 36777 | 42198 | 55079 | 70062 | 70232 | 70582) =>
        {
            greatest(c, mode)
        }
        ["resolution", mode] => resolution(c, mode),
        _ => unreachable!(),
    }
}
