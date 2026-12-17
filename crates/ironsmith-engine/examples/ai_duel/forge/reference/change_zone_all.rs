// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::CardDefinition;
use std::collections::BTreeMap;

const OURS: [&str; 5] = ["-", "1", "4", "LAIS", "25"];
const THEIRS: [&str; 8] = ["-", "1", "11111", "LAIS", "LAI", "5", "LLLLLLL", "2244"];

const RELIC: &str = "Mana cost: {1}\nType: Artifact\n{T}: Target player exiles a card from their graveyard.\n{1}, Exile Relic of Progenitus: Exile all graveyards. Draw a card.";
const SCAVENGER: &str =
    "Type: Land — Desert\n{T}: Add {C}.\n{2}, {T}, Sacrifice a Desert: Exile all graveyards.";
const CRYPT: &str = "Mana cost: {0}\nType: Artifact\n{T}, Sacrifice Tormod's Crypt: Exile all cards from target player's graveyard.";
const TWILIGHT: &str = "Mana cost: {4}{B}{B}\nType: Sorcery\nEach player returns all creature cards from their graveyard to the battlefield.";
const RISE: &str = "Mana cost: {7}{B}{B}\nType: Sorcery\nPut all creature cards from all graveyards onto the battlefield under your control.";
const GHASTLY: &str = "Mana cost: {5}{B}{B}\nType: Sorcery\nExile all creature cards from target player's graveyard in a face-down pile, shuffle that pile, then manifest those cards.";
const HAND: &str =
    "Mana cost: {1}\nType: Sorcery\nEach player shuffles their hand into their library.";
const GRAVE_HAND: &str =
    "Mana cost: {1}\nType: Sorcery\nReturn all creature cards from your graveyard to your hand.";
const BAG: &str = "Mana cost: {1}\nType: Artifact\nWhenever you discard a card, exile that card from your graveyard.\n{2}, {T}: Draw a card, then discard a card.\n{4}, {T}, Sacrifice Bag of Holding: Return all cards exiled with Bag of Holding to their owner's hand.";
const BOMAT: &str = "Mana cost: {1}\nType: Artifact Creature — Construct\nPower/Toughness: 1/1\nHaste\nWhenever Bomat Courier attacks, exile the top card of your library face down. (You can't look at it.)\n{R}, Discard your hand, Sacrifice Bomat Courier: Put all cards exiled with Bomat Courier into their owners' hands.";
const SHADOW: &str = "Mana cost: {1}{B}\nType: Instant\nReturn to your hand all cards in your graveyard that you cycled or discarded this turn.";
const SHUFFLE: &str = "Mana cost: {1}\nType: Sorcery\nShuffle your graveyard into your library.";
const LIVING_DEATH: &str = "Mana cost: {3}{B}{B}\nType: Sorcery\nEach player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all cards they exiled this way onto the battlefield.";
const TRIGGERS: [&str; 3] = [
    "Mana cost: {2}\nType: Enchantment\nAt the beginning of your upkeep, you may exile all cards from target player's graveyard.",
    "Mana cost: {2}\nType: Enchantment\nAt the beginning of your upkeep, you may put all creature cards from all graveyards onto the battlefield under your control.",
    "Mana cost: {2}\nType: Enchantment\nAt the beginning of your upkeep, you may return all creature cards from your graveyard to the battlefield.",
];
const DISCARD: &str = "Mana cost: {1}\nType: Sorcery\nDiscard your hand.";

