// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::grant_registry::GrantSource;

#[test]
fn java_replay_eligibility_and_reserve() {
    let source = compile(
        "Permission",
        "Mana cost: {2}{B}\nType: Sorcery\nUntil end of turn, you may play lands and cast spells from your graveyard.\nIf a card would be put into your graveyard from anywhere this turn, exile that card instead.",
    );
    let draw = compile("Vision", "Mana cost: {1}\nType: Sorcery\nDraw a card.");
    let unit = creature("Unit", (2, 2)).mana_cost(mana(1)).build();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut errors = Vec::new();
    let mut cases = 0;
    for line in include_str!("replay.txt").lines() {
        let (state, expected) = line.rsplit_once(' ').unwrap();
        let v: Vec<usize> = state
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let (mut g, p, q, mut ai) = setup();
        g.turn.turn_number = 14;
        if v[4] != 0 {
            g.turn.phase = Phase::NextMain
        }
        if v[4] == 2 {
            g.turn.active_player = q
        }
        let id = g.create_object_from_definition(&source, p, Zone::Hand);
        for _ in 0..v[1] {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for _ in 0..15 {
            g.create_object_from_definition(&unit, p, Zone::Library);
        }
        for n in 0..v[2] + v[3] {
            let card = g.create_object_from_definition(
                if n < v[2] { &unit } else { &draw },
                p,
                Zone::Graveyard,
            );
            if v[0] > 0 {
                g.effect_store.grant_registry.grant_play_from_to_card(
                    card,
                    Zone::Graveyard,
                    p,
                    Default::default(),
                    GrantSource::Effect {
                        source_id: id,
                        expires_end_of_turn: 14,
                    },
                );
            }
        }
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        if (ai.decide_priority(&g, &ctx) == cast(id)) != (expected == "true") {
            errors.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 600);
    assert!(
        errors.is_empty(),
        "{} mismatches starting with {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}
