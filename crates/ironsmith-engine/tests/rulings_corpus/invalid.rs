//! Announce legal targets and compare the same stack with and without a
//! response. Shared checks use a real targeted spell for a generic ruling
//! printed on many cards that do not themselves take targets.
use super::*;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::decisions::context::PartitionContext;
use ironsmith::game_loop::{
    build_target_assignments, extract_target_requirements_from_program_with_modes,
    resolve_stack_entry_with, validate_stack_entry_targets,
};
use ironsmith::{
    DecisionMaker, Effect, EffectContext, ManaCost, ObjectKind, StackEntry, Subtype, Target,
};

fn representative(kind: &str) -> CardDefinition {
    let (name, route) = match kind {
        "clue" => ("Auspicious Arrival", "auspicious-arrival"),
        "food" => ("Bake into a Pie", "bake-into-a-pie"),
        "role" => ("Monstrous Rage", "monstrous-rage"),
        "ring" => ("Claim the Precious", "claim-the-precious"),
        "jace" => ("No Admittance", "no-admittance"),
        "mutagen" => ("Return to the Sewers", "return-to-the-sewers"),
        "junk" => ("Break Down", "break-down"),
        "blood" => ("Grisly Ritual", "grisly-ritual"),
        "discover" => ("Daring Discovery", "daring-discovery"),
        "proliferate" => ("Atomize", "atomize"),
        "earthbend" => ("Earthbending Lesson", "earthbending-lesson"),
        "scry" => ("Magma Jet", "magma-jet"),
        "surveil" => ("Deadly Visit", "deadly-visit"),
        "multiple" => ("Cone of Flame", "cone-of-flame"),
        _ => unreachable!(),
    };
    subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

struct LibraryChoices(usize);
impl DecisionMaker for LibraryChoices {
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        self.0 += 1;
        vec![]
    }
}

