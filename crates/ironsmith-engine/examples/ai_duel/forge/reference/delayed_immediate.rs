// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    Subtype, cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
};

struct Cards {
    keyed: Vec<(u8, CardDefinition)>,
    narset: CardDefinition,
    reincarnation: CardDefinition,
    removal: [CardDefinition; 3],
    grist: CardDefinition,
    manticore: CardDefinition,
    mountain: CardDefinition,
}

const DRAW: &str = "Draw two cards.";

impl Cards {
    fn new() -> Self {
        let spell = |name: &str, cost: &str, kind: &str, text: &str| {
            compile(name, &format!("Mana cost: {cost}\nType: {kind}\n{text}"))
        };
        let pump = "{1}: This creature gets +1/+0 until end of turn.";
        Self {
            keyed: vec![
                (
                    b'd',
                    spell(
                        "Doublecast",
                        "{R}{R}",
                        "Sorcery",
                        "When you cast your next instant or sorcery spell this turn, copy that spell. You may choose new targets for the copy.",
                    ),
                ),
                (
                    b'h',
                    spell(
                        "Howl of the Horde",
                        "{2}{R}",
                        "Sorcery",
                        "When you cast your next instant or sorcery spell this turn, copy that spell. You may choose new targets for the copy.\nRaid — If you attacked this turn, when you cast your next instant or sorcery spell this turn, copy that spell an additional time. You may choose new targets for the copy.",
                    ),
                ),
                (
                    b'B',
                    spell(
                        "Bolt",
                        "{R}",
                        "Instant",
                        "Bolt deals 3 damage to any target.",
                    ),
                ),
                (b'S', spell("Study", "{1}{R}", "Sorcery", DRAW)),
                (b'X', spell("Epiphany", "{4}{R}", "Sorcery", DRAW)),
                (
                    b'R',
                    spell("Echo", "{1}{R}", "Instant", &format!("Rebound\n{DRAW}")),
                ),
                (b'K', creature("Bear", (2, 2)).mana_cost(mana(2)).build()),
                (
                    b'L',
                    compile(
                        "Ball Lightning",
                        &format!(
                            "Mana cost: {{R}}{{R}}{{R}}\nType: Creature — Elemental\nPower/Toughness: 6/1\nTrample\nHaste\nAt the beginning of the end step, sacrifice Ball Lightning.\n{pump}"
                        ),
                    ),
                ),
                (
                    b'F',
                    compile(
                        "Firebrand",
                        &format!(
                            "Mana cost: {{R}}{{R}}{{R}}\nType: Creature — Elemental\nPower/Toughness: 6/1\nTrample\nHaste\n{pump}"
                        ),
                    ),
                ),
                (
                    b'P',
                    spell(
                        "Probe",
                        "{1}{R}",
                        "Sorcery",
                        "At the beginning of the next end step, draw two cards.",
                    ),
                ),
                (
                    b'Q',
                    spell(
                        "Probe",
                        "{1}{R}",
                        "Sorcery",
                        "At the beginning of the next end step, Probe deals 3 damage to each opponent.",
                    ),
                ),
            ],
            narset: compile(
                "Narset Transcendent",
                "Mana cost: {2}{W}{U}\nType: Legendary Planeswalker — Narset\nLoyalty: 6\n−2: When you cast your next instant or sorcery spell from your hand this turn, it gains rebound.",
            ),
            reincarnation: spell(
                "Reincarnation",
                "{1}{G}{G}",
                "Instant",
                "Choose target creature. When that creature dies this turn, return a creature card from its owner's graveyard to the battlefield under the control of that creature's owner.",
            ),
            removal: [
                "Destroy target creature.",
                "Probe deals 3 damage to target creature.",
                "Probe deals 1 damage to target creature.",
            ]
            .map(|text| spell("Probe", "{1}", "Instant", text)),
            grist: compile(
                "Grist",
                "Mana cost: {1}{B}{G}\nType: Legendary Planeswalker — Grist\nLoyalty: 3\n−2: You may sacrifice a creature. When you do, destroy target creature or planeswalker.",
            ),
            manticore: compile(
                "Manticore",
                "Mana cost: {2}{R}{R}\nType: Creature — Manticore\nPower/Toughness: 4/3\nWhen Manticore enters, you may sacrifice another creature. When you do, Manticore deals damage equal to that creature's power to any target.",
            ),
            mountain: land("Mountain", Subtype::Mountain),
        }
    }

    fn card(&self, k: u8) -> &CardDefinition {
        let k = match k {
            b'C' => b'd',
            b'H' => b'h',
            k => k,
        };
        &self.keyed.iter().find(|(key, _)| *key == k).unwrap().1
    }
}

