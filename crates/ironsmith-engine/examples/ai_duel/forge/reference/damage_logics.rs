// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{Subtype, object::CounterType};

const CARDS: [(&str, &str); 14] = [
    (
        "Drain Life",
        "Mana cost: {X}{1}{B}\nType: Sorcery\nSpend only black mana on X.\nDrain Life deals X damage to any target. You gain life equal to the damage dealt, but not more life than the player's life total before the damage was dealt, the planeswalker's loyalty before the damage was dealt, or the creature's toughness.",
    ),
    (
        "Soul Burn",
        "Mana cost: {X}{2}{B}\nType: Sorcery\nSpend only black and/or red mana on X.\nSoul Burn deals X damage to any target. You gain life equal to the damage dealt, but not more than the amount of {B} spent on X, the player's life total before the damage was dealt, the planeswalker's loyalty before the damage was dealt, or the creature's toughness.",
    ),
    (
        "Firecannon Blast",
        "Mana cost: {1}{R}{R}\nType: Sorcery\nFirecannon Blast deals 3 damage to target creature.\nRaid — Firecannon Blast deals 6 damage instead if you attacked this turn.",
    ),
    (
        "Walking Ballista",
        "Mana cost: {X}{X}\nType: Artifact Creature — Construct\nPower/Toughness: 0/0\nWalking Ballista enters with X +1/+1 counters on it.\n{4}: Put a +1/+1 counter on Walking Ballista.\nRemove a +1/+1 counter from Walking Ballista: It deals 1 damage to any target.",
    ),
    (
        "Triskelion",
        "Mana cost: {6}\nType: Artifact Creature — Construct\nPower/Toughness: 1/1\nTriskelion enters with three +1/+1 counters on it.\nRemove a +1/+1 counter from Triskelion: It deals 1 damage to any target.",
    ),
    (
        "Polukranos, World Eater",
        "Mana cost: {2}{G}{G}\nType: Legendary Creature — Hydra\nPower/Toughness: 5/5\n{X}{X}{G}: Monstrosity X. (If this creature isn't monstrous, put X +1/+1 counters on it and it becomes monstrous.)\nWhen Polukranos, World Eater becomes monstrous, it deals X damage divided as you choose among any number of target creatures your opponents control. Each of those creatures deals damage equal to its power to Polukranos.",
    ),
    (
        "Fiery Justice",
        "Mana cost: {R}{G}{W}\nType: Sorcery\nFiery Justice deals 5 damage divided as you choose among any number of targets. Target opponent gains 5 life.",
    ),
    (
        "Sarkhan the Mad",
        "Mana cost: {3}{B}{R}\nType: Legendary Planeswalker — Sarkhan\nLoyalty: 7\n0: Reveal the top card of your library and put it into your hand. Sarkhan the Mad deals damage to himself equal to that card's mana value.\n−2: Target creature's controller sacrifices it, then that player creates a 5/5 red Dragon creature token with flying.\n−4: Each Dragon creature you control deals damage equal to its power to target player or planeswalker.",
    ),
    (
        "Fireslinger",
        "Mana cost: {1}{R}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\n{T}: Fireslinger deals 1 damage to any target and 1 damage to you.",
    ),
    (
        "Hidetsugu's Second Rite",
        "Mana cost: {3}{R}\nType: Instant\nIf target player has exactly 10 life, Hidetsugu's Second Rite deals 10 damage to that player.",
    ),
    (
        "Chandra, Fire of Kaladesh",
        "Mana cost: {1}{R}{R}\nType: Legendary Creature — Human Shaman\nPower/Toughness: 2/2\nWhenever you cast a red spell, untap Chandra, Fire of Kaladesh.\n{T}: Chandra, Fire of Kaladesh deals 1 damage to target player or planeswalker. If Chandra has dealt 3 or more damage this turn, exile her, then return her to the battlefield transformed under her owner's control.",
    ),
    (
        "Nin, the Pain Artist",
        "Mana cost: {U}{R}\nType: Legendary Creature — Vedalken Wizard\nPower/Toughness: 1/1\n{X}{U}{R}, {T}: Nin, the Pain Artist deals X damage to target creature. That creature's controller draws X cards.",
    ),
    (
        "Master of the Wild Hunt",
        "Mana cost: {2}{G}{G}\nType: Creature — Human Shaman\nPower/Toughness: 3/3\nAt the beginning of your upkeep, create a 2/2 green Wolf creature token.\n{T}: Tap all untapped Wolf creatures you control. Each Wolf tapped this way deals damage equal to its power to target creature. That creature deals damage equal to its power divided as its controller chooses among any number of those Wolves.",
    ),
    (
        "Wyrm",
        "Mana cost: {5}\nType: Creature — Dragon\nPower/Toughness: 5/5",
    ),
];

