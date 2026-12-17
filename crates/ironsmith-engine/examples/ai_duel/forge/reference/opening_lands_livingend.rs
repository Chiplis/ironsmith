// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::cards::CardDefinition;

fn card(k: char) -> CardDefinition {
    let (name, text) = match k {
        'F' => ("Forest", "Type: Basic Land — Forest"),
        'V' => (
            "Leyline of the Void",
            "Mana cost: {2}{B}{B}\nType: Enchantment\nIf Leyline of the Void is in your opening hand, you may begin the game with it on the battlefield.\nIf a card would be put into an opponent's graveyard from anywhere, exile it instead.",
        ),
        'S' => (
            "Leyline of Singularity",
            "Mana cost: {2}{U}{U}\nType: Enchantment\nIf Leyline of Singularity is in your opening hand, you may begin the game with it on the battlefield.\nAll nonland permanents are legendary.",
        ),
        'G' => (
            "Gemstone Caverns",
            "Type: Legendary Land\nIf Gemstone Caverns is in your opening hand and you're not the starting player, you may begin the game with Gemstone Caverns on the battlefield with a luck counter on it. If you do, exile a card from your hand.\n{T}: Add {C}. If Gemstone Caverns has a luck counter on it, instead add one mana of any color.",
        ),
        'C' => (
            "Chancellor of the Annex",
            "Mana cost: {4}{W}{W}{W}\nType: Creature — Phyrexian Angel\nPower/Toughness: 5/6\nYou may reveal this card from your opening hand. If you do, when each opponent casts their first spell of the game, counter that spell unless that player pays {1}.\nFlying\nWhenever an opponent casts a spell, counter it unless that player pays {1}.",
        ),
        'M' => (
            "Urza's Mine",
            "Type: Land — Urza's Mine\n{T}: Add {C}. If you control an Urza's Power-Plant and an Urza's Tower, add {C}{C} instead.",
        ),
        'T' => (
            "Urza's Tower",
            "Type: Land — Urza's Tower\n{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
        ),
        'P' => (
            "Urza's Power Plant",
            "Type: Land — Urza's Power-Plant\n{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C} instead.",
        ),
        'X' => ("Probe Vista", "Type: Land\n{T}: Add {C}."),
        'N' => ("Probe Legend", "Type: Legendary Land\n{T}: Add {G}."),
        'K' => (
            "Flagstones of Trokair",
            "Type: Legendary Land\n{T}: Add {W}.\nWhen Flagstones of Trokair is put into a graveyard from the battlefield, you may search your library for a Plains card, put it onto the battlefield tapped, then shuffle.",
        ),
        'L' => (
            "Living End",
            "Type: Sorcery\nSuspend 3—{2}{B}{B}\nEach player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all cards they exiled this way onto the battlefield.",
        ),
        'W' => (
            "Probe Wraith",
            "Mana cost: {3}{B}{B}\nType: Creature — Wraith\nPower/Toughness: 3/4\nCycling—Pay 2 life.",
        ),
        'Y' => (
            "Probe Cycler",
            "Mana cost: {4}{G}\nType: Creature — Beast\nPower/Toughness: 4/4\nCycling {1}",
        ),
        'O' => (
            "Probe Outburst",
            "Mana cost: {2}{G}\nType: Instant\nCascade\nCreatures you control get +1/+0 until end of turn.",
        ),
        'A' => (
            "Probe Agent",
            "Mana cost: {2}{G}\nType: Creature — Human Rogue\nPower/Toughness: 2/2\nCascade",
        ),
        '2' => (
            "Probe Bear",
            "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
        ),
        '5' => (
            "Probe Giant",
            "Mana cost: {5}\nType: Creature — Giant\nPower/Toughness: 5/5",
        ),
        '3' => (
            "Probe Filler",
            "Mana cost: {3}\nType: Creature — Elemental\nPower/Toughness: 3/3",
        ),
        _ => panic!("{k}"),
    };
    compile(name, text)
}

struct Cards(std::collections::HashMap<char, CardDefinition>);
impl Cards {
    fn new() -> Self {
        Self(
            "FVSGCMTPXNKLWYOA253"
                .chars()
                .map(|k| (k, card(k)))
                .collect(),
        )
    }
    fn put(&self, g: &mut GameState, who: PlayerId, group: &str, zone: Zone) -> Vec<ObjectId> {
        group
            .chars()
            .filter(|&k| k != '-')
            .map(|k| {
                let id = g.create_object_from_definition(&self.0[&k], who, zone);
                if zone == Zone::Battlefield {
                    g.remove_summoning_sickness(id);
                }
                id
            })
            .collect()
    }
}

