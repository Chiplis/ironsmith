// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::ManaCost;

#[test]
fn java_seating_direction_and_mana_parity() {
    let choices = [
        compile(
            "Pass",
            "Mana cost: {1}\nType: Sorcery\nChoose left or right. Starting with you and proceeding in the chosen direction, each player chooses a creature controlled by the next player in that direction. Each player gains control of the creature they chose.",
        ),
        compile(
            "Rotate",
            "Mana cost: {1}\nType: Sorcery\nChoose left or right. Each player gains control of all nonland permanents other than this planeswalker controlled by the next player in the chosen direction.",
        ),
        compile(
            "Direction",
            "Mana cost: {1}\nType: Sorcery\nChoose left or right.",
        ),
        compile(
            "Speed",
            "Mana cost: {2}\nType: Enchantment\nAs this enchantment enters, choose odd or even.\nEach creature with mana value of the chosen quality has haste.\nEach creature without mana value of the chosen quality enters tapped.",
        ),
        compile(
            "Ward",
            "Mana cost: {3}\nType: Creature — Human\nPower/Toughness: 3/3\nAs this creature enters, choose odd or even.\nProtection from each mana value of the chosen quality",
        ),
        compile(
            "Purge",
            "Mana cost: {1}\nType: Sorcery\nChoose odd or even. Exile each creature with mana value of the chosen quality.",
        ),
    ];
    let rock = compile("Relic", "Mana cost: {2}\nType: Artifact");
    let flyers = (1..=5)
        .map(|power| {
            compile(
                "Bird",
                &format!(
                    "Mana cost: {{2}}\nType: Creature — Bird\nPower/Toughness: {power}/3\nFlying"
                ),
            )
        })
        .collect::<Vec<_>>();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("seat.txt").lines() {
        let mut f = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let [size, state, seat, seed, mask, willing] = std::array::from_fn(|_| f.next().unwrap());
        let mut g = GameState::new((0..size).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(seat as u8);
        g.turn.turn_number = 8;
        g.turn.phase = Phase::NextMain;
        g.turn.active_player = p;
        for i in 0..size {
            let owner = PlayerId::from_index(i as u8);
            for j in 0..(state / (i % 3 + 1) + i) % 4 {
                let power = (state + i + j) % 5;
                let mut unit = if j == 1 {
                    flyers[power].clone()
                } else {
                    creature("Probe", (power as i32 + 1, 3)).build()
                };
                unit.card.mana_cost = Some(ManaCost::from_generic(((state + i + j) % 6) as _));
                g.create_object_from_definition(&unit, owner, Zone::Battlefield);
            }
            let mut artifact = rock.clone();
            artifact.card.mana_cost = Some(ManaCost::from_generic(((state * i) % 7) as _));
            g.create_object_from_definition(&artifact, owner, Zone::Battlefield);
            for j in 0..state % 5 {
                let card = creature("Hand", (2, 2))
                    .mana_cost(ManaCost::from_generic(((state + i + j) % 7) as _))
                    .build();
                g.create_object_from_definition(&card, owner, Zone::Hand);
            }
        }
        let (mut actual, mut accepts) = (0, 0);
        for (i, def) in choices.iter().enumerate() {
            let source = g.create_object_from_definition(def, p, Zone::Stack);
            let mut m = Memory::new(seed as u64);
            if let Some(program) = &g.object(source).unwrap().spell_effect
                && spell::program_score(&g, p, source, program, false, None, &mut m).0 > 0
            {
                accepts |= 1 << i;
            }
            let names = if i < 3 {
                ["right", "left"]
            } else {
                ["even", "odd"]
            };
            let menu = SelectOptionsContext::new(
                p,
                Some(source),
                "",
                names
                    .iter()
                    .enumerate()
                    .map(|(k, name)| SelectableOption::new(k, *name))
                    .collect(),
                1,
                1,
            );
            let response = options(&g, &menu, &mut m).unwrap_or_else(|| panic!("{line} {i}"));
            if response == [1] {
                actual |= 1 << i
            }
        }
        if (mask, willing) != (actual, accepts) {
            errors.push((line, actual, accepts));
        }
        cases += 1;
    }
    assert_eq!(cases, 1920);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}
