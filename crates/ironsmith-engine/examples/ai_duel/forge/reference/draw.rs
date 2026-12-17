// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

const SPELLS: [(&str, &str); 4] = [
    (
        "Sign in Blood",
        "Mana cost: {B}{B}\nType: Sorcery\nTarget player draws two cards and loses 2 life.",
    ),
    (
        "Night's Whisper",
        "Mana cost: {1}{B}\nType: Sorcery\nYou draw two cards and you lose 2 life.",
    ),
    (
        "Words of Wisdom",
        "Mana cost: {1}{U}\nType: Instant\nYou draw two cards, then each other player draws a card.",
    ),
    (
        "Stroke of Genius",
        "Mana cost: {X}{2}{U}\nType: Instant\nTarget player draws X cards.",
    ),
];
const MANIAC: &str = "Mana cost: {2}{U}\nType: Creature — Human Wizard\nPower/Toughness: 2/2\nIf you would draw a card while your library has no cards in it, you win the game instead.";
const VISE: &str = "Mana cost: {1}\nType: Artifact\nAs Black Vise enters, choose an opponent.\nAt the beginning of the chosen player's upkeep, Black Vise deals X damage to that player, where X is the number of cards in their hand minus 4.";
const BARGAIN: &str =
    "Mana cost: {4}{B}{B}\nType: Enchantment\nSkip your draw step.\nPay 1 life: Draw a card.";
const NECRO: &str = "Mana cost: {B}{B}{B}\nType: Enchantment\nPay 1 life: Exile the top card of your library face down. Put that card into your hand at the beginning of your next end step.";

fn activation(g: &GameState, source: ObjectId) -> LegalAction {
    let ability_index = g
        .object(source)
        .unwrap()
        .abilities
        .iter()
        .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .unwrap();
    LegalAction::ActivateAbility {
        source,
        ability_index,
    }
}

