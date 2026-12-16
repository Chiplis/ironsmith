// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{game_loop::resolve_stack_entry_with, game_state::StackEntry};

const FACT: &str = "Mana cost: {3}{U}\nType: Instant\nReveal the top five cards of your library. An opponent separates those cards into two piles. Put one pile into your hand and the other into your graveyard.";
const STEAM: &str = "Mana cost: {2}{U}{R}\nType: Instant\nReveal the top five cards of your library and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard.";
const GLORY: &str = "Mana cost: {4}{W}\nType: Sorcery\nSeparate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice and return the other to the battlefield.";
const DIE: &str = "Mana cost: {1}{B}\nType: Sorcery\nSeparate all creatures target player controls into two piles. Destroy all creatures in the pile of that player's choice. They can't be regenerated.";
const WHIMS: &str = "Mana cost: {5}{R}\nType: Sorcery\nStarting with you, each player separates all permanents they control into three piles. Then each player chooses one of their piles at random and sacrifices those permanents.";

#[test]
fn java_card_piles() {
    let unit = |kind: usize| {
        let n = kind as i32 + 1;
        let b = creature("Probe", (n, n)).mana_cost(mana([1, 2, 3, 4, 3, 1, 2, 4, 8][kind]));
        let mut c = if kind == 2 { b.flying() } else { b }.build();
        if kind >= 6 {
            c.card.card_types = vec![if kind == 7 {
                CardType::Sorcery
            } else {
                CardType::Artifact
            }]
        }
        c
    };
    let mut cards: Vec<_> = (0..9).map(unit).collect();
    cards.push(crate::finishers::tests::land(
        "Forest",
        ironsmith::Subtype::Forest,
    ));
    let split = compile("Probe", FACT);
    let groups = compile("Probe", WHIMS);
    for line in include_str!("pile.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        let mut ai = ForgeController::new(41);
        let ids: Vec<_> = f[1]
            .bytes()
            .map(|k| {
                g.create_object_from_definition(&cards[(k - b'0') as usize], p, Zone::Graveyard)
            })
            .collect();
        let mask = f[2].parse::<usize>().unwrap();
        let mut piles = [vec![], vec![]];
        for (i, &id) in ids.iter().enumerate() {
            piles[usize::from(mask & (1 << i) == 0)].push(id);
        }
        for (spell, answer) in [(&split, f[3]), (&groups, f[4])] {
            let source = g.create_object_from_definition(spell, p, Zone::Stack);
            let offered = ids
                .iter()
                .map(|&id| SelectableObject::new(id, "Probe"))
                .collect();
            let c = SelectObjectsContext::new(p, Some(source), "", offered, 0, Some(ids.len()));
            let expected: Vec<_> = answer.bytes().map(|i| ids[(i - b'0') as usize]).collect();
            assert_eq!(ai.decide_objects(&g, &c), expected, "{line}");
        }
        for i in 0..6 {
            let actual = piles::pick(&g, &piles[0], &piles[1], i >= 3, i % 3 != 0);
            assert_eq!(actual, f[5 + i].parse::<usize>().unwrap(), "{line} {i}");
        }
        assert_eq!(piles::willing(ids.len()), f[11] == "1");
    }
}

#[test]
fn both_choosers_resolve_the_compiled_split() {
    // With this mix the separator puts the highest and lowest mana values
    // in one pile. The three middle cards have a higher total creature score.
    for (text, expected) in [(FACT, vec![2, 3, 4]), (STEAM, vec![1, 5])] {
        let (mut g, p, _, _) = setup();
        for n in 1..=5 {
            let unit = creature(&format!("Unit{n}"), (n, n))
                .mana_cost(mana(n as u32))
                .build();
            g.create_object_from_definition(&unit, p, Zone::Library);
        }
        let source = g.create_object_from_definition(&compile("Probe", text), p, Zone::Stack);
        g.stack.push(StackEntry::new(source, p));
        let mut ai = ForgeController::new(1);
        resolve_stack_entry_with(&mut g, &mut ai)
            .unwrap()
            .expect_complete();
        let mut hand: Vec<_> = g.players[p.index()]
            .hand
            .iter()
            .map(|&id| mana_value(g.object(id).unwrap()))
            .collect();
        hand.sort();
        assert_eq!(hand, expected, "{text}");
        assert!(g.players[p.index()].library.is_empty());
    }
}

#[test]
fn direct_splits_require_three_eligible_cards() {
    for (text, zone) in [(GLORY, Zone::Graveyard), (DIE, Zone::Battlefield)] {
        let spell = compile("Probe", text);
        for n in 0..=5 {
            let (mut g, p, q, mut ai) = setup();
            let owner = if zone == Zone::Graveyard { p } else { q };
            for _ in 0..n {
                g.create_object_from_definition(&creature("Creature", (2, 2)).build(), owner, zone);
            }
            let id = g.create_object_from_definition(&spell, p, Zone::Hand);
            let ctx =
                PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
            assert_eq!(
                ai.decide_priority(&g, &ctx) == cast(id),
                n > 2,
                "{text} {n}"
            );
        }
    }
}