// Reference.fixture: a vanilla creature with mana value 3.
fn unit(g: &mut GameState, who: PlayerId, n: i32, defender: bool) -> ObjectId {
    let b = creature("Probe", (n, if defender { 1 } else { n })).mana_cost(mana(3));
    let card = if defender { b.defender() } else { b }.build();
    let id = g.create_object_from_definition(&card, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn units(g: &mut GameState, who: PlayerId, group: &str) -> Vec<ObjectId> {
    group
        .bytes()
        .filter(|&k| k != b'-')
        .map(|k| unit(g, who, (k - b'0') as i32, false))
        .collect()
}

fn game(cards: &Cards) -> (GameState, PlayerId, PlayerId) {
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 6;
    for who in [p, q] {
        for _ in 0..20 {
            g.create_object_from_definition(&cards.mountain, who, Zone::Library);
        }
    }
    (g, p, q)
}

fn lands(g: &mut GameState, cards: &Cards, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&cards.mountain, p, Zone::Battlefield);
    }
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize, attacker: ObjectId) {
    g.turn.active_player = if w == 0 { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 | 3 => (Phase::FirstMain, None),
        1 => (Phase::Ending, Some(Step::End)),
        _ => (Phase::Combat, Some(Step::DeclareAttackers)),
    };
    if w == 2 {
        let mut c = ironsmith::CombatState::default();
        c.attackers.push(ironsmith::AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(p),
        });
        g.combat = Some(c);
    }
}

fn memory(profile: &str, seed: &str) -> Memory {
    let mut m = Memory::new(seed.parse().unwrap());
    m.profile = java_profile(profile);
    m
}

fn spell_score(g: &GameState, p: PlayerId, id: ObjectId, m: &mut Memory) -> (i32, Plan) {
    let o = g.object(id).unwrap();
    let program = o.spell_effect.clone().unwrap();
    let instant = o.card_types.contains(&CardType::Instant);
    spell::program_score(g, p, id, &program, instant, None, m)
}

fn activation_score(g: &GameState, p: PlayerId, id: ObjectId, m: &mut Memory) -> i32 {
    let o = g.object(id).unwrap();
    let act = o
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some(act.clone()),
            _ => None,
        })
        .unwrap();
    spell::program_score(g, p, id, &act.effects, false, Some(&act), m).0
}