fn pregame(g: &GameState, id: ObjectId, first: bool) -> Option<LegalAction> {
    use ironsmith::static_abilities::PregameActionKind::*;
    let o = g.object(id)?;
    o.abilities
        .iter()
        .enumerate()
        .find_map(|(ability_index, a)| {
            let AbilityKind::Static(s) = &a.kind else {
                return None;
            };
            match s.pregame_action_kind()? {
                BeginOnBattlefield(spec) if spec.require_not_starting_player && first => None,
                BeginOnBattlefield(_) | RevealFromOpeningHand(_) => {
                    Some(LegalAction::UsePregameAction {
                        card_id: id,
                        ability_index,
                    })
                }
                _ => None,
            }
        })
}

fn cycling(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    let o = g.object(id)?;
    o.abilities
        .iter()
        .position(|a| {
            matches!(&a.kind, AbilityKind::Activated(act)
            if act.keyword == Some(ironsmith_core::ActivatedAbilityKeyword::Cycling))
        })
        .map(|ability_index| LegalAction::ActivateAbility {
            source: id,
            ability_index,
        })
}

#[test]
fn java_opening_lands_and_living_end() {
    let cards = Cards::new();
    let mut errors = vec![];
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for line in include_str!("opening_lands_livingend.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        *counts.entry(f[0]).or_default() += 1;
        let got = match f[0] {
            "O" => {
                let (mut g, p, _, _) = setup_profile(java_profile(f[1]));
                let held = cards.put(&mut g, p, f[3], Zone::Hand);
                let first = f[4] == "1";
                let mut menu: Vec<_> = held
                    .iter()
                    .filter_map(|&id| pregame(&g, id, first))
                    .collect();
                let order: String =
                    opening::opening_actions(&g, p, &menu.iter().collect::<Vec<_>>())
                        .iter()
                        .map(|a| match a {
                            LegalAction::UsePregameAction { card_id, .. } => held
                                .iter()
                                .position(|id| id == card_id)
                                .unwrap()
                                .to_string(),
                            _ => "?".into(),
                        })
                        .collect();
                let expected = order.chars().next().map(|c| {
                    menu.iter()
                        .find(|a| {
                            matches!(a, LegalAction::UsePregameAction { card_id, .. }
                            if *card_id == held[c.to_digit(10).unwrap() as usize])
                        })
                        .unwrap()
                        .clone()
                });
                menu.push(LegalAction::ContinuePregame);
                let ctx = PriorityContext::new(&g, p, menu).unwrap();
                let mut m = Memory::new(f[2].parse().unwrap());
                m.profile = java_profile(f[1]);
                let decision = priority(&g, &ctx, || 0, &mut m, &[]);
                if decision != Some(expected.unwrap_or(LegalAction::ContinuePregame)) {
                    format!("first action {decision:?}")
                } else if order.is_empty() {
                    "-".into()
                } else {
                    order
                }
            }
            "U" => {
                let (mut g, p, _, _) = setup();
                let have: Vec<char> = f[3].chars().filter(|&k| k != '-').collect();
                for (i, &k) in have.iter().enumerate() {
                    let zone = if i == 0 {
                        Zone::Battlefield
                    } else {
                        Zone::Hand
                    };
                    cards.put(&mut g, p, &k.to_string(), zone);
                }
                let options = cards.put(&mut g, p, f[2], Zone::Library);
                let mut m = Memory::new(f[1].parse().unwrap());
                land_removal::choose(&g, &options, &mut m)
                    .and_then(|id| options.iter().position(|&x| x == id))
                    .map_or("-1".into(), |i| i.to_string())
            }
            "N" => {
                let (mut g, p, q, mut ai) = setup_profile(java_profile(f[1]));
                let mine = f[3].trim_matches('-');
                g.turn.turn_number = (mine.len() * 2 + 1) as _;
                g.turn.phase = if f[6] == "1" {
                    Phase::FirstMain
                } else {
                    Phase::NextMain
                };
                cards.put(&mut g, p, f[3], Zone::Battlefield);
                cards.put(&mut g, q, f[4], Zone::Battlefield);
                let held = cards.put(&mut g, p, f[5], Zone::Hand);
                let mut actions: Vec<_> = held
                    .iter()
                    .map(|&land_id| LegalAction::PlayLand { land_id })
                    .collect();
                actions.push(LegalAction::PassPriority);
                let menu = PriorityContext::new(&g, p, actions).unwrap();
                match ai.decide_priority(&g, &menu) {
                    LegalAction::PlayLand { land_id } => {
                        held.iter().position(|&x| x == land_id).unwrap().to_string()
                    }
                    _ => "-".into(),
                }
            }
            "E" => {
                let profile = java_profile(f[1]);
                let (mut g, p, q, _) = setup_profile(profile);
                g.turn.turn_number = 7;
                let board: usize = f[4].parse().unwrap();
                cards.put(
                    &mut g,
                    p,
                    &format!("FFF{}", "2".repeat(board)),
                    Zone::Battlefield,
                );
                cards.put(&mut g, q, f[8], Zone::Battlefield);
                let grave: usize = f[3].parse().unwrap();
                cards.put(&mut g, p, &"3".repeat(grave), Zone::Graveyard);
                let size: usize = f[5][..f[5].len() - 1].parse().unwrap();
                let mut library = String::new();
                if f[5].ends_with('L') {
                    library.push('L');
                }
                while library.len() < size {
                    library.push('F');
                }
                cards.put(&mut g, p, &library, Zone::Library);
                g.players[p.index()].life = f[6].parse().unwrap();
                let held = cards.put(&mut g, p, f[7], Zone::Hand);
                let mut actions = vec![];
                for &id in &held {
                    let o = g.object(id).unwrap();
                    if mana_value(o) <= 3 {
                        actions.push(cast(id));
                    }
                    actions.extend(cycling(&g, id));
                }
                actions.push(LegalAction::PassPriority);
                let deck: Vec<_> = format!("FFF{library}")
                    .chars()
                    .map(|k| cards.0[&k].clone())
                    .collect();
                let mut m = Memory::new(f[2].parse().unwrap());
                m.profile = profile;
                m.register_deck(&deck);
                let ctx = PriorityContext::new(&g, p, actions).unwrap();
                match priority(&g, &ctx, || 0, &mut m, &[]) {
                    Some(LegalAction::CastSpell { spell_id, .. }) => {
                        format!("{}s", held.iter().position(|&x| x == spell_id).unwrap())
                    }
                    Some(LegalAction::ActivateAbility { source, .. }) => {
                        format!("{}c", held.iter().position(|&x| x == source).unwrap())
                    }
                    _ => "-".into(),
                }
            }
            "M" => {
                let profile = java_profile(f[1]);
                let lands: usize = f[2].parse().unwrap();
                let size: usize = f[3].parse().unwrap();
                let ends: usize = f[4].parse().unwrap();
                let mut m = Memory::new(7);
                m.profile = profile;
                m.redraws = f[5].parse().unwrap();
                (0..=size - ends)
                    .map(|l| {
                        let (mut g, p, _, _) = setup_profile(profile);
                        let library: String =
                            (0..32).map(|i| if i < lands { 'F' } else { '3' }).collect();
                        cards.put(&mut g, p, &library, Zone::Library);
                        let hand: String = (0..size)
                            .map(|i| {
                                if i < l {
                                    'F'
                                } else if i < l + ends {
                                    'L'
                                } else {
                                    '3'
                                }
                            })
                            .collect();
                        cards.put(&mut g, p, &hand, Zone::Hand);
                        if redraw(&g, p, lands + l, &m) {
                            '1'
                        } else {
                            '0'
                        }
                    })
                    .collect()
            }
            _ => panic!("{line}"),
        };
        if got != *f.last().unwrap() {
            errors.push((line, got));
        }
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [
            ("E", 17280),
            ("M", 288),
            ("N", 2304),
            ("O", 640),
            ("U", 432)
        ]
    );
    let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
    for (line, _) in &errors {
        *kinds.entry(&line[..1]).or_default() += 1;
    }
    assert!(
        errors.is_empty(),
        "{} differences {kinds:?}, first {:?}",
        errors.len(),
        &errors[..errors.len().min(24)]
    );
}
