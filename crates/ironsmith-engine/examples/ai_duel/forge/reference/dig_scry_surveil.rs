// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{cards::CardDefinition, game_state::StackEntry};

const SCRY: [(&str, &str); 11] = [
    (
        "Crystal Ball",
        "Mana cost: {3}\nType: Artifact\n{1}, {T}: Scry 2.",
    ),
    (
        "Sigiled Starfish",
        "Mana cost: {1}{U}\nType: Creature — Starfish\nPower/Toughness: 0/3\n{T}: Scry 1.",
    ),
    (
        "Glimmer of Genius",
        "Mana cost: {3}{U}\nType: Instant\nScry 2, then draw two cards. You get {E}{E} (two energy counters).",
    ),
    (
        "Omen of the Sea",
        "Mana cost: {1}{U}\nType: Enchantment\nFlash\nWhen Omen of the Sea enters, scry 2, then draw a card.\n{2}{U}, Sacrifice Omen of the Sea: Scry 2.",
    ),
    ("Reason", "Mana cost: {U}\nType: Sorcery\nScry 3."),
    (
        "Ral, Storm Conduit",
        "Mana cost: {2}{U}{R}\nType: Legendary Planeswalker — Ral\nLoyalty: 4\nWhenever you cast or copy an instant or sorcery spell, Ral, Storm Conduit deals 1 damage to target opponent or planeswalker.\n[+2]: Scry 1.\n[-2]: When you cast your next instant or sorcery spell this turn, copy that spell. You may choose new targets for the copy.",
    ),
    ("Foresight", "Mana cost: {X}{U}\nType: Sorcery\nScry X."),
    (
        "Doom Whisperer",
        "Mana cost: {3}{B}{B}\nType: Creature — Nightmare Demon\nPower/Toughness: 6/6\nFlying, trample\nPay 2 life: Surveil 2.",
    ),
    (
        "Rune-Sealed Wall",
        "Mana cost: {2}{U}\nType: Artifact Creature — Wall\nPower/Toughness: 0/6\nDefender\n{T}: Surveil 1.",
    ),
    (
        "Otherworldly Gaze",
        "Mana cost: {U}\nType: Instant\nSurveil 3.\nFlashback {1}{U}",
    ),
    (
        "Taigam's Scheming",
        "Mana cost: {1}{U}\nType: Sorcery\nSurveil 5.",
    ),
];
const FIELD: [bool; 11] = [
    true, true, false, true, false, true, false, true, true, false, false,
];

const DIG: [(&str, &str); 4] = [
    (
        "Lead the Stampede",
        "Mana cost: {2}{G}\nType: Sorcery\nLook at the top five cards of your library. You may reveal any number of creature cards from among them and put the revealed cards into your hand. Put the rest on the bottom of your library in any order.",
    ),
    (
        "Genesis Wave",
        "Mana cost: {X}{G}{G}{G}\nType: Sorcery\nReveal the top X cards of your library. You may put any number of permanent cards with mana value X or less from among them onto the battlefield. Then put all cards revealed this way that weren't put onto the battlefield into your graveyard.",
    ),
    (
        "Kayla's Reconstruction",
        "Mana cost: {X}{W}{W}{W}\nType: Sorcery\nLook at the top seven cards of your library. Put up to X artifact and/or creature cards with mana value 3 or less from among them onto the battlefield. Put the rest on the bottom of your library in a random order.",
    ),
    (
        "Vivien, Champion of the Wilds",
        "Mana cost: {2}{G}\nType: Legendary Planeswalker — Vivien\nLoyalty: 4\nYou may cast creature spells as though they had flash.\n[+1]: Until your next turn, up to one target creature gains vigilance and reach.\n[-2]: Look at the top three cards of your library. Exile one face down and put the rest on the bottom of your library in any order. For as long as it remains exiled, you may look at that card and you may cast it if it's a creature spell.",
    ),
];

fn window(g: &mut GameState, w: usize, p: PlayerId, q: PlayerId) {
    g.turn.turn_number = 6;
    g.turn.active_player = if w < 3 { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::Beginning, Some(Step::Upkeep)),
        1 | 4 => (Phase::FirstMain, None),
        2 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

// The activated ability with a loyalty cost or the last one listed.
fn activated(
    g: &GameState,
    id: ObjectId,
    loyalty: Option<bool>,
) -> ironsmith::ability::ActivatedAbility {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) if !a.is_mana_ability() => Some(a.clone()),
            _ => None,
        })
        .filter(|a| {
            loyalty.is_none_or(|minus| {
                !a.is_loyalty_ability
                    || a.mana_cost.costs().iter().any(|c| {
                        c.effect_ref().is_some_and(|e| {
                            cards::instruction(e).0.effect_kind()
                        == ironsmith_core::effect_capabilities::EffectKind::RemoveCountersEffect
                        })
                    }) == minus
            })
        })
        .last()
        .unwrap()
}

