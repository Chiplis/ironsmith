// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, Subtype};

#[test]
fn java_charge_and_scry() {
    let source = compile(
        "Vessel",
        "Mana cost: {2}\nType: Artifact\n{3}, {T}, Remove X charge counters from Vessel: Scry X.",
    );
    let forest = land("Forest", Subtype::Forest);
    let spells = ["R", "A", "T", "D"].map(|name| {
        let n = match name {
            "R" => 1,
            "A" => 2,
            _ => 3,
        };
        compile(
            &format!("Scroll{name}"),
            &format!("Mana cost: {{{n}}}\nType: Sorcery\nDraw a card."),
        )
    });
    let units = [1, 2, 3].map(|n| {
        let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(ManaCost::from_generic(n as _));
        if n == 3 { b.haste() } else { b }.build()
    });
    let enchantment = compile("Illusion", "Mana cost: {4}\nType: Enchantment");
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("jar.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let phase = f[2].parse::<usize>().unwrap();
        g.turn.active_player = if phase % 2 == 0 { p } else { q };
        g.turn.turn_number = 8;
        if phase >= 2 {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
        } else {
            g.turn.phase = Phase::NextMain;
        }
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        let n = f[3].parse::<u32>().unwrap();
        if n > 0 {
            g.add_counters(id, ironsmith::object::CounterType::Charge, n);
        }
        let mut deck = vec![source.clone()];
        for _ in 0..4 {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
            deck.push(forest.clone());
        }
        for (text, zone) in [(f[0], Zone::Hand), (f[1], Zone::Library)] {
            for ch in text.bytes().filter(|&c| c != b'-') {
                let def = b"RATD".iter().position(|&c| c == ch).map_or_else(
                    || {
                        if ch == b'I' {
                            &enchantment
                        } else {
                            &units[(ch - b'1') as usize]
                        }
                    },
                    |i| &spells[i],
                );
                g.create_object_from_definition(def, p, zone);
                deck.push(def.clone());
            }
        }
        let mut ai = ForgeController::new(f[4].parse().unwrap());
        ai.set_seat(p, Profile::Default, &deck);
        let action = LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        };
        let c =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &c) == action {
            let mut c = NumberContext::new(p, Some(id), 0, n, "");
            c.is_x_value = true;
            ai.decide_number(&g, &c) as i32
        } else {
            -1
        };
        if got != f[5].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"))
        }
    }
    assert_eq!(count, 3840);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