fn label(g: &GameState, p: PlayerId, t: Target) -> String {
    match t {
        Target::Player(who) if who == p => "Y".into(),
        Target::Player(_) => "P".into(),
        Target::Object(id) => {
            if g.object(id).is_some_and(|o| o.name.starts_with("Threat")) {
                format!("c{}", body(g, id).life)
            } else if g.controller_of(g.object(id).unwrap()) == p {
                "m".into()
            } else {
                "x".into()
            }
        }
    }
}

struct Board {
    g: GameState,
    p: PlayerId,
    q: PlayerId,
}

impl Board {
    fn new(window: usize) -> Self {
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if window < 3 { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::DeclareAttackers)),
            2 => (Phase::NextMain, None),
            3 => (Phase::Ending, Some(Step::End)),
            _ => (Phase::Combat, Some(Step::DeclareBlockers)),
        };
        if matches!(window, 1 | 4) {
            g.turn_store.combat_phases_started_this_turn = 1;
        }
        Board { g, p, q }
    }

    fn lands(&mut self, who: PlayerId, zone: Zone, colors: &str) {
        for k in colors.chars() {
            let (name, sub) = match k {
                'W' => ("Plains", Subtype::Plains),
                'U' => ("Island", Subtype::Island),
                'B' => ("Swamp", Subtype::Swamp),
                'R' => ("Mountain", Subtype::Mountain),
                _ => ("Forest", Subtype::Forest),
            };
            self.g
                .create_object_from_definition(&land(name, sub), who, zone);
        }
    }

    fn unit(&mut self, name: &str, sub: Subtype, n: i32) -> ObjectId {
        let def = creature(name, (n, n))
            .mana_cost(mana(n.max(1) as u32))
            .subtypes(vec![sub])
            .build();
        let id = self
            .g
            .create_object_from_definition(&def, self.p, Zone::Battlefield);
        self.g.remove_summoning_sickness(id);
        id
    }

    fn threats(&mut self, board: &str) -> Vec<ObjectId> {
        board
            .bytes()
            .filter(|&k| k != b'-')
            .map(|k| {
                let k = (k - b'0') as i32;
                let def = creature(&format!("Threat{k}"), (k, k))
                    .mana_cost(mana(k as u32))
                    .build();
                let id = self
                    .g
                    .create_object_from_definition(&def, self.q, Zone::Battlefield);
                self.g.remove_summoning_sickness(id);
                id
            })
            .collect()
    }

    fn attack(&mut self, attacker: ObjectId, defender: PlayerId) {
        let mut c = ironsmith::CombatState::default();
        c.attackers.push(ironsmith::AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(defender),
        });
        self.g.combat = Some(c);
    }
}

fn activations(g: &GameState, id: ObjectId) -> Vec<ironsmith::ability::ActivatedAbility> {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.clone()),
            _ => None,
        })
        .collect()
}

