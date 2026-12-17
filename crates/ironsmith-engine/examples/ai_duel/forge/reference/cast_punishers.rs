// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{CardDefinition, ManaCost, ManaSymbol, object::CounterType};

const CHALICE: &str = "Mana cost: {X}{X}\nType: Artifact\nChalice of the Void enters with X charge counters on it.\nWhenever a player casts a spell with mana value equal to the number of charge counters on Chalice of the Void, counter that spell.";
const BAZAAR: &str = "Mana cost: {3}{U}{U}\nType: World Enchantment\nWhen Bazaar of Wonders enters, exile all graveyards.\nWhenever a player casts a spell, counter it if a card with the same name is in a graveyard or a nontoken permanent with the same name is on the battlefield.";

struct Cards {
    hand: Vec<CardDefinition>,
    chalice: CardDefinition,
    plains: CardDefinition,
    ruric: CardDefinition,
    ankh: CardDefinition,
    quandary: CardDefinition,
    vapors: CardDefinition,
    presence: CardDefinition,
    glory: CardDefinition,
    bazaar: CardDefinition,
}

fn cards() -> Cards {
    let probe = |name: &str, n: i32| {
        creature(name, (n, n)).mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]))
    };
    Cards {
        hand: vec![
            probe("Probe One", 1).build(),
            probe("Probe Two", 2).build(),
            probe("Probe Flash", 2).flash().build(),
            compile("Probe Rock", "Mana cost: {2}\nType: Artifact"),
            compile("Probe Charm", "Mana cost: {2}\nType: Enchantment"),
            land("Plains", ironsmith::Subtype::Plains),
            compile(
                "Platinum Angel",
                "Mana cost: {7}\nType: Artifact Creature — Angel\nPower/Toughness: 4/4\nFlying\nYou can't lose the game and your opponents can't win the game.",
            ),
            compile(
                "Leyline of Sanctity",
                "Mana cost: {2}{W}{W}\nType: Enchantment\nIf Leyline of Sanctity is in your opening hand, you may begin the game with it on the battlefield.\nYou have hexproof.",
            ),
            compile(
                "Glorious Anthem",
                "Mana cost: {1}{W}{W}\nType: Enchantment\nCreatures you control get +1/+1.",
            ),
            compile(
                "Utility Knife",
                "Mana cost: {1}\nType: Artifact — Equipment\nWhen Utility Knife enters, attach it to target creature you control.\nEquipped creature gets +1/+1.\nEquip {3}",
            ),
            compile(
                "Holy Strength",
                "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+2.",
            ),
            compile("Chalice of the Void", CHALICE),
        ],
        chalice: compile("Chalice of the Void", CHALICE),
        plains: land("Plains", ironsmith::Subtype::Plains),
        ruric: compile(
            "Ruric Thar, the Unbowed",
            "Mana cost: {4}{R}{G}\nType: Legendary Creature — Ogre Warrior\nPower/Toughness: 6/6\nVigilance, reach\nRuric Thar, the Unbowed attacks each combat if able.\nWhenever a player casts a noncreature spell, Ruric Thar deals 6 damage to that player.",
        ),
        ankh: compile(
            "Ankh of Mishra",
            "Mana cost: {2}\nType: Artifact\nWhenever a land enters, Ankh of Mishra deals 2 damage to that land's controller.",
        ),
        quandary: compile(
            "Painful Quandary",
            "Mana cost: {3}{B}{B}\nType: Enchantment\nWhenever an opponent casts a spell, that player loses 5 life unless they discard a card.",
        ),
        // The fixture leaves out the {0} ability, which the comparison
        // does not offer to the other player.
        vapors: compile(
            "Lethal Vapors",
            "Mana cost: {2}{B}{B}\nType: Enchantment\nWhenever a creature enters, destroy it.",
        ),
        presence: compile(
            "Presence of the Master",
            "Mana cost: {3}{W}\nType: Enchantment\nWhenever a player casts an enchantment spell, counter it.",
        ),
        glory: compile(
            "Price of Glory",
            "Mana cost: {2}{R}\nType: Enchantment\nWhenever a player taps a land for mana, if it's not that player's turn, destroy that land.",
        ),
        bazaar: compile("Bazaar of Wonders", BAZAAR),
    }
}

#[test]
fn java_cast_punishers() {
    let defs = cards();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("cast_punishers.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[0]);
        let [seed, card, board, life, phase] =
            std::array::from_fn(|i| f[i + 1].parse::<usize>().unwrap());
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        g.turn.active_player = if phase == 2 { q } else { p };
        (g.turn.phase, g.turn.step) = match phase {
            0 => (Phase::FirstMain, None),
            1 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        g.players[p.index()].life = life as i32;
        for _ in 0..8 {
            g.create_object_from_definition(&defs.plains, p, Zone::Battlefield);
        }
        let put = |g: &mut GameState, d: &CardDefinition, who, zone| {
            let id = g.create_object_from_definition(d, who, zone);
            if zone == Zone::Battlefield {
                g.remove_summoning_sickness(id);
            }
            id
        };
        match board {
            1 | 2 => {
                let id = put(&mut g, &defs.chalice, q, Zone::Battlefield);
                g.add_counters(id, CounterType::Charge, board as _);
            }
            3 => _ = put(&mut g, &defs.ruric, q, Zone::Battlefield),
            4 => _ = put(&mut g, &defs.ankh, q, Zone::Battlefield),
            5 => _ = put(&mut g, &defs.quandary, q, Zone::Battlefield),
            6 => _ = put(&mut g, &defs.vapors, q, Zone::Battlefield),
            7 => _ = put(&mut g, &defs.presence, q, Zone::Battlefield),
            8 => _ = put(&mut g, &defs.glory, q, Zone::Battlefield),
            9 | 10 => {
                put(&mut g, &defs.bazaar, q, Zone::Battlefield);
                let zone = if board == 9 {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                };
                put(&mut g, &defs.hand[1], q, zone);
            }
            11 => _ = put(&mut g, &defs.hand[6], p, Zone::Battlefield),
            12 => _ = put(&mut g, &defs.hand[7], p, Zone::Battlefield),
            13 => _ = put(&mut g, &defs.hand[8], p, Zone::Battlefield),
            14 => _ = put(&mut g, &defs.hand[0], p, Zone::Battlefield),
            15 => {
                for _ in 0..4 {
                    put(&mut g, &defs.hand[0], q, Zone::Battlefield);
                }
            }
            _ => {}
        }
        let id = put(&mut g, &defs.hand[card], p, Zone::Hand);
        let o = g.object(id).unwrap();
        let main = phase < 2;
        let mut actions = vec![];
        if o.is_land() {
            if main {
                actions.push(LegalAction::PlayLand { land_id: id });
            }
        } else if main || o.has_static_ability_id(ironsmith_core::StaticAbilityId::Flash) {
            actions.push(cast(id));
        }
        actions.push(LegalAction::PassPriority);
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let mut m = Memory::new(seed as u64);
        m.profile = profile;
        let decision = priority(&g, &ctx, || 8, &mut m, &[]);
        let got = match decision {
            Some(LegalAction::PassPriority) | None => "-".to_string(),
            Some(_) if card == 11 => {
                let x = m
                    .intent
                    .as_ref()
                    .and_then(|(_, plan)| plan.announcement.x)
                    .unwrap_or(0);
                format!("X{x}")
            }
            Some(_) => "C".to_string(),
        };
        if got != f[6] {
            errors.push((line, got));
        }
        cases += 1;
    }
    assert_eq!(cases, 27648);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
