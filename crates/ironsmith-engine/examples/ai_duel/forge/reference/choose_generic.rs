// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

const SIEGES: [(&str, &str); 8] = [
    (
        "Citadel Siege",
        "Mana cost: {2}{W}{W}\nType: Enchantment\nAs this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of combat on your turn, put two +1/+1 counters on target creature you control.\n• Dragons — At the beginning of combat on each opponent's turn, tap target creature that player controls.",
    ),
    (
        "Frontier Siege",
        "Mana cost: {3}{G}\nType: Enchantment\nAs this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of each of your main phases, add {G}{G}.\n• Dragons — Whenever a creature with flying enters under your control, you may have it fight target creature you don't control.",
    ),
    (
        "Outpost Siege",
        "Mana cost: {3}{R}\nType: Enchantment\nAs this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of your upkeep, exile the top card of your library. Until end of turn, you may play that card.\n• Dragons — Whenever a creature you control leaves the battlefield, this enchantment deals 1 damage to any target.",
    ),
    (
        "Monastery Siege",
        "Mana cost: {2}{U}\nType: Enchantment\nAs this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of your draw step, draw an additional card, then discard a card.\n• Dragons — Spells your opponents cast that target you or a permanent you control cost {2} more to cast.",
    ),
    (
        "Palace Siege",
        "Mana cost: {3}{B}{B}\nType: Enchantment\nAs this enchantment enters, choose Khans or Dragons.\n• Khans — At the beginning of your upkeep, return target creature card from your graveyard to your hand.\n• Dragons — At the beginning of your upkeep, each opponent loses 2 life and you gain 2 life.",
    ),
    (
        "Struggle for Project Purity",
        "Mana cost: {3}{U}\nType: Enchantment\nAs this enchantment enters, choose Brotherhood or Enclave.\n• Brotherhood — At the beginning of your upkeep, each opponent draws a card. You draw a card for each card drawn this way.\n• Enclave — Whenever a player attacks you with one or more creatures, that player gets twice that many rad counters.",
    ),
    (
        "Mirrodin Besieged",
        "Mana cost: {2}{U}\nType: Enchantment\nAs this enchantment enters, choose Mirran or Phyrexian.\n• Mirran — Whenever you cast an artifact spell, create a 1/1 colorless Myr artifact creature token.\n• Phyrexian — At the beginning of your end step, draw a card, then discard a card. Then if there are fifteen or more artifact cards in your graveyard, target opponent loses the game.",
    ),
    (
        "Battle of Hoover Dam",
        "Mana cost: {3}{W}\nType: Enchantment\nAs this enchantment enters, choose NCR or Legion.\n• NCR — At the beginning of your end step, return target creature card with mana value 3 or less from your graveyard to the battlefield with a finality counter on it.\n• Legion — Whenever a creature you control dies, put two +1/+1 counters on target creature you control.",
    ),
];

const SEASON: &str = "Mana cost: {4}{G}{G}\nType: Sorcery\nChoose up to five {P} worth of modes. You may choose the same mode more than once.\n{P} — Put a +1/+1 counter on a creature you control. It gains vigilance and trample until end of turn.\n{P}{P} — Choose artifact or enchantment. Destroy all permanents of the chosen type.\n{P}{P}{P} — Draw cards equal to the greatest power among creatures you control.";
const ECHO: &str = "Mana cost: {X}{W}{W}\nType: Enchantment\nSoul Echo enters with X echo counters on it.\nYou don't lose the game for having 0 or less life.\nAt the beginning of your upkeep, sacrifice Soul Echo if there are no echo counters on it. Otherwise, target opponent may choose that for each 1 damage that would be dealt to you until your next upkeep, you remove an echo counter from Soul Echo instead.";
const PENDULUM: &str = "Mana cost: {1}\nType: Artifact\n{2}, {T}: Choose a card name. Target opponent guesses whether a card with that name is in your hand. You may reveal your hand. If you do and your opponent guessed wrong, draw a card.";
const GAMBIT: &str = "Mana cost: {2}{U}\nType: Instant\nFor each opponent, choose up to one target creature that player controls, then return that creature to its owner's hand unless its controller has you draw a card.";
// SelfOthers. The compiler doesn't read "chooses self or others".
const FEED: &str = "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters, target opponent chooses self or others. If that player chooses self, the player sacrifices two creatures. If the player chooses others, each of your other opponents sacrifices a creature.";

fn select(g: &GameState, p: PlayerId, source: ObjectId, m: &mut Memory, labels: &[&str]) -> i32 {
    let menu = SelectOptionsContext::new(
        p,
        Some(source),
        "Choose one",
        labels
            .iter()
            .enumerate()
            .map(|(i, &label)| SelectableOption::new(i, label))
            .collect(),
        1,
        1,
    );
    choices::options(g, &menu, m).unwrap()[0] as i32
}

