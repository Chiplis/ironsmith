// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{ManaCost, ManaSymbol};

fn snapshot(g: &GameState, p: PlayerId) -> String {
    let who = &g.players[p.index()];
    let mut result = who.life.to_string();
    for zone in [Zone::Hand, Zone::Battlefield, Zone::Graveyard] {
        let mut list = Vec::new();
        for &id in who.hand.iter().chain(&g.battlefield).chain(&who.graveyard) {
            let Some(o) = g.object(id) else { continue };
            if o.zone != zone || g.controller_of(o) != p {
                continue;
            }
            let mut name = if o.is_land() {
                "0".to_string()
            } else {
                o.name[6..].to_string()
            };
            if zone == Zone::Battlefield && g.is_tapped(id) {
                name.push('t')
            }
            list.push(name);
        }
        list.sort();
        result.push('/');
        result.push_str(&list.concat());
    }
    result
}

// Equivalent attackers and simultaneous block declarations have no
// meaningful ordering in these games. Compare each attacker's actual
// group of blockers, including attacks that were completely absorbed.
fn normalized(row: &str) -> String {
    if !row.starts_with("Attack ") {
        return row.to_owned();
    }
    let mut parts = row.split_whitespace().skip(1);
    let turn = parts.next().unwrap();
    let mut entries: Vec<_> = parts
        .map(|entry| {
            let (attacker, guards) = entry.split_once('/').unwrap();
            let mut guards: Vec<_> = guards.chars().collect();
            guards.sort_unstable();
            format!(" {attacker}/{}", guards.into_iter().collect::<String>())
        })
        .collect();
    entries.sort();
    format!("Attack {turn}{}", entries.concat())
}

#[test]
fn both_auto_passes_see_the_unresolved_spell() {
    use ironsmith::game_state::StackEntry;
    #[derive(Default)]
    struct Observe(Vec<(PlayerId, usize)>);
    impl DecisionMaker for Observe {
        fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) {
            self.0.push((p, g.stack.len()))
        }
    }
    let (mut g, p, q, _) = setup();
    g.turn.priority_player = Some(p);
    let spell = compile("Probe", "Mana cost: {1}\nType: Instant\nYou gain 2 life.");
    let id = g.create_object_from_definition(&spell, p, Zone::Stack);
    g.stack.push(StackEntry::new(id, p));
    let mut dm = Observe::default();
    ironsmith::game_loop::run_priority_loop_with(&mut g, &mut crate::TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.0.get(..2), Some([(p, 1), (q, 1)].as_slice()));
    assert_eq!(g.players[p.index()].life, 22);
}

#[test]
fn java_engine_matches() {
    compare(include_str!("round.txt"), false, false)
}

#[test]
fn java_interaction_matches() {
    compare(include_str!("interactive.txt"), true, false)
}

#[test]
fn java_tactics_matches() {
    compare(include_str!("tactics.txt"), true, true)
}

