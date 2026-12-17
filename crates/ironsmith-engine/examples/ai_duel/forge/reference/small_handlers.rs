// SPDX-License-Identifier: GPL-3.0-or-later
//! BecomesBlockedAi, MustBlockAi, ClashAi, BranchAi, VentureAi, LearnAi and
//! RestartGameAi against SmallHandlerReference.
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    AttackerInfo, CombatState, ManaCost, ManaSymbol, cards::CardDefinition,
    dungeon::ActiveDungeonProgress, game_state::StackEntry,
};

const RUNNER: &str = "Mana cost: {2}{W}{W}\nType: Creature — Human Soldier\nPower/Toughness: 2/3\n{T}: Target unblocked attacking creature becomes blocked. Activate only during combat after blockers are declared.";
const ANGLER: &str = "Mana cost: {3}{G}\nType: Creature — Phyrexian Horror\nPower/Toughness: 1/5\nInfect\n{G}: Target creature blocks Tangle Angler this turn if able.";
const LURE: &str = "Mana cost: {3}{G}\nType: Creature — Beast\nPower/Toughness: 4/4\n{G}: Target creature blocks Lure Probe this turn if able.";
const PROVOKE: &str = "Mana cost: {2}{W}\nType: Creature — Soldier\nPower/Toughness: 3/3\nProvoke";
const CLASH: &str = "Mana cost: {1}{R}\nType: Sorcery\nClash with an opponent.";
const SPRINGJACK: &str = "Mana cost: {2}{W}\nType: Creature — Kithkin Knight\nPower/Toughness: 2/1\nWhenever Springjack Knight attacks, clash with an opponent. If you win, target creature gains double strike until end of turn.";
const ENDING: &str = "Mana cost: {1}{U}\nType: Instant\nCounter target spell unless its controller pays {2}.\nCorrupted — Counter that spell instead if its controller has three or more poison counters.";
const ANTICOGNITION: &str = "Mana cost: {1}{U}\nType: Instant\nCounter target creature or planeswalker spell unless its controller pays {2}. If an opponent has eight or more cards in their graveyard, instead counter that spell, then scry 2.";
const GEODERM: &str = "Mana cost: {2}{R}{G}\nType: Creature — Dinosaur Beast\nPower/Toughness: 3/3\nTrample, haste\nWhenever you attack, target attacking creature gets +1/+1 until end of turn. If it's attacking a battle, put a +1/+1 counter on it instead.";
const VENTURE: &str = "Mana cost: {1}\nType: Sorcery\nVenture into the dungeon.";
const EYETWITCH: &str = "Mana cost: {B}\nType: Creature — Eye Bat\nPower/Toughness: 1/1\nFlying\nWhen Eyetwitch dies, learn.";
const KARN: &str = "Mana cost: {7}\nType: Legendary Planeswalker — Karn\nLoyalty: 6\n−14: Restart the game, leaving in exile all non-Aura permanent cards exiled with Karn Liberated. Then put those cards onto the battlefield under your control.";
const AURA: &str =
    "Mana cost: {5}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+1.";

// SmallHandlerReference.creatures: n/n with mana value 3, t a 4/4 with
// trample, d a 1/1 with deathtouch, x and y tapped 3/3 and 1/1.
fn unit(ch: char) -> CardDefinition {
    let b = |n| creature("Probe", (n, n)).mana_cost(mana(3));
    match ch {
        't' => b(4).trample().build(),
        'd' => b(1).deathtouch().build(),
        'x' => b(3).build(),
        'y' => b(1).build(),
        _ => b(ch.to_digit(10).unwrap() as _).build(),
    }
}

