// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{cards::CardDefinition, object::ObjectKind};

const PUMP: &str = "Probe gets +1/+0 until end of turn.";
const COSTS: [&str; 10] = [
    "Pay 1 life",
    "Pay 3 life",
    "Pay 5 life",
    "Sacrifice another creature",
    "Sacrifice Probe",
    "Remove a +1/+1 counter from Probe",
    "Discard a card",
    "Tap another untapped creature you control",
    "Put a -1/-1 counter on Probe",
    "{1}",
];

struct Pieces {
    token: CardDefinition,
    two: CardDefinition,
    three: CardDefinition,
    five: CardDefinition,
    six: CardDefinition,
    eight: CardDefinition,
    forest: CardDefinition,
}

impl Pieces {
    fn new() -> Self {
        let unit = |name: &str, n: i32| creature(name, (n, n)).mana_cost(mana(n as u32)).build();
        Self {
            token: creature("Soldier", (1, 1)).build(),
            two: unit("Threat2", 2),
            three: creature("Threat3", (3, 3))
                .mana_cost(mana(3))
                .haste()
                .build(),
            five: unit("Threat5", 5),
            six: unit("Threat6", 6),
            eight: unit("Giant", 8),
            forest: land("Forest", ironsmith::Subtype::Forest),
        }
    }
    fn place(&self, g: &mut GameState, p: PlayerId, group: &str, zone: Zone) {
        for k in group.chars().filter(|&k| k != '-') {
            let def = match k {
                'T' => &self.token,
                '2' => &self.two,
                '3' => &self.three,
                '5' => &self.five,
                '8' => &self.eight,
                'L' => &self.forest,
                _ => panic!("unknown piece {k}"),
            };
            let id = g.create_object_from_definition(def, p, zone);
            if k == 'T' {
                g.object_mut(id).unwrap().kind = ObjectKind::Token;
            }
            if zone == Zone::Battlefield {
                g.remove_summoning_sickness(id);
            }
        }
    }
}

// The Java phases: own main 1, opposing end step, opposing declare
// blockers with an unblocked 6/6, own end step.
fn phase(g: &mut GameState, p: PlayerId, q: PlayerId, n: usize, pieces: &Pieces) {
    g.turn.turn_number = 7;
    g.turn.active_player = if matches!(n, 1 | 2) { q } else { p };
    (g.turn.phase, g.turn.step) = match n {
        0 => (Phase::FirstMain, None),
        2 => (Phase::Combat, Some(Step::DeclareBlockers)),
        _ => (Phase::Ending, Some(Step::End)),
    };
    if n == 2 {
        let attacker = g.create_object_from_definition(&pieces.six, q, Zone::Battlefield);
        g.remove_summoning_sickness(attacker);
        let mut c = ironsmith::CombatState::default();
        c.attackers.push(ironsmith::AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(p),
        });
        g.combat = Some(c);
    }
}

fn board(profile: Profile, f: &[&str], pieces: &Pieces) -> (GameState, PlayerId, PlayerId, Memory) {
    let (mut g, p, q, _) = setup_profile(profile);
    let [life, others, hand, lands, step] = [f[0], f[1], f[2], f[3], f[4]];
    pieces.place(&mut g, p, others, Zone::Battlefield);
    pieces.place(&mut g, p, hand, Zone::Hand);
    pieces.place(
        &mut g,
        p,
        &"L".repeat(lands.parse().unwrap()),
        Zone::Battlefield,
    );
    g.players[p.index()].life = life.parse().unwrap();
    phase(&mut g, p, q, step.parse().unwrap(), pieces);
    let mut m = Memory::new(7);
    m.profile = profile;
    (g, p, q, m)
}

fn activated(g: &GameState, id: ObjectId) -> ironsmith::ability::ActivatedAbility {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.clone()),
            _ => None,
        })
        .unwrap()
}

fn report(errors: &[(String, String)], cases: usize, expected: usize) {
    assert_eq!(cases, expected);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}

