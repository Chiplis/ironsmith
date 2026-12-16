// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, ManaSymbol};
#[test]
fn java_intuition_piles() {
    let mut defs = vec![land("Forest", ironsmith::Subtype::Forest)];
    for n in 1..=6 {
        let b = creature(&format!("Threat{n}"), (n, n))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    defs.extend([
        compile("Gift","Mana cost: {3}\nType: Sorcery\nTarget player gains control of target permanent you control."),
        compile("Bargain","Mana cost: {4}\nType: Enchantment\nWhen this enchantment enters, you gain 20 life.\nWhen this enchantment leaves the battlefield, you lose 20 life."),
        compile("Rescue","Mana cost: {1}\nType: Sorcery\nPut target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value."),
        compile("Study","Mana cost: {2}\nType: Instant\nDraw a card, then draw cards equal to the number of cards named Study in all graveyards."),
        compile("Divvy","Mana cost: {3}\nType: Instant\nSearch your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle."),
    ]);
    let def = |ch: u8| &defs[b"0123456DIRAT".iter().position(|&b| b == ch).unwrap()];
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("intuition.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = PROFILES
            .iter()
            .find(|(p, _)| format!("{p:?}") == f[0])
            .unwrap()
            .0;
        let (mut g, p, q, mut ai) = setup_profile(profile);
        let source = g.create_object_from_definition(def(b'T'), p, Zone::Stack);
        g.players[q.index()].life = f[3].parse().unwrap();
        for _ in 0..f[4].parse::<usize>().unwrap() {
            g.create_object_from_definition(&defs[0], p, Zone::Battlefield);
        }
        if f[3] == "21" {
            g.create_object_from_definition(def(b'I'), p, Zone::Battlefield);
        }
        for ch in f[2].bytes().filter(|&v| v != b'-') {
            g.create_object_from_definition(def(ch), p, Zone::Hand);
        }
        let candidates = f[1]
            .bytes()
            .map(|ch| {
                let id = g.create_object_from_definition(def(ch), p, Zone::Library);
                SelectableObject::new(id, def(ch).name())
            })
            .collect::<Vec<_>>();
        let mut c = SelectObjectsContext::new(p, Some(source), "Search", candidates, 3, Some(3));
        c.private_search = true;
        if count == 1 {
            assert_eq!(
                Plan::current(&g, source, &Memory::new(7)).strategy,
                special::Sequence::Intuition
            );
        }
        let answer = if f[5] == "-" {
            // Empty answers defer to ChangeZoneAi. Check the same delegation.
            intuition::select(&g, &c, source, &mut Memory::new(7)).unwrap_or_default()
        } else {
            ai.decide_objects(&g, &c)
        };
        let got = answer
            .iter()
            .map(|&id| c.candidates.iter().position(|v| v.id == id).unwrap())
            .collect::<Vec<_>>();
        let expected = f[5]
            .split(',')
            .filter(|&v| v != "-")
            .take(3)
            .map(|v| v.parse::<usize>().unwrap())
            .collect::<Vec<_>>();
        if got != expected {
            errors.push(format!("{line} got {got:?}"))
        }
    }
    assert_eq!(count, 4320);
    assert!(
        errors.is_empty(),
        "{} mismatches {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}

#[test]
fn prepayment_mana_and_search_visibility() {
    let spell = compile(
        "Divvy",
        "Mana cost: {3}\nType: Instant\nSearch your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let (mut g, p, q, _) = setup();
    g.turn.active_player = q;
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let source = g.create_object_from_definition(&spell, p, Zone::Hand);
    let lands = (0..4)
        .map(|_| g.create_object_from_definition(&forest, p, Zone::Battlefield))
        .collect::<Vec<_>>();
    let choices = (1..=6)
        .map(|i| {
            let unit = creature(&format!("Unit{i}"), (i, i))
                .mana_cost(mana(i as _))
                .build();
            let id = g.create_object_from_definition(&unit, p, Zone::Library);
            SelectableObject::new(id, unit.name())
        })
        .collect::<Vec<_>>();
    let mut memory = Memory::new(7);
    assert_eq!(
        Plan::current(&g, source, &memory).strategy,
        special::Sequence::Intuition
    );
    // A search can still come from an externally selected play or a copy.
    memory.suggestion = Some(cast(source).into());
    let priority_prompt =
        PriorityContext::new(&g, p, vec![cast(source), LegalAction::PassPriority]).unwrap();
    assert_eq!(
        priority(&g, &priority_prompt, || 4, &mut memory, &[]),
        Some(cast(source))
    );
    let (_, view) = memory.search_origin.as_ref().expect("search snapshot");
    for choice in &choices {
        assert!(!view.object(choice.id).unwrap().is_creature());
    }
    for &id in &lands[..3] {
        g.tap(id);
    }
    let mut c = SelectObjectsContext::new(p, Some(source), "Search", choices, 3, Some(3));
    c.private_search = true;
    let expect = |indices: [usize; 3]| indices.map(|i| c.candidates[i].id).to_vec();
    assert_eq!(objects(&g, &c, &mut memory), Some(expect([3, 2, 1])));
    let mut restricted = c.clone();
    restricted.candidates[3].name = "Hidden".into();
    assert_eq!(
        objects(&g, &restricted, &mut memory),
        Some(expect([2, 1, 0]))
    );
    memory.next_turn();
    assert!(memory.search_origin.is_none());
    assert_eq!(objects(&g, &c, &mut memory), Some(expect([5, 4, 3])));
}
