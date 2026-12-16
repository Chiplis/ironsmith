// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the actual priority path with different names for the compiled
//! cards so the fixtures also check how SpecialCardAi policies are selected.
use super::*;
use ironsmith::{CastingMethod, ColorSet, ManaCost, game_state::StackEntry, object::CounterType};

#[test]
fn java_special_decisions() {
    let ring = compile(
        "Relic",
        "Mana cost: {4}\nType: Legendary Artifact\n{T}: Put a burden counter on Relic, then draw a card for each burden counter on Relic.",
    );
    let force = compile(
        "Response",
        "Mana cost: {3}{U}{U}\nType: Instant\nYou may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
    );
    let spell = compile("Spell", "Mana cost: {3}\nType: Instant\nDraw two cards.");
    let mut cases = 0;
    let mut failures = vec![];
    for line in include_str!("special.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let profile = match fields[1] {
            "Default" => Profile::Default,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let [a, b, c] = [2, 3, 4].map(|i: usize| fields[i].parse::<u32>().unwrap());
        let (mut g, p, q, mut ai) = setup_profile(profile);
        g.turn.turn_number = 6;
        g.turn.phase = Phase::NextMain;
        let mut filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
        let action = match fields[0] {
            "burden" => {
                let source = g.create_object_from_definition(&ring, p, Zone::Battlefield);
                g.add_counters(source, CounterType::Named("burden".into()), c);
                g.players[p.index()].life = b as i32;
                for _ in 0..a {
                    g.create_object_from_definition(&filler, p, Zone::Hand);
                }
                let ability_index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|ab| matches!(ab.kind, AbilityKind::Activated(_)))
                    .unwrap();
                LegalAction::ActivateAbility {
                    source,
                    ability_index,
                }
            }
            "pitch" => {
                g.turn.active_player = q;
                let id = g.create_object_from_definition(&force, p, Zone::Hand);
                assert!(!g.object(id).unwrap().alternative_casts.is_empty());
                filler.card.color_indicator = Some(if b == 1 {
                    ColorSet::BLUE
                } else {
                    ColorSet::GREEN
                });
                filler.card.mana_cost = Some(ManaCost::from_generic(c as _));
                g.create_object_from_definition(&filler, p, Zone::Hand);
                let target = g.create_object_from_definition(&spell, q, Zone::Stack);
                g.stack.push(StackEntry::new(target, q));
                if a == 0 {
                    cast(id)
                } else {
                    LegalAction::CastSpell {
                        spell_id: id,
                        from_zone: Zone::Hand,
                        casting_method: CastingMethod::Alternative(0),
                    }
                }
            }
            _ => panic!("{line}"),
        };
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let actual = ai.decide_priority(&g, &ctx) == action;
        if actual != (fields[5] == "true") {
            failures.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 288);
    assert!(
        failures.is_empty(),
        "{} differences, first {:?}",
        failures.len(),
        &failures[..failures.len().min(8)]
    );
}