#[test]
fn java_draw_decisions() {
    use crate::finishers::tests::land;
    use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;
    let spells = SPELLS.map(|(name, text)| compile(name, text));
    let maniac = compile("Laboratory Maniac", MANIAC);
    let vise = compile("Black Vise", VISE);
    let bargain = compile("Yawgmoth's Bargain", BARGAIN);
    let necro = compile("Necropotence", NECRO);
    let truce = compile(
        "Truce",
        "Mana cost: {2}{W}\nType: Instant\nEach player may draw up to two cards. For each card less than two a player draws this way, that player gains 2 life.",
    );
    let optional = compile(
        "Thought",
        "Mana cost: {1}{U}\nType: Sorcery\nDraw up to three cards.",
    );
    let island = land("Island", ironsmith::Subtype::Island);
    let swamp = land("Swamp", ironsmith::Subtype::Swamp);
    let filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<&str, Vec<String>>::new();
    for line in include_str!("draw.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        *counts.entry(f[0]).or_default() += 1;
        let (mut g, p, q, _) = setup();
        let fill = |g: &mut GameState, who, zone, total| {
            for _ in 0..total {
                g.create_object_from_definition(&filler, who, zone);
            }
        };
        let got = match f[0] {
            "cast" | "maniac" => {
                // cast: profile seed card window life library hand
                // maniac: card window side present library hand
                let (profile, seed, card, window, life, library, hand, owner, other) =
                    if f[0] == "cast" {
                        let lib = n(6);
                        (java_profile(f[1]), n(2), n(3), n(4), n(5), lib, n(7), 0, 40)
                    } else {
                        let side = n(3);
                        let owner = if n(4) == 0 { 0 } else { side + 1 };
                        let (mine, theirs) = if side == 0 { (n(5), 40) } else { (40, n(5)) };
                        (
                            Profile::Default,
                            0,
                            n(1),
                            n(2),
                            20,
                            mine,
                            n(6),
                            owner,
                            theirs,
                        )
                    };
                g.turn.turn_number = 5;
                g.turn.active_player = if window == 2 { q } else { p };
                (g.turn.phase, g.turn.step) = match window {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::NextMain, None),
                    2 => (Phase::Ending, Some(Step::End)),
                    _ => (Phase::Beginning, Some(Step::Upkeep)),
                };
                g.players[p.index()].life = life as i32;
                fill(&mut g, p, Zone::Hand, hand - 1);
                fill(&mut g, q, Zone::Hand, 3);
                fill(&mut g, p, Zone::Library, library);
                fill(&mut g, q, Zone::Library, other);
                for (def, total) in [(&island, 4), (&swamp, 3)] {
                    for _ in 0..total {
                        g.create_object_from_definition(def, p, Zone::Battlefield);
                    }
                }
                if owner > 0 {
                    let id = g.create_object_from_definition(
                        &maniac,
                        if owner == 1 { p } else { q },
                        Zone::Battlefield,
                    );
                    g.remove_summoning_sickness(id);
                }
                let id = g.create_object_from_definition(&spells[card], p, Zone::Hand);
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                let action = cast(id);
                let menu =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &menu) == action;
                let mut target = "-";
                let mut x = -1i64;
                if play {
                    let program = g.object(id).unwrap().spell_effect.clone().unwrap();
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
                            [Target::Player(x)] if *x == p => "self",
                            [Target::Player(x)] if *x == q => "foe",
                            _ => "?",
                        };
                    }
                    if card == 3 {
                        let mut menu = NumberContext::new(p, Some(id), 0, 99, "");
                        menu.is_x_value = true;
                        x = i64::from(ai.decide_number(&g, &menu));
                    }
                }
                let decision = if play { "cast" } else { "no" };
                let expected = f[f.len() - 3];
                let expected = if expected == "cast" { "cast" } else { "no" };
                (
                    format!("{decision} {target} {x}"),
                    format!("{expected} {} {}", f[f.len() - 2], f[f.len() - 1]),
                )
            }
            "necro" | "bargain" => {
                // necro: bargain vise hand pending library phase
                // bargain: vise hand library phase
                let necro_row = f[0] == "necro";
                let (has_bargain, has_vise, hand, pending, library, phase) = if necro_row {
                    (n(1), n(2), n(3), n(4), n(5), n(6))
                } else {
                    (1, n(1), n(2), 0, n(3), n(4))
                };
                g.turn.turn_number = 6;
                g.turn.active_player = if phase < 2 { p } else { q };
                (g.turn.phase, g.turn.step) = match (necro_row, phase) {
                    (_, 0) => (Phase::FirstMain, None),
                    (true, 3) | (false, 2) => (Phase::Ending, Some(Step::End)),
                    _ => (Phase::NextMain, None),
                };
                fill(&mut g, p, Zone::Library, library);
                fill(&mut g, p, Zone::Hand, hand);
                let source = if necro_row {
                    let source = g.create_object_from_definition(&necro, p, Zone::Battlefield);
                    for _ in 0..pending {
                        let id = g.create_object_from_definition(&filler, p, Zone::Exile);
                        g.set_face_down(id);
                        g.add_exiled_with_source_link(source, id);
                    }
                    if has_bargain == 1 {
                        g.create_object_from_definition(&bargain, p, Zone::Battlefield);
                    }
                    source
                } else {
                    g.create_object_from_definition(&bargain, p, Zone::Battlefield)
                };
                if has_vise == 1 {
                    g.create_object_from_definition(&vise, q, Zone::Battlefield);
                }
                let action = activation(&g, source);
                let mut ai = Agent::new([Seat::Forge(Profile::Default); 2], 7, false);
                let menu =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &menu) == action;
                (play.to_string(), f[f.len() - 1].to_string())
            }
            "truce" | "optional" => {
                let truce_row = f[0] == "truce";
                let who = if truce_row && n(1) == 1 { q } else { p };
                g.turn.turn_number = 6;
                g.turn.phase = Phase::NextMain;
                if truce_row {
                    g.players[who.index()].life = n(2) as i32;
                    fill(&mut g, who, Zone::Hand, n(3));
                } else {
                    if n(1) == 1 {
                        g.create_object_from_definition(&maniac, p, Zone::Battlefield);
                    }
                    fill(&mut g, p, Zone::Library, n(2));
                    fill(&mut g, p, Zone::Hand, n(3));
                }
                let id = g.create_object_from_definition(
                    if truce_row { &truce } else { &optional },
                    p,
                    Zone::Stack,
                );
                let menu = NumberContext::new(who, Some(id), 0, if truce_row { 2 } else { 3 }, "");
                let answer = choices::number(&g, &menu, &mut Memory::new(7));
                (answer.to_string(), f[f.len() - 1].to_string())
            }
            _ => panic!("{line}"),
        };
        if got.0 != got.1 {
            errors
                .entry(f[0])
                .or_default()
                .push(format!("{line} => {}", got.0));
        }
    }
    for (kind, list) in &errors {
        eprintln!(
            "{kind}: {} differences\n{}",
            list.len(),
            list[..list.len().min(40)].join("\n")
        );
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [
            ("bargain", 144),
            ("cast", 3456),
            ("maniac", 144),
            ("necro", 576),
            ("optional", 40),
            ("truce", 90)
        ]
    );
    assert!(errors.is_empty());
}
