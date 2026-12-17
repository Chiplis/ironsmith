// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;

const CARDS: [(&str, &str); 9] = [
    (
        "Glimpse the Unthinkable",
        "Mana cost: {U}{B}\nType: Sorcery\nTarget player mills ten cards.",
    ),
    (
        "Doorkeeper",
        "Mana cost: {1}{U}\nType: Creature — Homunculus\nPower/Toughness: 0/4\nDefender\n{2}{U}, {T}: Target player mills X cards, where X is the number of creatures with defender you control.",
    ),
    (
        "Psychic Drain",
        "Mana cost: {X}{U}{B}\nType: Sorcery\nTarget player mills X cards and you gain X life.",
    ),
    (
        "Liliana, the Last Hope",
        "Mana cost: {1}{B}{B}\nType: Legendary Planeswalker — Liliana\nLoyalty: 3\n+1: Up to one target creature gets -2/-1 until your next turn.\n−2: Mill two cards, then you may return a creature card from your graveyard to your hand.",
    ),
    (
        "Ghoulcaller's Bell",
        "Mana cost: {1}\nType: Artifact\n{T}: Each player mills a card.",
    ),
    (
        "Reflection",
        "Mana cost: {1}{U}\nType: Instant\nMill three cards.",
    ),
    (
        "Flood of Memories",
        "Mana cost: {X}{U}\nType: Sorcery\nEach player mills X cards.",
    ),
    (
        "Jace, the Perfected Mind",
        "Mana cost: {2}{U}{U}\nType: Legendary Planeswalker — Jace\nLoyalty: 5\n+1: Until your next turn, up to one target creature gets -3/-0.\n−2: Target player mills three cards. Then if a graveyard has twenty or more cards in it, you draw three cards. Otherwise, you draw a card.\n−X: Target player mills three times X cards.",
    ),
    (
        "Tidal Rally",
        "Mana cost: {1}{U}\nType: Sorcery\nTarget player mills two cards. Creatures you control get +1/+0 until end of turn.",
    ),
];
const TRIGGER: &str = "Mana cost: {2}\nType: Artifact\nAt the beginning of your upkeep, target player mills three cards.";

// The activated ability whose instructions mill: the first one, or the
// last one (Jace's -X).
fn mill_ability(g: &GameState, id: ObjectId, last: bool) -> usize {
    let mut mills = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| match &a.kind {
            AbilityKind::Activated(act) if !act.is_mana_ability() => {
                format!("{:?}", act.effects).contains("Mill")
            }
            _ => false,
        })
        .map(|(i, _)| i);
    if last { mills.last() } else { mills.next() }.unwrap()
}