fn stack(g: &mut GameState, def: &CardDefinition, choices: &[&[ObjectId]]) -> Vec<ObjectId> {
    let spell = g.create_object_from_definition(def, A, Zone::Stack);
    let requirements = extract_target_requirements_from_program_with_modes(
        g,
        def.spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    let mut entry = StackEntry::new(spell, A);
    let (ids, assignments) = choices
        .iter()
        .find_map(|&choice| {
            let targets = choice
                .iter()
                .copied()
                .map(Target::Object)
                .collect::<Vec<_>>();
            if requirements.len() == 1
                && !targets
                    .iter()
                    .all(|t| requirements[0].legal_targets.contains(t))
            {
                return None;
            }
            build_target_assignments(&requirements, &targets, 0)
                .ok()
                .map(|a| (choice.to_vec(), a))
        })
        .expect("no legal target in fixture");
    if def.card.name == "Grisly Ritual" {
        assert!(build_target_assignments(&requirements, &[], 0).is_err());
    }
    entry.targets = ids.iter().copied().map(Target::Object).collect();
    entry.target_assignments = assignments;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
    ids
}

fn multiple(def: &CardDefinition) {
    let mut base = game();
    let ids = [
        creature(&mut base, "One", 1, 9),
        creature(&mut base, "Two", 2, 9),
        creature(&mut base, "Three", 3, 9),
    ];
    stack(&mut base, def, &[&ids]);
    for mask in [0u8, 1, 2, 3, 5, 6, 7] {
        let mut g = base.clone();
        for (i, id) in ids.iter().enumerate() {
            if mask & (1 << i) != 0 {
                use ironsmith::continuous::EffectTarget;
                use ironsmith::effects::ApplyContinuousEffect;
                use ironsmith::{EffectExecutor, Modification, StaticAbility, Until};
                ApplyContinuousEffect::new(
                    EffectTarget::Specific(*id),
                    Modification::AddAbility(StaticAbility::shroud()),
                    Until::EndOfTurn,
                )
                .execute(&mut g, &mut EffectContext::new_default(*id, A))
                .unwrap();
            }
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(
            validate_stack_entry_targets(&g, g.stack.last().unwrap())
                .unwrap()
                .2,
            mask == 7
        );
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(
                g.damage_on(*id),
                if mask & (1 << i) == 0 {
                    i as u32 + 1
                } else {
                    0
                }
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    let shared = c.scenario.strip_prefix("shared:");
    let kind = shared.unwrap_or(c.scenario.as_str());
    let example = shared.map(representative);
    let def = example.as_ref().unwrap_or(&c.def);
    if kind == "multiple" {
        return multiple(def);
    }
    let mut base = game();
    // The ruling on this sweeper describes targeted investigation in
    // general. Verify that the sweeper investigates even on an empty board,
    // then exercise the contrasting targeted spell below.
    if c.name == "Eliminate the Impossible" && kind == "clue" {
        let mut empty = game();
        stack(&mut empty, &c.def, &[&[]]);
        resolve_stack_entry_with(&mut empty, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(empty.battlefield.len(), 1);
        assert!(empty.current_has_subtype(empty.battlefield[0], Subtype::Clue));
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Test construct")
        .card_types(vec![
            CardType::Creature,
            CardType::Artifact,
            CardType::Enchantment,
        ])
        .subtypes(vec![Subtype::Vampire, Subtype::Wizard])
        .with_ability(ironsmith::Ability::static_ability(
            ironsmith::StaticAbility::flying(),
        ))
        .power_toughness(PowerToughness::fixed(4, 8))
        .build();
    let enemy = base.create_object_from_definition(&d, B, Zone::Battlefield);
    let own = base.create_object_from_definition(&d, A, Zone::Battlefield);
    base.tap(enemy);
    if def.card.name == "Oblivion's Hunger" {
        base.add_counters(own, CounterType::PlusOnePlusOne, 1);
    }
    if def.card.name == "Feast of Blood" {
        base.create_object_from_definition(&d, A, Zone::Battlefield);
    }
    let yard = base.create_object_from_definition(&d, A, Zone::Graveyard);
    let land = base.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Test land")
            .card_types(vec![CardType::Land])
            .build(),
        A,
        Zone::Battlefield,
    );
    let witness = creature(&mut base, "Witness", 1, 4);
    base.add_counters(witness, CounterType::PlusOnePlusOne, 1);
    let top = CardDefinitionBuilder::new(CardId::new(), "Discovery hit")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    for _ in 0..5 {
        base.create_object_from_definition(&top, A, Zone::Library);
        base.create_object_from_definition(&top, B, Zone::Library);
    }
    if kind == "discover" || def.card.name == "Mourner's Surprise" {
        let mut no_targets = base.clone();
        stack(&mut no_targets, def, &[&[]]);
        resolve_stack_entry_with(&mut no_targets, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        if kind == "discover" {
            assert_eq!(no_targets.player(A).unwrap().library.len(), 4);
        } else {
            assert!(
                no_targets
                    .battlefield
                    .iter()
                    .any(|&id| no_targets.object(id).unwrap().kind == ObjectKind::Token)
            );
        }
    }
    let chosen = if kind.starts_with("land_") || kind == "earthbend" {
        stack(&mut base, def, &[&[land]])
    } else if kind == "grave_token" {
        stack(&mut base, def, &[&[yard]])
    } else {
        stack(&mut base, def, &[&[enemy], &[own]])
    };
    let target = chosen[0];
    for legal in [true, false] {
        let mut g = base.clone();
        if !legal {
            if kind == "earthbend" {
                use ironsmith::continuous::EffectTarget;
                use ironsmith::effects::ApplyContinuousEffect;
                use ironsmith::{EffectExecutor, Modification, StaticAbility, Until};
                ApplyContinuousEffect::new(
                    EffectTarget::Specific(target),
                    Modification::AddAbility(StaticAbility::shroud()),
                    Until::EndOfTurn,
                )
                .execute(&mut g, &mut EffectContext::new_default(witness, A))
                .unwrap();
                g.refresh_continuous_state().unwrap();
            } else {
                g.move_object_by_effect(target, Zone::Exile).unwrap();
            }
        }
        assert_eq!(
            validate_stack_entry_targets(&g, g.stack.last().unwrap())
                .unwrap()
                .2,
            !legal
        );
        let mut partitions = LibraryChoices(0);
        if matches!(kind, "scry" | "surveil" | "land_scry") || def.card.name == "Hithlain Knots" {
            resolve_stack_entry_with(&mut g, &mut partitions)
                .unwrap()
                .expect_complete();
            assert_eq!(partitions.0, usize::from(legal), "library choices");
        } else {
            resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
        }
        let p = g.player(A).unwrap();
        let tokens = g
            .battlefield
            .iter()
            .copied()
            .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
            .collect::<Vec<_>>();
        if !legal {
            assert!(tokens.is_empty());
            assert!(p.hand.is_empty());
            assert_eq!(p.life, 20);
            assert_eq!(p.library.len(), 5);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert!(g.stack.is_empty());
        }
        match kind {
            "scry" | "surveil" | "land_scry" => assert_eq!(partitions.0, usize::from(legal)),
            "draw" | "land_draw" => {
                assert_eq!(p.hand.len(), usize::from(legal));
                if def.card.name == "Glacial Grasp" {
                    assert_eq!(
                        g.player(B).unwrap().library.len(),
                        if legal { 3 } else { 5 }
                    );
                }
            }
            "drain2" | "drain3" => {
                let loss = if kind == "drain2" { 2 } else { 3 };
                assert_eq!(
                    g.player(B).unwrap().life,
                    if legal { 20 - loss } else { 20 }
                );
                assert_eq!(
                    p.life,
                    if legal && def.card.name != "Hideous End" {
                        20 + loss
                    } else {
                        20
                    }
                );
            }
            "ring" => assert_eq!(p.ring_temptations, u32::from(legal)),
            "discover" => assert_eq!(p.library.len(), if legal { 4 } else { 5 }),
            "proliferate" => assert_eq!(
                g.counter_count(witness, CounterType::PlusOnePlusOne),
                1 + u32::from(legal)
            ),
            "earthbend" => {
                assert_eq!(g.current_is_creature(land), legal);
                assert_eq!(
                    g.counter_count(land, CounterType::PlusOnePlusOne),
                    if legal { 4 } else { 0 }
                );
            }
            "token" | "land_token" | "grave_token" => assert_eq!(!tokens.is_empty(), legal),
            life if life.starts_with("life") => assert_eq!(
                p.life,
                20 + if legal {
                    life[4..].parse::<i32>().unwrap()
                } else {
                    0
                }
            ),
            _ => {
                let ty = match kind {
                    "clue" => Subtype::Clue,
                    "food" => Subtype::Food,
                    "role" => Subtype::Role,
                    "jace" => Subtype::Jace,
                    "mutagen" => Subtype::Mutagen,
                    "junk" => Subtype::Junk,
                    "blood" => Subtype::Blood,
                    _ => unreachable!(),
                };
                assert_eq!(
                    tokens.iter().any(|&id| g.current_has_subtype(id, ty)),
                    legal,
                    "expected {ty:?}"
                );
            }
        }
    }
}
