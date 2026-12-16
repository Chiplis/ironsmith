// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
#[test]
fn java_donate_permanent_and_opponent() {
    let gift = compile(
        "Gift",
        "Mana cost: {3}\nType: Sorcery\nTarget player gains control of target permanent you control.",
    );
    let permanent = |name: &str, text: &str| compile(name, &format!("Type: Enchantment\n{text}"));
    let cards = [
        land("Forest", ironsmith::Subtype::Forest),
        creature("Blank", (2, 2)).build(),
        permanent(
            "Bargain",
            "When this enchantment enters, you gain 20 life.\nWhen this enchantment leaves the battlefield, you lose 20 life.",
        ),
        permanent("Lock", "You can't cast creature spells."),
        permanent(
            "Fog",
            "Prevent all combat damage that would be dealt to and dealt by creatures you control.",
        ),
        permanent("Tax", "At the beginning of your upkeep, you lose 2 life."),
        permanent(
            "Debt",
            "When this enchantment enters, draw three cards.\nAt the beginning of your end step, you lose 2 life for each card in your hand.",
        ),
        permanent(
            "Trap",
            "When a player other than this permanent's owner controls it, that player sacrifices it. If the player does, this permanent deals 7 damage to the player.",
        ),
        permanent("Mine", "You can't play lands."),
        permanent(
            "Rust",
            "At the beginning of your upkeep, sacrifice another artifact. If you can't, tap this enchantment and you lose 4 life.",
        ),
        permanent(
            "Banquet",
            "At the beginning of your upkeep, each opponent draws a card.",
        ),
        permanent(
            "Curse",
            "When this enchantment leaves the battlefield, you lose the game.",
        ),
        permanent(
            "Hunger",
            "At the beginning of your end step, sacrifice all other creatures you control.",
        ),
    ];
    let def = |ch: u8| &cards[b"0XIGSPDBARMNV".iter().position(|&b| b == ch).unwrap()];
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("donate.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let seats = [0, 1, 2, 3].map(PlayerId::from_index);
        let p = seats[f[1].parse::<usize>().unwrap()];
        let mut g = GameState::new(["A", "B", "C", "D"].map(String::from).to_vec(), 20);
        if f[0] == "1" {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        g.turn.active_player = p;
        g.turn.turn_number = 8;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let id = g.create_object_from_definition(&gift, p, Zone::Hand);
        let mine = f[2]
            .bytes()
            .map(|ch| g.create_object_from_definition(def(ch), p, Zone::Battlefield))
            .collect::<Vec<_>>();
        let copies = f[4].parse::<usize>().unwrap();
        for (i, who) in seats.iter().copied().filter(|&s| s != p).enumerate() {
            for _ in 0..f[3].as_bytes()[i] - b'0' {
                g.create_object_from_definition(&cards[0], who, Zone::Battlefield);
            }
            if copies & (1 << i) != 0 {
                for ch in f[2].bytes().filter(|&b| b != b'0') {
                    g.create_object_from_definition(def(ch), who, Zone::Battlefield);
                }
            }
        }
        let mut ai = ForgeController::new(7);
        if count == 1 {
            assert_eq!(
                Plan::current(&g, id, &Memory::new(7)).strategy,
                special::Sequence::Donate
            );
        }
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == cast(id) {
            let c = TargetsContext::new(
                p,
                id,
                "",
                vec![
                    TargetRequirementContext::single("", seats.map(Target::Player).to_vec()),
                    TargetRequirementContext::single(
                        "",
                        mine.iter().copied().map(Target::Object).collect(),
                    ),
                ],
            );
            match ai.decide_targets(&g, &c).as_slice() {
                [Target::Player(player), Target::Object(obj)] => (
                    player.index() as i32,
                    mine.iter().position(|v| v == obj).unwrap() as i32,
                ),
                other => panic!("bad transfer {line} {other:?}"),
            }
        } else {
            (-1, -1)
        };
        let expected = (f[5].parse::<i32>().unwrap(), f[6].parse::<i32>().unwrap());
        if got != expected {
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(count, 2400);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(10)]
    );
}
