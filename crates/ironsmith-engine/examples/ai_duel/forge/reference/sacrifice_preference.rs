// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
    object::ObjectKind,
};

// Oracle text of the Forge scripts the Java reference loads. Curse of the
// Cabal omits "if Curse of the Cabal is suspended", which IronSmith does not
// compile; Forge checks it before the trigger, not during the choice.
const CARDS: [(char, &str, &str); 18] = [
    (
        'K',
        "Kitchen Finks",
        "Mana cost: {1}{G/W}{G/W}\nType: Creature — Ouphe\nPower/Toughness: 3/2\nWhen Kitchen Finks enters, you gain 2 life.\nPersist",
    ),
    (
        'G',
        "Bloodghast",
        "Mana cost: {B}{B}\nType: Creature — Vampire Spirit\nPower/Toughness: 2/1\nBloodghast can't block.\nBloodghast has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return Bloodghast from your graveyard to the battlefield.",
    ),
    (
        'W',
        "Craw Wurm",
        "Mana cost: {4}{G}{G}\nType: Creature — Wurm\nPower/Toughness: 6/4",
    ),
    (
        'X',
        "Mox Pearl",
        "Mana cost: {0}\nType: Artifact\n{T}: Add {W}.",
    ),
    (
        'M',
        "Basking Rootwalla",
        "Mana cost: {G}\nType: Creature — Lizard\nPower/Toughness: 1/1\n{1}{G}: Basking Rootwalla gets +2/+2 until end of turn. Activate only once each turn.\nMadness {0}",
    ),
    (
        'S',
        "Squee, Goblin Nabob",
        "Mana cost: {2}{R}\nType: Legendary Creature — Goblin\nPower/Toughness: 1/1\nAt the beginning of your upkeep, you may return Squee, Goblin Nabob from your graveyard to your hand.",
    ),
    (
        'R',
        "Roar of the Wurm",
        "Mana cost: {6}{G}\nType: Sorcery\nCreate a 6/6 green Wurm creature token.\nFlashback {3}{G}",
    ),
    (
        'C',
        "Gravecrawler",
        "Mana cost: {B}\nType: Creature — Zombie\nPower/Toughness: 2/1\nGravecrawler can't block.\nYou may cast Gravecrawler from your graveyard as long as you control a Zombie.",
    ),
    (
        'c',
        "Crucible of Worlds",
        "Mana cost: {3}\nType: Artifact\nYou may play lands from your graveyard.",
    ),
    (
        'a',
        "Ashnod's Altar",
        "Mana cost: {3}\nType: Artifact\nSacrifice a creature: Add {C}{C}.",
    ),
    (
        'f',
        "Carrion Feeder",
        "Mana cost: {B}\nType: Creature — Zombie\nPower/Toughness: 1/1\nCarrion Feeder can't block.\nSacrifice a creature: Put a +1/+1 counter on Carrion Feeder.",
    ),
    (
        'g',
        "Claws of Gix",
        "Mana cost: {0}\nType: Artifact\n{1}, Sacrifice a permanent: You gain 1 life.",
    ),
    (
        'm',
        "Wild Mongrel",
        "Mana cost: {1}{G}\nType: Creature — Dog\nPower/Toughness: 2/2\nDiscard a card: Wild Mongrel gets +1/+1 and becomes the color of your choice until end of turn.",
    ),
    (
        'n',
        "Accursed Centaur",
        "Mana cost: {B}\nType: Creature — Zombie Centaur\nPower/Toughness: 2/2\nWhen Accursed Centaur enters, sacrifice a creature.",
    ),
    (
        'h',
        "Fleshbag Marauder",
        "Mana cost: {2}{B}\nType: Creature — Zombie Warrior\nPower/Toughness: 3/1\nWhen Fleshbag Marauder enters, each player sacrifices a creature.",
    ),
    (
        'b',
        "Minsc & Boo, Timeless Heroes",
        "Mana cost: {2}{R}{G}\nType: Legendary Planeswalker — Minsc\nLoyalty: 3\nWhen Minsc & Boo, Timeless Heroes enters and at the beginning of your upkeep, you may create Boo, a legendary 1/1 red Hamster creature token with trample and haste.\n+1: Put three +1/+1 counters on up to one target creature with trample or haste.\n−2: Sacrifice a creature. When you do, Minsc & Boo, Timeless Heroes deals X damage to any target, where X is that creature's power. If the sacrificed creature was a Hamster, draw X cards.",
    ),
    (
        'u',
        "Curse of the Cabal",
        "Mana cost: {9}{B}\nType: Sorcery\nTarget player sacrifices half the permanents they control, rounded down.\nSuspend 2—{2}{B}{B}\nAt the beginning of each player's upkeep, that player may sacrifice a permanent. If the player does, put two time counters on Curse of the Cabal.",
    ),
    ('L', "Forest", ""),
];

