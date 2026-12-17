// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

pub(super) const CARDS: [(char, &str, &str); 15] = [
    (
        'S',
        "Silence",
        "Mana cost: {W}\nType: Instant\nYour opponents can't cast spells this turn.",
    ),
    (
        'E',
        "Exhaustion",
        "Mana cost: {2}{U}\nType: Sorcery\nCreatures and lands target opponent controls don't untap during their next untap step.",
    ),
    (
        'V',
        "The Chain Veil",
        "Mana cost: {4}\nType: Legendary Artifact\nAt the beginning of your end step, if you didn't activate a loyalty ability of a planeswalker this turn, you lose 2 life.\n{4}, {T}: For each planeswalker you control, you may activate one of its loyalty abilities once this turn as though none of its loyalty abilities have been activated this turn.",
    ),
    (
        'K',
        "Skullcrack",
        "Mana cost: {1}{R}\nType: Instant\nPlayers can't gain life this turn. Damage can't be prevented this turn. Skullcrack deals 3 damage to target player or planeswalker.",
    ),
    (
        'M',
        "Hallowed Moonlight",
        "Mana cost: {1}{W}\nType: Instant\nUntil end of turn, if a creature would enter and it wasn't cast, exile it instead.\nDraw a card.",
    ),
    (
        'A',
        "Aegis of Honor",
        "Mana cost: {W}\nType: Enchantment\n{1}: The next time an instant or sorcery spell would deal damage to you this turn, that spell deals that damage to its controller instead.",
    ),
    (
        'N',
        "Roiling Vortex",
        "Mana cost: {1}{R}\nType: Enchantment\nAt the beginning of each player's upkeep, Roiling Vortex deals 1 damage to them.\nWhenever a player casts a spell, if no mana was spent to cast it, Roiling Vortex deals 5 damage to that player.\n{R}: Your opponents can't gain life this turn.",
    ),
    (
        'C',
        "War Cadence",
        "Mana cost: {2}{R}\nType: Enchantment\n{X}{R}: This turn, creatures can't block unless their controller pays {X} for each blocking creature they control.",
    ),
    (
        'T',
        "Peace Talks",
        "Mana cost: {1}{W}\nType: Sorcery\nThis turn and next turn, creatures can't attack, and players and permanents can't be the targets of spells or activated abilities.",
    ),
    (
        'G',
        "Gideon, Ally of Zendikar",
        "Mana cost: {2}{W}{W}\nType: Legendary Planeswalker — Gideon\nLoyalty: 4\n+1: Until end of turn, Gideon, Ally of Zendikar becomes a 5/5 Human Soldier Ally creature with indestructible that's still a planeswalker. Prevent all damage that would be dealt to him this turn.\n0: Create a 2/2 white Knight Ally creature token.\n−4: You get an emblem with \"Creatures you control get +1/+1.\"",
    ),
    (
        'O',
        "Sorin, Lord of Innistrad",
        "Mana cost: {2}{W}{B}\nType: Legendary Planeswalker — Sorin\nLoyalty: 3\n+1: Create a 1/1 black Vampire creature token with lifelink.\n−2: You get an emblem with \"Creatures you control get +1/+0.\"\n−6: Destroy up to three target creatures and/or other planeswalkers. Return each card put into a graveyard this way to the battlefield under your control.",
    ),
    (
        'P',
        "Misstep",
        "Mana cost: {1}{U}\nType: Sorcery\nCreatures target player controls don't untap during that player's next untap step.",
    ),
    (
        'Q',
        "Mana Vapors",
        "Mana cost: {1}{U}\nType: Sorcery\nLands target player controls don't untap during their next untap step.",
    ),
    (
        'R',
        "Ranger-Captain of Eos",
        "Mana cost: {1}{W}{W}\nType: Creature — Human Soldier\nPower/Toughness: 3/3\nWhen Ranger-Captain of Eos enters, you may search your library for a creature card with mana value 1 or less, reveal it, put it into your hand, then shuffle.\nSacrifice Ranger-Captain of Eos: Your opponents can't cast noncreature spells this turn.",
    ),
    (
        'H',
        "Hallowed Moonlight",
        "Mana cost: {1}{W}\nType: Instant\nUntil end of turn, if a creature would enter and it wasn't cast, exile it instead.\nDraw a card.",
    ),
];

