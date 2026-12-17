// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    CardDefinition, CastingMethod, Subtype,
    decisions::context::{SelectOptionsContext, SelectableOption},
};

const TEXTS: [(&str, &str); 18] = [
    (
        "Everflowing Chalice",
        "Mana cost: {0}\nType: Artifact\nMultikicker {2}\nEverflowing Chalice enters with a charge counter on it for each time it was kicked.\n{T}: Add {C} for each charge counter on Everflowing Chalice.",
    ),
    (
        "Chamber Sentry",
        "Mana cost: {X}\nType: Artifact Creature — Construct\nPower/Toughness: 0/0\nChamber Sentry enters with a +1/+1 counter on it for each color of mana spent to cast it.",
    ),
    (
        "Bitterblossom",
        "Mana cost: {1}{B}\nType: Kindred Enchantment — Faerie\nAt the beginning of your upkeep, you lose 1 life and create a 1/1 black Faerie Rogue creature token with flying.",
    ),
    (
        "Transcendence",
        "Mana cost: {3}{W}{W}{W}\nType: Enchantment\nYou don't lose the game for having 0 or less life.\nWhen you have 20 or more life, you lose the game.",
    ),
    (
        "Mass Hysteria",
        "Mana cost: {R}\nType: Enchantment\nAll creatures have haste.",
    ),
    (
        "Ball Lightning",
        "Mana cost: {R}{R}{R}\nType: Creature — Elemental\nPower/Toughness: 6/1\nTrample\nHaste\nAt the beginning of the end step, sacrifice Ball Lightning.",
    ),
    (
        "Flash Lightning",
        "Mana cost: {R}{R}{R}\nType: Creature — Elemental\nPower/Toughness: 6/1\nFlash\nTrample\nHaste\nAt the beginning of the end step, sacrifice Flash Lightning.",
    ),
    (
        "Goblin Heelcutter",
        "Mana cost: {3}{R}\nType: Creature — Goblin Berserker\nPower/Toughness: 3/2\nDash {2}{R}",
    ),
    (
        "Tenacious Underdog",
        "Mana cost: {1}{B}\nType: Creature — Human Warrior\nPower/Toughness: 3/2\nBlitz—{2}{B}{B}, Pay 2 life.",
    ),
    (
        "Brothers Yamazaki",
        "Mana cost: {2}{R}\nType: Legendary Creature — Human Samurai\nPower/Toughness: 2/1\nIf there are exactly two permanents named Brothers Yamazaki on the battlefield, the \"legend rule\" doesn't apply to them.\nEach other creature named Brothers Yamazaki gets +2/+2 and has haste.",
    ),
    (
        "Leech",
        "Mana cost: {1}\nType: Creature — Leech\nPower/Toughness: 3/3\nAt the beginning of your upkeep, sacrifice Leech unless you pay {2}.",
    ),
    (
        "Weakling",
        "Mana cost: {1}\nType: Creature — Human\nPower/Toughness: 1/1",
    ),
    (
        "Necropotence",
        "Mana cost: {B}{B}{B}\nType: Enchantment\nSkip your draw step.\nPay 1 life: Exile the top card of your library face down.",
    ),
    (
        "Viashino Sandstalker",
        "Mana cost: {1}{R}{R}\nType: Creature — Lizard Warrior\nPower/Toughness: 4/2\nHaste\nAt the beginning of the end step, return Viashino Sandstalker to its owner's hand.",
    ),
    (
        "Skittish Raider",
        "Mana cost: {1}{R}\nType: Creature — Goblin\nPower/Toughness: 3/2\nAt the beginning of your end step, if you didn't attack with a creature this turn, sacrifice Skittish Raider.",
    ),
    (
        "Phyrexian Unlife",
        "Mana cost: {2}{W}\nType: Enchantment\nYou don't lose the game for having 0 or less life.",
    ),
    (
        "Grinning Demon",
        "Mana cost: {2}{B}{B}\nType: Creature — Demon\nPower/Toughness: 6/6\nAt the beginning of your upkeep, you lose 2 life.",
    ),
    (
        "Fleeting Boon",
        "Mana cost: {1}{R}\nType: Enchantment\nAt the beginning of the end step, sacrifice Fleeting Boon.",
    ),
];

