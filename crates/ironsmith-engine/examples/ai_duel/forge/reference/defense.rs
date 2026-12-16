// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_sacrifice_and_recovery_after_damage() {
    let demon = compile(
        "Threat",
        "Mana cost: {2}{B}{B}\nType: Creature — Demon\nPower/Toughness: 6/6\nFlying\nAt the beginning of each combat, any opponent may sacrifice a creature. If a player does, tap Threat and put a +1/+1 counter on it.",
    );
    let rescuer = compile(
        "Rider",
        "Mana cost: {1}{W}{W}\nType: Creature — Human Soldier\nPower/Toughness: 1/2\nTraining\nWhenever Rider trains, exile up to one other target creature from the battlefield or creature card from a graveyard.\nWhen Rider leaves the battlefield, put the exiled cards onto the battlefield under their owners' control.",
    );
    let mut count = 0;
    let mut errors = vec![];
    let group = |g: &mut GameState, p: PlayerId, z: Zone, s: &str| {
        s.bytes()
            .filter(|&c| c != b'-')
            .map(|ch| {
                let n = if ch.is_ascii_digit() {
                    (ch - b'0').into()
                } else {
                    1
                };
                let card = creature("Probe", (n, n)).mana_cost(mana(3));
                let def = match ch {
                    b'F' | b'T' => card.flying(),
                    b'R' => card.reach(),
                    _ => card,
                }
                .build();
                let id = g.create_object_from_definition(&def, p, z);
                if ch == b'T' {
                    g.tap(id);
                }
                id
            })
            .collect::<Vec<_>>()
    };
    for line in include_str!("defense.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let [p, q, r] = [0, 1, 2].map(PlayerId::from_index);
        let mut ai = ForgeController::new(7);
        ai.set_seat(
            p,
            PROFILES
                .iter()
                .find(|(v, _)| format!("{v:?}") == f[1])
                .unwrap()
                .0,
            &[],
        );
        g.turn.turn_number = 8;
        g.turn.phase = Phase::Combat;
        let got = if f[0] == "D" {
            group(&mut g, p, Zone::Battlefield, f[2]);
            let id = g.create_object_from_definition(&demon, q, Zone::Battlefield);
            if count == 1 {
                assert_eq!(
                    Plan::current(&g, id, &Memory::new(7)).strategy,
                    special::Sequence::Demon
                );
            }
            g.players[p.index()].life = f[3].parse().unwrap();
            g.turn.active_player = if f[4] == "1" { p } else { q };
            g.turn.step = Some(Step::BeginCombat);
            if f[4] == "3" {
                g.set_summoning_sick(id);
            } else {
                g.remove_summoning_sickness(id);
            }
            if f[4] == "2" {
                g.tap(id);
            }
            i32::from(ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), "Sacrifice?")))
        } else {
            g.turn.active_player = p;
            g.turn.step = Some(Step::DeclareAttackers);
            let id = g.create_object_from_definition(&rescuer, p, Zone::Battlefield);
            assert!(exile::savior(&g, id));
            let mut board = group(&mut g, p, Zone::Graveyard, f[2]);
            board.extend(group(&mut g, q, Zone::Battlefield, f[3]));
            board.extend(group(&mut g, r, Zone::Battlefield, f[4]));
            g.players[p.index()].life = f[5].parse().unwrap();
            if f[6] != "0" {
                let history = if f[6] == "1" {
                    &mut g.turn_store.turn_history
                } else {
                    &mut g.turn_store.previous_turn_history
                };
                history.record_event(
                    &ironsmith::triggers::TriggerEvent::new(
                        ironsmith::events::LifeLossEvent::new(p, 2, false),
                        Default::default(),
                    ),
                    None,
                    None,
                );
            }
            let legal = board.iter().copied().map(Target::Object).collect();
            let mut req = TargetRequirementContext::single("", legal);
            req.min_targets = 0;
            let c = TargetsContext::new(p, id, "", vec![req]);
            match ai.decide_targets(&g, &c).as_slice() {
                [Target::Object(id)] => board.iter().position(|v| v == id).unwrap() as i32,
                [] => -1,
                _ => -2,
            }
        };
        if got != f.last().unwrap().parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"))
        }
    }
    assert_eq!(count, 2368);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