// The position of the nth activated ability that is not a mana ability.
fn activated(def: &CardDefinition, n: usize) -> usize {
    def.abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(act) if !act.is_mana_ability()))
        .nth(n)
        .map(|(i, _)| i)
        .unwrap()
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w == 1 { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

struct Cards {
    artifact: CardDefinition,
    instant: CardDefinition,
    sorcery: CardDefinition,
    forest: CardDefinition,
    swamp: CardDefinition,
    mountain: CardDefinition,
}

impl Cards {
    fn grave(&self, g: &mut GameState, who: PlayerId, pattern: &str) {
        for k in pattern.bytes().filter(|&k| k != b'-') {
            let def = match k {
                b'L' => self.forest.clone(),
                b'A' => self.artifact.clone(),
                b'I' => self.instant.clone(),
                b'S' => self.sorcery.clone(),
                _ => {
                    let n = (k - b'0') as i32;
                    creature(&format!("Threat{n}"), (n, n))
                        .mana_cost(mana(n as u32))
                        .build()
                }
            };
            g.create_object_from_definition(&def, who, Zone::Graveyard);
        }
    }
    fn put(&self, g: &mut GameState, who: PlayerId, def: &CardDefinition, zone: Zone, n: usize) {
        for _ in 0..n {
            g.create_object_from_definition(def, who, zone);
        }
    }
}

// The play decision, then the player chosen when a targeted change
// announces its target.
fn decide(
    g: &GameState,
    p: PlayerId,
    profile: Profile,
    seed: u64,
    action: LegalAction,
    target: Option<ObjectId>,
) -> (bool, i64) {
    let mut ai = ForgeController::new(seed);
    ai.set_seat(p, profile, &[]);
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    let play = ai.decide_priority(g, &ctx) == action;
    let chosen = match target {
        Some(source) if play => {
            let legal = (0..2)
                .map(|i| Target::Player(PlayerId::from_index(i)))
                .collect();
            let c = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single("", legal)],
            );
            match ai.decide_targets(g, &c).as_slice() {
                [Target::Player(who)] => who.index() as i64,
                _ => -1,
            }
        }
        _ => -1,
    };
    (play, chosen)
}

