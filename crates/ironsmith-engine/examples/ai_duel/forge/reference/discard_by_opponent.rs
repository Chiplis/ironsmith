// SPDX-License-Identifier: GPL-3.0-or-later
//! DiscardMeByOpp: the ByOpp rows of discard_choice.txt, recorded by
//! DiscardChoiceReference.byOpponent.
use super::*;
use ironsmith::{
    cards::CardDefinition, game_loop::resolve_stack_entry_with, game_state::StackEntry,
    ids::StableId,
};

const CARDS: [(char, &str, &str); 9] = [
    ('L', "Forest", "Type: Basic Land — Forest"),
    ('S', "Epic", "Mana cost: {5}\nType: Sorcery\nDraw a card."),
    (
        'O',
        "Obstinate Baloth",
        "Mana cost: {2}{G}{G}\nType: Creature — Beast\nPower/Toughness: 4/4\nWhen this creature enters, you gain 4 life.\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.",
    ),
    (
        'T',
        "Guerrilla Tactics",
        "Mana cost: {1}{R}\nType: Instant\nGuerrilla Tactics deals 2 damage to any target.\nWhen a spell or ability an opponent controls causes you to discard this card, it deals 4 damage to any target.",
    ),
    (
        'b',
        "Lightning Bolt",
        "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target.",
    ),
    (
        'g',
        "Bloodghast",
        "Mana cost: {B}{B}\nType: Creature — Vampire Spirit\nPower/Toughness: 2/1\nThis creature can't block.\nThis creature has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return this card from your graveyard to the battlefield.",
    ),
    (
        'X',
        "Loxodon Smiter",
        "Mana cost: {1}{G}{W}\nType: Creature — Elephant Soldier\nPower/Toughness: 4/4\nThis spell can't be countered.\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.",
    ),
    (
        'W',
        "Wilt-Leaf Liege",
        "Mana cost: {1}{G/W}{G/W}{G/W}\nType: Creature — Elf Knight\nPower/Toughness: 4/4\nOther green creatures you control get +1/+1.\nOther white creatures you control get +1/+1.\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.",
    ),
    (
        'P',
        "Psychic Purge",
        "Mana cost: {U}\nType: Sorcery\nPsychic Purge deals 1 damage to any target.\nWhen a spell or ability an opponent controls causes you to discard this card, that player loses 5 life.",
    ),
];
const MIND_ROT: &str = "Mana cost: {2}{B}\nType: Sorcery\nTarget player discards two cards.";
const DURESS: &str = "Mana cost: {B}\nType: Sorcery\nTarget opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.";
const THOUGHTSEIZE: &str = "Mana cost: {B}\nType: Sorcery\nTarget player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.";

struct Cards {
    hand: Vec<(char, CardDefinition)>,
    rot: CardDefinition,
    duress: CardDefinition,
    seize: CardDefinition,
}

impl Cards {
    fn new() -> Self {
        Self {
            hand: CARDS.iter().map(|&(k, n, t)| (k, compile(n, t))).collect(),
            rot: compile("Mind Rot", MIND_ROT),
            duress: compile("Duress", DURESS),
            seize: compile("Thoughtseize", THOUGHTSEIZE),
        }
    }
    fn card(&self, k: char) -> &CardDefinition {
        &self.hand.iter().find(|(c, _)| *c == k).unwrap().1
    }
}

// Our choices use the Forge memory and record the next roll after the
// first one; the opponent answers with the fallback.
struct Rec {
    me: PlayerId,
    m: Memory,
    next: Option<i64>,
}

impl DecisionMaker for Rec {
    fn answers_player_choices(&self) -> bool {
        true
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.player != self.me {
            return fallback::objects(g, c).unwrap_or_default();
        }
        let answer = choices::objects(g, c, &mut self.m)
            .or_else(|| fallback::objects(g, c))
            .unwrap_or_default();
        if self.next.is_none() {
            self.next = Some(self.m.clone().percent_roll() as i64);
        }
        answer
    }
}

fn sorted(s: &str) -> String {
    let mut v: Vec<char> = s.chars().collect();
    v.sort();
    v.into_iter().collect()
}

