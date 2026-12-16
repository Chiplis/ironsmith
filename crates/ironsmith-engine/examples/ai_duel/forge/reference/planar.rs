// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{Color, ColorSet};
use planar::{EARLY, Mode, NORMAL, Policy, REPEAT, Requirement::*};

fn policy(k: usize) -> Option<Policy> {
    let require = |require| Policy { require, ..NORMAL };
    let random = |chance| Policy {
        mode: Mode::Random(chance),
        ..NORMAL
    };
    Some(match k {
        0 => return None,
        1 => NORMAL,
        2 => require(Graveyard),
        3 => require(LargeHand),
        4 => require(Colors([Color::Green, Color::White, Color::Blue])),
        5 => require(Colors([Color::Red, Color::Green, Color::White])),
        6 => require(BlueGraveyard),
        7 => require(Creature),
        8 | 19 => Policy {
            require: Creature,
            ..EARLY
        },
        9 => Policy {
            low: true,
            ..NORMAL
        },
        10 => Policy {
            low: true,
            require: SmallHand,
            ..NORMAL
        },
        11 => REPEAT,
        12 => Policy {
            min_turn: Some(1),
            ..EARLY
        },
        13 => Policy {
            min_turn: Some(3),
            ..NORMAL
        },
        14 => Policy {
            min_turn: Some(3),
            ..REPEAT
        },
        15 => Policy {
            min_turn: Some(3),
            ..EARLY
        },
        16 => require(Enemy),
        17 => Policy {
            require: Enemy,
            ..EARLY
        },
        18 => EARLY,
        20 => Policy {
            max_rolls: 9,
            ..EARLY
        },
        21 => random(None),
        22 => random(Some(20)),
        23 => random(Some(30)),
        24 => Policy {
            min_turn: Some(5),
            ..random(None)
        },
        _ => unreachable!(),
    })
}
#[test]
fn java_planar_rolls() {
    let units = [
        ColorSet::WHITE,
        ColorSet::BLUE,
        ColorSet::BLACK,
        ColorSet::RED,
    ]
    .map(|c| creature("Unit", (2, 2)).color_indicator(c).build());
    let mut errors = [0; 25];
    let mut rows = 0;
    let (mut g, p, q, _) = setup();
    for line in include_str!("planar.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let k = n(1);
        if k == 0 {
            g = setup().0;
            for _ in 0..n(2) {
                g.create_object_from_definition(&units[0], p, Zone::Hand);
            }
            if n(3) != 0 {
                g.create_object_from_definition(&units[n(3) - 1], p, Zone::Battlefield);
            }
            if n(4) != 0 {
                g.create_object_from_definition(&units[n(4)], p, Zone::Graveyard);
            }
            if n(5) != 0 {
                g.create_object_from_definition(&units[0], q, Zone::Battlefield);
            }
            g.turn.phase = if n(6) == 1 {
                Phase::FirstMain
            } else {
                Phase::NextMain
            };
            g.turn.turn_number = n(7) as u32;
            g.turn.active_player = p;
            g.turn.step = None;
        }
        let mut m = Memory::new(n(9) as u64);
        m.profile = java_profile(f[0]);
        let roll = policy(k).is_some_and(|policy| policy.roll(&g, p, n(8) as u32, &mut m));
        let got = (roll, m.percent_roll() as usize);
        if got != (n(10) == 1, n(11)) {
            if errors[k] < 1 {
                eprintln!("{line} {got:?}")
            }
            errors[k] += 1;
        }
        rows += 1;
    }
    assert_eq!(rows, 6400);
    assert_eq!(errors, [0; 25]);
}

#[test]
fn compiled_planar_trigger() {
    let (mut g, p, _, _) = setup();
    let plane = compile(
        "Equinox",
        "Type: Plane\nWhenever chaos ensues, draw a card.",
    );
    let blank = compile(
        "Fogbank",
        "Type: Plane\nWhenever chaos ensues, investigate.",
    );
    let mut m = Memory::new(42);
    m.profile = Profile::Reckless;
    g.turn.active_player = p;
    g.turn.phase = Phase::NextMain;
    assert!(!planar::willing(&g, p, &mut m));
    let mut cards = Vec::new();
    for i in 0..20 {
        let mut def = if i == 19 {
            plane.clone()
        } else {
            blank.clone()
        };
        def.card.name = format!("World {i}").into();
        cards.push((def, ironsmith::game_state::PlanarCardKind::Plane));
    }
    g.enable_planechase_communal(cards).unwrap();
    // The communal deck is shuffled at setup. Put the known draw
    // trigger on top and leave only unknown triggers below it.
    let top = g
        .planechase
        .as_ref()
        .unwrap()
        .communal_deck
        .as_ref()
        .unwrap()
        .iter()
        .position(|&id| g.object(id).unwrap().name.as_str() == "World 19")
        .unwrap();
    g.planechase
        .as_mut()
        .unwrap()
        .communal_deck
        .as_mut()
        .unwrap()
        .swap(top, 19);
    g.reveal_starting_plane().unwrap();
    assert!(planar::willing(&g, p, &mut m));
    g.planechase
        .as_mut()
        .unwrap()
        .voluntary_rolls_this_turn
        .insert(p, 1);
    assert!(!planar::willing(&g, p, &mut m));
}

#[test]
fn java_chaos_abilities() {
    let mut total = 0;
    let mut compiled = [0; 2];
    let mut misses = Vec::new();
    for line in include_str!("chaos.txt").lines() {
        total += 1;
        let mut row = line.split('\t');
        let key = row.next().unwrap().parse::<usize>().unwrap();
        let name = row.next().unwrap();
        let text = row.next().unwrap().replace("\\n", "\n");
        let Ok(def) = ironsmith_compiler_runtime::compile_to_runtime_definition(
            name,
            &format!("Type: Plane\n{text}"),
            false,
        ) else {
            continue;
        };
        compiled[usize::from(key != 0)] += 1;
        let got = planar::policy(&cards::face(&def));
        if got != policy(key) {
            misses.push((name, key, got));
        }
    }
    assert_eq!(total, 139);
    assert!(misses.is_empty(), "{misses:?}");
    // Some restrictions lasting until planeswalking and planar-deck
    // reveals are outside the current compiler. Enforce a coverage floor
    // for both unconfigured planes and those with a reference policy.
    assert!(compiled[0] >= 58 && compiled[1] >= 64, "{compiled:?}");
}
