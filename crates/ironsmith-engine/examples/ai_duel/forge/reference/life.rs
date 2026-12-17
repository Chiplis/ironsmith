// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;

const CARDS: [(&str, &str); 8] = [
    (
        "Healing Salve",
        "Mana cost: {W}\nType: Instant\nTarget player gains 3 life.",
    ),
    (
        "Zuran Orb",
        "Mana cost: {0}\nType: Artifact\nSacrifice a land: You gain 2 life.",
    ),
    (
        "Sovereign's Bite",
        "Mana cost: {1}{B}\nType: Sorcery\nTarget player loses 3 life and you gain 3 life.",
    ),
    (
        "Exsanguinate",
        "Mana cost: {X}{B}{B}\nType: Sorcery\nEach opponent loses X life. You gain life equal to the life lost this way.",
    ),
    (
        "Sorin Markov",
        "Mana cost: {3}{B}{B}{B}\nType: Legendary Planeswalker — Sorin\nLoyalty: 4\n+2: Sorin Markov deals 2 damage to any target and you gain 2 life.\n−3: Target opponent's life total becomes 10.\n−7: You control target player during that player's next turn.",
    ),
    (
        "Blessed Wind",
        "Mana cost: {7}{W}{W}\nType: Sorcery\nTarget player's life total becomes 20.",
    ),
    (
        "Time Walk",
        "Mana cost: {1}{U}\nType: Sorcery\nTake an extra turn after this one.",
    ),
    (
        "Sage of Hours",
        "Mana cost: {1}{U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\nHeroic — Whenever you cast a spell that targets Sage of Hours, put a +1/+1 counter on it.\nRemove all +1/+1 counters from Sage of Hours: For each five counters removed this way, take an extra turn after this one.",
    ),
];
const DROPLET: &str = "Mana cost: {2}\nType: Artifact\nWhenever you're dealt damage, put that many charge counters on Sun Droplet.\nAt the beginning of each upkeep, you may remove a charge counter from Sun Droplet. If you do, you gain 1 life.";
const PHAGE: &str = "Mana cost: {3}{B}{B}{B}{B}\nType: Legendary Creature — Avatar Minion\nPower/Toughness: 4/4\nWhenever Phage deals combat damage to a player, that player loses the game.";
const SLIVER: &str = "Mana cost: {G}\nType: Creature — Sliver\nPower/Toughness: 1/1\nAll Sliver creatures have poisonous 1.";
const ANGEL: &str = "Mana cost: {7}\nType: Artifact Creature — Angel\nPower/Toughness: 4/4\nFlying\nYou can't lose the game and your opponents can't win the game.";

fn ability_index(
    g: &GameState,
    source: ObjectId,
    want: Option<ironsmith_core::effect_capabilities::EffectKind>,
) -> usize {
    g.object(source)
        .unwrap()
        .abilities
        .iter()
        .position(|a| match &a.kind {
            AbilityKind::Activated(act) if !act.is_mana_ability() => want.is_none_or(|k| {
                act.effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .any(|e| crate::cards::instruction(e).0.effect_kind() == k)
            }),
            _ => false,
        })
        .unwrap()
}

fn triggered(
    g: &GameState,
    id: ObjectId,
    upkeep: bool,
) -> ironsmith::resolution::ResolutionProgram {
    g.current_abilities(id)
        .unwrap()
        .into_iter()
        .find_map(|a| match a.kind {
            AbilityKind::Triggered(t)
                if upkeep == format!("{:?}", t.trigger).contains("BeginningOfUpkeep") =>
            {
                Some(t.effects)
            }
            _ => None,
        })
        .expect("compiled trigger")
}