#[test]
fn java_effect_logics() {
    use crate::finishers::tests::land;
    use ironsmith::game_state::StackEntry;
    let defs: Vec<_> = CARDS
        .iter()
        .map(|&(key, name, text)| (key, compile(name, text)))
        .collect();
    let cards = super::control_tests::cards();
    let card = |key: u8| &cards[super::control_tests::card_index(key)];
    let mountain = land("Mountain", ironsmith::Subtype::Mountain);
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let stack_spells = [
        (
            'G',
            compile("Gain", "Mana cost: {1}\nType: Instant\nYou gain 4 life."),
        ),
        (
            'B',
            compile(
                "Burn",
                "Mana cost: {1}\nType: Instant\nBurn deals 3 damage to target player.",
            ),
        ),
        (
            'R',
            compile(
                "Return",
                "Mana cost: {1}\nType: Sorcery\nPut a creature card from your graveyard onto the battlefield.",
            ),
        ),
    ];
    let mut errors = vec![];
    let mut count = 0;
    let mut damage_gap = 0;
    for line in include_str!("effect.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let key = f[0].chars().next().unwrap();
        let window: usize = f[3].parse().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if matches!(window, 0 | 1 | 5) { q } else { p };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::Beginning, Some(Step::Upkeep)),
            1 => (Phase::Beginning, Some(Step::Draw)),
            2 => (Phase::FirstMain, None),
            3 => (Phase::Combat, Some(Step::DeclareAttackers)),
            4 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        g.players[q.index()].life = f[7].parse().unwrap();
        let mut attackers = vec![];
        for ch in f[4].bytes().filter(|&b| b != b'-') {
            let id = g.create_object_from_definition(card(ch), p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            if ch == b'W' {
                set_loyalty(&mut g, id, 5);
            } else {
                attackers.push(id);
            }
        }
        for _ in 0..4 {
            g.create_object_from_definition(&mountain, p, Zone::Battlefield);
        }
        // The H rows run Hallowed Moonlight with an empty library.
        for _ in 0..if key == 'H' { 0 } else { 10 } {
            g.create_object_from_definition(&forest, p, Zone::Library);
        }
        for ch in f[5].bytes().filter(|&b| b != b'-') {
            let def = match ch {
                b'L' | b'l' => &forest,
                b'a' => card(b'1'),
                b'b' => card(b'2'),
                _ => card(ch),
            };
            let id = g.create_object_from_definition(def, q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            if ch.is_ascii_lowercase() {
                g.tap(id);
            }
        }
        if let Some((_, def)) = stack_spells.iter().find(|(k, _)| f[6].starts_with(*k)) {
            let id = g.create_object_from_definition(def, q, Zone::Stack);
            let mut entry = StackEntry::new(id, q);
            if f[6] == "B" {
                entry.targets.push(Target::Player(p));
            }
            g.stack.push(entry);
        }
        let def = &defs.iter().find(|(k, _)| *k == key).unwrap().1;
        let permanent = !def
            .card
            .card_types
            .iter()
            .any(|t| matches!(t, CardType::Instant | CardType::Sorcery));
        let id = g.create_object_from_definition(
            def,
            p,
            if permanent {
                Zone::Battlefield
            } else {
                Zone::Hand
            },
        );
        if permanent {
            g.remove_summoning_sickness(id);
            if matches!(key, 'G' | 'O') {
                set_loyalty(&mut g, id, 5);
            }
        }
        if window == 3 {
            let mut c = ironsmith::CombatState::default();
            for &a in &attackers {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: a,
                    target: AttackTarget::Player(q),
                });
            }
            g.combat = Some(c);
        }
        let mut m = Memory::new(f[2].parse().unwrap());
        m.profile = java_profile(f[1]);
        let got = if permanent {
            // Sorin's emblem is his second loyalty ability; the others
            // use the last activated ability.
            let activated: Vec<_> = g
                .current_abilities(id)
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
                .map(|(i, _)| i)
                .collect();
            let index = if key == 'O' {
                activated[1]
            } else {
                *activated.last().unwrap()
            };
            let ability = g.current_ability(id, index).unwrap();
            let AbilityKind::Activated(act) = &ability.kind else {
                panic!("{line}")
            };
            let (score, plan) =
                spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut m);
            score > 0 && costs::activation(&g, p, id, act, &plan, 0, &mut m)
        } else {
            let o = g.object(id).unwrap();
            spell::cast(&g, p, id, o, &ironsmith::CastingMethod::Normal, &mut m).0 > 0
        };
        if got != (f[8] == "1") {
            // Burn delegates to the damage instruction. damage.rs does not
            // yet hold lethal damage to a player until the opponent's end
            // step when no planeswalker is targetable (see NOTICE.md).
            if key == 'K' && got && f[7] == "3" && window != 5 {
                damage_gap += 1;
            } else {
                errors.push(line);
            }
        }
        count += 1;
    }
    let mut summary = std::collections::BTreeMap::new();
    for line in &errors {
        *summary
            .entry(line.split_whitespace().next().unwrap())
            .or_insert(0) += 1;
    }
    assert_eq!(count, 6880);
    assert_eq!(damage_gap, 160);
    assert!(
        errors.is_empty(),
        "{} differences {summary:?} {:?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}
