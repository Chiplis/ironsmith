// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_state::StackEntry;
use ironsmith::object::ObjectKind;

const OUTLETS: [(&str, &str); 4] = [
    (
        "Nantuko Husk",
        "Mana cost: {2}{B}\nType: Creature — Zombie Insect\nPower/Toughness: 2/2\nSacrifice a creature: Nantuko Husk gets +2/+2 until end of turn.",
    ),
    (
        "Falkenrath Aristocrat",
        "Mana cost: {2}{B}{R}\nType: Creature — Vampire Noble\nPower/Toughness: 4/1\nFlying, haste\nSacrifice a creature: Falkenrath Aristocrat gains indestructible until end of turn. If the sacrificed creature was a Human, put a +1/+1 counter on Falkenrath Aristocrat.",
    ),
    (
        "Carrion Feeder",
        "Mana cost: {B}\nType: Creature — Zombie\nPower/Toughness: 1/1\nCarrion Feeder can't block.\nSacrifice a creature: Put a +1/+1 counter on Carrion Feeder.",
    ),
    (
        "Thallid Omnivore",
        "Mana cost: {3}{B}\nType: Creature — Fungus\nPower/Toughness: 3/3\n{1}, Sacrifice another creature: Thallid Omnivore gets +2/+2 until end of turn. If a Saproling was sacrificed this way, you gain 2 life.",
    ),
];

#[test]
fn java_aristocrat_sacrifice_outlets() {
    let outlets = OUTLETS.map(|(name, text)| compile(name, text));
    let burn = compile(
        "Fire",
        "Mana cost: {R}\nType: Instant\nFire deals 3 damage to target creature.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let human = creature("Human Token", (1, 1))
        .subtypes(vec![ironsmith::Subtype::Human])
        .build();
    let body = |n: i32| creature("Probe", (n, n)).mana_cost(mana(3)).build();
    let mut count = 0;
    let mut errors = vec![];
    let wall = creature("Wall Probe", (0, 1)).mana_cost(mana(3)).build();
    let saproling = creature("Saproling Token", (1, 1))
        .subtypes(vec![ironsmith::Subtype::Saproling])
        .build();
    let mut sacs = 0;
    for line in include_str!("aristocrat.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] == "Sac" {
            sacs += 1;
            let n = |i: usize| f[i].parse::<usize>().unwrap();
            let (outlet, humans, walls, big, sap) = (n(1), n(2), n(3), n(4), n(5));
            let (mut g, p, _, _) = setup();
            g.turn.turn_number = 7;
            g.turn.active_player = p;
            (g.turn.phase, g.turn.step) = (Phase::FirstMain, None);
            let id = g.create_object_from_definition(&outlets[outlet], p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            for _ in 0..2 {
                g.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
            let mut others = vec![];
            let groups = [
                (&human, humans, true),
                (&wall, walls, false),
                (&body(2), big, false),
                (&saproling, sap, true),
            ];
            for (def, count, token) in groups {
                for _ in 0..count {
                    let t = g.create_object_from_definition(def, p, Zone::Battlefield);
                    if token {
                        g.object_mut(t).unwrap().kind = ObjectKind::Token;
                    }
                    g.remove_summoning_sickness(t);
                    others.push(t);
                }
            }
            let act = g
                .current_abilities(id)
                .unwrap()
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(act) => Some(act.clone()),
                    _ => None,
                })
                .expect("compiled sacrifice outlet");
            let mut plan = spell::Plan::default();
            let mut memory = Memory::new(0);
            aristocrat::activate(&g, p, id, &act, &mut plan, &mut memory)
                .expect("recognized sacrifice outlet");
            let got = plan
                .sacrifice
                .and_then(|s| others.iter().position(|&o| o == s))
                .map_or(-1, |i| i as i64);
            if got != f[6].parse::<i64>().unwrap() {
                errors.push(line);
            }
            continue;
        }
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (outlet, window, cfg, vs, life, lands, fodder, seed) =
            (n(1), n(2), n(3), n(4), n(5), n(6), n(7), n(8));
        let victim = vs >= 2;
        let stack = [0, 2, 0, 1, 2][vs];
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if window < 2 { p } else { q };
        (g.turn.phase, g.turn.step) = if window == 0 || window == 3 {
            (Phase::FirstMain, None)
        } else {
            (Phase::Combat, Some(Step::DeclareBlockers))
        };
        g.players[q.index()].life = life as i32;
        let id = g.create_object_from_definition(&outlets[outlet], p, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        for _ in 0..2 {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for _ in 0..fodder {
            let t = g.create_object_from_definition(&human, p, Zone::Battlefield);
            g.object_mut(t).unwrap().kind = ObjectKind::Token;
            g.remove_summoning_sickness(t);
        }
        let ally = victim.then(|| {
            let a = g.create_object_from_definition(&body(2), p, Zone::Battlefield);
            g.remove_summoning_sickness(a);
            a
        });
        for _ in 0..lands {
            g.create_object_from_definition(&forest, q, Zone::Battlefield);
        }
        let foe = (window == 1 && cfg > 0 || window == 2).then(|| {
            let size = if window == 1 {
                cfg * 2
            } else if cfg == 2 {
                4
            } else {
                2
            };
            let e = g.create_object_from_definition(&body(size as i32), q, Zone::Battlefield);
            g.remove_summoning_sickness(e);
            e
        });
        let brute = (victim && (window == 1 || window == 2)).then(|| {
            let e = g.create_object_from_definition(&body(3), q, Zone::Battlefield);
            g.remove_summoning_sickness(e);
            e
        });
        let mut combat = ironsmith::CombatState::default();
        let mut fight = |attacker: ObjectId, defender: PlayerId, blocker: Option<ObjectId>| {
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(defender),
            });
            if let Some(b) = blocker {
                combat.blockers.insert(attacker, vec![b]);
                combat.blocked_attackers.insert(attacker);
            }
        };
        if window == 1 {
            fight(id, q, foe);
            if let Some(b) = brute {
                fight(ally.unwrap(), q, Some(b));
            }
        } else if window == 2 {
            fight(foe.unwrap(), p, (cfg > 0).then_some(id));
            if let Some(b) = brute {
                fight(b, p, ally);
            }
        }
        if window == 1 || window == 2 {
            g.combat = Some(combat);
        }
        if stack > 0 {
            let spell = g.create_object_from_definition(&burn, q, Zone::Stack);
            let mut entry = StackEntry::new(spell, q);
            let target = if stack == 1 { ally.unwrap() } else { id };
            entry.targets.push(Target::Object(target));
            g.stack.push(entry);
        }
        let ability_index = g
            .current_abilities(id)
            .unwrap()
            .iter()
            .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .expect("compiled sacrifice outlet");
        let action = LegalAction::ActivateAbility {
            source: id,
            ability_index,
        };
        let mut ai = ForgeController::new(seed as u64);
        ai.set_seat(p, java_profile(f[0]), &[]);
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let got = usize::from(ai.decide_priority(&g, &ctx) == action);
        if got != n(9) {
            errors.push(line);
        }
    }
    assert_eq!((count, sacs), (13532, 92));
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}
