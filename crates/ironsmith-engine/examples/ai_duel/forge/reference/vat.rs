// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    events::{EventCause, ZoneChangeEvent},
    game_state::StackEntry,
    triggers::TriggerEvent,
};
#[test]
fn java_imprint_and_token_copy() {
    let vat = compile(
        "Vessel",
        "Mana cost: {3}\nType: Artifact\nImprint — Whenever a nontoken creature dies, you may exile that card. If you do, return each other card exiled with Vessel to its owner's graveyard.\n{3}, {T}: Create a token that's a copy of a card exiled with Vessel. It gains haste. Exile it at the beginning of the next end step.",
    );
    let units = (1..=6)
        .map(|n| {
            let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
            if n == 3 { b.haste() } else { b }.build()
        })
        .collect::<Vec<_>>();
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("vat.txt").lines() {
        cases += 1;
        let f: Vec<_> = line
            .split_whitespace()
            .map(|n| n.parse::<usize>().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        let owner = if f[0] == 0 { p } else { q };
        let phase = f[4];
        g.turn.turn_number = 7;
        g.turn.active_player = if phase < 2 { p } else { q };
        (g.turn.phase, g.turn.step) = match phase {
            0 | 2 => (Phase::FirstMain, None),
            1 => (Phase::NextMain, None),
            3 => (Phase::Combat, Some(Step::BeginCombat)),
            4 => (Phase::Combat, Some(Step::DeclareAttackers)),
            _ => (Phase::Ending, Some(Step::End)),
        };
        let host = g.create_object_from_definition(&vat, p, Zone::Battlefield);
        if f[3] > 0 {
            let foe = g.create_object_from_definition(&units[f[3] - 1], q, Zone::Battlefield);
            g.remove_summoning_sickness(foe);
            if phase == 4 {
                let mut combat = ironsmith::CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: foe,
                    target: AttackTarget::Player(p),
                });
                g.combat = Some(combat);
            }
        }
        if f[1] > 0 {
            let imprint = g.create_object_from_definition(&units[f[1] - 1], owner, Zone::Exile);
            g.add_exiled_with_source_link(host, imprint);
        }
        let previous = g.create_object_from_definition(&units[f[2] - 1], owner, Zone::Battlefield);
        let candidate = g.move_object_by_effect(previous, Zone::Graveyard).unwrap();
        let mut entry = StackEntry::new(host, p);
        entry.is_ability = true;
        entry.ability_effects = Some(
            vat.abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap(),
        );
        entry.triggering_event = Some(TriggerEvent::new(
            ZoneChangeEvent::with_results(
                previous,
                vec![candidate],
                Zone::Battlefield,
                Zone::Graveyard,
                EventCause::effect(),
                None,
            ),
            Default::default(),
        ));
        g.stack.push(entry);
        let mut ai = ForgeController::new(7);
        ai.on_auto_pass(&g, p);
        g.pop_from_stack();
        let exile = ai.decide_boolean(&g, &BooleanContext::new(p, Some(host), ""));
        let ability_index = vat
            .abilities
            .iter()
            .position(|a| matches!(&a.kind,AbilityKind::Activated(act) if pending::vat_copy(act)))
            .expect("compiled imprint copy");
        let act = LegalAction::ActivateAbility {
            source: host,
            ability_index,
        };
        let c = PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        // Compare the two questions independently against the same imprint.
        let copy = ai.decide_priority(&g, &c) == act;
        if [exile as usize, copy as usize] != [f[5], f[6]] {
            errors.push(format!("{line} got {exile} {copy}"));
        }
    }
    assert_eq!(cases, 1380);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