// Play decision, X, targets (with divided amounts) and the next roll.
fn decide(
    g: &GameState,
    p: PlayerId,
    host: ObjectId,
    act: Option<&ironsmith::ability::ActivatedAbility>,
    memory: &mut Memory,
) -> (usize, u32, Vec<String>) {
    let (score, plan) = match act {
        Some(act) => spell::program_score(g, p, host, &act.effects, false, Some(act), memory),
        None => {
            let o = g.object(host).unwrap().clone();
            spell::cast(g, p, host, &o, &ironsmith::CastingMethod::Normal, memory)
        }
    };
    if score <= 0 {
        return (0, 0, vec![]);
    }
    let x = plan.pay_x.unwrap_or(0);
    let mut tokens = vec![];
    let mut division = plan.division.clone();
    for t in plan.announcement.targets.clone().unwrap_or_default() {
        let mut n = label(g, p, t);
        if let Some(k) = division.iter().position(|(d, _)| *d == t) {
            n += &format!(":{}", division.remove(k).1);
        }
        tokens.push(n);
    }
    (1, x, tokens)
}

#[test]
fn java_damage_logics() {
    let defs: Vec<_> = CARDS.iter().map(|(n, t)| compile(n, t)).collect();
    let def = |name: &str| &defs[CARDS.iter().position(|(n, _)| *n == name).unwrap()];
    let mut errors = vec![];
    let mut count = std::collections::BTreeMap::<&str, usize>::new();
    let mut wrong = std::collections::BTreeMap::<&str, usize>::new();
    for line in include_str!("damage_logics.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let section = f[1];
        let seed = n(f.len() - 5);
        let mut memory = Memory::new(seed as u64);
        memory.profile = java_profile(f[0]);
        let got = match section {
            "X" => {
                let mut b = Board::new(0);
                let host = b.g.create_object_from_definition(
                    def(["Drain Life", "Soul Burn"][n(2)]),
                    b.p,
                    Zone::Hand,
                );
                let (p, q) = (b.p, b.q);
                b.lands(p, Zone::Hand, "BBB");
                b.lands(p, Zone::Battlefield, f[3]);
                b.threats(f[4]);
                b.g.players[q.index()].life = n(5) as i32;
                decide(&b.g, p, host, None, &mut memory)
            }
            "R" => {
                let window = n(4);
                let mut b = Board::new(window);
                let (p, q) = (b.p, b.q);
                let host =
                    b.g.create_object_from_definition(def("Firecannon Blast"), p, Zone::Hand);
                b.lands(p, Zone::Hand, "RRR");
                b.lands(p, Zone::Battlefield, "RRRR");
                if n(3) > 0 {
                    let ally = b.unit("Ally", Subtype::Soldier, 3);
                    if n(3) == 2 && window != 3 && window != 0 {
                        b.g.tap(ally);
                        b.g.mark_creature_attacked_this_turn(ally);
                        if window == 1 {
                            b.attack(ally, q);
                        }
                    }
                }
                b.threats(f[2]);
                decide(&b.g, p, host, None, &mut memory)
            }
            "T" => {
                let window = n(6);
                let mut b = Board::new(window);
                let (p, q) = (b.p, b.q);
                let host = b.g.create_object_from_definition(
                    def(["Walking Ballista", "Triskelion"][n(2)]),
                    p,
                    Zone::Battlefield,
                );
                b.g.remove_summoning_sickness(host);
                let have = b.g.counter_count(host, CounterType::PlusOnePlusOne);
                if have > 0 {
                    b.g.remove_counters(host, CounterType::PlusOnePlusOne, have, None, None);
                }
                b.g.add_counters(host, CounterType::PlusOnePlusOne, n(3) as u32);
                b.lands(p, Zone::Hand, "RRR");
                let theirs = b.threats(f[4]);
                b.g.players[q.index()].life = n(5) as i32;
                if window == 1 && n(7) == 1 {
                    b.g.tap(host);
                    b.g.mark_creature_attacked_this_turn(host);
                    b.attack(host, q);
                }
                if window == 4
                    && let Some(&big) = theirs.last()
                {
                    b.attack(big, p);
                    b.g.combat
                        .as_mut()
                        .unwrap()
                        .blockers
                        .insert(big, vec![host]);
                    b.g.combat.as_mut().unwrap().blocked_attackers.insert(big);
                }
                let act = activations(&b.g, host).pop().unwrap();
                decide(&b.g, p, host, Some(&act), &mut memory)
            }
            "K" => {
                let window = n(4);
                let mut b = Board::new(window);
                let p = b.p;
                let host = b.g.create_object_from_definition(
                    def("Polukranos, World Eater"),
                    p,
                    Zone::Battlefield,
                );
                b.g.remove_summoning_sickness(host);
                b.lands(p, Zone::Hand, "GG");
                b.lands(p, Zone::Battlefield, f[2]);
                b.threats(f[3]);
                let act = activations(&b.g, host).pop().unwrap();
                decide(&b.g, p, host, Some(&act), &mut memory)
            }
            "M" => {
                let mut b = Board::new(0);
                let p = b.p;
                let host = b.g.create_object_from_definition(
                    def("Polukranos, World Eater"),
                    p,
                    Zone::Battlefield,
                );
                b.g.remove_summoning_sickness(host);
                let x = n(2) as u32;
                b.g.add_counters(host, CounterType::PlusOnePlusOne, x);
                let theirs = b.threats(f[3]);
                let legal: Vec<_> = theirs.iter().map(|&t| Target::Object(t)).collect();
                match crate::forge::spell::monstrous(&b.g, p, host, x, &legal, &mut memory) {
                    Some(list) => (
                        1,
                        0,
                        list.iter()
                            .map(|&(t, a)| format!("{}:{a}", label(&b.g, p, t)))
                            .collect(),
                    ),
                    None => (0, 0, vec![]),
                }
            }
            "J" => {
                let window = n(4);
                let mut b = Board::new(window);
                let (p, q) = (b.p, b.q);
                let host =
                    b.g.create_object_from_definition(def("Fiery Justice"), p, Zone::Hand);
                b.lands(p, Zone::Hand, "RGW");
                b.lands(p, Zone::Battlefield, "RGW");
                b.threats(f[2]);
                b.g.players[q.index()].life = n(3) as i32;
                decide(&b.g, p, host, None, &mut memory)
            }
            "S" => {
                let window = n(5);
                let mut b = Board::new(window);
                let (p, q) = (b.p, b.q);
                b.lands(p, Zone::Battlefield, "BBRRR");
                for k in f[3].bytes().filter(|&k| k != b'-') {
                    if k == b'D' {
                        let id =
                            b.g.create_object_from_definition(def("Wyrm"), p, Zone::Battlefield);
                        b.g.remove_summoning_sickness(id);
                    } else {
                        b.unit(
                            &format!("Ally{}", k as char),
                            Subtype::Soldier,
                            (k - b'0') as i32,
                        );
                    }
                }
                let host =
                    b.g.create_object_from_definition(def("Sarkhan the Mad"), p, Zone::Battlefield);
                set_loyalty(&mut b.g, host, n(2) as u32);
                b.lands(p, Zone::Library, "BBB");
                b.lands(p, Zone::Hand, "BB");
                b.threats("3");
                b.g.players[q.index()].life = n(4) as i32;
                let act = activations(&b.g, host).swap_remove(n(6));
                decide(&b.g, p, host, Some(&act), &mut memory)
            }
            "G" => {
                let card = n(2);
                let window = n(6);
                let mut b = Board::new(window);
                let (p, q) = (b.p, b.q);
                let names = [
                    "Fireslinger",
                    "Hidetsugu's Second Rite",
                    "Chandra, Fire of Kaladesh",
                    "Nin, the Pain Artist",
                    "Master of the Wild Hunt",
                ];
                b.lands(p, Zone::Battlefield, "UURRR");
                let host = if card == 1 {
                    let id =
                        b.g.create_object_from_definition(def(names[card]), p, Zone::Hand);
                    b.lands(p, Zone::Hand, "RRR");
                    id
                } else {
                    b.lands(p, Zone::Hand, "RRR");
                    let id =
                        b.g.create_object_from_definition(def(names[card]), p, Zone::Battlefield);
                    b.g.remove_summoning_sickness(id);
                    id
                };
                for _ in 0..n(7) {
                    b.unit("Wolf", Subtype::Wolf, 2);
                }
                b.threats(f[3]);
                b.g.players[p.index()].life = n(4) as i32;
                b.g.players[q.index()].life = n(5) as i32;
                if card == 1 {
                    decide(&b.g, p, host, None, &mut memory)
                } else {
                    let act = activations(&b.g, host).pop().unwrap();
                    decide(&b.g, p, host, Some(&act), &mut memory)
                }
            }
            _ => panic!("{line}"),
        };
        let next = memory.percent_roll() as usize;
        let (play, x, mut tokens) = got;
        let mut want: Vec<String> = if f[f.len() - 2] == "-" {
            vec![]
        } else {
            f[f.len() - 2].split(',').map(str::to_owned).collect()
        };
        want.sort();
        tokens.sort();
        let expected = (n(f.len() - 4), n(f.len() - 3) as u32, want, n(f.len() - 1));
        let got = (play, x, tokens, next);
        *count.entry(section).or_default() += 1;
        if got != expected {
            *wrong.entry(section).or_default() += 1;
            errors.push((line, got));
        }
    }
    if let Ok(path) = std::env::var("DL_ERRORS") {
        let text: String = errors
            .iter()
            .map(|(l, g)| format!("{l} => {g:?}\n"))
            .collect();
        std::fs::write(path, text).unwrap();
    }
    assert_eq!(count.values().sum::<usize>(), 32832);
    assert!(
        errors.is_empty(),
        "{} differences {wrong:?} {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}

// Forge sets XLifeDrain only on the capped drains and PingAfterAttack only
// on Chandra; look-alikes without the AILogic keep the generic path.
#[test]
fn damage_logic_recognizers_stay_narrow() {
    let cards = [
        (
            "Consume Spirit",
            "Mana cost: {X}{1}{B}\nType: Sorcery\nSpend only black mana on X.\nConsume Spirit deals X damage to any target and you gain X life.",
            None,
        ),
        ("Drain Life", CARDS[0].1, Some("XLifeDrain")),
        (
            "Goblin Fireslinger",
            "Mana cost: {R}\nType: Creature — Goblin Warrior\nPower/Toughness: 1/1\n{T}: Goblin Fireslinger deals 1 damage to target player or planeswalker.",
            None,
        ),
        (
            "Chandra, Fire of Kaladesh",
            CARDS[10].1,
            Some("PingAfterAttack"),
        ),
    ];
    for (name, text, want) in cards {
        let (mut g, p, _, _) = setup();
        let id = g.create_object_from_definition(&compile(name, text), p, Zone::Battlefield);
        let o = g.object(id).unwrap().clone();
        let got = match activations(&g, id).pop() {
            Some(act) => spell::damage_logic(&o, &act.effects, Some(&act)),
            None => spell::damage_logic(&o, o.spell_effect.as_deref().unwrap(), None),
        };
        assert_eq!(got.as_deref(), want, "{name}");
    }
}

#[test]
#[ignore]
fn dump_damage_logic_cards() {
    let mut out = String::new();
    for (name, text) in CARDS {
        let def = compile(name, text);
        out += &format!("==== {name}\n{def:#?}\n");
    }
    std::fs::write(
        std::env::var("DUMP").unwrap_or("/tmp/damage_logic_dump.txt".into()),
        out,
    )
    .unwrap();
}