// One comparison per profile, so the test harness runs them in parallel.
fn will_pay_costs(mode: &str) {
    let pieces = Pieces::new();
    let hosts: Vec<[CardDefinition; 2]> = COSTS
        .iter()
        .map(|cost| {
            [(0, 0), (2, 2)].map(|(a, b)| {
                compile(
                    "Probe",
                    &format!(
                        "Mana cost: {{2}}\nType: Creature — Probe\nPower/Toughness: {a}/{b}\n{cost}: {PUMP}"
                    ),
                )
            })
        })
        .collect();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("cost_gates.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "C" || f[1] != mode {
            continue;
        }
        let body = f[2];
        let (base, p, _, m) = board(java_profile(mode), &f[3..8], &pieces);
        let mut got = String::new();
        for (i, host) in hosts.iter().enumerate() {
            // Each cost has its own source, as in Java.
            let mut g = base.clone();
            let id = g.create_object_from_definition(
                &host[usize::from(body != "c")],
                p,
                Zone::Battlefield,
            );
            g.remove_summoning_sickness(id);
            let counters = match body {
                "c" => 1,
                "C" => 2,
                _ => 0,
            };
            if counters > 0 {
                g.add_counters(id, ironsmith::object::CounterType::PlusOnePlusOne, counters);
            }
            let act = activated(&g, id);
            let parts = costs::components(act.mana_cost.costs());
            let ok = match i {
                7 => costs::tap_type_ok(&g, p, id, &parts),
                8 => costs::m1m1_ok(&parts),
                // IronSmith does not compile damage to its controller as an
                // activation cost. The amount is checked directly.
                9 => costs::damage_ok(&g, p, 2, 4),
                _ => costs::acceptable(&g, p, id, &parts, &m),
            };
            got.push_str(if ok { " 1" } else { " 0" });
        }
        let expected: String = f[8..].iter().map(|x| format!(" {x}")).collect();
        if got != expected {
            errors.push((line.to_string(), got));
        }
        cases += 1;
    }
    report(&errors, cases, 3456);
}

#[test]
fn java_will_pay_costs_default() {
    will_pay_costs("Default");
}

#[test]
fn java_will_pay_costs_cautious() {
    will_pay_costs("Cautious");
}

#[test]
fn java_will_pay_costs_reckless() {
    will_pay_costs("Reckless");
}

#[test]
fn java_will_pay_costs_experimental() {
    will_pay_costs("Experimental");
}

#[test]
fn java_will_pay_unless_costs() {
    let pieces = Pieces::new();
    let offer = |cost: &str| {
        compile(
            "Source",
            &format!(
                "Mana cost: {{1}}\nType: Artifact\n{{T}}: Each opponent gains 3 life unless that player {cost}."
            ),
        )
    };
    let sources = [
        offer("pays {1}"),
        offer("pays {3}"),
        offer("pays 2 life"),
        offer("sacrifices a creature"),
        offer("discards a card"),
    ];
    // Any player may pay this one.
    let shared = compile(
        "Source",
        "Mana cost: {1}\nType: Artifact\n{T}: You gain 3 life unless any player pays {1}.",
    );
    let shared = activated_effects(&shared);
    assert!(
        matches!(costs_offer(&shared).0, ironsmith::PlayerFilter::Any),
        "an offer to any player"
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("cost_gates.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "U" {
            continue;
        }
        let profile = java_profile(f[1]);
        let [mine, several, k] = [2, 3, 4].map(|i| f[i].parse::<usize>().unwrap());
        let (mut g, p, q, m) = board(profile, &f[5..10], &pieces);
        let owner = if mine == 1 { p } else { q };
        let source = g.create_object_from_definition(&sources[k], owner, Zone::Battlefield);
        let program = activated(&g, source).effects;
        let (_, parts) = costs_offer(&program);
        let parts = parts.iter().map(costs::effect_part).collect::<Vec<_>>();
        let parts = if parts.is_empty() {
            let unless = costs::offers(g.object(source).unwrap());
            costs::parts(&unless[0].cost).unwrap()
        } else {
            parts
        };
        let will = costs::will_pay_unless(&g, p, source, mine == 1, several == 1, &parts, &m);
        let pay = will && costs::affordable(&g, p, source, &parts);
        let mut got = format!("{} {}", usize::from(will), usize::from(pay));
        // The prompt IronSmith shows for an opposing offer to this player.
        if mine == 0 && several == 0 {
            let unless = costs::offers(g.object(source).unwrap());
            let prompt = match unless.first() {
                Some(u) => format!("{} to prevent effect?", u.cost.display()),
                // An unless action (unless_action.rs) names no cost.
                None => "Perform alternative action to prevent effect?".to_string(),
            };
            let answer = costs::unless(&g, &BooleanContext::new(p, Some(source), prompt), &m);
            if answer != Some(pay) {
                got.push_str(&format!(" prompt {answer:?}"));
            }
        }
        if got != format!("{} {}", f[10], f[11]) {
            errors.push((line.to_string(), got));
        }
        cases += 1;
    }
    report(&errors, cases, 12960);
}

fn activated_effects(def: &CardDefinition) -> ironsmith::resolution::ResolutionProgram {
    def.abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some(act.effects.clone()),
            _ => None,
        })
        .unwrap()
}

