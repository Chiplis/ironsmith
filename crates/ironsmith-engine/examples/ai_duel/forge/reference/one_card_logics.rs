// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::cards::CardDefinition;
use std::collections::HashMap;

const GORYO: &str = "Mana cost: {1}{B}\nType: Instant — Arcane\nReturn target legendary creature card from your graveyard to the battlefield. That creature gains haste. Exile it at the beginning of the next end step.";
const CAPSIZE: &str = "Mana cost: {1}{U}{U}\nType: Instant\nBuyback {3}\nReturn target permanent to its owner's hand.";
const DEPLOYMENT: &str = "Mana cost: {3}{W}\nType: Instant\nCast this spell only during combat.\nYou may put a nonwhite creature card from your hand onto the battlefield. At the beginning of the next end step, return that creature to your hand. (Return it only if it's on the battlefield.)";
const URZA: &str = "Mana cost: {2}{U}{U}\nType: Legendary Creature — Human Artificer\nPower/Toughness: 1/4\nWhen Urza, Lord High Artificer enters, create a 0/0 colorless Construct artifact creature token with \"This creature gets +1/+1 for each artifact you control.\"\nTap an untapped artifact you control: Add {U}.\n{5}: Shuffle your library, then exile the top card. Until end of turn, you may play that card without paying its mana cost.";
const DESIRE: &str = "Mana cost: {4}{U}{U}\nType: Sorcery\nShuffle your library. Then exile the top card of your library. Until end of turn, you may play that card without paying its mana cost.\nStorm (When you cast this spell, copy it for each spell cast before it this turn.)";
const HAZORET: &str = "Mana cost: {4}{R}{R}\nType: Sorcery\nShuffle your library, then exile the top four cards. You may cast any number of spells with mana value 5 or less from among them without paying their mana costs. Lands you control don't untap during your next untap step.";
const MAGUS: &str = "Mana cost: {4}{U}{U}\nType: Creature — Human Wizard\nPower/Toughness: 4/5\n{U}, {T}, Sacrifice Magus of the Mind: Shuffle your library, then exile the top X cards, where X is one plus the number of spells cast this turn. Until end of turn, you may play lands and cast spells from among cards exiled this way without paying their mana costs.";
const MARAUDER: &str = "Mana cost: {3}{B}\nType: Creature — Aetherborn Rogue\nPower/Toughness: 2/2\nFlying, lifelink\nWhen Aetherborn Marauder enters, move any number of +1/+1 counters from other permanents you control onto Aetherborn Marauder.";

struct Cards(HashMap<u8, CardDefinition>);

impl Cards {
    fn new() -> Self {
        let mut m = HashMap::new();
        for (k, name) in [
            (b'S', "Swamp"),
            (b'I', "Island"),
            (b'P', "Plains"),
            (b'R', "Mountain"),
        ] {
            m.insert(k, compile(name, &format!("Type: Basic Land — {name}")));
        }
        m.insert(
            b'L',
            compile(
                "ProbeL",
                "Mana cost: {5}\nType: Legendary Creature — Spirit\nPower/Toughness: 5/5",
            ),
        );
        m.insert(
            b'N',
            compile(
                "ProbeN",
                "Mana cost: {4}\nType: Creature — Spirit\nPower/Toughness: 4/4",
            ),
        );
        m.insert(
            b'W',
            compile(
                "ProbeW",
                "Mana cost: {1}{W}\nType: Creature — Soldier\nPower/Toughness: 2/2",
            ),
        );
        m.insert(b'A', compile("ProbeA", "Mana cost: {2}\nType: Artifact"));
        for n in 1..=6u8 {
            m.insert(
                b'0' + n,
                creature(&format!("Probe{n}"), (n as i32, n as i32))
                    .mana_cost(mana(n as _))
                    .build(),
            );
        }
        Self(m)
    }
    fn add(&self, g: &mut GameState, owner: PlayerId, keys: &str, zone: Zone) -> Vec<ObjectId> {
        keys.bytes()
            .filter(|&k| k != b'-')
            .map(|k| {
                let id = g.create_object_from_definition(&self.0[&k], owner, zone);
                if zone == Zone::Battlefield {
                    g.remove_summoning_sickness(id);
                }
                id
            })
            .collect()
    }
}

