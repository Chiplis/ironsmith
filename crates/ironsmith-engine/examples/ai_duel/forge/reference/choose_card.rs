// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
    object::CounterType,
};

const DUNEBLAST: &str =
    "Mana cost: {4}{W}{B}{G}\nType: Sorcery\nChoose up to one creature. Destroy the rest.";
const WAR_CRY: &str = "Mana cost: {2}{R}\nType: Sorcery\nTarget opponent chooses a creature they control. Other creatures they control can't block this turn.";
const SLAUGHTER: &str = "Mana cost: {1}{W}{W}\nType: Sorcery\nEach player chooses any number of creatures they control with total power 4 or less, then sacrifices all other creatures they control.";
const SHELL_GAME: &str = "Mana cost: {4}{B}\nType: Sorcery\nStarting with the next opponent in turn order, each player chooses a creature you don't control. Destroy the chosen creatures.";
const ADVOKIST: &str = "Mana cost: {2}{W}\nType: Creature — Human Advisor\nPower/Toughness: 1/4\nAt the beginning of your upkeep, each player may put two +1/+1 counters on a creature they control. If a player does, creatures that player controls can't attack you or planeswalkers you control until your next turn.";
const TANGLE_WIRE: &str = "Mana cost: {3}\nType: Artifact\nFading 4 (This artifact enters with four fade counters on it. At the beginning of your upkeep, remove a fade counter from it. If you can't, sacrifice it.)\nAt the beginning of each player's upkeep, that player taps an untapped artifact, creature, or land they control for each fade counter on Tangle Wire.";
const LICH: &str = "Mana cost: {B}{B}{B}\nType: Creature — Zombie\nPower/Toughness: 5/5\nIndestructible\nAs Phylactery Lich enters, put a phylactery counter on an artifact you control.\nWhen you control no permanents with phylactery counters on them, sacrifice Phylactery Lich.";
const GAMBIT: &str = "Mana cost: {1}{R}\nType: Sorcery\nEach player chooses a card in their hand. Then each player reveals their chosen card. The owner of each creature card revealed this way with the lowest mana value puts it onto the battlefield.";
const MOUNT_DOOM: &str =
    "Mana cost: {5}{B}{R}\nType: Sorcery\nChoose up to two creatures, then destroy the rest.";
const MONOMANIA: &str = "Mana cost: {3}{B}{B}\nType: Sorcery\nTarget player chooses a card in their hand and discards the rest.";

struct Cards {
    base: Vec<CardDefinition>,
    extra: Vec<(u8, CardDefinition)>,
}

impl Cards {
    fn new() -> Self {
        let extra = [
            (
                b'X',
                "Mana cost: {4}\nType: Artifact Creature\nPower/Toughness: 3/3",
            ),
            (b'J', "Mana cost: {2}\nType: Artifact\nIndestructible"),
            (b'K', "Mana cost: {2}\nType: Artifact\n{T}: Draw a card."),
            (
                b'Y',
                "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nInfect",
            ),
            (
                b'Z',
                "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nLifelink",
            ),
        ]
        .map(|(k, text)| (k, compile(&format!("Probe{}", k as char), text)))
        .to_vec();
        Self {
            base: super::control_tests::cards(),
            extra,
        }
    }
    fn card(&self, key: u8) -> &CardDefinition {
        self.extra
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, d)| d)
            .unwrap_or_else(|| &self.base[super::control_tests::card_index(key)])
    }
    fn make(&self, g: &mut GameState, owner: PlayerId, group: &str, zone: Zone) -> Vec<ObjectId> {
        let mut ids: Vec<ObjectId> = vec![];
        for key in group.bytes() {
            match key {
                b'-' => (),
                b'*' => g.tap(*ids.last().unwrap()),
                _ => {
                    let id = g.create_object_from_definition(self.card(key), owner, zone);
                    if zone == Zone::Battlefield {
                        g.remove_summoning_sickness(id);
                    }
                    ids.push(id);
                }
            }
        }
        ids
    }
}

// Records the first selection each player makes for the source.
struct Rec {
    ai: ForgeController,
    source: ObjectId,
    picks: Vec<(PlayerId, Vec<ObjectId>)>,
}

