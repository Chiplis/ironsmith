// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
};

const MIND_ROT: &str = "Mana cost: {2}{B}\nType: Sorcery\nTarget player discards two cards.";
const LOOTING: &str =
    "Mana cost: {R}\nType: Sorcery\nDraw two cards, then discard two cards.\nFlashback {2}{R}";
const ILLUMINATE: &str = "Mana cost: {2}{R}{R}\nType: Sorcery — Lesson\nDiscard any number of cards, then draw that many cards. Then if there are seven or more cards in your graveyard, create a 3/2 red and white Spirit creature token.";
const LAST_RITES: &str = "Mana cost: {2}{B}\nType: Sorcery\nDiscard any number of cards. Target player reveals their hand, then you choose a nonland card from it for each card discarded this way. That player discards those cards.";
const MASTERY: &str = "Mana cost: {3}{R}{R}\nType: Sorcery\nYou may pay {2}{R}{R} rather than pay this spell's mana cost.\nIf the {2}{R}{R} cost was paid, an opponent discards any number of cards, then draws that many cards.\nSearch your library for up to three cards, put them into your hand, shuffle, then discard three cards at random.";
// Fervent Mastery's alternative-cost branch. Resolving the card itself would
// need a paid alternative cost; the recognizer is checked on both texts.
const MASTERY_PAID: &str = "Mana cost: {2}{R}{R}\nType: Sorcery\nAn opponent discards any number of cards, then draws that many cards.";
const ONYX: &str = "Mana cost: {4}{B}{B}\nType: Legendary Planeswalker — Liliana\nLoyalty: 5\n−8: Each opponent may discard a card. If they don't, they lose 3 life. Repeat this process six more times.";
const MOX: &str = "Mana cost: {0}\nType: Artifact\nIf Mox Diamond would enter, you may discard a land card instead. If you do, put Mox Diamond onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add one mana of any color.";

struct Cards {
    hand: Vec<(char, CardDefinition)>,
    ogre: CardDefinition,
    spells: Vec<CardDefinition>,
    mastery: CardDefinition,
    onyx: CardDefinition,
    mox: CardDefinition,
}

impl Cards {
    fn new() -> Self {
        let hand = [
            ('L', "Forest", "Type: Basic Land — Forest"),
            (
                'G',
                "Giant",
                "Mana cost: {6}\nType: Creature — Giant\nPower/Toughness: 6/6",
            ),
            ('S', "Epic", "Mana cost: {6}\nType: Sorcery\nDraw a card."),
            (
                'c',
                "Bear",
                "Mana cost: {2}\nType: Creature — Bear\nPower/Toughness: 2/2",
            ),
            ('s', "Peek", "Mana cost: {1}\nType: Sorcery\nDraw a card."),
        ]
        .map(|(k, name, text)| (k, compile(name, text)))
        .to_vec();
        Self {
            hand,
            ogre: compile(
                "Ogre",
                "Mana cost: {3}\nType: Creature — Ogre\nPower/Toughness: 3/3",
            ),
            spells: [
                ("Mind Rot", MIND_ROT),
                ("Faithless Looting", LOOTING),
                ("Illuminate History", ILLUMINATE),
                ("Last Rites", LAST_RITES),
            ]
            .map(|(n, t)| compile(n, t))
            .to_vec(),
            mastery: compile("Fervent Mastery", MASTERY_PAID),
            onyx: compile("Professor Onyx", ONYX),
            mox: compile("Mox Diamond", MOX),
        }
    }
    fn card(&self, k: char) -> &CardDefinition {
        &self.hand.iter().find(|(c, _)| *c == k).unwrap().1
    }
}