fn decide(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    loyalty: Option<bool>,
    memory: &mut Memory,
) -> (bool, i64) {
    let o = g.object(id).unwrap();
    let (score, plan) = if o.zone == Zone::Battlefield {
        let act = activated(g, id, loyalty);
        spell::program_score(g, p, id, &act.effects, false, Some(&act), memory)
    } else {
        spell::cast(g, p, id, o, &ironsmith::CastingMethod::Normal, memory)
    };
    let play = score > 0;
    (
        play,
        if play {
            plan.pay_x.map_or(-1, i64::from)
        } else {
            -1
        },
    )
}

#[test]
fn java_dig_scry_surveil() {
    let scry = SCRY.map(|(name, text)| compile(name, text));
    let dig = DIG.map(|(name, text)| compile(name, text));
    let island = land("Island", ironsmith::Subtype::Island);
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let plains = land("Plains", ironsmith::Subtype::Plains);
    let filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let held = [
        compile(
            "Bear",
            "Mana cost: {1}{U}\nType: Creature — Bear\nPower/Toughness: 2/2",
        ),
        compile(
            "Giant",
            "Mana cost: {7}{U}{U}\nType: Creature — Giant\nPower/Toughness: 9/9",
        ),
        compile(
            "Opt",
            "Mana cost: {U}\nType: Instant\nScry 1.\nDraw a card.",
        ),
    ];
    let dug = |k: u8| match k {
        b'c' => compile(
            "Cub",
            "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
        ),
        b'C' => compile(
            "Brute",
            "Mana cost: {3}{G}\nType: Creature — Beast\nPower/Toughness: 4/4",
        ),
        b'f' => compile(
            "Hawk",
            "Mana cost: {2}{W}\nType: Creature — Bird\nPower/Toughness: 1/1\nFlying",
        ),
        b'L' => land("Forest", ironsmith::Subtype::Forest),
        b'i' => compile(
            "Shock",
            "Mana cost: {R}\nType: Instant\nShock deals 2 damage to any target.",
        ),
        b'a' => compile("Relic", "Mana cost: {3}\nType: Artifact"),
        _ => compile("Charm", "Mana cost: {4}{W}\nType: Enchantment"),
    };
    let oath = compile(
        "Oath of Druids",
        "Mana cost: {1}{G}\nType: Enchantment\nAt the beginning of each player's upkeep, that player chooses target player who controls more creatures than they do and is their opponent. The first player may reveal cards from the top of their library until they reveal a creature card. If the first player does, that player puts that card onto the battlefield and all other cards revealed this way into their graveyard.",
    );
    let druid = compile(
        "Hermit Druid",
        "Mana cost: {1}{G}\nType: Creature — Human Druid\nPower/Toughness: 1/1\n{G}, {T}: Reveal cards from the top of your library until you reveal a basic land card. Put that card into your hand and all other cards revealed this way into your graveyard.",
    );
    let funeral = compile(
        "Mind Funeral",
        "Mana cost: {1}{U}{B}\nType: Sorcery\nTarget opponent reveals cards from the top of their library until four land cards are revealed. That player puts all cards revealed this way into their graveyard.",
    );
    let unit = |power: i32| creature("Probe", (power, power)).mana_cost(mana(3)).build();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<String, Vec<String>>::new();
    for line in include_str!("dig_scry_surveil.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        *counts.entry(f[0]).or_default() += 1;
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let fill = |g: &mut GameState, who, zone, def: &CardDefinition, total| {
            for _ in 0..total {
                g.create_object_from_definition(def, who, zone);
            }
        };
        let (key, got, expected) = match f[0] {
            "S" => {
                // profile seed card window hand life lands library
                let (seed, card, w, hand, life, lands, library) =
                    (n(2), n(3), n(4), n(5), n(6), n(7), n(8));
                window(&mut g, w, p, q);
                g.players[p.index()].life = life as i32;
                fill(&mut g, p, Zone::Battlefield, &island, lands);
                let zone = if FIELD[card] {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                };
                let id = g.create_object_from_definition(&scry[card], p, zone);
                if FIELD[card] {
                    g.remove_summoning_sickness(id);
                    if card == 5 {
                        set_loyalty(&mut g, id, 4);
                    }
                }
                if hand > 0 {
                    g.create_object_from_definition(&held[hand - 1], p, Zone::Hand);
                }
                fill(&mut g, p, Zone::Library, &filler, library);
                fill(&mut g, q, Zone::Library, &filler, 20);
                let mut m = Memory::new(seed as u64);
                m.profile = java_profile(f[1]);
                let (play, x) = decide(&g, p, id, Some(false), &mut m);
                (
                    format!("S{card} {}", SCRY[card].0),
                    format!("{} {x} {}", u8::from(play), m.roll(100)),
                    f[9..].join(" "),
                )
            }
            "D" => {
                // seed card window lands library
                let (seed, card, w, lands, library) = (n(1), n(2), n(3), n(4), n(5));
                window(&mut g, w, p, q);
                fill(
                    &mut g,
                    p,
                    Zone::Battlefield,
                    if card == 2 { &plains } else { &forest },
                    lands,
                );
                fill(&mut g, p, Zone::Hand, &filler, 2);
                let zone = if card == 3 {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                };
                let id = g.create_object_from_definition(&dig[card], p, zone);
                if card == 3 {
                    set_loyalty(&mut g, id, 4);
                }
                fill(&mut g, p, Zone::Library, &filler, library);
                fill(&mut g, q, Zone::Library, &filler, 20);
                let mut m = Memory::new(seed as u64);
                let (play, x) = decide(&g, p, id, Some(true), &mut m);
                (
                    format!("D{card} {}", DIG[card].0),
                    format!("{} {x} {}", u8::from(play), m.roll(100)),
                    f[6..].join(" "),
                )
            }
            "C" => {
                let vivien = g.create_object_from_definition(&dig[3], p, Zone::Battlefield);
                let program = activated(&g, vivien, Some(true)).effects;
                g.stack.push(StackEntry::ability(vivien, p, program));
                let options: Vec<_> = f[1]
                    .bytes()
                    .map(|k| {
                        let def = dug(k);
                        let id = g.create_object_from_definition(&def, p, Zone::Library);
                        SelectableObject::new(id, def.name())
                    })
                    .collect();
                let c = SelectObjectsContext::new(
                    p,
                    Some(vivien),
                    "Choose a card",
                    options,
                    1,
                    Some(1),
                );
                let choice = ForgeController::new(7).decide_objects(&g, &c);
                let got = c
                    .candidates
                    .iter()
                    .position(|o| choice.as_slice() == [o.id])
                    .map_or(-1, |i| i as i64);
                ("C DigForCreature".into(), got.to_string(), f[2].to_string())
            }
            "O" => {
                let (creatures, units) = (n(1), n(2));
                let trigger = g.create_object_from_definition(&oath, p, Zone::Battlefield);
                let mut deck = vec![oath.clone()];
                for _ in 0..units {
                    deck.push(unit(2));
                    g.create_object_from_definition(&unit(2), p, Zone::Battlefield);
                }
                for i in 0..10 {
                    let def = if i < creatures {
                        unit(3)
                    } else {
                        forest.clone()
                    };
                    g.create_object_from_definition(&def, p, Zone::Library);
                    deck.push(def);
                }
                let mut m = Memory::new(7);
                m.register_deck(&deck);
                let c = BooleanContext::new(p, Some(trigger), "");
                (
                    "O OathOfDruids".into(),
                    choices::boolean(&g, &c, &mut m).to_string(),
                    f[3].to_string(),
                )
            }
            "U" => {
                // seed library land window activate next [cast target next]
                let (seed, library, has_land, w) = (n(1), n(2), n(3), n(4));
                window(&mut g, w, p, q);
                let mut deck = vec![druid.clone(), funeral.clone()];
                fill(&mut g, p, Zone::Battlefield, &forest, 2);
                deck.extend([forest.clone(), forest.clone()]);
                let source = g.create_object_from_definition(&druid, p, Zone::Battlefield);
                g.remove_summoning_sickness(source);
                let spell = g.create_object_from_definition(&funeral, p, Zone::Hand);
                if has_land == 1 {
                    g.create_object_from_definition(&forest, p, Zone::Hand);
                    deck.push(forest.clone());
                }
                for who in [p, q] {
                    for i in 0..library {
                        let def = if i % 2 == 0 { forest.clone() } else { unit(2) };
                        g.create_object_from_definition(&def, who, Zone::Library);
                        if who == p {
                            deck.push(def);
                        }
                    }
                }
                let mut m = Memory::new(seed as u64);
                m.register_deck(&deck);
                let (activate, _) = decide(&g, p, source, None, &mut m);
                let mut got = format!("{} {}", u8::from(activate), m.roll(100));
                if w == 1 || w == 2 {
                    let mut m = Memory::new(seed as u64);
                    m.register_deck(&deck);
                    let (cast, _) = decide(&g, p, spell, None, &mut m);
                    let target = if cast { "foe" } else { "-" };
                    got += &format!(" {} {target} {}", u8::from(cast), m.roll(100));
                } else {
                    got += " -";
                }
                ("U DigUntil".into(), got, f[5..].join(" "))
            }
            _ => panic!("{line}"),
        };
        if got != expected {
            errors
                .entry(key)
                .or_default()
                .push(format!("{line} => {got}"));
        }
    }
    for (kind, list) in &errors {
        eprintln!(
            "{kind}: {} differences\n{}",
            list.len(),
            list[..list.len().min(12)].join("\n")
        );
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [("C", 28), ("D", 480), ("O", 15), ("S", 2224), ("U", 50)]
    );
    assert!(errors.is_empty());
}
