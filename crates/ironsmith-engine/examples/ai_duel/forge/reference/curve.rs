// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, ManaSymbol, events::EventCause};

#[test]
fn java_seven_turn_mana_curves() {
    check_turns(include_str!("curve.txt"), false, 336);
}

pub(super) fn check_turns(rows: &str, tempo: bool, count: usize) {
    let mut defs = vec![land("Forest", ironsmith::Subtype::Forest)];
    for n in 1..=5 {
        let b = creature(&format!("Threat{n}"), (n, n))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as _)]));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    if tempo {
        defs.push(compile(
            "Action6",
            "Mana cost: {1}\nType: Sorcery\nAction6 deals 2 damage to any target.",
        ));
        defs.push(compile(
            "Action7",
            "Mana cost: {2}\nType: Sorcery\nDestroy target creature.",
        ));
    }
    let rows: Vec<_> = rows.lines().collect();
    let mut errors = vec![];
    assert_eq!(rows.len(), count);
    for game in rows.chunks_exact(14) {
        let mut first = game[0].split_whitespace();
        let profile = match first.next().unwrap() {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{}", game[0]),
        };
        let cards: Vec<_> = first
            .next()
            .unwrap()
            .bytes()
            .map(|v| &defs[usize::from(v - b'0')])
            .collect();
        let (mut g, p, q, _) = setup();
        let mut threats = Vec::new();
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, profile, &[]);
        for card in &cards[..6] {
            g.create_object_from_definition(card, p, Zone::Hand);
        }
        for (i, turn) in game.chunks_exact(2).enumerate() {
            g.turn.turn_number = 2 * i as u32 + 1;
            g.create_object_from_definition(cards[i + 6], p, Zone::Hand);
            if tempo && i > 0 {
                let size = [1, 3, 2, 4, 5, 2, 6][i];
                let enemy = creature(&format!("Unit{}", i + 1), (size, size))
                    .mana_cost(mana(1))
                    .build();
                threats.push(g.create_object_from_definition(&enemy, q, Zone::Battlefield));
            }
            for id in g.battlefield.to_vec() {
                g.clear_damage(id);
                g.untap(id);
                g.remove_summoning_sickness(id);
            }
            let mut played = false;
            for (&line, phase) in turn.iter().zip([Phase::FirstMain, Phase::NextMain]) {
                g.turn.phase = phase;
                let mut result = String::new();
                for _ in 0..16 {
                    let mut open: Vec<_> = g
                        .battlefield
                        .iter()
                        .copied()
                        .filter(|&id| {
                            g.object(id).unwrap().is_land()
                                && !g.is_tapped(id)
                                && g.current_controller(id) == Some(p)
                        })
                        .collect();
                    let mut actions = Vec::new();
                    for &id in &g.players[p.index()].hand {
                        let o = g.object(id).unwrap();
                        if o.is_land() {
                            if !played {
                                actions.push(LegalAction::PlayLand { land_id: id });
                            }
                        } else if mana_value(o) as usize <= open.len()
                            && !(o.card_types.contains(&CardType::Sorcery)
                                && mana_value(o) == 2
                                && !g
                                    .battlefield
                                    .iter()
                                    .any(|&id| g.object(id).is_some_and(|o| o.is_creature())))
                        {
                            actions.push(cast(id));
                        }
                    }
                    actions.push(LegalAction::PassPriority);
                    let ctx = PriorityContext::new(&g, p, actions).unwrap();
                    let id = match ai.decide_priority(&g, &ctx) {
                        LegalAction::PlayLand { land_id } => {
                            played = true;
                            land_id
                        }
                        LegalAction::CastSpell { spell_id, .. } => spell_id,
                        LegalAction::PassPriority => break,
                        action => panic!("{action:?}"),
                    };
                    let cost = mana_value(g.object(id).unwrap());

                    for _ in 0..cost {
                        g.tap(open.pop().unwrap());
                    }
                    if g.object(id)
                        .unwrap()
                        .card_types
                        .contains(&CardType::Sorcery)
                    {
                        let damage = cost == 1;
                        result.push(if damage { '6' } else { '7' });
                        let mut legal: Vec<_> = g
                            .battlefield
                            .iter()
                            .copied()
                            .filter(|&id| g.object(id).unwrap().is_creature())
                            .map(Target::Object)
                            .collect();
                        if damage {
                            legal.extend([Target::Player(p), Target::Player(q)])
                        }
                        let prompt = TargetsContext::new(
                            p,
                            id,
                            "",
                            vec![TargetRequirementContext::single("", legal)],
                        );
                        match ai.decide_targets(&g, &prompt).as_slice() {
                            [Target::Object(victim)] => {
                                let victim = *victim;
                                let Some(index) = threats.iter().position(|&x| x == victim) else {
                                    panic!("friendly target for {line}")
                                };
                                result.push(char::from(b'A' + index as u8));
                                if damage {
                                    g.mark_damage(victim, 2)
                                }
                                if !damage
                                    || g.damage_on(victim) as i32
                                        >= g.calculated_toughness(victim).unwrap()
                                {
                                    threats.remove(index);
                                    g.move_object(victim, Zone::Graveyard, EventCause::effect())
                                        .unwrap();
                                }
                            }
                            [Target::Player(who)] if *who == q => {
                                result.push('P');
                                g.players[q.index()].life -= 2;
                            }
                            _ => panic!("unexpected target at {line}"),
                        }
                        g.move_object(id, Zone::Graveyard, EventCause::effect())
                            .unwrap();
                        continue;
                    }
                    result.push_str(&cost.to_string());
                    let permanent = g
                        .move_object(id, Zone::Battlefield, EventCause::effect())
                        .unwrap();
                    g.set_summoning_sick(permanent);
                }
                if result.is_empty() {
                    result.push('-');
                }
                if result != line.split_whitespace().last().unwrap() {
                    errors.push((line, result));
                }
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(22)]
    );
}
