// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_nonbasic_damage_and_deferred_draws() {
    let damage = compile(
        "Scorch",
        "Mana cost: {1}{R}\nType: Instant\nScorch deals damage to each player equal to twice the number of nonbasic lands that player controls.",
    );
    let necro = compile(
        "Debt",
        "Mana cost: {B}{B}{B}\nType: Enchantment\nPay 1 life: Exile the top card of your library face down. Put that card into your hand at the beginning of your next end step.",
    );
    let basic = compile("Forest", "Type: Basic Land — Forest");
    let land = compile("Grove", "Type: Land\n{T}: Add {G}.");
    let unit = creature("Unit", (1, 1)).build();
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("resources.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<u32>().unwrap();
        let (mut g, p, q, mut agent) = setup();
        g.turn.phase = Phase::NextMain;
        let action = match f[0] {
            "lands" => {
                g.turn.turn_number = n(1);
                for (who, count, life) in [(p, n(2), n(4)), (q, n(3), n(5))] {
                    g.players[who.index()].life = life as i32;
                    g.create_object_from_definition(&basic, who, Zone::Battlefield);
                    for _ in 0..count {
                        g.create_object_from_definition(&land, who, Zone::Battlefield);
                    }
                }
                cast(g.create_object_from_definition(&damage, p, Zone::Hand))
            }
            "exile" => {
                g.turn.turn_number = 6;
                let phase = n(4);
                if phase >= 2 {
                    g.turn.active_player = q
                }
                if phase == 0 {
                    g.turn.phase = Phase::FirstMain
                }
                if phase == 3 {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End)
                }
                for _ in 0..n(1) {
                    g.create_object_from_definition(&unit, p, Zone::Library);
                }
                for _ in 0..n(2) {
                    g.create_object_from_definition(&unit, p, Zone::Hand);
                }
                let source = g.create_object_from_definition(&necro, p, Zone::Battlefield);
                for _ in 0..n(3) {
                    let id = g.create_object_from_definition(&unit, p, Zone::Exile);
                    g.set_face_down(id);
                    g.add_exiled_with_source_link(source, id);
                }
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
            _ => panic!("{line}"),
        };
        let menu =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        if (agent.decide_priority(&g, &menu) == action) != (*f.last().unwrap() == "true") {
            errors.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 1140);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(10)]
    );
}
