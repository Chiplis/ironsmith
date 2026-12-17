// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{Subtype, cards::CardDefinition, game_state::StackEntry};

struct Cards {
    snapcaster: CardDefinition,
    appraiser: CardDefinition,
    terminus: CardDefinition,
    delver: CardDefinition,
    bridge: CardDefinition,
    scepter: CardDefinition,
    bolt: CardDefinition,
    counterspell: CardDefinition,
    murder: CardDefinition,
    draw: CardDefinition,
    lands: [CardDefinition; 5],
}

impl Cards {
    fn new() -> Self {
        Self {
            snapcaster: compile(
                "Snapcaster Mage",
                "Mana cost: {1}{U}\nType: Creature — Human Wizard\nPower/Toughness: 2/1\nFlash\nWhen Snapcaster Mage enters, target instant or sorcery card in your graveyard gains flashback until end of turn. The flashback cost is equal to its mana cost.",
            ),
            appraiser: compile(
                "Geological Appraiser",
                "Mana cost: {2}{R}{R}\nType: Creature — Human Artificer\nPower/Toughness: 3/2\nWhen Geological Appraiser enters, if you cast it, discover 3.",
            ),
            terminus: compile(
                "Terminus",
                "Mana cost: {4}{W}{W}\nType: Sorcery\nPut all creatures on the bottom of their owners' libraries.\nMiracle {W}",
            ),
            delver: compile(
                "Delver of Secrets",
                "Mana cost: {U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\nAt the beginning of your upkeep, look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, transform Delver of Secrets.",
            ),
            bridge: compile(
                "Mosswort Bridge",
                "Type: Land\nHideaway 4\nMosswort Bridge enters tapped.\n{T}: Add {G}.\n{G}, {T}: You may play the exiled card without paying its mana cost if creatures you control have total power 10 or greater.",
            ),
            scepter: compile(
                "Isochron Scepter",
                "Mana cost: {2}\nType: Artifact\nImprint — When Isochron Scepter enters, you may exile an instant card with mana value 2 or less from your hand.\n{2}, {T}: You may copy the exiled card. If you do, you may cast the copy without paying its mana cost.",
            ),
            bolt: compile(
                "Lightning Bolt",
                "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target.",
            ),
            counterspell: compile(
                "Counterspell",
                "Mana cost: {U}{U}\nType: Instant\nCounter target spell.",
            ),
            murder: compile(
                "Murder",
                "Mana cost: {1}{B}{B}\nType: Instant\nDestroy target creature.",
            ),
            draw: compile("Spell", "Mana cost: {2}\nType: Instant\nDraw two cards."),
            lands: [
                land("Plains", Subtype::Plains),
                land("Island", Subtype::Island),
                land("Swamp", Subtype::Swamp),
                land("Mountain", Subtype::Mountain),
                land("Forest", Subtype::Forest),
            ],
        }
    }

    fn card(&self, key: u8) -> CardDefinition {
        match key {
            b'B' => self.bolt.clone(),
            b'C' => self.counterspell.clone(),
            b'M' => self.murder.clone(),
            b'T' => self.terminus.clone(),
            b'L' => self.lands[4].clone(),
            b'1'..=b'9' => {
                let n = (key - b'0') as i32;
                creature(&format!("Threat{n}"), (n, n))
                    .mana_cost(mana(n as _))
                    .build()
            }
            _ => panic!("unknown card {key}"),
        }
    }