#[test]
fn java_life_decisions() {
    use ironsmith_core::effect_capabilities::EffectKind as K;
    let cards = CARDS.map(|(name, text)| compile(name, text));
    let droplet = compile("Sun Droplet", DROPLET);
    let phage = compile("Phage the Untouchable", PHAGE);
    let sliver = compile("Virulent Sliver", SLIVER);
    let angel = compile("Platinum Angel", ANGEL);
    let plains = land("Plains", ironsmith::Subtype::Plains);
    let swamp = land("Swamp", ironsmith::Subtype::Swamp);
    let filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let unit = |n| creature("Probe", (n, n)).mana_cost(mana(3)).build();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<String, Vec<String>>::new();
    for line in include_str!("life.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        *counts.entry(f[0]).or_default() += 1;
        let (mut g, p, q, _) = setup();
        let fill = |g: &mut GameState, who, zone, total| {
            for _ in 0..total {
                g.create_object_from_definition(&filler, who, zone);
            }
        };
        let (key, got, expected) = match f[0] {
            "cast" => {
                // cast profile seed card window life other angel
                let (profile, seed, card, window) = (java_profile(f[1]), n(2), n(3), n(4));
                g.turn.turn_number = 5;
                g.turn.active_player = if window % 2 == 1 { q } else { p };
                (g.turn.phase, g.turn.step) = match window {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::Combat, Some(Step::DeclareBlockers)),
                    2 => (Phase::NextMain, None),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                g.players[p.index()].life = n(5) as i32;
                g.players[q.index()].life = n(6) as i32;
                fill(&mut g, p, Zone::Hand, 2);
                fill(&mut g, q, Zone::Hand, 2);
                fill(&mut g, p, Zone::Library, 20);
                fill(&mut g, q, Zone::Library, 20);
                for (def, total) in [(&plains, 3), (&swamp, 3)] {
                    for _ in 0..total {
                        g.create_object_from_definition(def, p, Zone::Battlefield);
                    }
                }
                let ours = g.create_object_from_definition(&unit(2), p, Zone::Battlefield);
                g.remove_summoning_sickness(ours);
                let permanent = matches!(card, 1 | 4 | 7);
                let id = g.create_object_from_definition(
                    &cards[card],
                    p,
                    if permanent {
                        Zone::Battlefield
                    } else {
                        Zone::Hand
                    },
                );
                let enemy = g.create_object_from_definition(&unit(3), q, Zone::Battlefield);
                g.remove_summoning_sickness(enemy);
                if n(7) == 1 {
                    g.create_object_from_definition(&angel, q, Zone::Battlefield);
                }
                g.update_cant_effects();
                if card == 4 {
                    set_loyalty(&mut g, id, 4);
                }
                if card == 7 {
                    g.remove_summoning_sickness(id);
                    g.add_counters(id, ironsmith::object::CounterType::PlusOnePlusOne, 5);
                }
                if window == 1 {
                    let mut c = ironsmith::CombatState::default();
                    c.attackers.push(ironsmith::AttackerInfo {
                        creature: enemy,
                        target: ironsmith::combat_state::AttackTarget::Player(p),
                    });
                    g.combat = Some(c);
                }
                let action = if permanent {
                    LegalAction::ActivateAbility {
                        source: id,
                        ability_index: ability_index(
                            &g,
                            id,
                            (card == 4).then_some(K::SetLifeTotalEffect),
                        ),
                    }
                } else {
                    cast(id)
                };
                let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
                let menu =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &menu) == action;
                let mut target = "-";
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
                let expected = f[f.len() - 3];
                let expected = if expected == "cast" { "cast" } else { "no" };
                (
                    format!("cast {card}"),
                    format!("{} {target} {x}", if play { "cast" } else { "no" }),
                    format!("{expected} {} {}", f[f.len() - 2], f[f.len() - 1]),
                )
            }
            "trigger" => {
                // trigger card combat life poison otherPoison angel mandatory
                let (card, combat) = (n(1), n(2));
                g.turn.turn_number = 5;
                (g.turn.phase, g.turn.step) = if card == 0 {
                    (Phase::Beginning, Some(Step::Upkeep))
                } else {
                    (Phase::Combat, Some(Step::CombatDamage))
                };
                g.players[p.index()].life = n(3) as i32;
                g.players[p.index()].poison_counters = n(4) as u32;
                g.players[q.index()].poison_counters = n(5) as u32;
                let host = g.create_object_from_definition(
                    [&droplet, &phage, &sliver][card],
                    p,
                    Zone::Battlefield,
                );
                g.remove_summoning_sickness(host);
                if card == 0 {
                    g.add_counters(
                        host,
                        ironsmith::object::CounterType::Charge,
                        1 + combat as u32,
                    );
                }
                if n(6) == 1 {
                    g.create_object_from_definition(&angel, q, Zone::Battlefield);
                }
                g.update_cant_effects();
                if card != 0 && combat == 1 {
                    let mut c = ironsmith::CombatState::default();
                    c.attackers.push(ironsmith::AttackerInfo {
                        creature: host,
                        target: ironsmith::combat_state::AttackTarget::Player(q),
                    });
                    g.combat = Some(c);
                }
                let mandatory = n(7) == 1;
                let got = if card == 0 && !mandatory {
                    // The optional payment is the controller's yes/no prompt.
                    let mut entry = ironsmith::game_state::StackEntry::new(host, p);
                    entry.is_ability = true;
                    entry.ability_effects = Some(triggered(&g, host, true));
                    g.stack.push(entry);
                    let mut ai = ForgeController::new(7);
                    ai.decide_boolean(&g, &BooleanContext::new(p, Some(host), ""))
                } else {
                    let program = triggered(&g, host, card == 0);
                    life::trigger(&g, p, host, &program, mandatory, Some(q)).unwrap()
                };
                (
                    format!("trigger {card}"),
                    if got { "yes" } else { "no" }.to_string(),
                    f[f.len() - 1].to_string(),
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
            list[..list.len().min(25)].join("\n")
        );
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [("cast", 5984), ("trigger", 864)]
    );
    assert!(errors.is_empty());
}