#[test]
fn java_mass_zone_changes() {
    let defs = [
        ("Relic of Progenitus", RELIC),
        ("Scavenger Grounds", SCAVENGER),
        ("Tormod's Crypt", CRYPT),
        ("Twilight's Call", TWILIGHT),
        ("Rise of the Dark Realms", RISE),
        ("Ghastly Conscription", GHASTLY),
        ("Probe Hand", HAND),
        ("Probe Grave Hand", GRAVE_HAND),
    ]
    .map(|(name, text)| compile(name, text));
    let bag = compile("Bag of Holding", BAG);
    let bomat = compile("Bomat Courier", BOMAT);
    let shadow = compile("Shadow of the Grave", SHADOW);
    let shuffle = compile("Probe Shuffle", SHUFFLE);
    let living = compile("Living Death", LIVING_DEATH);
    let discard = compile("Probe Discard", DISCARD);
    let triggers = TRIGGERS.map(|text| compile("Probe Trigger", text));
    let cards = Cards {
        artifact: compile("Probe Artifact", "Mana cost: {2}\nType: Artifact"),
        instant: compile(
            "Probe Instant",
            "Mana cost: {1}\nType: Instant\nDraw a card.",
        ),
        sorcery: compile(
            "Probe Sorcery",
            "Mana cost: {1}\nType: Sorcery\nDraw a card.",
        ),
        forest: land("Forest", ironsmith::Subtype::Forest),
        swamp: land("Swamp", ironsmith::Subtype::Swamp),
        mountain: land("Mountain", ironsmith::Subtype::Mountain),
    };
    let mut errors: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let only = std::env::var("ZONE_ALL_ROWS").unwrap_or_default();
    for line in include_str!("change_zone_all.txt").lines() {
        if !line.starts_with(only.as_str()) {
            continue;
        }
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i64>().unwrap();
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let profile = java_profile(f[1]);
        let (key, got, want) = match f[0] {
            "A" => {
                let (card, w, ours, theirs, seed) = (
                    n(2) as usize,
                    n(3) as usize,
                    n(4) as usize,
                    n(5) as usize,
                    n(6) as u64,
                );
                window(&mut g, p, q, w);
                cards.grave(&mut g, p, OURS[ours]);
                cards.grave(&mut g, q, THEIRS[theirs]);
                cards.put(&mut g, p, &cards.forest, Zone::Library, 20);
                cards.put(&mut g, q, &cards.forest, Zone::Library, 20);
                cards.put(&mut g, p, &cards.swamp, Zone::Battlefield, 9);
                let def = &defs[card];
                let (id, action) = if card < 3 {
                    let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                    g.remove_summoning_sickness(id);
                    let index = activated(def, usize::from(card == 0));
                    (
                        id,
                        LegalAction::ActivateAbility {
                            source: id,
                            ability_index: index,
                        },
                    )
                } else {
                    let id = g.create_object_from_definition(def, p, Zone::Hand);
                    (id, cast(id))
                };
                let targeted = matches!(card, 2 | 5).then_some(id);
                let (play, target) = decide(&g, p, profile, seed, action, targeted);
                (format!("A{card}"), (i64::from(play), target), (n(7), n(8)))
            }
            "B" => {
                let (card, w, exiled, hand, seed) = (
                    n(2) as usize,
                    n(3) as usize,
                    n(4) as usize,
                    n(5) as usize,
                    n(6) as u64,
                );
                window(&mut g, p, q, w);
                let def = if card == 0 { &bag } else { &bomat };
                let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let mana = if card == 0 {
                    &cards.swamp
                } else {
                    &cards.mountain
                };
                cards.put(&mut g, p, mana, Zone::Battlefield, 9);
                cards.put(&mut g, p, &cards.swamp, Zone::Hand, hand);
                for _ in 0..exiled {
                    let c = g.create_object_from_definition(&cards.swamp, p, Zone::Exile);
                    g.add_exiled_with_source_link(id, c);
                }
                cards.put(&mut g, p, &cards.forest, Zone::Library, 20);
                let action = LegalAction::ActivateAbility {
                    source: id,
                    ability_index: activated(def, usize::from(card == 0)),
                };
                let (play, _) = decide(&g, p, profile, seed, action, None);
                (format!("B{card}"), (i64::from(play), 0), (n(7), 0))
            }
            "D" => {
                let (w, discards, seed) = (n(2) as usize, n(3) as usize, n(4) as u64);
                window(&mut g, p, q, w);
                cards.put(&mut g, p, &cards.swamp, Zone::Battlefield, 9);
                cards.put(&mut g, p, &cards.forest, Zone::Hand, discards);
                if discards > 0 {
                    let source = g.create_object_from_definition(&discard, p, Zone::Exile);
                    for segment in &discard.spell_effect.as_ref().unwrap().segments {
                        for e in &segment.default_effects {
                            let mut ctx = ironsmith::effects::EffectContext::new_default(source, p);
                            ironsmith::effects::execute_effect(&mut g, e, &mut ctx).unwrap();
                        }
                    }
                }
                let id = g.create_object_from_definition(&shadow, p, Zone::Hand);
                let (play, _) = decide(&g, p, profile, seed, cast(id), None);
                ("D".into(), (i64::from(play), 0), (n(5), 0))
            }
            "T" => {
                let (trigger, w, ours, theirs) =
                    (n(2) as usize, n(3) as usize, n(4) as usize, n(5) as usize);
                window(&mut g, p, q, w);
                cards.grave(&mut g, p, OURS[ours]);
                cards.grave(&mut g, q, THEIRS[theirs]);
                let id = g.create_object_from_definition(&triggers[trigger], p, Zone::Battlefield);
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &[]);
                let yes = ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), ""));
                (format!("T{trigger}"), (i64::from(yes), 0), (n(6), 0))
            }
            "L" => {
                let (ours, library, reanimate, seed) =
                    (n(2) as usize, n(3) as usize, n(4), n(5) as u64);
                window(&mut g, p, q, 0);
                let id = g.create_object_from_definition(&shuffle, p, Zone::Hand);
                if reanimate == 1 {
                    g.create_object_from_definition(&living, p, Zone::Hand);
                }
                cards.put(&mut g, p, &cards.swamp, Zone::Battlefield, 9);
                cards.put(&mut g, p, &cards.forest, Zone::Graveyard, ours);
                cards.put(&mut g, p, &cards.forest, Zone::Library, library);
                let (play, _) = decide(&g, p, profile, seed, cast(id), None);
                ("L".into(), (i64::from(play), 0), (n(6), 0))
            }
            other => panic!("unknown row {other}"),
        };
        *counts.entry(key.clone()).or_default() += 1;
        if got != want {
            errors
                .entry(key)
                .or_default()
                .push(format!("{line} => {got:?}"));
        }
    }
    let total: usize = counts.values().sum();
    if only.is_empty() {
        assert_eq!(total, 15824);
    }
    let summary: Vec<_> = errors
        .iter()
        .map(|(k, v)| {
            format!(
                "{k}: {} of {} {:?}",
                v.len(),
                counts[k],
                &v[..v.len().min(6)]
            )
        })
        .collect();
    assert!(errors.is_empty(), "{summary:#?}");
}