#[test]
fn java_permanent_cast_decisions() {
    let cards = TEXTS.map(|(name, text)| compile(name, text));
    let shrink = compile(
        "Summoning",
        "Mana cost: {1}{B}\nType: Enchantment\nCreatures you control get -1/-1.",
    );
    let lands = [
        ("Plains", Subtype::Plains),
        ("Island", Subtype::Island),
        ("Swamp", Subtype::Swamp),
        ("Mountain", Subtype::Mountain),
        ("Forest", Subtype::Forest),
    ]
    .map(|(name, kind)| land(name, kind));
    let threat = creature("Threat4", (4, 4)).mana_cost(mana(4)).build();
    let sentry = ["", "4", "44", "41", "412", "4412", "01234"];
    let rows = include_str!("permanent_cast.txt")
        .lines()
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3200);
    let mut errors = vec![];
    let mut cases = 0;
    for line in rows {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[5] == "-" {
            continue;
        }
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let [c, cfg, w, seed, x, kicks] =
            [1, 2, 3, 4, 6, 7].map(|i| f[i].parse::<usize>().unwrap());
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let source = g.create_object_from_definition(&cards[c], p, Zone::Hand);
        let put = |g: &mut GameState, def: &CardDefinition, who: PlayerId| {
            let id = g.create_object_from_definition(def, who, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        };
        match c {
            0 | 10 => (0..cfg).for_each(|_| put(&mut g, &lands[4], p)),
            1 => sentry[cfg]
                .bytes()
                .for_each(|k| put(&mut g, &lands[usize::from(k - b'0')], p)),
            2 => {
                g.players[0].life = [3, 4, 5, 20][cfg];
                (0..2).for_each(|_| put(&mut g, &lands[2], p));
            }
            3 => {
                g.players[0].life = [3, 5, 6, 20][cfg];
                (0..6).for_each(|_| put(&mut g, &lands[0], p));
            }
            4 => {
                put(&mut g, &lands[3], p);
                if cfg > 0 {
                    put(&mut g, &cards[4], if cfg == 1 { p } else { q });
                }
            }
            15 => (0..3).for_each(|_| put(&mut g, &lands[0], p)),
            16 => {
                g.players[0].life = [3, 20][cfg];
                (0..4).for_each(|_| put(&mut g, &lands[2], p));
            }
            5 | 6 | 9 | 13 | 14 | 17 => {
                (0..3).for_each(|_| put(&mut g, &lands[3], p));
                if c == 9 {
                    (0..cfg).for_each(|_| put(&mut g, &cards[9], p));
                }
            }
            7 => {
                (0..3 + cfg % 2).for_each(|_| put(&mut g, &lands[3], p));
                if cfg >= 2 {
                    put(&mut g, &threat, q);
                }
            }
            8 => {
                (0..4).for_each(|_| put(&mut g, &lands[2], p));
                if cfg == 1 {
                    put(&mut g, &threat, q);
                }
            }
            12 => {
                g.players[0].life = [6, 7, 20][cfg];
                (0..3).for_each(|_| put(&mut g, &lands[2], p));
            }
            _ => {
                (0..2).for_each(|_| put(&mut g, &lands[4], p));
                if cfg > 0 {
                    put(&mut g, &shrink, if cfg == 1 { p } else { q });
                }
            }
        }
        g.turn.turn_number = 7;
        g.turn.active_player = if w == 3 { q } else { p };
        (g.turn.phase, g.turn.step) = match w {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::BeginCombat)),
            2 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        let action = LegalAction::CastSpell {
            spell_id: source,
            from_zone: Zone::Hand,
            casting_method: if matches!(c, 7 | 8) {
                CastingMethod::Alternative(0)
            } else {
                CastingMethod::Normal
            },
        };
        let mut ai = ForgeController::new(seed as u64);
        ai.set_seat(p, profile, &[]);
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let yes = ai.decide_priority(&g, &ctx) == action;
        let mut got = (yes, 0, 0);
        if yes && c == 1 {
            let mut menu = NumberContext::new(p, Some(source), 0, 100, "");
            menu.is_x_value = true;
            got.1 = ai.decide_number(&g, &menu) as usize;
        }
        if yes && c == 0 {
            let menu = SelectOptionsContext::new(
                p,
                Some(source),
                "Choose optional costs for Everflowing Chalice",
                vec![
                    SelectableOption::with_legality(0, "Multikicker: 2", cfg >= 2)
                        .with_repeatability(true, None),
                ],
                0,
                64,
            );
            got.2 = ai.decide_options(&g, &menu).len();
        }
        if got != (f[5] == "cast", x, kicks) {
            errors.push((line, got));
        }
        cases += 1;
    }
    assert_eq!(cases, 1632);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}
