// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, Subtype};

#[test]
fn java_discard_to_change_text() {
    let mut defs = vec![land("Forest", Subtype::Forest)];
    for n in 1..=7 {
        let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(ManaCost::from_generic(n as _));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    let source = compile(
        "Mirror",
        "Mana cost: {1}{U}{U}\nType: Creature — Phyrexian Shapeshifter\nPower/Toughness: 0/1\nAs long as the top card of your graveyard is a creature card, Mirror has the full text of that card and has the text \"{2}: Discard a card.\" (Mirror has that card's name, mana cost, color, types, abilities, power, and toughness.)\n{2}: Discard a card.",
    );
    let mut count = 0;
    let mut errors = vec![];
    // With only a land to discard Java dereferences a missing
    // creature. IronSmith safely declines this activation.
    for line in include_str!("shape.txt").lines().chain(["3 - 0 4 -1"]) {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let phase = f[3].parse::<usize>().unwrap();
        g.turn.active_player = if phase < 3 { p } else { q };
        g.turn.turn_number = 8;
        (g.turn.phase, g.turn.step) = match phase {
            0 => (Phase::FirstMain, None),
            1 | 3 => (Phase::Combat, Some(Step::BeginCombat)),
            2 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        let host = g.create_object_from_definition(&source, p, Zone::Battlefield);
        for _ in 0..f[0].parse::<usize>().unwrap() {
            g.create_object_from_definition(&defs[0], p, Zone::Battlefield);
        }
        if let Ok(n) = f[1].parse::<usize>() {
            g.create_object_from_definition(&defs[n], p, Zone::Graveyard);
        }
        let hand = f[2]
            .bytes()
            .filter(|&x| x != b'-')
            .map(|x| {
                let def = &defs[(x - b'0') as usize];
                let id = g.create_object_from_definition(def, p, Zone::Hand);
                SelectableObject::new(id, def.name())
            })
            .collect::<Vec<_>>();
        let ability_index = g
            .current_abilities(host)
            .unwrap()
            .iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let act = LegalAction::ActivateAbility {
            source: host,
            ability_index,
        };
        let c = PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let mut ai = ForgeController::new(7);
        let got = if ai.decide_priority(&g, &c) == act {
            let menu = SelectObjectsContext::new(p, Some(host), "", hand, 1, Some(1));
            let selected = ai.decide_objects(&g, &menu);
            assert_eq!(selected.len(), 1);
            menu.candidates
                .iter()
                .position(|c| c.id == selected[0])
                .unwrap() as i32
        } else {
            -1
        };
        if got != f[4].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 1821);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
