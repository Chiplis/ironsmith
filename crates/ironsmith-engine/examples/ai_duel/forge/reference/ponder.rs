// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
#[test]
fn java_library_order_and_shuffle() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let rock = compile("Stone", "Mana cost: {3}\nType: Artifact\n{T}: Add {C}{C}.");
    let basics = compile("Well", "Type: Land\n{T}: Add {G}.");
    let cards = [0, 1, 4, 8].map(|n| {
        compile(
            "Test",
            &format!("Mana cost: {{{n}}}\nType: Sorcery\nDraw a card."),
        )
    });
    let source = compile(
        "Inspect",
        "Mana cost: {U}\nType: Sorcery\nLook at the top three cards of target player's library, then put them back in any order. You may have that player shuffle.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("ponder.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| fields[i].parse::<usize>().unwrap();
        let (mut g, owner, q, _) = setup();
        let p = if n(4) == 0 { owner } else { q };
        let mut m = Memory::new(7);
        m.profile = match fields[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            "Reckless" => Profile::Reckless,
            _ => unreachable!(),
        };
        for j in 0..n(1) {
            let id = g.create_object_from_definition(&forest, owner, Zone::Battlefield);
            if j % 2 == 0 {
                g.tap(id);
            }
        }
        if n(2) > 0 {
            g.create_object_from_definition(&rock, owner, Zone::Battlefield);
        }
        for _ in 0..n(3) {
            g.create_object_from_definition(&forest, owner, Zone::Hand);
        }
        let id = g.create_object_from_definition(&source, p, Zone::Stack);
        let mut ids = vec![];
        for symbol in fields[5].bytes().rev() {
            let def = match symbol {
                b'A' => &forest,
                b'B' => &basics,
                i => &cards[b"0148".iter().position(|&k| k == i).unwrap()],
            };
            ids.push(g.create_object_from_definition(def, owner, Zone::Library));
        }
        ids.reverse();
        g.remember_library_group(p, owner, &ids, false);
        m.view(
            &g,
            p,
            &ids,
            &ViewCardsContext::new(p, owner, Some(id), Zone::Library, ""),
        );
        let items = ids
            .iter()
            .map(|&id| (id, g.object(id).unwrap().name.to_string()))
            .collect();
        let menu = OrderContext::new(p, Some(id), "", items).with_private_options(true);
        let selection = order(&g, &menu, &m);
        let sequence = selection
            .iter()
            .map(|x| ids.iter().position(|i| i == x).unwrap().to_string())
            .collect::<String>();
        g.players[owner.index()].library = selection.iter().rev().copied().collect();
        g.remember_library_group(p, owner, &selection, false);
        let ctx = BooleanContext::new(p, Some(id), "");
        let shuffle = boolean(&g, &ctx, &mut m);
        if sequence != fields[6] || shuffle != (n(7) == 1) {
            errors.push((line, sequence, shuffle));
        }
        if shuffle {
            g.create_object_from_definition(&cards[3], owner, Zone::Library);
            assert!(!boolean(&g, &ctx, &mut m), "unseen new top {line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 2880);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}
