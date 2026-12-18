// SPDX-License-Identifier: GPL-3.0-or-later
//! AiBlockController.makeRequiredBlocks against RequiredBlocksReference:
//! blockers told to block several creatures stay available for later
//! passes while they can block more, lure requirements do not.
use super::*;
use ironsmith::{AttackerInfo, CombatState, cards::CardDefinition};
use std::collections::HashMap;

const CAPACITY: [&str; 4] = [
    "",
    "This creature can block an additional creature each combat.",
    "This creature can block any number of creatures.",
    "This creature can block an additional two creatures each combat.",
];

struct Cards(HashMap<String, CardDefinition>);

impl Cards {
    fn unit(&mut self, power: i32, toughness: i32, line: &str) -> CardDefinition {
        let mut text =
            format!("Mana cost: {{3}}\nType: Creature\nPower/Toughness: {power}/{toughness}");
        if !line.is_empty() {
            text.push('\n');
            text.push_str(line);
        }
        self.0
            .entry(text.clone())
            .or_insert_with(|| compile("Unit", &text))
            .clone()
    }
}

fn place(g: &mut GameState, def: &CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn declare(cards: &mut Cards, profile: Profile, req: i32, kind: usize, menace: i32) -> Vec<i32> {
    let (mut g, p, q, _) = setup_profile(profile);
    g.turn.turn_number = 8;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.players[q.index()].life = 20;
    let lure = if req == 0 {
        "All creatures able to block this creature do so."
    } else {
        ""
    };
    let big = place(&mut g, &cards.unit(3, 3, lure), p);
    let small = place(
        &mut g,
        &if req == 5 {
            cards.unit(menace, 4, "")
        } else {
            cards.unit(menace, 3, "Menace")
        },
        p,
    );
    let home = place(&mut g, &cards.unit(2, 2, ""), p);
    let blocker = cards.unit(2, 2, CAPACITY[kind]);
    let b: Vec<_> = (0..2).map(|_| place(&mut g, &blocker, q)).collect();
    g.update_cant_effects();
    // "Target creature blocks target creature this turn if able",
    // resolved once for each creature the blockers must block.
    let told = match req {
        1 => vec![big],
        2 => vec![big, home],
        3 => vec![big, small],
        5 | 6 => vec![small],
        7 => vec![big, big],
        _ => vec![],
    };
    for &id in &b {
        for &attacker in &told {
            let tracker = &mut g.effect_store.cant_effects;
            tracker
                .must_block_specific_attackers
                .entry(id)
                .or_default()
                .insert(attacker);
            *tracker
                .must_block_specific_attacker_counts
                .entry((id, attacker))
                .or_default() += 1;
        }
    }
    let attackers = [big, small];
    let mut combat = CombatState::default();
    for &creature in &attackers {
        combat.attackers.push(AttackerInfo {
            creature,
            target: AttackTarget::Player(q),
        });
    }
    g.combat = Some(combat.clone());
    let DecisionContext::Blockers(c) = ironsmith::get_declare_blockers_decision(&g, &combat, q)
    else {
        panic!("blockers context");
    };
    let mut ai = Agent::new([Seat::Forge(profile); 2], 0, false);
    let declared = ai.decide_blockers(&g, &c);
    attackers
        .iter()
        .map(|&attacker| {
            declared
                .iter()
                .filter(|d| d.blocking == attacker)
                .map(|d| 1 << b.iter().position(|&id| id == d.blocker).unwrap())
                .sum()
        })
        .collect()
}

#[test]
fn java_required_blocks_reuse_blockers_that_can_block_more() {
    let mut cards = Cards(HashMap::new());
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("required_blocks.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        cases += 1;
        let got = declare(&mut cards, java_profile(f[0]), n(1), n(2) as usize, n(3));
        if got != [n(4), n(5)] {
            errors.push(format!("{line} => {got:?}"));
        }
    }
    assert_eq!(cases, 128);
    assert!(
        errors.is_empty(),
        "{} mismatches:\n{}",
        errors.len(),
        errors.join("\n")
    );
}
