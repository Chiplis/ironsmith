// SPDX-License-Identifier: GPL-3.0-or-later
//! BlightAi rows recorded by BlightReference: T rows target an opponent
//! that blights, C rows choose the blighting player's creature.
use super::*;
use ironsmith::{
    cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
    object::CounterType,
};

struct Cards {
    probes: Vec<(char, CardDefinition)>,
    hosts: std::cell::RefCell<std::collections::HashMap<String, CardDefinition>>,
}

impl Cards {
    fn new() -> Self {
        let probes = "1234KUABC"
            .chars()
            .map(|k| {
                let (pt, extra) = match k {
                    '1'..='4' => (format!("{k}/{k}"), ""),
                    'K' => (
                        "1/1".into(),
                        "\nThis creature can't have counters put on it.",
                    ),
                    'A' => ("3/3".into(), "\nUndying"),
                    'B' => ("2/2".into(), "\nUndying"),
                    _ => ("1/1".into(), "\nUndying"),
                };
                let name = format!("Probe {k}");
                let text = format!(
                    "Mana cost: {{3}}\nType: Creature — Beast\nPower/Toughness: {pt}{extra}"
                );
                (k, compile(&name, &text))
            })
            .collect();
        Self {
            probes,
            hosts: Default::default(),
        }
    }

    fn host(&self, text: String) -> CardDefinition {
        self.hosts
            .borrow_mut()
            .entry(text.clone())
            .or_insert_with(|| compile("Probe Host", &text))
            .clone()
    }

    // The +1/+1 counters BlightReference puts on B and C.
    fn board(&self, g: &mut GameState, who: PlayerId, group: &str) -> Vec<ObjectId> {
        group
            .chars()
            .filter(|&k| k != '-')
            .map(|k| {
                let def = &self.probes.iter().find(|(c, _)| *c == k).unwrap().1;
                let id = g.create_object_from_definition(def, who, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                match k {
                    'B' => {
                        g.add_counters(id, CounterType::PlusOnePlusOne, 1);
                    }
                    'C' => {
                        g.add_counters(id, CounterType::PlusOnePlusOne, 2);
                    }
                    _ => (),
                }
                id
            })
            .collect()
    }
}

fn game(seats: usize) -> (GameState, Vec<PlayerId>) {
    let names = ["A", "B", "C"][..seats]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut g = GameState::new(names, 20);
    let players: Vec<_> = (0..seats as u8).map(PlayerId::from_index).collect();
    g.turn.active_player = players[0];
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 7;
    (g, players)
}

fn label(players: &[PlayerId], answer: &[Target]) -> &'static str {
    match answer {
        [] => "-",
        [Target::Player(x)] if *x == players[1] => "q",
        [Target::Player(x)] if players.get(2) == Some(x) => "r",
        _ => "?",
    }
}

fn target_row(cards: &Cards, f: &[&str]) -> &'static str {
    let seats: usize = f[2].parse().unwrap();
    let amount: usize = f[5].parse().unwrap();
    let trigger = f[6] == "Trigger";
    let (mut g, players) = game(seats);
    let p = players[0];
    cards.board(&mut g, players[1], f[3]);
    if seats == 3 {
        cards.board(&mut g, players[2], f[4]);
    }
    let text = if trigger {
        format!("When this creature enters, target opponent blights {amount}.")
    } else {
        format!("{{1}}: Target opponent blights {amount}.")
    };
    let host = cards.host(format!(
        "Mana cost: {{3}}\nType: Creature — Beast\nPower/Toughness: 0/4\n{text}"
    ));
    let host = g.create_object_from_definition(&host, p, Zone::Battlefield);
    g.remove_summoning_sickness(host);
    g.update_cant_effects();
    let mut ai = ForgeController::new(7);
    ai.set_seat(p, java_profile(f[1]), &[]);
    let (index, program) = g
        .object(host)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(act) if !trigger && !a.is_mana_ability() => {
                Some((i, act.effects.clone()))
            }
            _ => None,
        })
        .unwrap();
    if !trigger {
        let action = LegalAction::ActivateAbility {
            source: host,
            ability_index: index,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        if ai.decide_priority(&g, &ctx) != action {
            return "-";
        }
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        &program,
        p,
        Some(host),
        None,
    );
    let [req] = reqs.as_slice() else {
        panic!("one requirement")
    };
    let mut requirement = TargetRequirementContext::single("", req.legal_targets.clone());
    requirement.min_targets = req.min_targets;
    let prompt = TargetsContext::new(p, host, "", vec![requirement]);
    label(&players, &ai.decide_targets(&g, &prompt))
}

// Every player answers with the Forge prompt handlers.
struct Rec {
    m: Memory,
}

impl DecisionMaker for Rec {
    fn answers_player_choices(&self) -> bool {
        true
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        choices::objects(g, c, &mut self.m)
            .or_else(|| fallback::objects(g, c))
            .unwrap_or_default()
    }
}

fn choice_row(cards: &Cards, f: &[&str]) -> String {
    let opp = f[2] == "Opp";
    let group = f[3];
    let amount: usize = f[4].parse().unwrap();
    let (mut g, players) = game(2);
    let (p, q) = (players[0], players[1]);
    let blighter = if opp { q } else { p };
    let mine = cards.board(&mut g, blighter, group);
    let text = if opp {
        format!("Target opponent blights {amount}.")
    } else {
        format!("Blight {amount}.")
    };
    let spell = cards.host(format!("Mana cost: {{1}}\nType: Sorcery\n{text}"));
    g.update_cant_effects();
    let id = g.create_object_from_definition(&spell, p, Zone::Stack);
    let targets = if opp { vec![Target::Player(q)] } else { vec![] };
    g.stack.push(StackEntry::new(id, p).with_targets(targets));
    let mut m = Memory::new(7);
    m.profile = java_profile(f[1]);
    let mut rec = Rec { m };
    resolve_stack_entry_with(&mut g, &mut rec)
        .unwrap()
        .expect_complete();
    let hit: Vec<_> = mine
        .iter()
        .zip(group.chars())
        .filter(|(id, _)| g.counter_count(**id, CounterType::MinusOneMinusOne) > 0)
        .map(|(_, k)| k)
        .collect();
    match hit.as_slice() {
        [] => "-".into(),
        [k] => k.to_string(),
        _ => "?".into(),
    }
}

#[test]
fn java_blight_targets_and_choices() {
    let cards = Cards::new();
    let mut errors = vec![];
    let (mut targets, mut picks) = (0, 0);
    for line in include_str!("blight.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (got, want) = if f[0] == "T" {
            targets += 1;
            (target_row(&cards, &f).to_string(), f[7])
        } else {
            assert_eq!(f[0], "C");
            picks += 1;
            (choice_row(&cards, &f), f[5])
        };
        if got != want {
            errors.push(format!("{line} => {got}"));
        }
    }
    assert_eq!((targets, picks), (4 * (36 + 324), 4 * 378));
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(40)].join("\n")
    );
}