fn row(cards: &Cards, f: &[&str]) -> String {
    let (mut g, p, q) = game(cards);
    let num = |i: usize| f[i].parse::<usize>().unwrap();
    match f[0] {
        "S" => {
            let host =
                g.create_object_from_definition(cards.card(f[2].as_bytes()[0]), p, Zone::Hand);
            for k in f[3].bytes().filter(|&k| k != b'-') {
                g.create_object_from_definition(cards.card(k), p, Zone::Hand);
            }
            lands(&mut g, cards, p, num(4));
            let foe = unit(&mut g, q, 2, false);
            window(&mut g, p, q, num(5), foe);
            // Window 3: the opponent's Bolt at us is on the stack.
            if num(5) == 3 {
                let bolt = g.create_object_from_definition(cards.card(b'B'), q, Zone::Stack);
                let mut entry = StackEntry::new(bolt, q);
                entry.targets.push(Target::Player(p));
                g.stack.push(entry);
            }
            let mut m = memory(f[1], f[6]);
            usize::from(spell_score(&g, p, host, &mut m).0 > 0).to_string()
        }
        "N" => {
            let narset = g.create_object_from_definition(&cards.narset, p, Zone::Battlefield);
            set_loyalty(&mut g, narset, 6);
            lands(&mut g, cards, p, num(3));
            for k in f[2].bytes().filter(|&k| k != b'-') {
                g.create_object_from_definition(cards.card(k), p, Zone::Hand);
            }
            let foe = unit(&mut g, q, 2, false);
            window(&mut g, p, q, num(4), foe);
            let mut m = memory(f[1], f[5]);
            usize::from(activation_score(&g, p, narset, &mut m) > 0).to_string()
        }
        "R" => {
            let own: Vec<_> = f[2]
                .bytes()
                .filter(|&k| k != b'-')
                .map(|k| unit(&mut g, p, (k - b'0') as i32, k == b'0'))
                .collect();
            unit(&mut g, q, 2, false);
            g.turn.active_player = q;
            g.turn.phase = Phase::FirstMain;
            let reinc = g.create_object_from_definition(&cards.reincarnation, p, Zone::Hand);
            let (threat, victim) = (num(3), num(4));
            if threat > 0 && victim < own.len() {
                let id =
                    g.create_object_from_definition(&cards.removal[threat - 1], q, Zone::Stack);
                let mut entry = StackEntry::new(id, q);
                entry.targets.push(Target::Object(own[victim]));
                g.stack.push(entry);
            }
            let mut m = memory(f[1], "7");
            let (score, plan) = spell_score(&g, p, reinc, &mut m);
            let target = match plan.announcement.targets.as_deref() {
                Some([Target::Object(t)]) if score > 0 => {
                    own.iter().position(|x| x == t).map_or(-2, |i| i as i32)
                }
                _ if score > 0 => -2,
                _ => -1,
            };
            target.to_string()
        }
        "G" => {
            let host =
                g.create_object_from_definition(cards.card(f[2].as_bytes()[0]), p, Zone::Hand);
            lands(&mut g, cards, p, 2);
            g.players[q.index()].life = num(4) as i32;
            let foe = unit(&mut g, q, 2, false);
            window(&mut g, p, q, num(3), foe);
            let mut m = memory(f[1], f[5]);
            usize::from(spell_score(&g, p, host, &mut m).0 > 0).to_string()
        }
        "W" => {
            let grist = g.create_object_from_definition(&cards.grist, p, Zone::Battlefield);
            set_loyalty(&mut g, grist, 3);
            units(&mut g, p, f[2]);
            units(&mut g, q, f[3]);
            let mut m = memory(f[1], f[4]);
            usize::from(activation_score(&g, p, grist, &mut m) > 0).to_string()
        }
        "I" => {
            let host = g.create_object_from_definition(&cards.manticore, p, Zone::Battlefield);
            g.remove_summoning_sickness(host);
            let mut own = vec![host];
            own.extend(units(&mut g, p, f[2]));
            units(&mut g, q, f[3]);
            g.players[q.index()].life = num(4) as i32;
            let effects = g
                .object(host)
                .unwrap()
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.stack.push(StackEntry::ability(host, p, effects));
            let mut ai = ForgeController::new(7);
            ai.set_seat(p, java_profile(f[1]), &[]);
            resolve_stack_entry_with(&mut g, &mut ai)
                .unwrap()
                .expect_complete();
            let gone: Vec<_> = own
                .iter()
                .enumerate()
                .filter(|(_, id)| !g.battlefield.contains(id))
                .map(|(i, _)| i)
                .collect();
            match gone.as_slice() {
                [] => "-1".into(),
                [i] => i.to_string(),
                _ => "many".into(),
            }
        }
        _ => unreachable!("{}", f[0]),
    }
}

fn expected(f: &[&str]) -> String {
    match f[0] {
        // I: the trigger decision, then the sacrifice choice.
        "I" if f[5] == "0" => "-1".into(),
        "I" => f[6].into(),
        _ => f[f.len() - 1].into(),
    }
}

#[test]
fn java_delayed_and_immediate_triggers() {
    let cards = Cards::new();
    let mut cases = 0;
    let mut errors = vec![];
    let mut order = None;
    for line in include_str!("delayed_immediate.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        cases += 1;
        if f[0] == "O" {
            let (g, p, actions) = order.get_or_insert_with(|| {
                let (mut g, p, _) = game(&cards);
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                let mut actions: Vec<_> = b"dhBSKLX"
                    .iter()
                    .map(|&k| cast(g.create_object_from_definition(cards.card(k), p, Zone::Hand)))
                    .collect();
                for k in [b'L', b'F'] {
                    let id = g.create_object_from_definition(cards.card(k), p, Zone::Battlefield);
                    let index = g
                        .object(id)
                        .unwrap()
                        .abilities
                        .iter()
                        .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .unwrap();
                    actions.push(LegalAction::ActivateAbility {
                        source: id,
                        ability_index: index,
                    });
                }
                (g, p, actions)
            });
            let (input, want) = line[2..].split_once(" = ").unwrap();
            let parse = |s: &str| {
                s.split_whitespace()
                    .map(|i| &actions[i.parse::<usize>().unwrap()])
                    .collect::<Vec<_>>()
            };
            let mut offered = parse(input);
            ordering::sort(g, *p, &mut offered, Profile::Default);
            if offered != parse(want) {
                let got: Vec<_> = offered
                    .iter()
                    .map(|a| actions.iter().position(|b| b == *a).unwrap())
                    .collect();
                errors.push(format!("{line} got {got:?}"));
            }
            continue;
        }
        let got = row(&cards, &f);
        if got != expected(&f) {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 6824);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