#[test]
fn java_choose_generic() {
    use crate::forge::generic::Policy;
    let cards = super::control_tests::cards();
    let card = |key: u8| &cards[super::control_tests::card_index(key)];
    let sieges = SIEGES.map(|(name, text)| compile(name, text));
    let season = compile("Season of Gathering", SEASON);
    let echo = compile("Soul Echo", ECHO);
    let random = [
        compile("Liar's Pendulum", PENDULUM),
        compile("Decoy Gambit", GAMBIT),
    ];
    assert!(
        std::panic::catch_unwind(|| compile("Feed the Machine", FEED)).is_err(),
        "SelfOthers compiles now: compare the O rows"
    );
    let plan = |def: &ironsmith::cards::CardDefinition| {
        let (mut g, p, _, _) = setup();
        let id = g.create_object_from_definition(def, p, Zone::Battlefield);
        let o = g.object(id).unwrap();
        let program = o
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(&t.effects),
                AbilityKind::Activated(a) => Some(&a.effects),
                _ => None,
            })
            .or(o.spell_effect.as_deref())
            .unwrap();
        Plan::from_program(program)
    };
    for (def, expected) in [
        (&season, Policy::Sweep),
        (&echo, Policy::Echo),
        (&random[0], Policy::Guess),
        (&random[1], Policy::Gambit),
    ] {
        assert_eq!(plan(def).generic, Some(expected));
    }
    let mut errors = vec![];
    let mut count = [0; 5];
    for line in include_str!("choose_generic.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        let kind = "KBERO".find(f[0]).unwrap();
        count[kind] += 1;
        let (profile, seed) = match kind {
            0 => (f[2], n(3)),
            1 => (f[3], 3),
            2 => (f[2], n(3)),
            3 => (f[5], n(6)),
            _ => (f[2], n(3)),
        };
        let mut m = Memory::new(seed as u64);
        m.profile = java_profile(profile);
        let got = match kind {
            0 => {
                let def = &sieges[n(1) as usize];
                // The choice is made while the permanent is entering.
                let id = g.create_object_from_definition(def, p, Zone::Hand);
                let named = if n(1) < 5 {
                    ["khans", "dragons"]
                } else {
                    [
                        ["brotherhood", "enclave"],
                        ["mirran", "phyrexian"],
                        ["ncr", "legion"],
                    ][n(1) as usize - 5]
                };
                select(&g, p, id, &mut m, &named)
            }
            1 => {
                for (seat, army) in [(p, f[1]), (q, f[2])] {
                    for ch in army.bytes().filter(|&b| b != b'-') {
                        g.create_object_from_definition(card(ch), seat, Zone::Battlefield);
                    }
                }
                let id = g.create_object_from_definition(&season, p, Zone::Hand);
                m.intent = Some((g.object(id).unwrap().stable_id.object_id(), plan(&season)));
                select(&g, p, id, &mut m, &["artifact", "enchantment"])
            }
            2 => {
                let id = g.create_object_from_definition(&echo, p, Zone::Battlefield);
                g.players[p.index()].life = n(1);
                let yes = choices::boolean(&g, &BooleanContext::new(q, Some(id), "Choose"), &mut m);
                i32::from(!yes)
            }
            3 => {
                for ch in b"123".iter().take(n(2) as usize) {
                    g.create_object_from_definition(card(*ch), q, Zone::Battlefield);
                }
                for i in 0..n(3) {
                    g.create_object_from_definition(card(b"12345"[i as usize % 5]), q, Zone::Hand);
                }
                let def = &random[n(1) as usize];
                if n(1) == 0 {
                    let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                    m.intent = Some((g.object(id).unwrap().stable_id.object_id(), plan(def)));
                    select(
                        &g,
                        q,
                        id,
                        &mut m,
                        &["It's in their hand", "It isn't in their hand"],
                    )
                } else {
                    let id = g.create_object_from_definition(def, p, Zone::Hand);
                    m.intent = Some((g.object(id).unwrap().stable_id.object_id(), plan(def)));
                    let context = BooleanContext::new(
                        q,
                        Some(id),
                        "Perform alternative action to prevent effect?",
                    );
                    i32::from(choices::boolean(&g, &context, &mut m))
                }
            }
            // Recorded for when the compiler reads Feed the Machine.
            _ => continue,
        };
        let next = m.roll(100) as i32;
        let (index, roll) = (n(f.len() - 2), n(f.len() - 1));
        if got != index || next != roll {
            errors.push(format!("{line} got {got} {next}"));
        }
    }
    assert_eq!(count, [256, 864, 192, 4608, 128]);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}