// Three Forests, both libraries of twenty, the opposing hand and ours.
fn board(
    cards: &Cards,
    window: usize,
    hand: &str,
    opp: usize,
    library: bool,
) -> (GameState, PlayerId, PlayerId, Vec<ObjectId>) {
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 6;
    g.turn.active_player = if window == 2 { q } else { p };
    (g.turn.phase, g.turn.step) = match window {
        0 => (Phase::FirstMain, None),
        1 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
    let forest = cards.card('L');
    for _ in 0..3 {
        g.create_object_from_definition(forest, p, Zone::Battlefield);
    }
    if library {
        for who in [p, q] {
            for _ in 0..20 {
                g.create_object_from_definition(forest, who, Zone::Library);
            }
        }
    }
    for _ in 0..opp {
        g.create_object_from_definition(&cards.ogre, q, Zone::Hand);
    }
    let mine = hand
        .chars()
        .filter(|&k| k != '-')
        .map(|k| g.create_object_from_definition(cards.card(k), p, Zone::Hand))
        .collect();
    (g, p, q, mine)
}

// Answers our first prompt of the source with the Forge controller's
// memory, and records the next roll right after it. Later prompts of an
// UnlessAtLife repetition are declined so only the first one counts.
struct Rec {
    me: PlayerId,
    m: Memory,
    other: Memory,
    next: Option<i64>,
    asked: bool,
}

impl Rec {
    fn snapshot(&mut self) {
        if self.next.is_none() {
            self.next = Some(self.m.clone().percent_roll() as i64);
        }
    }
}

impl DecisionMaker for Rec {
    fn answers_player_choices(&self) -> bool {
        true
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.player != self.me {
            return choices::objects(g, c, &mut self.other)
                .or_else(|| fallback::objects(g, c))
                .unwrap_or_default();
        }
        let answer = if self.next.is_some() && self.asked {
            fallback::objects(g, c)
        } else {
            choices::objects(g, c, &mut self.m).or_else(|| fallback::objects(g, c))
        }
        .unwrap_or_default();
        self.snapshot();
        answer
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        if c.player != self.me {
            return choices::boolean(g, c, &mut self.other);
        }
        if self.asked {
            self.snapshot();
            return false;
        }
        self.asked = true;
        let answer = choices::boolean(g, c, &mut self.m);
        if !answer {
            self.snapshot();
        }
        answer
    }
}

// Zone changes make new objects, so cards are followed by stable id.
fn letters(all: &[ironsmith::ids::StableId], g: &GameState, owner: PlayerId) -> String {
    let gone: Vec<_> = g.players[owner.index()]
        .graveyard
        .iter()
        .filter_map(|&id| g.object(id).map(|o| o.stable_id))
        .collect();
    let mut v: Vec<char> = all
        .iter()
        .enumerate()
        .filter(|&(_, id)| gone.contains(id))
        .map(|(i, _)| (b'a' + i as u8) as char)
        .collect();
    v.sort();
    if v.is_empty() {
        "-".into()
    } else {
        v.into_iter().collect()
    }
}

fn sorted(s: &str) -> String {
    let mut v: Vec<char> = s.chars().collect();
    v.sort();
    v.into_iter().collect()
}

#[test]
fn recognizes_fervent_mastery_alternative_branch() {
    let shape = |text| {
        let d = compile("Fervent Mastery", text);
        discard::Excess::read(d.spell_effect.as_ref().unwrap())
    };
    assert!(shape(MASTERY).is_some());
    assert_eq!(shape(MASTERY), shape(MASTERY_PAID));
    // The same words on an ability or with an extra card carry no AILogic.
    let plus = compile(
        "Into the Night",
        "Mana cost: {3}{R}\nType: Sorcery\nDiscard any number of cards, then draw that many cards plus one.",
    );
    assert!(discard::Excess::read(plus.spell_effect.as_ref().unwrap()).is_none());
    // Chance (Leave // Chance) has the words but is an aftermath half,
    // which Forge scripts without AILogic.
    let chance = compile(
        "Chance",
        "Mana cost: {4}{R}\nType: Sorcery\nAftermath (Cast this spell only from your graveyard. Then exile it.)\nDiscard any number of cards, then draw that many cards.",
    );
    let program = chance.spell_effect.as_ref().unwrap();
    assert!(discard::Excess::read(program).is_some());
    assert!(discard::face(&chance.abilities, program).is_none());
    let illuminate = compile("Illuminate History", ILLUMINATE);
    let program = illuminate.spell_effect.as_ref().unwrap();
    assert!(discard::face(&illuminate.abilities, program).is_some());
}

#[test]
fn unless_at_life_needs_an_opponent_loop() {
    assert_eq!(
        discard::unless_at_life(&compile("Professor Onyx", ONYX).abilities),
        Some(3)
    );
    // The Death of Gwen Stacy's chapter II: every player, Forge's
    // GenericChoice rather than UnlessAtLife.
    let each = compile(
        "Each Player Discards",
        "Mana cost: {2}{B}\nType: Enchantment\nAt the beginning of your upkeep, each player may discard a card. Each player who doesn't loses 3 life.",
    );
    assert_eq!(discard::unless_at_life(&each.abilities), None);
    let opponents = compile(
        "Each Opponent Discards",
        "Mana cost: {2}{B}\nType: Enchantment\nAt the beginning of your upkeep, each opponent may discard a card. Each opponent who doesn't loses 3 life.",
    );
    assert_eq!(discard::unless_at_life(&opponents.abilities), Some(3));
}

#[test]
fn java_discard_choices() {
    let cards = Cards::new();
    let mut errors = vec![];
    let mut rows = 0;
    for line in include_str!("discard_choice.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        // DiscardMeByOpp rows belong to discard_by_opponent.rs.
        if f[0] == "ByOpp" {
            continue;
        }
        let profile = java_profile(f[0]);
        let window: usize = f[1].parse().unwrap();
        let hand = f[2];
        let opp: usize = f[3].parse().unwrap();
        let seed: u64 = f[4].parse().unwrap();
        let kind = f[5];
        let mut m = Memory::new(seed);
        m.profile = profile;
        let got = if let Some(k) = kind.strip_prefix('C') {
            let k: usize = k.parse().unwrap();
            let (mut g, p, q, _) = board(&cards, window, hand, opp, true);
            let id = g.create_object_from_definition(&cards.spells[k], p, Zone::Hand);
            // A sorcery isn't offered during the opposing end step; Forge
            // refuses it in SpellAbilityRestriction before any AI logic.
            let (cast, target) = if window == 2 {
                (0, -1)
            } else {
                let (score, plan) = spell::cast(
                    &g,
                    p,
                    id,
                    g.object(id).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut m,
                );
                let target = plan
                    .announcement
                    .targets
                    .as_ref()
                    .and_then(|v| v.first())
                    .map_or(-1, |t| match t {
                        Target::Player(x) if *x == p => 0,
                        Target::Player(x) if *x == q => 1,
                        _ => -2,
                    });
                if score > 0 { (1, target) } else { (0, -1) }
            };
            format!("{cast} {target} {}", m.percent_roll())
        } else {
            // The library stays empty so the looting draw keeps our hand.
            let (mut g, p, q, mine) = board(&cards, window, hand, opp, false);
            let mine: Vec<_> = mine
                .iter()
                .map(|&id| g.object(id).unwrap().stable_id)
                .collect();
            let entry = match kind {
                "D0" | "D4" => {
                    let def = if kind == "D0" {
                        &cards.spells[0]
                    } else {
                        &cards.mastery
                    };
                    let id = g.create_object_from_definition(def, q, Zone::Stack);
                    let e = StackEntry::new(id, q);
                    if kind == "D0" {
                        e.with_targets(vec![Target::Player(p)])
                    } else {
                        e
                    }
                }
                "D1" | "D2" | "D3" => {
                    let k = kind[1..].parse::<usize>().unwrap();
                    let id = g.create_object_from_definition(&cards.spells[k], p, Zone::Stack);
                    let e = StackEntry::new(id, p);
                    if k == 3 {
                        e.with_targets(vec![Target::Player(q)])
                    } else {
                        e
                    }
                }
                "A" => {
                    let id = g.create_object_from_definition(&cards.mox, p, Zone::Stack);
                    StackEntry::new(id, p)
                }
                u => {
                    let life: i32 = u[1..].parse().unwrap();
                    g.players[p.index()].life = life;
                    let id = g.create_object_from_definition(&cards.onyx, q, Zone::Battlefield);
                    let program = g
                        .object(id)
                        .unwrap()
                        .abilities
                        .iter()
                        .find_map(|a| match &a.kind {
                            AbilityKind::Activated(t) if t.is_loyalty_ability => {
                                Some(t.effects.clone())
                            }
                            _ => None,
                        })
                        .unwrap();
                    StackEntry::ability(id, q, program)
                }
            };
            g.stack.push(entry);
            let mut rec = Rec {
                me: p,
                m,
                other: Memory::new(seed),
                next: None,
                asked: false,
            };
            resolve_stack_entry_with(&mut g, &mut rec)
                .unwrap()
                .expect_complete();
            let next = rec.next.unwrap_or_else(|| rec.m.percent_roll() as i64);
            format!("{} {next}", letters(&mine, &g, p))
        };
        let want = if kind.starts_with('C') {
            f[6..].join(" ")
        } else {
            format!("{} {}", sorted(f[6]), f[7])
        };
        if got != want {
            errors.push(format!("{line} => {got}"));
        }
        rows += 1;
    }
    assert_eq!(rows, 26752);
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(40)].join("\n")
    );
}
