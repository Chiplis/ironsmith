// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{CardId, card::LinkedFaceLayout, object::CounterType};

#[test]
fn java_transform_decisions() {
    let mut count = 0;
    let mut errors = [0; 3];
    let mut prior = None;
    let (mut base, p, q, _) = setup_profile(Profile::Default);
    let mut id = ObjectId::new();
    let mut fronts = std::collections::HashMap::new();
    for line in include_str!("transform.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let key = (f[0], f[1], f[2], f[3], f[4]);
        if prior != Some(key) {
            prior = Some(key);
            base = setup_profile(Profile::Default).0;
            let (a, b, skill, legend, blocker) = key;
            let front=fronts.entry((a,legend>=4)).or_insert_with(||{
                let kind=if legend>=4{"Legendary Creature"}else{"Creature"};
                let mut face=compile("Day",&format!("Mana cost: {{3}}\nType: {kind}\nPower/Toughness: {a}/{a}\n{{0}}: Transform this creature.\nAt the beginning of your upkeep, you may transform this creature."));
                face.card.id=CardId::from_raw(998150);
                face.card.linked_face_layout=LinkedFaceLayout::TransformLike;
                face.card.other_face=Some(CardId::from_raw(998151));
                face.card.other_face_name=Some("Night".into());
                face
            });
            let c = creature("Night", (b, b));
            let c = if legend > 0 {
                c.supertypes(vec![ironsmith::Supertype::Legendary])
            } else {
                c
            };
            let mut back = match skill {
                1 => c.flying(),
                2 => c.first_strike(),
                3 => c.deathtouch(),
                4 => c.defender(),
                _ => c,
            }
            .build();
            back.card.id = CardId::from_raw(998151);
            back.card.linked_face_layout = LinkedFaceLayout::TransformLike;
            back.card.other_face = Some(front.card.id);
            back.card.other_face_name = Some("Day".into());
            base.register_linked_face_definition(front);
            base.register_linked_face_definition(&back);
            id = base.create_object_from_definition(front, p, Zone::Battlefield);
            base.remove_summoning_sickness(id);
            if legend >= 2 {
                let copy = creature("Night", (2, 2))
                    .supertypes(vec![ironsmith::Supertype::Legendary])
                    .mana_cost(mana(3))
                    .build();
                base.create_object_from_definition(&copy, p, Zone::Battlefield);
            }
            if legend == 3 || legend == 5 {
                base.add_counters(id, CounterType::Ki, 1);
            }
            if blocker > 0 {
                let other = base.create_object_from_definition(
                    &creature("Unit", (blocker, blocker))
                        .mana_cost(mana(3))
                        .build(),
                    q,
                    Zone::Battlefield,
                );
                base.remove_summoning_sickness(other);
            }
        }
        let mut g = base.clone();
        match f[5] {
            1 => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                let mut combat = ironsmith::CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: id,
                    target: AttackTarget::Player(q),
                });
                combat.block_declaration_complete = true;
                g.combat = Some(combat);
            }
            2 => g.turn.phase = Phase::NextMain,
            _ => (),
        }
        let mut m = Memory::new(7);
        let act = g
            .object(id)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a),
                _ => None,
            })
            .unwrap();
        let (score, _) = spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut m);
        let confirm = choices::boolean(&g, &BooleanContext::new(p, Some(id), ""), &mut m);
        assert!(!g.is_transformed_permanent(id));
        let got = [i32::from(score > 0), i32::from(confirm), m.roll(100) as i32];
        for i in 0..3 {
            if got[i] != f[i + 6] {
                if errors[i] < 8 {
                    let mut after = g.clone();
                    assert!(after.transform_permanent(id).unwrap());
                    eprintln!(
                        "{i} {line} {got:?} before={} after={}",
                        body(&g, id).value,
                        body(&after, id).value
                    );
                }
                errors[i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 3240);
    assert_eq!(errors, [0; 3]);
}
