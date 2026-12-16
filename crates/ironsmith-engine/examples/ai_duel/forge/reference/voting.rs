// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::ColorSet;

#[test]
fn java_public_ballots() {
    let cards = [
        compile(
            "Governor 0",
            "Mana cost: {3}\nType: Sorcery\nWill of the council — Starting with you, each player votes for death or torture. If death gets more votes, each opponent sacrifices a creature of their choice. If torture gets more votes or the vote is tied, each opponent loses 4 life.",
        ),
        compile(
            "Governor 1",
            "Mana cost: {3}\nType: Sorcery\nWill of the council — Starting with you, each player votes for time or knowledge. If time gets more votes, you take an extra turn after this one. If knowledge gets more votes or the vote is tied, draw three cards.",
        ),
        compile(
            "Governor 2",
            "Mana cost: {3}\nType: Sorcery\nCouncil's dilemma — Starting with you, each player votes for death or taxes. Each opponent sacrifices a creature of their choice for each death vote and discards a card for each taxes vote.",
        ),
        compile(
            "Governor 3",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nWill of the council — At the beginning of your upkeep, starting with you, each player votes for carnage or homage. If carnage gets more votes, sacrifice this creature and destroy all nonland permanents. If homage gets more votes or the vote is tied, draw a card.",
        ),
        compile(
            "Governor 4",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nFlying\nWill of the council — When this creature enters, starting with you, each player votes for grace or condemnation. If grace gets more votes, each player returns all creature cards from their graveyard to the battlefield. If condemnation gets more votes or the vote is tied, destroy all creatures other than this creature.",
        ),
        compile(
            "Governor 5",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nFlying\nCouncil's dilemma — When this creature enters, starting with you, each player votes for feather or quill. Put a +1/+1 counter on this creature for each feather vote and draw a card for each quill vote. For each card drawn this way, you discard a card.",
        ),
        compile(
            "Governor 6",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nCouncil's dilemma — When this creature enters, starting with you, each player votes for Sprout or Harvest. For each Sprout vote, put two +1/+1 counters on this creature. For each Harvest vote, you gain 3 life.",
        ),
        compile(
            "Governor 7",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nCouncil's dilemma — When this creature enters, starting with you, each player votes for Strength or Numbers. For each Strength vote, put a +1/+1 counter on this creature. For each Numbers vote, create a 1/1 white Soldier creature token.",
        ),
        compile(
            "Governor 8",
            "Mana cost: {3}\nType: Sorcery\nStarting with you, each player votes for a nonland permanent you don't control. Exile each permanent with the most votes or tied for most votes.",
        ),
        compile(
            "Governor 9",
            "Mana cost: {3}\nType: Sorcery\nCouncil's dilemma — Starting with you, each player votes for time or money. For each time vote, take an extra turn after this one. For each money vote, choose a permanent owned by the voter and gain control of it. Exile Governor 9.",
        ),
        compile(
            "Governor 10",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nWill of the council — When this creature enters, starting with you, each player votes for blue, black, red, or green. This creature gains protection from each color with the most votes or tied for most votes.",
        ),
    ];
    let rows: Vec<[usize; 26]> = include_str!("voting.txt")
        .lines()
        .map(|line| {
            let mut it = line.split_whitespace().map(|x| x.parse().unwrap());
            std::array::from_fn(|_| it.next().unwrap())
        })
        .collect();
    assert_eq!(rows.len(), 1160);
    let mut failures = [0; 21];
    let mut first = [None; 21];
    let mut start = 0;
    let colors = [
        ColorSet::BLUE,
        ColorSet::BLACK,
        ColorSet::RED,
        ColorSet::GREEN,
    ];
    let cost = || ironsmith::ManaCost::from_symbols(vec![ironsmith::ManaSymbol::Generic(3)]);
    let plain = creature("Probe", (2, 2)).mana_cost(cost()).build();
    while start < rows.len() {
        let [n, controller, k, ..] = rows[start];
        let p = PlayerId::from_index(controller as u8);
        let mut base = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        base.turn.turn_number = 6;
        base.turn.active_player = p;
        for i in 0..n {
            let q = PlayerId::from_index(i as u8);
            for j in 0..if k == 0 { 0 } else { (k + 3 * i) % 5 } {
                let s = j as i32 + 1;
                let body = creature("Probe", (s, s))
                    .mana_cost(cost())
                    .color_indicator(colors[(i + j + k + usize::from(i == controller)) % 4])
                    .build();
                base.create_object_from_definition(&body, q, Zone::Battlefield);
            }
            for _ in 0..if k == 0 { 0 } else { (k + 2 * i) % 3 } {
                base.create_object_from_definition(&plain, q, Zone::Graveyard);
            }
            for _ in 0..k % 4 {
                base.create_object_from_definition(&plain, q, Zone::Hand);
            }
            for _ in 0..k % 5 {
                base.create_object_from_definition(&plain, q, Zone::Library);
            }
        }
        let candidates = [1, 3, 2].map(|s| {
            base.create_object_from_definition(
                &creature("Candidate", (s, s)).mana_cost(cost()).build(),
                p,
                Zone::Exile,
            )
        });
        for (i, card) in cards.iter().enumerate() {
            let mut g = base.clone();
            let trigger = matches!(i, 3..=7 | 10);
            let mut def = if trigger { card.clone() } else { plain.clone() };
            def.card.color_indicator = Some(colors[(controller + k) % 4]);
            let host = g.create_object_from_definition(&def, p, Zone::Battlefield);
            let id = if trigger {
                host
            } else {
                g.create_object_from_definition(card, p, Zone::Stack)
            };
            let mut check = |j: usize, row: &[usize; 26], answer: usize| {
                if answer != row[5 + j] {
                    failures[j] += 1;
                    first[j].get_or_insert((*row, answer));
                }
            };
            if let Some(col) = [0, 1, 2, 8, 9].iter().position(|&kind| kind == i) {
                for (phase, step) in [Phase::FirstMain, Phase::NextMain].into_iter().enumerate() {
                    g.turn.phase = step;
                    let mut memory = Memory::new(7);
                    let (value, _) = spell::program_score(
                        &g,
                        p,
                        id,
                        g.object(id).unwrap().spell_effect.as_deref().unwrap(),
                        false,
                        None,
                        &mut memory,
                    );
                    check(11 + phase * 5 + col, &rows[start], usize::from(value > 0));
                }
            }
            g.turn.phase = Phase::NextMain;
            for row in &rows[start..start + 5 * n] {
                let [size, active, variation, seat, len, ..] = *row;
                assert_eq!((size, active, variation), (n, controller, k));
                let voter = PlayerId::from_index(seat as u8);
                let prior: Vec<_> = (0..len).map(|j| (j + len) % 2).collect();
                let mut memory = Memory::new(if k % 2 == 0 { 4096 } else { 7 });
                let answer = if i == 8 {
                    let mut ctx = SelectObjectsContext::new(
                        voter,
                        Some(id),
                        "",
                        candidates
                            .iter()
                            .map(|&x| SelectableObject::new(x, "Candidate"))
                            .collect(),
                        1,
                        Some(1),
                    );
                    ctx.ballot = Some(Ballot {
                        controller: p,
                        voter,
                        prior: prior.iter().map(|&x| candidates[x]).collect(),
                    });
                    let pick = objects(&g, &ctx, &mut memory).unwrap()[0];
                    candidates.iter().position(|&x| x == pick).unwrap()
                } else {
                    let mut ctx = SelectOptionsContext::new(
                        voter,
                        Some(id),
                        "",
                        (0..if i == 10 { 4 } else { 2 })
                            .map(|j| SelectableOption::new(j, ""))
                            .collect(),
                        1,
                        1,
                    );
                    ctx.ballot = Some(Ballot {
                        controller: p,
                        voter,
                        prior,
                    });
                    options(&g, &ctx, &mut memory)
                        .unwrap_or_default()
                        .first()
                        .copied()
                        .unwrap_or(99)
                };
                check(i, row, answer);
            }
        }
        start += 5 * n;
    }
    assert_eq!(failures, [0; 21], "{first:?}");
}
