// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::decisions::context::SelectableOption;

const CARDS: [(char, &str, &str); 10] = [
    (
        'R',
        "Rhox Faithmender",
        "Mana cost: {3}{W}\nType: Creature — Rhino Monk\nPower/Toughness: 1/5\nLifelink\nIf you would gain life, you gain twice that much life instead.",
    ),
    (
        'H',
        "Leyline of Hope",
        "Mana cost: {2}{W}{W}\nType: Enchantment\nIf you would gain life, you gain that much life plus 1 instead.\nAs long as you have at least 7 life more than your starting life total, creatures you control get +2/+2.",
    ),
    (
        'T',
        "Tainted Remedy",
        "Mana cost: {2}{B}\nType: Enchantment\nIf an opponent would gain life, that player loses that much life instead.",
    ),
    (
        'G',
        "Rain of Gore",
        "Mana cost: {B}{R}\nType: Enchantment\nIf a spell or ability would cause its controller to gain life, that player loses that much life instead.",
    ),
    (
        'L',
        "Lich",
        "Mana cost: {B}{B}{B}{B}\nType: Enchantment\nAs Lich enters, you lose life equal to your life total.\nYou don't lose the game for having 0 or less life.\nIf you would gain life, draw that many cards instead.\nWhenever you're dealt damage, sacrifice that many nontoken permanents. If you can't, you lose the game.\nWhen Lich is put into a graveyard from the battlefield, you lose the game.",
    ),
    (
        'N',
        "Nefarious Lich",
        "Mana cost: {B}{B}{B}{B}\nType: Enchantment\nIf damage would be dealt to you, exile that many cards from your graveyard instead. If you can't, you lose the game.\nIf you would gain life, draw that many cards instead.\nWhen Nefarious Lich leaves the battlefield, you lose the game.",
    ),
    (
        'V',
        "Sulfuric Vortex",
        "Mana cost: {1}{R}{R}\nType: Enchantment\nAt the beginning of each player's upkeep, Sulfuric Vortex deals 2 damage to that player.\nIf a player would gain life, that player gains no life instead.",
    ),
    (
        'D',
        "Golgari Thug",
        "Mana cost: {1}{B}\nType: Creature — Human Warrior\nPower/Toughness: 1/1\nWhen this creature dies, put target creature card from your graveyard on top of your library.\nDredge 4",
    ),
    (
        'M',
        "Laboratory Maniac",
        "Mana cost: {2}{U}\nType: Creature — Human Wizard\nPower/Toughness: 2/2\nIf you would draw a card while your library has no cards in it, you win the game instead.",
    ),
    (
        'O',
        "Obstinate Familiar",
        "Mana cost: {R}\nType: Creature — Lizard\nPower/Toughness: 1/1\nIf you would draw a card, you may skip that draw instead.",
    ),
];

// Records the replacement menu of a real draw and declines everything.
struct Menu(Option<SelectOptionsContext>);

impl DecisionMaker for Menu {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.0.get_or_insert_with(|| c.clone());
        c.options
            .iter()
            .filter(|o| o.description.starts_with("Do not apply "))
            .map(|o| o.index)
            .take(1)
            .collect()
    }
}

// The menu IronSmith builds for competing replacements, in Java's order.
fn menu(g: &GameState, p: PlayerId, ids: &[ObjectId]) -> SelectOptionsContext {
    let options = ids
        .iter()
        .enumerate()
        .map(|(i, &id)| SelectableOption::new(i, g.current_name(id).unwrap()).with_object(id))
        .collect();
    SelectOptionsContext::new(
        p,
        None,
        "Choose which replacement effect to apply",
        options,
        1,
        1,
    )
}

#[test]
fn java_replacement_choices() {
    let defs: std::collections::HashMap<char, ironsmith::CardDefinition> = CARDS
        .iter()
        .map(|&(k, name, text)| (k, compile(name, text)))
        .collect();
    let filler = creature("Filler", (2, 2)).mana_cost(mana(2)).build();
    let big = creature("Big", (6, 6)).mana_cost(mana(6)).build();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("replacement_choices.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup_profile(java_profile(f[1]));
        let seed: u64 = f[2].parse().unwrap();
        let mut memory = Memory::new(seed);
        let got = match f[0] {
            "G" | "W" => {
                let ids: Vec<_> = f[3]
                    .chars()
                    .map(|k| {
                        let (owner, zone) = match k {
                            'T' => (q, Zone::Battlefield),
                            'D' => (p, Zone::Graveyard),
                            _ => (p, Zone::Battlefield),
                        };
                        g.create_object_from_definition(&defs[&k], owner, zone)
                    })
                    .collect();
                let c = menu(&g, p, &ids);
                options(&g, &c, &mut memory)
                    .and_then(|a| a.first().copied())
                    .map_or(-1, |i| i as i64)
            }
            "D" | "O" => {
                let n: usize = f[3].parse().unwrap();
                for _ in 0..n {
                    g.create_object_from_definition(&filler, p, Zone::Library);
                }
                let source = if f[0] == "D" {
                    if f[4] == "1" {
                        g.create_object_from_definition(&defs[&'M'], p, Zone::Battlefield);
                    }
                    let thug = g.create_object_from_definition(&defs[&'D'], p, Zone::Graveyard);
                    if f[5] == "1" {
                        g.create_object_from_definition(&big, p, Zone::Graveyard);
                    }
                    thug
                } else {
                    g.create_object_from_definition(&defs[&'O'], p, Zone::Battlefield)
                };
                g.update_replacement_effects().unwrap();
                // Draw through the engine to obtain its menu, then answer the
                // part of it that belongs to the source, as Java confirms it.
                // Dredge 4 isn't offered from a library of fewer than four
                // cards, where the same pair of options stands in.
                let before = g.clone();
                let mut rec = Menu(None);
                let mut ctx = ironsmith::effects::EffectContext::new(source, p, &mut rec);
                let _ = ironsmith::effects::execute_effect(
                    &mut g,
                    &ironsmith::effect::Effect::draw(1),
                    &mut ctx,
                );
                let g = before;
                let mut c = rec.0.unwrap_or_else(|| {
                    assert!(n < 4, "{line}");
                    let name = g.current_name(source).unwrap();
                    let mut c = menu(&g, p, &[source]);
                    c.options.push(
                        SelectableOption::new(1, format!("Do not apply {name}"))
                            .with_object(source),
                    );
                    c
                });
                c.options.retain(|o| o.object_id == Some(source));
                assert_eq!(c.options.len(), 2, "{line}: {:?}", c.options);
                let answer = options(&g, &c, &mut memory).expect("decision");
                let [i] = answer.as_slice() else {
                    panic!("{answer:?}")
                };
                let chosen = c.options.iter().find(|o| o.index == *i).unwrap();
                i64::from(!chosen.description.starts_with("Do not apply "))
            }
            _ => panic!("{line}"),
        };
        if f.last().unwrap().parse::<i64>().unwrap() != got {
            errors.push((line, got));
        }
        cases += 1;
    }
    assert_eq!(cases, 1376);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}