// The Java windows: 0..5 are our first main phase, beginning of combat,
// declare attackers, declare blockers, second main phase and end step.
fn window(g: &mut GameState, active: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = active;
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 => (Phase::Combat, Some(Step::BeginCombat)),
        2 => (Phase::Combat, Some(Step::DeclareAttackers)),
        3 => (Phase::Combat, Some(Step::DeclareBlockers)),
        4 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn attack(g: &mut GameState, units: &[ObjectId], defender: PlayerId) {
    let mut c = ironsmith::CombatState::default();
    for &creature in units {
        c.attackers.push(ironsmith::AttackerInfo {
            creature,
            target: AttackTarget::Player(defender),
        });
    }
    g.combat = Some(c);
}

fn decide(g: &GameState, p: PlayerId, profile: Profile, seed: u64, action: &LegalAction) -> bool {
    let mut ai = ForgeController::new(seed);
    ai.set_seat(p, profile, &[]);
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    ai.decide_priority(g, &ctx) == *action
}

#[test]
fn java_one_card_logics() {
    let cards = Cards::new();
    let goryo = compile("Goryo's Vengeance", GORYO);
    let capsize = compile("Capsize", CAPSIZE);
    let deployment = compile("Surprise Deployment", DEPLOYMENT);
    let urza = compile("Urza, Lord High Artificer", URZA);
    let marauder = compile("Aetherborn Marauder", MARAUDER);
    let shufflers = HashMap::from([
        ("minds_desire", compile("Mind's Desire", DESIRE)),
        (
            "hazorets_undying_fury",
            compile("Hazoret's Undying Fury", HAZORET),
        ),
        ("magus_of_the_mind", compile("Magus of the Mind", MAGUS)),
    ]);
    let mut diff: Vec<String> = vec![];
    let mut count = 0;
    for line in include_str!("one_card_logics.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        match f[0] {
            "G" => {
                let profile = java_profile(f[1]);
                let w: usize = f[3].parse().unwrap();
                window(
                    &mut g,
                    if w < 6 { p } else { q },
                    if w == 7 { 2 } else { w.min(5) },
                );
                cards.add(&mut g, p, "SS", Zone::Battlefield);
                let host = g.create_object_from_definition(&goryo, p, Zone::Hand);
                cards.add(&mut g, p, f[2], Zone::Graveyard);
                cards.add(&mut g, p, "SSSS", Zone::Library);
                let enemy = cards.add(&mut g, q, "3", Zone::Battlefield);
                cards.add(&mut g, q, "SSSS", Zone::Library);
                if w == 7 {
                    attack(&mut g, &enemy, p);
                }
                for seed in 0..4 {
                    count += 1;
                    let want = f[4 + seed].starts_with('1');
                    let got = decide(&g, p, profile, seed as u64, &cast(host));
                    if want != got {
                        diff.push(format!("{line} seed {seed}: {got}"));
                    }
                }
            }
            "K" => {
                let profile = java_profile(f[1]);
                let lands: usize = f[2].parse().unwrap();
                let copies: usize = f[3].parse().unwrap();
                let life: i32 = f[4].parse().unwrap();
                let w: usize = f[5].parse().unwrap();
                window(&mut g, if w == 0 { p } else { q }, [0, 3, 5][w]);
                g.players[p.index()].life = life;
                let host = g.create_object_from_definition(&capsize, p, Zone::Hand);
                if copies == 2 {
                    g.create_object_from_definition(&capsize, p, Zone::Hand);
                }
                cards.add(&mut g, p, &"I".repeat(lands), Zone::Battlefield);
                cards.add(&mut g, p, "IIII", Zone::Library);
                let enemy = cards.add(&mut g, q, "4", Zone::Battlefield);
                cards.add(&mut g, q, "IIII", Zone::Library);
                if w == 1 {
                    attack(&mut g, &enemy, p);
                }
                for seed in 0..4 {
                    count += 1;
                    let (base, buyback) = f[6 + seed].split_once('/').unwrap();
                    let want = base.starts_with('1') || lands >= 6 && buyback.starts_with('1');
                    let got = decide(&g, p, profile, seed as u64, &cast(host));
                    if want != got {
                        diff.push(format!("{line} seed {seed}: {got}"));
                    }
                }
            }
            "B" => {
                let profile = java_profile(f[1]);
                let w: usize = f[3].parse().unwrap();
                let ours = w >= 3;
                window(&mut g, if ours { p } else { q }, 1 + w % 3);
                let host = g.create_object_from_definition(&deployment, p, Zone::Hand);
                cards.add(&mut g, p, f[2], Zone::Hand);
                cards.add(&mut g, p, "PPPP", Zone::Battlefield);
                cards.add(&mut g, p, "PPPP", Zone::Library);
                let enemy = cards.add(&mut g, q, "2", Zone::Battlefield);
                cards.add(&mut g, q, "PPPP", Zone::Library);
                if !ours && w % 3 > 0 {
                    attack(&mut g, &enemy, p);
                }
                for seed in 0..4 {
                    count += 1;
                    let want = f[4 + seed].starts_with('1');
                    let got = decide(&g, p, profile, seed as u64, &cast(host));
                    if want != got {
                        diff.push(format!("{line} seed {seed}: {got}"));
                    }
                }
            }
            "U" => {
                let profile = java_profile(f[1]);
                let w: usize = f[2].parse().unwrap();
                window(&mut g, if w < 6 { p } else { q }, w % 6);
                cards.add(&mut g, p, "IIIII", Zone::Battlefield);
                let host = g.create_object_from_definition(&urza, p, Zone::Battlefield);
                g.remove_summoning_sickness(host);
                cards.add(&mut g, p, "I3I5", Zone::Library);
                cards.add(&mut g, q, "IIII", Zone::Library);
                let index = g
                    .object(host)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|a| {
                        matches!(&a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability()
                    })
                    .unwrap();
                let action = LegalAction::ActivateAbility {
                    source: host,
                    ability_index: index,
                };
                for seed in 0..4 {
                    count += 1;
                    let want = f[3 + seed].starts_with('1');
                    let got = decide(&g, p, profile, seed as u64, &action);
                    if want != got {
                        diff.push(format!("{line} seed {seed}: {got}"));
                    }
                }
            }
            "D" => {
                let profile = java_profile(f[1]);
                let w: usize = f[3].parse().unwrap();
                window(&mut g, if w < 6 { p } else { q }, w % 6);
                let lands = if f[2] == "hazorets_undying_fury" {
                    "RRRRRR"
                } else {
                    "IIIIII"
                };
                cards.add(&mut g, p, lands, Zone::Battlefield);
                let action = if f[2] == "magus_of_the_mind" {
                    let host =
                        g.create_object_from_definition(&shufflers[f[2]], p, Zone::Battlefield);
                    g.remove_summoning_sickness(host);
                    let index = g
                        .object(host)
                        .unwrap()
                        .abilities
                        .iter()
                        .position(|a| {
                            matches!(&a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability()
                        })
                        .unwrap();
                    LegalAction::ActivateAbility {
                        source: host,
                        ability_index: index,
                    }
                } else {
                    cast(g.create_object_from_definition(&shufflers[f[2]], p, Zone::Hand))
                };
                cards.add(&mut g, p, "I3I5", Zone::Library);
                cards.add(&mut g, q, "IIII", Zone::Library);
                for seed in 0..4 {
                    count += 1;
                    let want = f[4 + seed].starts_with('1');
                    let got = decide(&g, p, profile, seed as u64, &action);
                    if want != got {
                        diff.push(format!("{line} seed {seed}: {got}"));
                    }
                }
            }
            "M" => {
                g.turn.turn_number = 7;
                let donors = cards.add(
                    &mut g,
                    p,
                    f.get(1).copied().unwrap_or("-"),
                    Zone::Battlefield,
                );
                let host = g.create_object_from_definition(&marauder, p, Zone::Battlefield);
                let mut memory = Memory::new(0);
                for (i, &id) in donors.iter().enumerate() {
                    let n = if g.object(id).unwrap().is_creature() {
                        g.calculated_toughness(id).unwrap() as u32
                    } else {
                        2
                    };
                    g.add_counters(id, ironsmith::object::CounterType::PlusOnePlusOne, n);
                    let name = g.object(id).unwrap().name.clone();
                    let ctx = NumberContext::new(
                        p,
                        Some(host),
                        0,
                        n,
                        format!("Choose how many +1/+1 counters to move from {name}"),
                    );
                    count += 1;
                    let got = number(&g, &ctx, &mut memory);
                    if f[2 + i] != got.to_string() {
                        diff.push(format!("{line} donor {i}: {got}"));
                    }
                }
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(count, 4 * (32 * 4 + 24 * 4 + 24 * 4 + 12 * 4 + 36 * 4) + 11);
    assert!(
        diff.is_empty(),
        "{} differences:\n{}",
        diff.len(),
        diff[..diff.len().min(40)].join("\n")
    );
}