#[test]
fn recognizes_discard_me_by_opp() {
    let cards = Cards::new();
    let (mut g, p, _, _) = setup();
    for (k, want) in [
        ('O', true),
        ('X', true),
        ('W', true),
        ('T', true),
        ('P', true),
        ('b', false),
        ('g', false),
        ('L', false),
    ] {
        // Bloodghast returns itself from the graveyard (DiscardMe 3).
        if k == 'g' {
            let id = g.create_object_from_definition(cards.card(k), p, Zone::Hand);
            assert_eq!(tribute::discard_me(g.object(id).unwrap()), Some(3));
        }
        let id = g.create_object_from_definition(cards.card(k), p, Zone::Hand);
        assert_eq!(
            tribute::discard_me_by_opp(g.object(id).unwrap()),
            want,
            "{k}"
        );
    }
    // The other scripted DiscardMeByOpp cards.
    for (name, text) in [
        (
            "Dodecapod",
            "Mana cost: {4}\nType: Artifact Creature — Golem\nPower/Toughness: 3/3\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield with two +1/+1 counters on it instead of putting it into your graveyard.",
        ),
        (
            "Mangara's Blessing",
            "Mana cost: {2}{W}\nType: Instant\nYou gain 5 life.\nWhen a spell or ability an opponent controls causes you to discard this card, you gain 2 life, and you return this card from your graveyard to your hand at the beginning of the next end step.",
        ),
        (
            "Metrognome",
            "Mana cost: {4}\nType: Artifact\nWhen a spell or ability an opponent controls causes you to discard this card, create four 1/1 colorless Gnome artifact creature tokens.\n{4}, {T}: Create a 1/1 colorless Gnome artifact creature token.",
        ),
        (
            "Nullhide Ferox",
            "Mana cost: {2}{G}{G}\nType: Creature — Beast\nPower/Toughness: 6/6\nHexproof\nYou can't cast noncreature spells.\n{2}: This creature loses all abilities until end of turn. Any player may activate this ability.\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.",
        ),
        (
            "Orvar, the All-Form",
            "Mana cost: {3}{U}\nType: Legendary Creature — Shapeshifter\nPower/Toughness: 3/3\nChangeling\nWhenever you cast an instant or sorcery spell, if it targets one or more other permanents you control, create a token that's a copy of one of those permanents.\nWhen a spell or ability an opponent controls causes you to discard this card, create a token that's a copy of target permanent.",
        ),
        (
            "Pure Intentions",
            "Mana cost: {W}\nType: Instant — Arcane\nWhenever a spell or ability an opponent controls causes you to discard cards this turn, return those cards from your graveyard to your hand.\nWhen a spell or ability an opponent controls causes you to discard this card, return this card from your graveyard to your hand at the beginning of the next end step.",
        ),
        (
            "Quagnoth",
            "Mana cost: {5}{G}\nType: Creature — Beast\nPower/Toughness: 4/5\nSplit second (As long as this spell is on the stack, players can't cast spells or activate abilities that aren't mana abilities.)\nShroud (This creature can't be the target of spells or abilities.)\nWhen a spell or ability an opponent controls causes you to discard this card, return it to your hand.",
        ),
        (
            "Sand Golem",
            "Mana cost: {5}\nType: Artifact Creature — Golem\nPower/Toughness: 3/3\nWhen a spell or ability an opponent controls causes you to discard this card, return this card from your graveyard to the battlefield with a +1/+1 counter on it at the beginning of the next end step.",
        ),
    ] {
        let id = g.create_object_from_definition(&compile(name, text), p, Zone::Hand);
        assert!(tribute::discard_me_by_opp(g.object(id).unwrap()), "{name}");
    }
    // "Whenever you discard a card" is no opponent-caused discard.
    let madness = compile(
        "Discard Payoff",
        "Mana cost: {1}{R}\nType: Creature — Elemental\nPower/Toughness: 2/2\nWhenever you discard a card, this creature deals 1 damage to any target.",
    );
    let id = g.create_object_from_definition(&madness, p, Zone::Hand);
    assert!(!tribute::discard_me_by_opp(g.object(id).unwrap()));
}

#[test]
fn java_discard_by_opponent_choices() {
    let cards = Cards::new();
    let mut errors = vec![];
    let mut rows = 0;
    for line in include_str!("discard_choice.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "ByOpp" {
            continue;
        }
        let kind = f[2];
        let hand = f[3];
        let seed: u64 = f[4].parse().unwrap();
        let mut m = Memory::new(seed);
        m.profile = java_profile(f[1]);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        for _ in 0..3 {
            g.create_object_from_definition(cards.card('L'), p, Zone::Battlefield);
        }
        let discarder = if matches!(kind, "R" | "M") { p } else { q };
        let mine: Vec<StableId> = hand
            .chars()
            .map(|k| {
                let id = g.create_object_from_definition(cards.card(k), discarder, Zone::Hand);
                g.object(id).unwrap().stable_id
            })
            .collect();
        let (def, caster) = match kind {
            "R" => (&cards.rot, q),
            "M" => (&cards.rot, p),
            "D" => (&cards.duress, p),
            _ => (&cards.seize, p),
        };
        let id = g.create_object_from_definition(def, caster, Zone::Stack);
        g.stack
            .push(StackEntry::new(id, caster).with_targets(vec![Target::Player(discarder)]));
        let mut rec = Rec {
            me: p,
            m,
            next: None,
        };
        resolve_stack_entry_with(&mut g, &mut rec)
            .unwrap()
            .expect_complete();
        let kept: Vec<_> = g.players[discarder.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id).map(|o| o.stable_id))
            .collect();
        let gone: String = mine
            .iter()
            .enumerate()
            .filter(|(_, id)| !kept.contains(id))
            .map(|(i, _)| (b'a' + i as u8) as char)
            .collect();
        let next = rec.next.unwrap_or_else(|| rec.m.percent_roll() as i64);
        let got = format!("{} {next}", if gone.is_empty() { "-".into() } else { gone });
        let want = format!("{} {}", sorted(f[5]), f[6]);
        if got != want {
            errors.push(format!("{line} => {got}"));
        }
        rows += 1;
    }
    assert_eq!(rows, 216);
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(40)].join("\n")
    );
}