struct Pool(Vec<(char, CardDefinition)>);

impl Pool {
    fn new() -> Self {
        let mut cards: Vec<_> = CARDS
            .iter()
            .map(|&(key, name, text)| {
                let def = if key == 'L' {
                    land("Forest", ironsmith::Subtype::Forest)
                } else {
                    compile(name, text)
                };
                (key, def)
            })
            .collect();
        cards.push(('T', creature("Saproling", (1, 1)).build()));
        Self(cards)
    }

    fn add(&self, g: &mut GameState, p: PlayerId, key: char, zone: Zone) -> ObjectId {
        let def = &self.0.iter().find(|(k, _)| *k == key).unwrap().1;
        let id = g.create_object_from_definition(def, p, zone);
        if key == 'T' {
            g.object_mut(id).unwrap().kind = ObjectKind::Token;
        }
        id
    }
}

fn subset(letters: &str, mask: usize) -> impl Iterator<Item = char> + '_ {
    letters
        .chars()
        .enumerate()
        .filter(move |(i, _)| mask >> i & 1 != 0)
        .map(|(_, c)| c)
}

fn letter(board: &[(char, ObjectId)], id: ObjectId) -> char {
    board.iter().find(|(_, x)| *x == id).unwrap().0
}

fn menu(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    description: &str,
    ids: &[ObjectId],
) -> SelectObjectsContext {
    SelectObjectsContext::new(
        p,
        Some(source),
        description,
        ids.iter()
            .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
            .collect(),
        1,
        Some(1),
    )
}

fn program(
    g: &GameState,
    id: ObjectId,
    last_trigger: bool,
) -> ironsmith::resolution::ResolutionProgram {
    let o = g.object(id).unwrap();
    let mut found = None;
    for a in o.abilities.iter() {
        match &a.kind {
            AbilityKind::Triggered(t) if last_trigger => found = Some(t.effects.clone()),
            AbilityKind::Activated(act)
                if !last_trigger
                    && act.effects.flattened_default_effects().iter().any(|e| {
                        cards::instruction(e).0.effect_kind()
                        == ironsmith_core::effect_capabilities::EffectKind::SacrificePlayerEffect
                    }) =>
            {
                found = Some(act.effects.clone())
            }
            _ => (),
        }
    }
    found.unwrap()
}

// The letter of the board permanent that left, or '-'.
fn resolve(
    g: &mut GameState,
    p: PlayerId,
    entry: StackEntry,
    profile: Profile,
    seed: u64,
    board: &[(char, ObjectId)],
) -> char {
    g.stack.push(entry);
    let mut ai = ForgeController::new(seed);
    ai.set_seat(p, profile, &[]);
    resolve_stack_entry_with(g, &mut ai)
        .unwrap()
        .expect_complete();
    let gone: Vec<_> = board
        .iter()
        .filter(|(_, id)| !g.battlefield.contains(id))
        .map(|(k, _)| *k)
        .collect();
    match gone.as_slice() {
        [] => '-',
        [k] => *k,
        _ => panic!("several sacrificed {gone:?}"),
    }
}