impl DecisionMaker for Rec {
    fn answers_player_choices(&self) -> bool {
        true
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let answer = self.ai.decide_objects(g, c);
        if c.source == Some(self.source) && !self.picks.iter().any(|(p, _)| *p == c.player) {
            self.picks.push((c.player, answer.clone()));
        }
        answer
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.ai.decide_boolean(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.ai.decide_targets(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.ai.decide_options(g, c)
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.ai.decide_number(g, c)
    }
}

fn resolve(g: &mut GameState, entry: StackEntry) -> Rec {
    let source = entry.object_id;
    g.stack.push(entry);
    let mut rec = Rec {
        ai: ForgeController::new(7),
        source,
        picks: vec![],
    };
    resolve_stack_entry_with(g, &mut rec)
        .unwrap()
        .expect_complete();
    rec
}

// Selections as sorted letters of the Java list: IronSmith selections are
// sets, while Forge records the order of its repeated single choices.
fn letters(all: &[ObjectId], ids: impl IntoIterator<Item = ObjectId>) -> String {
    let mut v: Vec<char> = ids
        .into_iter()
        .map(|id| (b'a' + all.iter().position(|&a| a == id).unwrap() as u8) as char)
        .collect();
    v.sort();
    v.dedup();
    if v.is_empty() {
        "-".into()
    } else {
        v.into_iter().collect()
    }
}

fn sorted(s: &str) -> String {
    let mut v: Vec<char> = s.chars().collect();
    v.sort();
    v.dedup();
    v.into_iter().collect()
}

fn creatures_of(g: &GameState, p: PlayerId, ids: &[ObjectId]) -> Vec<ObjectId> {
    ids.iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .collect()
}

fn triggered(g: &GameState, id: ObjectId) -> ironsmith::resolution::ResolutionProgram {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap()
}

#[test]
fn java_choose_card() {
    let cards = Cards::new();
    let spells = [
        ("Duneblast", DUNEBLAST),
        ("Goblin War Cry", WAR_CRY),
        ("Slaughter the Strong", SLAUGHTER),
        ("Sadistic Shell Game", SHELL_GAME),
    ]
    .map(|(name, text)| compile(name, text));
    let [advokist, wire, lich, gambit, mono] = [
        ("Orzhov Advokist", ADVOKIST),
        ("Tangle Wire", TANGLE_WIRE),
        ("Phylactery Lich", LICH),
        ("Stronghold Gambit", GAMBIT),
        ("Monomania", MONOMANIA),
    ]
    .map(|(name, text)| compile(name, text));
    let doom = compile("Mount Doom", MOUNT_DOOM);
    let mut count = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = vec![];
    for line in include_str!("choose_card.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        *count.entry(f[0]).or_default() += 1;
        let got: String = match f[0] {
            "D" | "W" | "S" | "G" => {
                let k = ["D", "W", "S", "G"]
                    .iter()
                    .position(|&s| s == f[0])
                    .unwrap();
                let (mut g, p, q, _) = setup_profile(java_profile(f[1]));
                g.turn.turn_number = 6;
                let mut all = cards.make(&mut g, p, f[2], Zone::Battlefield);
                all.extend(cards.make(&mut g, q, f[3], Zone::Battlefield));
                g.players[p.index()].life = f[4].parse().unwrap();
                let hand: Vec<_> = spells
                    .iter()
                    .map(|s| g.create_object_from_definition(s, p, Zone::Hand))
                    .collect();
                let mut m = Memory::new(7);
                m.profile = java_profile(f[1]);
                let (score, _) = spell::cast(
                    &g,
                    p,
                    hand[k],
                    g.object(hand[k]).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut m,
                );
                let source = g.create_object_from_definition(&spells[k], p, Zone::Stack);
                let mut entry = StackEntry::new(source, p);
                if k == 1 {
                    entry = entry.with_targets(vec![Target::Player(q)]);
                }
                let pool = creatures_of(&g, q, &all);
                let rec = resolve(&mut g, entry);
                let mut picked: Vec<ObjectId> = vec![];
                for (_, ids) in &rec.picks {
                    picked.extend(ids);
                }
                // IronSmith selects a single mandatory candidate itself.
                if k == 1 && rec.picks.is_empty() && pool.len() == 1 {
                    picked = pool.clone();
                }
                if k == 3 {
                    for who in [q, p] {
                        if !rec.picks.iter().any(|(x, _)| *x == who) && pool.len() == 1 {
                            picked.extend(&pool);
                        }
                    }
                }
                format!("{} {}", usize::from(score > 0), letters(&all, picked))
            }
            "U" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                let mut all = cards.make(&mut g, p, f[1], Zone::Battlefield);
                all.extend(cards.make(&mut g, q, f[2], Zone::Battlefield));
                let source = g.create_object_from_definition(&doom, p, Zone::Stack);
                let rec = resolve(&mut g, StackEntry::new(source, p));
                let picked: Vec<ObjectId> = rec
                    .picks
                    .iter()
                    .filter(|(x, _)| *x == p)
                    .flat_map(|(_, ids)| ids.clone())
                    .collect();
                // letters() merges repeats, so a repeated pick shows here.
                let mut unique = picked.clone();
                unique.sort();
                unique.dedup();
                if unique.len() != picked.len() {
                    errors.push(format!("{line} repeated {picked:?}"));
                }
                letters(&all, picked)
            }
            "O" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut all = cards.make(&mut g, p, f[1], Zone::Battlefield);
                let host = g.create_object_from_definition(&advokist, p, Zone::Battlefield);
                g.remove_summoning_sickness(host);
                all.push(host);
                all.extend(cards.make(&mut g, q, f[2], Zone::Battlefield));
                let program = triggered(&g, host);
                resolve(&mut g, StackEntry::ability(host, p, program));
                let grown = all
                    .iter()
                    .copied()
                    .filter(|&id| g.counter_count(id, CounterType::PlusOnePlusOne) > 0);
                letters(&all, grown)
            }
            "T" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                let active = if f[2] == "0" { p } else { q };
                g.turn.active_player = active;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut all = cards.make(
                    &mut g,
                    p,
                    if active == p { f[1] } else { "1" },
                    Zone::Battlefield,
                );
                let host = g.create_object_from_definition(&wire, p, Zone::Battlefield);
                let fade = g.counter_count(host, CounterType::Fade);
                g.remove_counters(host, CounterType::Fade, fade, None, None);
                g.add_counters(host, CounterType::Fade, f[3].parse().unwrap());
                all.push(host);
                all.extend(cards.make(
                    &mut g,
                    q,
                    if active == q { f[1] } else { "1" },
                    Zone::Battlefield,
                ));
                let untapped: Vec<_> = all.iter().copied().filter(|&id| !g.is_tapped(id)).collect();
                let mut entry = StackEntry::ability(host, p, triggered(&g, host));
                entry.iteration.trigger_bound_player = Some(active);
                entry.iteration.iterated_player = Some(active);
                resolve(&mut g, entry);
                letters(&all, untapped.into_iter().filter(|&id| g.is_tapped(id)))
            }
            "P" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                let mut all = cards.make(&mut g, p, f[1], Zone::Battlefield);
                all.extend(cards.make(&mut g, q, f[2], Zone::Battlefield));
                let source = g.create_object_from_definition(&lich, p, Zone::Stack);
                resolve(&mut g, StackEntry::new(source, p));
                let marked = all
                    .iter()
                    .copied()
                    .filter(|&id| g.counter_count(id, CounterType::Phylactery) > 0);
                letters(&all, marked)
            }
            "L" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                let who = if f[2] == "0" { p } else { q };
                let held = cards.make(&mut g, who, f[1], Zone::Hand);
                let source = g.create_object_from_definition(&gambit, who, Zone::Stack);
                let rec = resolve(&mut g, StackEntry::new(source, who));
                let mut picked: Vec<ObjectId> = rec
                    .picks
                    .iter()
                    .filter(|(x, _)| *x == who)
                    .flat_map(|(_, ids)| ids.clone())
                    .collect();
                if picked.is_empty() && held.len() == 1 {
                    picked = held.clone();
                }
                letters(&held, picked)
            }
            "M" => {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 6;
                cards.make(&mut g, p, f[2], Zone::Battlefield);
                let held = cards.make(&mut g, q, f[1], Zone::Hand);
                let id = g.create_object_from_definition(&mono, p, Zone::Hand);
                let mut m = Memory::new(7);
                let (score, _) = spell::cast(
                    &g,
                    p,
                    id,
                    g.object(id).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut m,
                );
                let source = g.create_object_from_definition(&mono, p, Zone::Stack);
                let rec = resolve(
                    &mut g,
                    StackEntry::new(source, p).with_targets(vec![Target::Player(q)]),
                );
                let mut picked: Vec<ObjectId> = rec
                    .picks
                    .iter()
                    .filter(|(x, _)| *x == q)
                    .flat_map(|(_, ids)| ids.clone())
                    .collect();
                if picked.is_empty() && held.len() == 1 {
                    picked = held.clone();
                }
                format!("{} {}", usize::from(score > 0), letters(&held, picked))
            }
            "R" => {
                let (mut g, _, q, _) = setup();
                let all = cards.make(&mut g, q, f[1], Zone::Battlefield);
                let mut m = Memory::new(7);
                letters(&all, choose_card::prevention_source(&g, &all, &mut m))
            }
            _ => panic!("{line}"),
        };
        let fields = got.split(' ').count();
        let expected = f[f.len() - fields..]
            .iter()
            .map(|s| sorted(s))
            .collect::<Vec<_>>()
            .join(" ");
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    let total: usize = count.values().sum();
    assert_eq!(total, 5100, "{count:?}");
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}