// The payer of an unless offer and, for an unless action, the alternative
// instructions. An unless payment keeps its parts in the total cost.
fn costs_offer(
    program: &ironsmith::resolution::ResolutionProgram,
) -> (ironsmith::PlayerFilter, Vec<ironsmith::Effect>) {
    fn walk(e: &ironsmith::Effect) -> Option<(ironsmith::PlayerFilter, Vec<ironsmith::Effect>)> {
        let e = cards::instruction(e);
        if let Some(u) = e.downcast_ref::<ironsmith::effects::UnlessPaysEffect>() {
            return Some((u.player.clone(), vec![]));
        }
        if let Some(u) = e.downcast_ref::<ironsmith::effects::UnlessActionEffect>() {
            return Some((u.player.clone(), u.alternative.clone()));
        }
        let each = e.downcast_ref::<ironsmith::effects::ForPlayersEffect>()?;
        each.effects.iter().find_map(walk)
    }
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(walk)
        .unwrap()
}

#[test]
fn java_repeat_logic_reuse_and_fallback() {
    let pieces = Pieces::new();
    let reuse = [
        "{T}: Probe gets +1/+0 until end of turn.",
        "{1}: Probe gets +1/+0 until end of turn.",
        "{T}, Pay 1 life: Probe gets +1/+0 until end of turn.",
        "Sacrifice Probe: Probe gets +1/+0 until end of turn.",
        "Remove a +1/+1 counter from Probe: Probe gets +1/+0 until end of turn.",
    ]
    .map(|text| {
        compile(
            "Probe",
            &format!("Mana cost: {{2}}\nType: Creature — Probe\nPower/Toughness: 2/2\n{text}"),
        )
    });
    let walkers = ["+1", "−1"].map(|cost| {
        compile(
            "Walker",
            &format!("Mana cost: {{3}}\nType: Planeswalker — Walker\nLoyalty: 3\n{cost}: You gain 1 life."),
        )
    });
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("cost_gates.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<u64>().unwrap();
        let got = match f[0] {
            "G" => {
                let mut m = Memory::new(n(2));
                let play = costs::repeat(&mut m, n(1) as usize);
                format!("{} {}", usize::from(play), m.roll(100))
            }
            "A" => {
                let (mut g, p, q, _) = setup();
                phase(&mut g, p, q, n(2) as usize, &pieces);
                pieces.place(&mut g, p, &"3".repeat(n(1) as usize), Zone::Hand);
                let play = costs::logic(&g, p, n(3) as usize, true, false);
                format!("{} {}", usize::from(play), Memory::new(7).roll(100))
            }
            "R" => {
                let (mut g, p, q, _) = setup();
                g.turn.active_player = if matches!(n(2), 2 | 4) { q } else { p };
                (g.turn.phase, g.turn.step) = match n(2) {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::NextMain, None),
                    4 => (Phase::Combat, Some(Step::DeclareAttackers)),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                let k = n(1) as usize;
                let def = if k < 5 { &reuse[k] } else { &walkers[k - 5] };
                let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                if k < 5 {
                    g.add_counters(id, ironsmith::object::CounterType::PlusOnePlusOne, 1);
                }
                usize::from(costs::reusable(&g, p, id, &activated(&g, id))).to_string()
            }
            "T" => {
                let (g, p, q, _) = setup();
                let legal = match f[1] {
                    "Player" => vec![p, q],
                    "You" => vec![p],
                    _ => vec![q],
                };
                let chosen = costs::mandatory_player(&g, p, &legal);
                format!("1 {}", chosen.map_or(-1, |x| x.index() as i64))
            }
            _ => continue,
        };
        let expected = f[f.len() - got.split(' ').count()..].join(" ");
        if got != expected {
            errors.push((line.to_string(), got));
        }
        cases += 1;
    }
    report(&errors, cases, 80 + 24 + 35 + 4);
}

// The additional costs of a spell share the activation checks. The life
// rows of the comparison give the threshold for five life.
#[test]
fn spell_additional_costs_use_the_same_checks() {
    let spell = compile(
        "Wither",
        "Mana cost: {B}\nType: Instant\nAs an additional cost to cast this spell, pay 5 life.\nTarget creature gets -2/-2 until end of turn.",
    );
    for (life, expected) in [(8, false), (9, true), (20, true)] {
        let (mut g, p, _, _) = setup();
        g.players[p.index()].life = life;
        let id = g.create_object_from_definition(&spell, p, Zone::Hand);
        let o = g.object(id).unwrap();
        let program = o.spell_effect.as_deref().unwrap();
        assert_eq!(
            costs::spell(&g, p, id, o, program, &Memory::new(7)),
            expected,
            "life {life}"
        );
    }
}