#[test]
fn java_mill_decisions() {
    let cards = CARDS.map(|(name, text)| compile(name, text));
    let trigger = compile("Millwatch", TRIGGER);
    let island = land("Island", ironsmith::Subtype::Island);
    let swamp = land("Swamp", ironsmith::Subtype::Swamp);
    let filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<String, Vec<String>>::new();
    for line in include_str!("mill.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        *counts.entry(f[0]).or_default() += 1;
        let (mut g, p, q, _) = setup();
        let fill = |g: &mut GameState, who, zone, total| {
            for _ in 0..total {
                g.create_object_from_definition(&filler, who, zone);
            }
        };
        g.turn.turn_number = 5;
        let (key, got, expected) = match f[0] {
            "cast" => {
                // cast profile seed card window mine theirs creature
                let (profile, seed, card, window) = (java_profile(f[1]), n(2), n(3), n(4));
                g.turn.active_player = if window == 2 { q } else { p };
                (g.turn.phase, g.turn.step) = match window {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::NextMain, None),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                fill(&mut g, p, Zone::Library, n(5));
                fill(&mut g, q, Zone::Library, n(6));
                // Tidal Rally's creature column is a creature on our
                // battlefield instead.
                if card == 8 {
                    fill(&mut g, p, Zone::Battlefield, n(7));
                } else {
                    fill(&mut g, p, Zone::Graveyard, n(7));
                }
                for def in [&island, &swamp] {
                    for _ in 0..6 {
                        g.create_object_from_definition(def, p, Zone::Battlefield);
                    }
                }
                let permanent = matches!(card, 1 | 3 | 4 | 7);
                let id = g.create_object_from_definition(
                    &cards[card],
                    p,
                    if permanent {
                        Zone::Battlefield
                    } else {
                        Zone::Hand
                    },
                );
                g.remove_summoning_sickness(id);
                if card == 3 {
                    set_loyalty(&mut g, id, 3);
                }
                if card == 7 {
                    set_loyalty(&mut g, id, 5);
                }
                g.update_cant_effects();
                let action = if permanent {
                    LegalAction::ActivateAbility {
                        source: id,
                        ability_index: mill_ability(&g, id, card == 7),
                    }
                } else {
                    cast(id)
                };
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                let menu =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &menu) == action;
                let mut target = -1;
                let mut x = -1i64;
                if play {
                    let program = match &action {
                        LegalAction::ActivateAbility { ability_index, .. } => {
                            match &g.object(id).unwrap().abilities[*ability_index].kind {
                                AbilityKind::Activated(a) => a.effects.clone(),
                                _ => unreachable!(),
                            }
                        }
                        _ => (*g.object(id).unwrap().spell_effect.clone().unwrap()).clone(),
                    };
                    let reqs = extract_target_requirements_from_program_with_modes(
                        &g,
                        &program,
                        p,
                        Some(id),
                        None,
                    );
                    if let [req] = reqs.as_slice() {
                        let menu = TargetsContext::new(
                            p,
                            id,
                            "",
                            vec![TargetRequirementContext::single(
                                "",
                                req.legal_targets.clone(),
                            )],
                        );
                        target = match ai.decide_targets(&g, &menu).as_slice() {
                            [Target::Player(x)] if *x == p => 0,
                            [Target::Player(x)] if *x == q => 1,
                            _ => -2,
                        };
                    }
                    if matches!(card, 2 | 6 | 7) {
                        // Jace's X is bounded by its loyalty.
                        let max = if card == 7 { 5 } else { 99 };
                        let mut menu = NumberContext::new(p, Some(id), 0, max, "");
                        menu.is_x_value = true;
                        x = i64::from(ai.decide_number(&g, &menu));
                    }
                }
                (
                    format!("cast {card} window {window}"),
                    format!("{} {target} {x}", if play { "cast" } else { "no" }),
                    f[f.len() - 3..].join(" "),
                )
            }
            "trigger" => {
                // trigger mine theirs mandatory
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Beginning, Some(Step::Upkeep));
                fill(&mut g, p, Zone::Library, n(1));
                fill(&mut g, q, Zone::Library, n(2));
                let host = g.create_object_from_definition(&trigger, p, Zone::Battlefield);
                let program = g
                    .current_abilities(host)
                    .unwrap()
                    .into_iter()
                    .find_map(|a| match a.kind {
                        AbilityKind::Triggered(t) => Some(t.effects),
                        _ => None,
                    })
                    .expect("compiled trigger");
                let answer = mill::trigger(&g, p, host, &program, n(3) == 1);
                let who = match answer {
                    Some(Some(x)) if x == p => 0,
                    Some(Some(x)) if x == q => 1,
                    _ => -1,
                };
                (
                    "trigger".to_string(),
                    format!("{} {who}", if answer.is_some() { "yes" } else { "no" }),
                    f[f.len() - 2..].join(" "),
                )
            }
            _ => panic!("{line}"),
        };
        if got != expected {
            errors
                .entry(key)
                .or_default()
                .push(format!("{line} => {got}"));
        }
    }
    for (kind, list) in &errors {
        eprintln!(
            "{kind}: {} differences\n{}",
            list.len(),
            list[..list.len().min(12)].join("\n")
        );
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [("cast", 10752), ("trigger", 24)]
    );
    assert!(errors.is_empty());
}