#[test]
fn java_sacrifice_and_discard_preferences() {
    let pool = Pool::new();
    let enemy = [2, 5].map(|n| creature("Probe", (n, n)).mana_cost(mana(3)).build());
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("sacrifice_preference.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let expected = f.last().unwrap().chars().next().unwrap();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (profile, seed) = if f[0] == "E" {
            (java_profile(f[2]), n(6))
        } else {
            (java_profile(f[1]), n(5))
        };
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 5;
        g.turn.phase = Phase::NextMain;
        let mut m = Memory::new(seed as u64);
        m.profile = profile;
        let mut board: Vec<(char, ObjectId)> = vec![];
        let got = match f[0] {
            "S" => {
                let src = f[2].chars().next().unwrap();
                let source = pool.add(&mut g, p, src, Zone::Battlefield);
                board.push((src, source));
                if n(3) == 1 {
                    board.push(('c', pool.add(&mut g, p, 'c', Zone::Battlefield)));
                }
                for k in subset("TKGWXL", n(4)) {
                    board.push((k, pool.add(&mut g, p, k, Zone::Battlefield)));
                }
                let creatures = src != 'g';
                let ids: Vec<_> = board
                    .iter()
                    .map(|&(_, id)| id)
                    .filter(|&id| {
                        !creatures || g.calculated_card_types(id).contains(&CardType::Creature)
                    })
                    .collect();
                if ids.is_empty() {
                    '-'
                } else {
                    let kind = if creatures { "creature" } else { "permanent" };
                    let c = menu(
                        &g,
                        p,
                        source,
                        &format!("Choose 1 {kind} to sacrifice"),
                        &ids,
                    );
                    letter(&board, objects(&g, &c, &mut m).unwrap()[0])
                }
            }
            "D" => {
                let mongrel = pool.add(&mut g, p, 'm', Zone::Battlefield);
                if n(2) == 1 {
                    pool.add(&mut g, p, 'c', Zone::Battlefield);
                }
                for _ in 0..n(3) {
                    pool.add(&mut g, p, 'L', Zone::Battlefield);
                }
                for k in subset("MGSRLWC", n(4)) {
                    board.push((k, pool.add(&mut g, p, k, Zone::Hand)));
                }
                let ids: Vec<_> = board.iter().map(|&(_, id)| id).collect();
                let mut c = menu(&g, p, mongrel, "Choose 1 card to discard", &ids);
                c.cost_payment = Some(CostPaymentIdentity {
                    source: mongrel,
                    payer: p,
                });
                letter(&board, objects(&g, &c, &mut m).unwrap()[0])
            }
            _ => match f[1] {
                "ExceptSelf" | "EachPlayer" => {
                    let key = if f[1] == "ExceptSelf" { 'n' } else { 'h' };
                    let host = pool.add(&mut g, p, key, Zone::Battlefield);
                    board.push((key, host));
                    for k in subset("TKGW", n(3)) {
                        board.push((k, pool.add(&mut g, p, k, Zone::Battlefield)));
                    }
                    let effects = program(&g, host, true);
                    resolve(
                        &mut g,
                        p,
                        StackEntry::ability(host, p, effects),
                        profile,
                        seed as u64,
                        &board,
                    )
                }
                "Lethal" => {
                    let host = pool.add(&mut g, p, 'b', Zone::Battlefield);
                    for k in subset("TKGW", n(3)) {
                        board.push((k, pool.add(&mut g, p, k, Zone::Battlefield)));
                    }
                    g.players[q.index()].life = n(4) as i32;
                    if n(5) > 0 {
                        g.create_object_from_definition(
                            &enemy[usize::from(n(5) == 5)],
                            q,
                            Zone::Battlefield,
                        );
                    }
                    let effects = program(&g, host, false);
                    resolve(
                        &mut g,
                        p,
                        StackEntry::ability(host, p, effects),
                        profile,
                        seed as u64,
                        &board,
                    )
                }
                _ => {
                    let owner = if n(4) == 0 { p } else { q };
                    let curse = pool.add(&mut g, owner, 'u', Zone::Exile);
                    for k in subset("TKGWXL", n(3)) {
                        board.push((k, pool.add(&mut g, p, k, Zone::Battlefield)));
                    }
                    // IronSmith compiles "that player may" with the curse's
                    // controller as the decider, so the seat is asked directly.
                    let may = program(&g, curse, true);
                    let may = cards::instruction(&may.flattened_default_effects()[0])
                        .downcast_ref::<ironsmith::effects::MayEffect>()
                        .unwrap();
                    let prompt =
                        ironsmith::runtime_display::effect_sentences::optional_effect_prompt(
                            &g,
                            curse,
                            None,
                            None,
                            &may.effects,
                        );
                    let ask = BooleanContext::new(p, Some(curse), prompt);
                    if !choices::boolean(&g, &ask, &mut m) {
                        '-'
                    } else {
                        let ids: Vec<_> = board.iter().map(|&(_, id)| id).collect();
                        let c = menu(&g, p, curse, "Choose 1 permanent to sacrifice", &ids);
                        letter(&board, objects(&g, &c, &mut m).unwrap()[0])
                    }
                }
            },
        };
        count += 1;
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 18864);
    assert!(errors.is_empty(), "{} differences\n{}", errors.len(), {
        let mut groups = std::collections::BTreeMap::<String, usize>::new();
        for e in &errors {
            let key: Vec<_> = e.split_whitespace().take(3).collect();
            *groups.entry(key.join(" ")).or_default() += 1;
        }
        format!(
            "{groups:?}\n{}",
            errors
                .iter()
                .step_by((errors.len() / 60).max(1))
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
}