#[test]
fn java_multiplayer_games() {
    let defs = definitions(true, false);
    let mut misses = 0;
    let mut games = 0;
    for (index, block) in include_str!("table.txt")
        .split("Table ")
        .skip(1)
        .enumerate()
    {
        let mut rows = block.lines();
        let header = rows.next().unwrap();
        let fields: Vec<_> = header.split_whitespace().collect();
        let profile = java_profile(fields[0]);
        let mut ai = ForgeController::new(fields[2].parse().unwrap());
        let decks = &fields[3..];
        let seats: Vec<_> = (0..decks.len())
            .map(|v| PlayerId::from_index(v as u8))
            .collect();
        let mut g = GameState::new(
            seats
                .iter()
                .map(|p| format!("Player{}", p.index()))
                .collect(),
            20,
        );
        if fields[1] == "2" {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        for (&owner, list) in seats.iter().zip(decks) {
            let deck: Vec<_> = list
                .chars()
                .map(|ch| defs[ch.to_digit(36).unwrap() as usize].clone())
                .collect();
            ai.set_seat(owner, profile, &deck);
            for card in &deck[..7] {
                g.create_object_from_definition(card, owner, Zone::Hand);
            }
            for card in deck[7..].iter().rev() {
                g.create_object_from_definition(card, owner, Zone::Library);
            }
        }
        let mut queue = crate::TriggerQueue::new();
        let mut failed = false;
        assert_eq!(rows.clone().count(), 12);
        for expected in rows {
            let mut combat = ironsmith::CombatState::default();
            ironsmith::game_loop::execute_turn_with(&mut g, &mut combat, &mut queue, &mut ai)
                .unwrap()
                .expect_complete();
            let mut actual = g.turn.turn_number.to_string();
            for &player in &seats {
                actual.push(' ');
                actual.push_str(&snapshot(&g, player));
            }
            if actual != expected && !failed {
                eprintln!("Table {index} {header} Java {expected}, Rust {actual}");
                failed = true;
                misses += 1;
            }
            g.next_turn();
        }
        games += 1;
    }
    assert_eq!(games, 36);
    assert_eq!(misses, 0);
}

fn definitions(interaction: bool, tactics: bool) -> Vec<crate::CardDefinition> {
    let mut defs = vec![compile("Forest", "Type: Basic Land — Forest")];
    for n in 1..=5 {
        let b = creature(&format!("Threat{n}"), (n, n))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    defs.push(compile(
        "Action6",
        "Mana cost: {1}\nType: Sorcery\nAction6 deals 2 damage to any target.",
    ));
    defs.push(compile(
        "Action7",
        "Mana cost: {2}\nType: Sorcery\nDestroy target creature.",
    ));
    if interaction {
        for (key, oracle) in [
            (
                "Action8",
                "Mana cost: {1}\nType: Instant\nAction8 deals 2 damage to any target.",
            ),
            (
                "Action9",
                "Mana cost: {2}\nType: Instant\nDestroy target creature.",
            ),
            (
                "ThreatA",
                "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nFlying",
            ),
            (
                "ThreatB",
                "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nReach",
            ),
            (
                "ThreatC",
                "Mana cost: {1}\nType: Creature\nPower/Toughness: 1/1\nDeathtouch",
            ),
            (
                "ThreatD",
                "Mana cost: {4}\nType: Creature\nPower/Toughness: 4/4\nTrample",
            ),
            ("ActionE", "Mana cost: {2}\nType: Instant\nDraw two cards."),
            (
                "ActionF",
                "Mana cost: {1}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
            ),
        ] {
            defs.push(compile(key, oracle));
        }
    }

    if tactics {
        for (key, oracle) in [
            (
                "ActionG",
                "Mana cost: {2}\nType: Instant\nCounter target spell.",
            ),
            (
                "ActionH",
                "Mana cost: {1}\nType: Instant\nReturn target creature to its owner's hand.",
            ),
            ("ActionI", "Mana cost: {1}\nType: Instant\nYou gain 3 life."),
            (
                "ActionJ",
                "Mana cost: {2}\nType: Instant\nLook at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order.",
            ),
            ("ActionK", "Mana cost: {1}\nType: Instant\nScry 2."),
            (
                "ActionL",
                "Mana cost: {2}\nType: Instant\nExile target creature.",
            ),
        ] {
            defs.push(compile(key, oracle));
        }
    }
    defs
}

fn compare(reference: &str, interaction: bool, tactics: bool) {
    compare_games(reference, &definitions(interaction, tactics));
}

#[test]
fn java_mixed_profile_matches() {
    let mut defs = definitions(true, true);
    for (i, (cost, size, ability)) in [
        (1, 1, "{T}: Add {G}."),
        (3, 1, "{T}: This creature deals 1 damage to any target."),
        (2, 1, "When this creature enters, draw a card."),
        (2, 1, "When this creature enters, you gain 3 life."),
        (2, 2, "Flash"),
        (2, 2, "Lifelink"),
        (2, 2, "{T}: Tap target creature."),
        (
            3,
            2,
            "When this creature enters, it deals 2 damage to target opponent.",
        ),
    ]
    .iter()
    .enumerate()
    {
        let key = char::from(b'M' + i as u8);
        defs.push(compile(
            &format!("Threat{key}"),
            &format!(
                "Mana cost: {{{cost}}}\nType: Creature\nPower/Toughness: {size}/{size}\n{ability}"
            ),
        ));
    }
    compare_games(include_str!("season.txt"), &defs);
}

fn compare_games(reference: &str, defs: &[crate::CardDefinition]) {
    let mut misses = 0;
    let mut games = 0;
    for (index, game) in reference.split("Game ").skip(1).enumerate() {
        let mut lines = game.lines();
        let header = lines.next().unwrap();
        let f: Vec<_> = header.split_whitespace().collect();
        let profile = java_profile(f[0]);
        let opponent = f.get(4).map_or(profile, |name| java_profile(name));
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let decks = [f[1], f[2]].map(|list| {
            list.bytes()
                .map(|v| defs[char::from(v).to_digit(36).unwrap() as usize].clone())
                .collect::<Vec<_>>()
        });
        let seed = f[3].parse::<u64>().unwrap();
        let mut ai = Agent::new([Seat::Forge(profile), Seat::Forge(opponent)], seed, false);
        ai.spells = true;
        ai.lists = Lists::new([&decks[0], &decks[1]]);
        for owner in [p, q] {
            let deck = &decks[owner.index()];
            ai.forge[owner.index()].register_deck(deck);
            for def in &deck[..7] {
                g.create_object_from_definition(def, owner, Zone::Hand);
            }
            for def in deck[7..].iter().rev() {
                g.create_object_from_definition(def, owner, Zone::Library);
            }
        }
        let mut duel = crate::duel::Duel::new(g);
        let mut states = std::collections::BTreeMap::new();
        let mut done = false;
        let mut before_blocks = None;
        for _ in 0..4096 {
            // Java reports the declarations before either side gains
            // priority. Duel::step runs the priority loop in the same
            // call that completes blocking, so preserve the powers now.
            if matches!(
                duel.runner.state(),
                ironsmith::turn_runner::TurnState::DeclareBlockersCheck
            ) {
                let g = &duel.game;
                before_blocks = Some(
                    g.battlefield
                        .iter()
                        .filter_map(|&id| g.calculated_power(id).map(|power| (id, power)))
                        .collect::<std::collections::HashMap<_, _>>(),
                );
            }
            let result = duel.step(&mut ai, false).unwrap();
            let g = &duel.game;
            let marker = match g.turn.phase {
                Phase::FirstMain => 1,
                Phase::Combat => 2,
                Phase::NextMain => 3,
                _ => 0,
            };
            if marker == 2 {
                let turn = g.turn.turn_number;
                let key = (turn, 3);
                states
                    .entry(key)
                    .or_insert_with(|| format!("Attack {turn}"));
                if g.turn.step == Some(Step::DeclareBlockers)
                    && duel.runner.combat().block_declaration_complete
                    && let Some(powers) = before_blocks.take()
                {
                    let combat = duel.runner.combat();
                    let mut report = format!("Attack {turn}");
                    for attacker in &combat.attackers {
                        let power = |id| powers[&id].to_string();
                        report.push_str(&format!(" {}/", power(attacker.creature)));
                        for &blocker in combat
                            .blockers
                            .get(&attacker.creature)
                            .into_iter()
                            .flatten()
                        {
                            report.push_str(&power(blocker));
                        }
                    }
                    states.insert(key, normalized(&report));
                }
            }
            // Forge writes a final checkpoint with marker 2 if a
            // game ends outside a main phase, including in upkeep.
            // Preserve any earlier combat checkpoint for that turn.
            let key = if marker != 0 { 2 * marker } else { 7 };
            let marker = if marker == 0 && result.is_some() {
                2
            } else {
                marker
            };
            if marker != 0 {
                states.insert(
                    (g.turn.turn_number, key),
                    format!(
                        "{} {} {} {}",
                        g.turn.turn_number,
                        marker,
                        snapshot(g, p),
                        snapshot(g, q)
                    ),
                );
            }
            if result.is_some() || g.turn.turn_number > 16 {
                done = true;
                break;
            }
        }
        assert!(done);
        let g = &duel.game;
        let mut rows = states.into_values().collect::<Vec<_>>();
        rows.push(format!(
            "Final {} {} {}",
            g.turn.turn_number, g.players[0].life, g.players[1].life
        ));
        let expected = lines.map(normalized).collect::<Vec<_>>();
        if expected != rows {
            let first = expected
                .iter()
                .zip(&rows)
                .take_while(|(a, b)| **a == b.as_str())
                .count();
            eprintln!(
                "Game {index} {header} at {first}: Java {:?} Rust {:?}",
                expected.get(first),
                rows.get(first)
            );
            misses += 1;
        }
        games += 1;
    }
    assert_eq!(misses, 0);
    assert_eq!(games, 64);
}
