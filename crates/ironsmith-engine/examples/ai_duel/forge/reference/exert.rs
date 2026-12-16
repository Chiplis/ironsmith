// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_exert() {
    let probes: Vec<_> = (0..16)
        .map(|k| {
            let mut text = String::from("Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\n");
            if k & 1 != 0 {
                text.push_str("Vigilance\n")
            }
            text.push_str("You may exert this creature as it attacks. When you do, ");
            text.push_str(
                [
                    "this creature gets +2/+2 until end of turn.",
                    "target creature gets -2/-2 until end of turn.",
                    "it deals 4 damage to target creature an opponent controls.",
                    "untap all other creatures you control.",
                ][k / 4],
            );
            if k & 2 != 0 {
                text.push_str("\nAt the beginning of the end step, sacrifice this creature.")
            }
            compile("Probe", &text)
        })
        .collect();
    let untap = compile(
        "Helper",
        "Type: Creature — Spirit\nPower/Toughness: 2/4\nUntap all permanents you control during each other player's untap step.",
    );
    let unit = creature("Unit", (2, 2)).build();
    let mut misses = std::collections::BTreeMap::new();
    for row in include_str!("exert.txt").lines() {
        let f: Vec<_> = row.split_whitespace().collect();
        let [kind, flags, own, enemies, helper] =
            std::array::from_fn(|i| f[i].parse::<usize>().unwrap());
        let (mut g, p, q, _) = setup();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        for _ in 0..own {
            let id = g.create_object_from_definition(&unit, p, Zone::Battlefield);
            g.tap(id);
        }
        let id =
            g.create_object_from_definition(&probes[4 * kind + (flags & 3)], p, Zone::Battlefield);
        if flags & 4 != 0 {
            g.tap(id);
        }
        if helper == 1 {
            g.create_object_from_definition(&untap, p, Zone::Battlefield);
        }
        for _ in 0..enemies {
            g.create_object_from_definition(&unit, q, Zone::Battlefield);
        }
        let ctx = BooleanContext::new(p, Some(id), "Exert this creature as it attacks");
        let mut m = Memory::default();
        for (aggression, answer) in f[5].bytes().enumerate() {
            m.exert_aggressive = aggression > 3;
            if boolean(&g, &ctx, &mut m) != (answer == b'1') {
                let n = misses.entry((kind, flags & 3)).or_insert(0);
                *n += 1;
                if *n == 1 {
                    eprintln!("{row} at {aggression}");
                }
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}
