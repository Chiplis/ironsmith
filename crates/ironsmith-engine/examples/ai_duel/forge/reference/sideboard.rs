// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::cards::CardDefinition;

#[test]
fn java_sideboarding() {
    let types = [
        "Creature",
        "Creature",
        "Creature",
        "Artifact Creature",
        "Instant",
        "Sorcery",
        "Planeswalker",
        "Artifact",
        "Land",
        "Enchantment",
        "Creature",
        "Artifact",
    ];
    let cost = [
        "{1}{G}", "{1}{G}", "{1}{R}", "{2}", "{1}{G}", "{1}{G}", "{1}{G}", "{2}", "", "{G}{R}",
        "{G}{R}", "{1}{G}",
    ];
    let cards: Vec<_> = (0..24)
        .map(|i| {
            let t = types[i % 12];
            let extra = if t.contains("Creature") {
                "\nPower/Toughness: 2/2"
            } else if t == "Planeswalker" {
                "\nLoyalty: 3"
            } else {
                ""
            };
            let name = format!("Card{i}");
            let mut def = if t == "Land" {
                crate::finishers::tests::land(&name, ironsmith::Subtype::Island)
            } else {
                compile(
                    &name,
                    &format!(
                        "Mana cost: {}\nType: {t}{extra}{}",
                        cost[i % 12],
                        if i == 0 || i == 11 {
                            "\n{T}: Add {G}."
                        } else {
                            ""
                        }
                    ),
                )
            };
            def.card.name = name;
            def
        })
        .collect();
    let deck = |s: &str| {
        s.bytes()
            .map(|b| cards[usize::from(b - b'a')].clone())
            .collect::<Vec<_>>()
    };
    let encode = |list: &[CardDefinition]| {
        list.iter()
            .map(|c| (b'a' + c.card.name[4..].parse::<u8>().unwrap()) as char)
            .collect::<String>()
    };
    let mut missed = 0;
    for line in include_str!("sideboard.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[0]);
        let n = f[1].parse::<usize>().unwrap();
        let mut memory = Memory::new(f[2].parse().unwrap());
        memory.profile = profile;
        let mut main = deck(f[3]);
        let mut side = deck(f[4]);
        let plan: &[(&str, &str)] = if n % 7 == 0 {
            &[("Card0", "Card13"), ("Card9", "Card23")]
        } else {
            &[]
        };
        let accepted = sideboard::apply(
            &mut memory,
            &mut main,
            &mut side,
            n % 4 == 0,
            n % 13 == 0,
            plan,
        );
        let answer = if accepted { encode(&main) } else { "-".into() };
        let next = memory.percent_roll();
        if answer != f[5] || next != f[6].parse::<u64>().unwrap() {
            missed += 1;
            if missed <= 8 {
                eprintln!("{line} got {answer} {next}")
            }
        }
        let mut before = [f[3], f[4]].concat().into_bytes();
        let mut after = (encode(&main) + &encode(&side)).into_bytes();
        before.sort_unstable();
        after.sort_unstable();
        assert_eq!(before, after);
        assert_eq!(main.len(), f[3].len());
        if !accepted {
            assert_eq!(encode(&main), f[3]);
        }
    }
    assert_eq!(missed, 0);
    let mut controller = ForgeController::new(17);
    let mut main = deck("abbb");
    let mut side = deck("nn");
    let p = PlayerId::from_index(0);
    controller.set_simulation_seat(p, Profile::Reckless, &main);
    assert!(controller.sideboard(
        p,
        &mut main,
        &mut side,
        false,
        false,
        &[("Card1", "Card13")]
    ));
    assert_eq!(encode(&main), "abnn");
    assert_eq!(encode(&side), "bb");
}