    // Two Islands, a Mountain and the extra lands named by the string.
    fn lands(&self, g: &mut GameState, p: PlayerId, extra: &str) {
        for i in [1, 1, 3].into_iter().chain(
            extra
                .bytes()
                .map(|k| b"WUBRG".iter().position(|&c| c == k).unwrap()),
        ) {
            g.create_object_from_definition(&self.lands[i], p, Zone::Battlefield);
        }
    }
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w == 0 { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 => (Phase::Beginning, Some(Step::Upkeep)),
        2 => (Phase::Beginning, Some(Step::Draw)),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn creatures(g: &mut GameState, cards: &Cards, who: PlayerId, n: usize) {
    for _ in 0..n {
        let id = g.create_object_from_definition(&cards.card(b'2'), who, Zone::Battlefield);
        g.remove_summoning_sickness(id);
    }
}

fn stack(g: &mut GameState, cards: &Cards, q: PlayerId, on: bool) {
    if on {
        let id = g.create_object_from_definition(&cards.draw, q, Zone::Stack);
        g.stack.push(StackEntry::new(id, q));
    }
}

fn name(g: &GameState, id: Option<ObjectId>) -> String {
    id.and_then(|id| g.object(id))
        .map_or("-".into(), |o| o.name.replace(' ', "_"))
}

fn memory(profile: &str, seed: &str) -> Memory {
    let mut m = Memory::new(seed.parse().unwrap());
    m.profile = java_profile(profile);
    m
}

fn last_activation(g: &GameState, id: ObjectId) -> usize {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .rposition(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .unwrap()
}

fn play_row(cards: &Cards, f: &[&str]) -> Vec<String> {
    let (mut g, p, q, _) = setup();
    let mut m = memory(f[1], f[2]);
    let w: usize = f[3].parse().unwrap();
    match f[0] {
        "S" => {
            let [grave, opp, st, mandatory] = [f[4], f[5], f[6], f[7]];
            stack(&mut g, cards, q, st == "1");
            let snap = g.create_object_from_definition(&cards.snapcaster, p, Zone::Battlefield);
            g.set_summoning_sick(snap);
            cards.lands(&mut g, p, "");
            let options: Vec<_> = grave
                .bytes()
                .filter(|&k| k != b'-')
                .map(|k| g.create_object_from_definition(&cards.card(k), p, Zone::Graveyard))
                .collect();
            creatures(&mut g, cards, q, opp.parse().unwrap());
            window(&mut g, p, q, w);
            assert_eq!(
                Plan::current(&g, snap, &m).strategy,
                special::Sequence::ReplaySpell
            );
            let mut req = TargetRequirementContext::single(
                "",
                options.iter().map(|&x| Target::Object(x)).collect(),
            );
            req.min_targets = usize::from(mandatory == "1" && !options.is_empty());
            let c = TargetsContext::new(p, snap, "", vec![req]);
            let chosen = play::targets(&g, &c, &mut m).unwrap_or_default();
            let id = match chosen.as_slice() {
                [Target::Object(id)] => Some(*id),
                _ => None,
            };
            if mandatory == "1" && !options.is_empty() {
                // The full prompt path answers the same as the handler.
                let mut again = memory(f[1], f[2]);
                assert_eq!(targets(&g, &c, &mut again), Some(chosen.clone()));
            }
            vec![usize::from(id.is_some()).to_string(), name(&g, id)]
        }
        "D" => {
            let host = g.create_object_from_definition(&cards.appraiser, p, Zone::Battlefield);
            g.remove_summoning_sickness(host);
            cards.lands(&mut g, p, "");
            let card =
                g.create_object_from_definition(&cards.card(f[4].as_bytes()[0]), p, Zone::Exile);
            creatures(&mut g, cards, q, f[5].parse().unwrap());
            window(&mut g, p, q, w);
            let text = format!(
                "Cast {} without paying its mana cost?",
                g.object(card).unwrap().name
            );
            let yes = boolean(&g, &BooleanContext::new(p, Some(card), text), &mut m);
            vec![usize::from(yes).to_string()]
        }
        "M" => {
            let host = g.create_object_from_definition(&cards.terminus, p, Zone::Hand);
            cards.lands(&mut g, p, if f[6] == "1" { "W" } else { "" });
            creatures(&mut g, cards, p, f[4].parse().unwrap());
            creatures(&mut g, cards, q, f[5].parse().unwrap());
            window(&mut g, p, q, w);
            let menu = SelectOptionsContext::new(
                p,
                Some(host),
                "Choose a Miracle reveal",
                vec![
                    SelectableOption::new(0, "Do not reveal using Miracle"),
                    SelectableOption::new(1, "Reveal using Miracle ({W})"),
                ],
                1,
                1,
            );
            let reveal = options(&g, &menu, &mut m) == Some(vec![1]);
            let mut again = memory(f[1], f[2]);
            let cast = boolean(
                &g,
                &BooleanContext::new(p, Some(host), "Cast Terminus for its miracle cost ({W})?"),
                &mut again,
            );
            assert_eq!(reveal, cast, "{f:?}");
            vec![usize::from(reveal).to_string()]
        }
        "V" => {
            let host = g.create_object_from_definition(&cards.delver, p, Zone::Battlefield);
            cards.lands(&mut g, p, "");
            g.create_object_from_definition(&cards.card(f[4].as_bytes()[0]), p, Zone::Library);
            window(&mut g, p, q, w);
            let yes = boolean(
                &g,
                &BooleanContext::new(p, Some(host), "You may reveal that card."),
                &mut m,
            );
            vec![usize::from(yes).to_string()]
        }
        "H" => {
            let [exiled, power, st] = [f[4], f[5], f[6]];
            stack(&mut g, cards, q, st == "1");
            let host = g.create_object_from_definition(&cards.bridge, p, Zone::Battlefield);
            cards.lands(&mut g, p, "GG");
            if power == "1" {
                let big = g.create_object_from_definition(&cards.card(b'9'), p, Zone::Battlefield);
                g.remove_summoning_sickness(big);
                g.create_object_from_definition(&cards.card(b'1'), p, Zone::Battlefield);
            }
            for k in exiled.bytes().filter(|&k| k != b'-') {
                let card = g.create_object_from_definition(&cards.card(k), p, Zone::Exile);
                g.add_exiled_with_source_link(host, card);
            }
            window(&mut g, p, q, w);
            let act = LegalAction::ActivateAbility {
                source: host,
                ability_index: last_activation(&g, host),
            };
            let ctx =
                PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
            let decision = priority(&g, &ctx, || 18, &mut m, &[]);
            vec![usize::from(decision == Some(act)).to_string()]
        }
        "I" => {
            let [imprinted, opp, st] = [f[4], f[5], f[6]];
            stack(&mut g, cards, q, st == "1");
            let host = g.create_object_from_definition(&cards.scepter, p, Zone::Battlefield);
            cards.lands(&mut g, p, "");
            let hidden: Vec<_> = imprinted
                .bytes()
                .filter(|&k| k != b'-')
                .map(|k| {
                    let card = g.create_object_from_definition(&cards.card(k), p, Zone::Exile);
                    g.add_exiled_with_source_link(host, card);
                    card
                })
                .collect();
            creatures(&mut g, cards, q, opp.parse().unwrap());
            window(&mut g, p, q, w);
            let act = LegalAction::ActivateAbility {
                source: host,
                ability_index: last_activation(&g, host),
            };
            let ctx =
                PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
            let decision = priority(&g, &ctx, || 18, &mut m, &[]);
            let offered = hidden
                .iter()
                .map(|&x| SelectableObject::new(x, g.object(x).unwrap().name.to_string()))
                .collect();
            let prompt = SelectObjectsContext::new(p, Some(host), "Choose", offered, 0, Some(1));
            let mut again = memory(f[1], f[2]);
            let chosen = objects(&g, &prompt, &mut again).unwrap_or_default();
            vec![
                usize::from(decision == Some(act)).to_string(),
                name(&g, chosen.first().copied()),
            ]
        }
        other => panic!("unknown section {other}"),
    }
}

#[test]
fn java_play_and_reveal() {
    let cards = Cards::new();
    let outputs = |s: &str| if matches!(s, "S" | "I") { 2 } else { 1 };
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("play_reveal.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = outputs(f[0]);
        let got = play_row(&cards, &f[..f.len() - n]);
        if f[f.len() - n..] != got {
            errors.push(format!("{line} got {}", got.join(" ")));
        }
        cases += 1;
    }
    if let Ok(path) = std::env::var("PLAY_ERRORS") {
        std::fs::write(path, errors.join("\n")).unwrap();
    }
    assert_eq!(cases, 6208);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}

#[test]
fn scepter_imprint_prompts_are_not_play_choices() {
    let cards = Cards::new();
    let (mut g, p, q, _) = setup();
    let host = g.create_object_from_definition(&cards.scepter, p, Zone::Battlefield);
    cards.lands(&mut g, p, "");
    let bolt = g.create_object_from_definition(&cards.bolt, p, Zone::Hand);
    let counter = g.create_object_from_definition(&cards.counterspell, p, Zone::Hand);
    window(&mut g, p, q, 0);
    let mut m = memory("Default", "0");
    let may = BooleanContext::new(
        p,
        Some(host),
        "You may exile an instant card with mana value 2 or less from your hand.",
    );
    assert_eq!(play::confirm(&g, &may, &mut m), None);
    let offered = [bolt, counter]
        .iter()
        .map(|&x| SelectableObject::new(x, g.object(x).unwrap().name.to_string()))
        .collect();
    let prompt = SelectObjectsContext::new(p, Some(host), "Choose", offered, 0, Some(1));
    assert_eq!(play::objects(&g, &prompt, &mut m), None);
}