fn place(g: &mut GameState, owner: PlayerId, group: &str) -> Vec<ObjectId> {
    let mut out = vec![];
    for ch in group.chars().filter(|&c| c != '-') {
        let id = g.create_object_from_definition(&unit(ch), owner, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        if matches!(ch, 'x' | 'y') {
            g.tap(id);
        }
        out.push(id);
    }
    out
}

// CurveReference.card: an n/n with mana value n (haste at 3), 0 a Forest.
fn threat(n: u32) -> CardDefinition {
    if n == 0 {
        return land("Forest", ironsmith::Subtype::Forest);
    }
    let b = creature(&format!("Threat{n}"), (n as _, n as _))
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]));
    if n == 3 { b.haste() } else { b }.build()
}

fn game(players: usize, profile: Profile, seed: u64) -> (GameState, Memory) {
    let names = ["A", "B", "C"][..players]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut g = GameState::new(names, 20);
    g.turn.turn_number = 7;
    let mut m = Memory::new(seed);
    m.profile = profile;
    (g, m)
}

fn slot(list: &[ObjectId], answer: &[Target]) -> i32 {
    match answer {
        [Target::Object(id)] => list.iter().position(|x| x == id).map_or(-2, |i| i as i32),
        _ => -1,
    }
}

fn ability(
    g: &GameState,
    id: ObjectId,
    test: impl Fn(&ironsmith::ability::ActivatedAbility) -> bool,
) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(act) if test(act)))
        .unwrap()
}

fn activate(g: &GameState, p: PlayerId, source: ObjectId, index: usize, m: &mut Memory) -> bool {
    let act = LegalAction::ActivateAbility {
        source,
        ability_index: index,
    };
    let ctx = PriorityContext::new(g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
    priority(g, &ctx, || 0, m, &[]) == Some(act)
}

fn choose(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    legal: &[ObjectId],
    m: &mut Memory,
) -> Vec<Target> {
    let req =
        TargetRequirementContext::single("", legal.iter().map(|&id| Target::Object(id)).collect());
    targets(g, &TargetsContext::new(p, source, "", vec![req]), m).unwrap_or_default()
}

fn attack(g: &mut GameState, attackers: &[ObjectId], target: PlayerId) {
    let mut c = CombatState::default();
    for &creature in attackers {
        c.attackers.push(AttackerInfo {
            creature,
            target: AttackTarget::Player(target),
        });
    }
    g.combat = Some(c);
}

#[test]
fn java_small_handlers() {
    let runner = compile("Trap Runner", RUNNER);
    let lures = [
        compile("Tangle Angler", ANGLER),
        compile("Lure Probe", LURE),
    ];
    let provoke = compile("Provoke Probe", PROVOKE);
    let clash = compile("Clash Probe", CLASH);
    let springjack = compile("Springjack Knight", SPRINGJACK);
    let counters = [
        compile("Bring the Ending", ENDING),
        compile("Anticognition", ANTICOGNITION),
    ];
    let geoderm = compile("Rampaging Geoderm", GEODERM);
    let venture = compile("Venture Probe", VENTURE);
    let eyetwitch = compile("Eyetwitch", EYETWITCH);
    let karn = compile("Karn Liberated", KARN);
    let aura = compile("Aura Probe", AURA);
    crate::catalog::register_dungeons().unwrap();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("small_handlers.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let num = |i: usize| f[i].parse::<i64>().unwrap();
        let got: String = match f[0] {
            "B" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                let (phase, active) = (num(2), num(3));
                g.turn.active_player = if active == 0 { p } else { q };
                (g.turn.phase, g.turn.step) = match phase {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::Combat, Some(Step::DeclareAttackers)),
                    _ => (Phase::Combat, Some(Step::DeclareBlockers)),
                };
                let id = g.create_object_from_definition(&runner, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let theirs = place(&mut g, q, f[4]);
                if phase > 0 {
                    attack(&mut g, if active == 1 { &theirs } else { &[] }, p);
                    g.combat.as_mut().unwrap().block_declaration_complete = phase == 2;
                }
                let index = ability(&g, id, |a| a.effects.segments.iter().count() > 0);
                if activate(&g, p, id, index, &mut m) {
                    format!("1 {}", slot(&theirs, &choose(&g, p, id, &theirs, &mut m)))
                } else {
                    "0 -1".into()
                }
            }
            "M" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                let id =
                    g.create_object_from_definition(&lures[num(2) as usize], p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let theirs = place(&mut g, q, f[5]);
                let attackers = if num(3) == 1 { vec![id] } else { vec![] };
                attack(&mut g, &attackers, q);
                let index = ability(&g, id, |_| true);
                if num(4) == 1 {
                    let stable = g.object(id).unwrap().stable_id.object_id();
                    m.activations.push((stable, index));
                }
                if activate(&g, p, id, index, &mut m) {
                    let mut legal = theirs.clone();
                    legal.push(id);
                    format!("1 {}", slot(&theirs, &choose(&g, p, id, &legal, &mut m)))
                } else {
                    "0 -1".into()
                }
            }
            "P" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                g.players[q.index()].life = num(3) as i32;
                let id = g.create_object_from_definition(&provoke, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let theirs = place(&mut g, q, f[2]);
                attack(&mut g, &[id], q);
                let willing = boolean(&g, &BooleanContext::new(p, Some(id), ""), &mut m);
                if willing && !theirs.is_empty() {
                    format!("1 {}", slot(&theirs, &choose(&g, p, id, &theirs, &mut m)))
                } else {
                    format!("{} -1", u8::from(willing))
                }
            }
            "C" => {
                let (mut g, mut m) = game(3, profile, 7);
                let players = [0, 1, 2].map(PlayerId::from_index);
                g.turn.active_player = players[0];
                g.turn.phase = Phase::FirstMain;
                let visible = num(3) == 1;
                let mut tops = vec![];
                for (i, state) in [f[2], f[4], f[5]].into_iter().enumerate() {
                    if state == "e" {
                        continue;
                    }
                    g.create_object_from_definition(&threat(1), players[i], Zone::Library);
                    let top = g.create_object_from_definition(
                        &threat(state.parse().unwrap()),
                        players[i],
                        Zone::Library,
                    );
                    assert_eq!(g.players[i].library.last(), Some(&top));
                    tops.push(top);
                }
                // Forge reads the opponents' top cards outright; the port
                // needs them known, so the visible rows show every top.
                if visible {
                    for &top in &tops {
                        let owner = g.object(top).unwrap().owner;
                        g.remember_library_group(players[0], owner, &[top], false);
                    }
                }
                let id = g.create_object_from_definition(&clash, players[0], Zone::Hand);
                let names = ["B", "C"];
                let options = (0..2).map(|i| SelectableOption::new(i, names[i])).collect();
                let c = SelectOptionsContext::new(
                    players[0],
                    Some(id),
                    "Choose an opponent",
                    options,
                    1,
                    1,
                );
                match super::options(&g, &c, &mut m).as_deref() {
                    Some([i]) => i.to_string(),
                    _ => "-1".into(),
                }
            }
            "S" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                let onfield = num(2) == 1;
                let id = g.create_object_from_definition(
                    &springjack,
                    p,
                    if onfield {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard
                    },
                );
                let mut all = vec![];
                if onfield {
                    g.remove_summoning_sickness(id);
                    all.push(id);
                }
                all.extend(place(&mut g, p, f[3]));
                all.extend(place(&mut g, q, f[4]));
                if all.is_empty() {
                    "0 -1".into()
                } else {
                    format!("1 {}", slot(&all, &choose(&g, p, id, &all, &mut m)))
                }
            }
            "R" => {
                let (mut g, _) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = q;
                g.turn.phase = Phase::FirstMain;
                g.turn.turn_number = 6;
                let kind = num(2) as usize;
                let id = g.create_object_from_definition(&counters[kind], p, Zone::Hand);
                for _ in 0..num(4) {
                    g.create_object_from_definition(&forest, q, Zone::Battlefield);
                }
                if num(3) == 1 {
                    if kind == 0 {
                        g.players[q.index()].poison_counters = 3;
                    } else {
                        for _ in 0..8 {
                            g.create_object_from_definition(&threat(0), q, Zone::Graveyard);
                        }
                    }
                }
                let spell = g.create_object_from_definition(&threat(num(5) as u32), q, Zone::Stack);
                g.stack.push(StackEntry::new(spell, q));
                let mut ai = Agent::new([Seat::Forge(profile); 2], num(6) as u64, false);
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                u8::from(ai.decide_priority(&g, &ctx) == cast(id)).to_string()
            }
            "A" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                let active = num(2) == 0;
                let (owner, other) = if active { (p, q) } else { (q, p) };
                g.turn.active_player = owner;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                let id = g.create_object_from_definition(&geoderm, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let list = place(&mut g, owner, f[3]);
                attack(&mut g, &list, other);
                match small::tgt_attacker(&g, p) {
                    None => "0 -1".into(),
                    Some(_) => format!("1 {}", slot(&list, &choose(&g, p, id, &list, &mut m))),
                }
            }
            "V" => {
                let (mut g, mut m) = game(2, profile, num(7) as u64);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = if num(4) == 0 { p } else { q };
                g.turn.phase = Phase::NextMain;
                place(&mut g, p, f[5]);
                place(&mut g, q, f[6]);
                let dungeon = if f[2].starts_with("lost") {
                    "Lost Mine of Phandelver"
                } else {
                    "Tomb of Annihilation"
                };
                let room = f[3].replace('_', " ");
                g.set_active_dungeon(p, ActiveDungeonProgress::new(dungeon, room.clone()));
                let id = g.create_object_from_definition(&venture, p, Zone::Hand);
                let next = ironsmith::dungeon::next_room_names(dungeon, &room).unwrap();
                let options = next
                    .iter()
                    .enumerate()
                    .map(|(i, n)| SelectableOption::new(i, n.clone()))
                    .collect();
                let c = SelectOptionsContext::new(
                    p,
                    Some(id),
                    "Choose the next dungeon room",
                    options,
                    1,
                    1,
                );
                let bits: String = small::viable_rooms(&g, &c, &mut m.clone())
                    .unwrap()
                    .iter()
                    .map(|&v| if v { '1' } else { '0' })
                    .collect();
                match super::options(&g, &c, &mut m).as_deref() {
                    Some([i]) => format!("{bits} {i}"),
                    _ => format!("{bits} -1"),
                }
            }
            "D" => {
                let (mut g, mut m) = game(2, profile, num(4) as u64);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                g.players[p.index()].life = num(2) as i32;
                g.players[q.index()].life = num(3) as i32;
                let id = g.create_object_from_definition(&venture, p, Zone::Hand);
                let names = ironsmith::dungeon::venture_dungeon_names(None);
                let options = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| SelectableOption::new(i, n.clone()))
                    .collect();
                let c = SelectOptionsContext::new(p, Some(id), "Choose a dungeon", options, 1, 1);
                match super::options(&g, &c, &mut m).as_deref() {
                    Some([i]) => i.to_string(),
                    _ => "-1".into(),
                }
            }
            "L" => {
                let (mut g, mut m) = game(2, profile, 7);
                let p = PlayerId::from_index(0);
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                let id = g.create_object_from_definition(&eyetwitch, p, Zone::Graveyard);
                let mut options = vec![];
                for ch in f[2].chars().filter(|&c| c != '-') {
                    let lesson = compile(
                        &format!("Lesson {ch}"),
                        &format!("Mana cost: {{{ch}}}\nType: Sorcery — Lesson\nDraw a card."),
                    );
                    options.push(g.create_object_from_definition(&lesson, p, Zone::OutsideGame));
                }
                let lessons = options.clone();
                let mut hand = vec![];
                for ch in f[3].chars().filter(|&c| c != '-') {
                    let card = threat(ch.to_digit(10).unwrap());
                    hand.push(g.create_object_from_definition(&card, p, Zone::Hand));
                }
                options.extend(&hand);
                let menu = |ids: &[ObjectId]| {
                    ids.iter()
                        .map(|&x| SelectableObject::new(x, g.object(x).unwrap().name.clone()))
                        .collect::<Vec<_>>()
                };
                let chosen = if boolean(
                    &g,
                    &BooleanContext::new(p, Some(id), "Discard a card?"),
                    &mut m,
                ) {
                    let c = SelectObjectsContext::new(
                        p,
                        Some(id),
                        "Choose a card to discard",
                        menu(&hand),
                        1,
                        Some(1),
                    );
                    objects(&g, &c, &mut m).or_else(|| crate::fallback::objects(&g, &c))
                } else {
                    let c = SelectObjectsContext::new(
                        p,
                        Some(id),
                        "Choose a Lesson",
                        menu(&lessons),
                        0,
                        Some(1),
                    );
                    objects(&g, &c, &mut m)
                };
                match chosen.as_deref() {
                    Some([x]) => options.iter().position(|o| o == x).unwrap().to_string(),
                    _ => "-1".into(),
                }
            }
            "K" => {
                let (mut g, mut m) = game(2, profile, 7);
                let [p, q] = [0, 1].map(PlayerId::from_index);
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                g.players[p.index()].life = num(4) as i32;
                let id = g.create_object_from_definition(&karn, p, Zone::Battlefield);
                set_loyalty(&mut g, id, 14);
                place(&mut g, q, f[3]);
                for ch in f[2].chars().filter(|&c| c != '-') {
                    let card = if ch == 'a' {
                        g.create_object_from_definition(&aura, q, Zone::Exile)
                    } else {
                        g.create_object_from_definition(
                            &threat(ch.to_digit(10).unwrap()),
                            q,
                            Zone::Exile,
                        )
                    };
                    g.add_exiled_with_source_link(id, card);
                }
                let index = ability(&g, id, |_| true);
                u8::from(activate(&g, p, id, index, &mut m)).to_string()
            }
            other => panic!("unknown section {other}"),
        };
        let start = match f[0] {
            "B" => 5,
            "M" => 6,
            "P" => 4,
            "C" => 6,
            "S" => 5,
            "R" => 7,
            "A" => 4,
            "V" => 8,
            "D" => 5,
            "L" => 4,
            _ => 5,
        };
        let expected = f[start..].join(" ");
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 2252);
    let mut counts = std::collections::BTreeMap::new();
    for e in &errors {
        *counts.entry(&e[..1]).or_insert(0) += 1;
    }
    assert!(
        errors.is_empty(),
        "{} differences {counts:?} {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}

// Forge picks VentureAi by the top-level API only: a venture sub-ability
// leaves the spell to its own handler (ChangeZoneAi, CounterAi), while a
// head venture still waits for main 2.
#[test]
fn venture_sub_ability_keeps_head_handler() {
    crate::catalog::register_dungeons().unwrap();
    let (mut g, mut m) = game(2, java_profile("Default"), 7);
    let p = PlayerId::from_index(0);
    g.turn.active_player = p;
    (g.turn.phase, g.turn.step) = (Phase::FirstMain, None);
    let cards = [
        (
            "Fates' Reversal",
            "Mana cost: {1}{B}\nType: Sorcery\nReturn up to one target creature card from your graveyard to your hand. Venture into the dungeon.",
        ),
        (
            "Bar the Gate",
            "Mana cost: {1}{U}\nType: Instant\nCounter target creature spell unless its controller pays {4}. Venture into the dungeon.",
        ),
        ("Venture Probe", VENTURE),
    ];
    let got: Vec<_> = cards
        .iter()
        .map(|(name, text)| {
            let id = g.create_object_from_definition(&compile(name, text), p, Zone::Hand);
            let program = g.object(id).unwrap().spell_effect.clone().unwrap();
            let mut plan = spell::Plan::default();
            small::score(&g, p, id, &program, None, &mut plan, &mut m)
        })
        .collect();
    assert_eq!(got, [None, None, Some(0)]);
}
