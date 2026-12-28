//! Siege copies use the underlying physical card after zone changes.
//! Shared Jace scenarios exercise the keyword action with a fixed amount.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, StackEntry, Subtype, TriggerQueue, Until,
    card::LinkedFaceLayout,
    continuous::EffectTarget,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectObjectsContext,
    effects::{
        ApplyContinuousEffect, DealDamageEffect, EmpowerJaceEffect, MoveToZoneEffect,
        RuntimeModification, TransformEffect,
    },
    execute_effect,
    game_loop::resolve_stack_entry_with,
    object::{AttachmentTarget, ObjectKind},
};

fn copied(g: &mut GameState, original: ObjectId, mode: &str) -> ObjectId {
    let front_id = CardId::new();
    let mut front = CardDefinitionBuilder::new(front_id, "Copy fixture")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1));
    if mode == "copy_transform" {
        let back = CardDefinitionBuilder::new(CardId::new(), "Original reverse face")
            .other_face(front_id)
            .other_face_name("Copy fixture")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .card_types(vec![CardType::Artifact])
            .build();
        front = front
            .other_face(back.card.id)
            .other_face_name("Original reverse face")
            .linked_face_layout(LinkedFaceLayout::TransformLike);
        g.register_linked_face_definition(&back);
    }
    let d = front.build();
    let id = if mode == "token" {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    };
    if mode != "copy_zero" {
        g.add_counters(id, CounterType::Defense, 2).unwrap();
    }
    ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(original),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    assert!(
        g.current_has_card_type(id, CardType::Battle) && g.current_has_subtype(id, Subtype::Siege)
    );
    id
}

fn siege(c: &Case, mode: &str) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    // The reverse of Invasion of Alara requires a permanent controlled by an opponent.
    if mode == "defeat" {
        let victim = CardDefinitionBuilder::new(CardId::new(), "Opponent permanent")
            .card_types(vec![CardType::Artifact])
            .build();
        g.create_object_from_definition(&victim, B, Zone::Battlefield);
        creature(&mut g, "Friendly permanent", 2, 2);
    }
    let original = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if mode == "defeat" {
        original
    } else {
        copied(&mut g, original, mode)
    };
    let stable = g.object(id).unwrap().stable_id;
    let n = g.counter_count(id, CounterType::Defense);
    if mode == "copy_zero" {
        assert_eq!(n, 0);
        assert_eq!(g.legal_battle_protectors(id), vec![B]);
        assert!(g.set_battle_protector(id, B));
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.battlefield.contains(&original));
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    } else {
        assert!(n >= 2);
        let (_, first) = g
            .remove_counters(id, CounterType::Defense, n - 1, None, Some(B))
            .unwrap();
        assert!(
            !ironsmith::triggers::check_triggers(&g, &first)
                .iter()
                .any(|e| e.source == id)
        );
        let (_, last) = g
            .remove_counters(id, CounterType::Defense, 1, None, Some(B))
            .unwrap();
        let mut queue = TriggerQueue::new();
        for t in ironsmith::triggers::check_triggers(&g, &last) {
            queue.add(t);
        }
        ironsmith::put_triggers_on_stack(&mut g, &mut queue).unwrap();
        assert_eq!(g.stack.len(), 1, "last defense removed");
        assert_eq!(g.stack[0].object_id, id);
        assert_eq!(g.stack[0].controller, A);
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        if mode == "copy_single" || mode == "token" {
            assert!(
                g.stack.is_empty(),
                "one-faced objects cannot cast another face"
            );
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            if mode == "token" {
                assert!(g.find_object_by_stable_id(stable).is_none());
            } else {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
            }
        } else {
            assert_eq!(g.stack.len(), 1, "cast reverse face for free");
            let back = g.object(g.stack[0].object_id).unwrap();
            assert_eq!(back.stable_id, stable);
            let name = if mode == "defeat" {
                c.faces[1].card.name.as_str()
            } else {
                "Original reverse face"
            };
            assert_eq!(back.name, name);
            assert_eq!(g.stack[0].controller, A);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id).unwrap().kind == ObjectKind::Token
                && g.current_controller(id) == Some(A)
                && g.current_has_card_type(id, CardType::Planeswalker)
                && g.current_has_subtype(id, Subtype::Jace)
        })
        .collect()
}

struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|o| o.id == self.0 && o.legal));
        vec![self.0]
    }
}
fn empower(g: &mut GameState, source: ObjectId, n: i32, dm: &mut impl DecisionMaker) {
    let mut ctx = EffectContext::new_default(source, A).with_decision_maker(dm);
    execute_effect(g, &Effect::new(EmpowerJaceEffect::new(n)), &mut ctx).unwrap();
}
fn jace(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let base = CardDefinitionBuilder::new(CardId::new(), "Alternate")
        .card_types(vec![CardType::Planeswalker])
        .subtypes(vec![Subtype::Jace])
        .loyalty(4)
        .build();
    let ordinary = g.create_object_from_definition(&base, A, Zone::Battlefield);
    let foreign = g.create_token_object_from_definition(&base, B, Zone::Battlefield);
    let before = g.counter_count(foreign, CounterType::Loyalty);
    empower(&mut g, src, 3, &mut First);
    let [first]: [ObjectId; 1] = tokens(&g).try_into().unwrap();
    assert_eq!(g.current_colors(first), Some(ColorSet::BLUE));
    assert_eq!(g.counter_count(first, CounterType::Loyalty), 3);
    assert_eq!(g.counter_count(ordinary, CounterType::Loyalty), 4);
    assert_eq!(g.counter_count(foreign, CounterType::Loyalty), before);
    if c.scenario == "shared:create" {
        assert_eq!(
            g.current_abilities(first)
                .unwrap()
                .iter()
                .filter(|a| matches!(&a.kind,AbilityKind::Activated(x) if x.is_loyalty_ability()))
                .count(),
            2
        );
        for (amount, expected) in [(0, 0), (1, 1), (3, 2)] {
            let mut state = g.clone();
            if amount < 3 {
                state
                    .remove_counters(first, CounterType::Loyalty, 3 - amount, None, Some(A))
                    .unwrap();
            }
            assert_eq!(actions(&state, first), expected);
        }
    } else {
        empower(&mut g, src, 1, &mut First);
        assert_eq!(tokens(&g), vec![first]);
        assert_eq!(g.counter_count(first, CounterType::Loyalty), 4);
        execute_effect(
            &mut g,
            &Effect::create_token_copy(ChooseSpec::SpecificObject(ordinary)),
            &mut EffectContext::new_default(src, A),
        )
        .unwrap();
        let copy = tokens(&g).into_iter().find(|id| *id != first).unwrap();
        let start = g.counter_count(copy, CounterType::Loyalty);
        empower(&mut g, src, 2, &mut Choose(copy));
        assert_eq!(tokens(&g).len(), 2);
        assert_eq!(g.counter_count(copy, CounterType::Loyalty), start + 2);
        assert_eq!(g.counter_count(first, CounterType::Loyalty), 4);
        assert_eq!(g.counter_count(ordinary, CounterType::Loyalty), 4);
    }
}

fn actions(g: &GameState, id: ObjectId) -> usize {
    ironsmith::compute_legal_actions(g,A).unwrap().iter().filter(|action|
        matches!(action,LegalAction::ActivateAbility{source,ability_index} if *source==id &&
            g.current_ability(id,*ability_index).is_some_and(|a|matches!(a.kind,AbilityKind::Activated(ref x) if x.is_loyalty_ability())))
    ).count()
}
fn timing(g: &mut GameState, id: ObjectId) {
    assert!(actions(g, id) > 0, "loyalty action available immediately");
    g.turn.phase = Phase::Combat;
    assert_eq!(actions(g, id), 0);
    g.turn.phase = Phase::NextMain;
    g.stack
        .push(StackEntry::ability(id, A, vec![Effect::gain_life(1)]));
    assert_eq!(actions(g, id), 0);
    g.stack.pop();
    assert!(actions(g, id) > 0);
    g.record_loyalty_ability_activation(id);
    assert_eq!(actions(g, id), 0);
}

fn origins(c: &Case) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let zone = if c.scenario == "in_place" {
        Zone::Battlefield
    } else {
        Zone::Exile
    };
    let front = g.create_object_from_definition(&c.def, A, zone);
    let key = g.object(front).unwrap().stable_id;
    if zone == Zone::Battlefield {
        TransformEffect::source()
            .execute(&mut g, &mut EffectContext::new_default(front, A))
            .unwrap();
        assert!(g.current_has_card_type(front, CardType::Planeswalker));
        assert_eq!(g.counter_count(front, CounterType::Loyalty), 0);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    } else {
        let src = creature(&mut g, "Entry source", 2, 2);
        let mv = MoveToZoneEffect::new(ChooseSpec::SpecificObject(front), Zone::Battlefield, false)
            .transformed();
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(mv)]));
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        let walker = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&walker));
        assert!(g.current_has_card_type(walker, CardType::Planeswalker));
        assert_eq!(g.object(walker).unwrap().name, c.faces[1].card.name);
        assert_eq!(
            g.counter_count(walker, CounterType::Loyalty),
            c.faces[1].card.loyalty.unwrap()
        );
        if c.scenario == "back_timing" {
            timing(&mut g, walker);
        }
    }
}

fn granted(c: &Case) {
    let mut g = game();
    let src = creature(&mut g, "Empower source", 2, 2);
    empower(
        &mut g,
        src,
        if c.scenario == "zero" { 0 } else { 15 },
        &mut First,
    );
    let walker = tokens(&g)[0];
    let grant = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "grant_aura" {
        assert!(g.attach_object_to_target(grant, AttachmentTarget::Object(walker)));
    }
    g.refresh_continuous_state().unwrap();
    if c.scenario == "zero" {
        assert_eq!(g.counter_count(walker, CounterType::Loyalty), 0);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.battlefield.contains(&walker));
        assert_eq!(actions(&g, walker), 1);
        g.move_object_by_effect(grant, Zone::Exile).unwrap();
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.battlefield.contains(&walker));
    } else {
        assert!(
            actions(&g, walker) >= 3,
            "two original actions plus granted loyalty ability"
        );
        timing(&mut g, walker);
    }
}

fn infect(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let walker = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let control = creature(&mut g, "Control", 4, 4);
    for target in [walker, control] {
        DealDamageEffect::new(2, ChooseSpec::SpecificObject(target))
            .execute(
                &mut g,
                &mut EffectContext::new_default(src, A).with_decision_maker(&mut First),
            )
            .unwrap();
    }
    assert_eq!(g.counter_count(walker, CounterType::Loyalty), 2);
    assert_eq!(g.counter_count(walker, CounterType::MinusOneMinusOne), 0);
    assert_eq!(g.counter_count(control, CounterType::MinusOneMinusOne), 2);
}

fn loyalty_mana(c: &Case) {
    let mut g = game();
    let walker = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.add_counters(walker, CounterType::Loyalty, 15).unwrap();
    let abilities = g.current_abilities(walker).unwrap();
    let loyalty: Vec<_> = abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind,AbilityKind::Activated(x) if x.is_loyalty_ability()))
        .collect();
    let (index, ability) = if c.comment.contains("second ability") {
        loyalty[1]
    } else if c.comment.contains("last ability") {
        *loyalty.last().unwrap()
    } else {
        loyalty[0]
    };
    assert!(!ability.is_mana_ability());
    assert!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|
        matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==walker && *ability_index==index)));
    timing(&mut g, walker);
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "copy_single" => {
            siege(c, "copy_single");
            siege(c, "token");
        }
        mode @ ("copy_transform" | "copy_zero" | "defeat") => siege(c, mode),
        "shared:create" | "shared:reuse" | "shared:copy" => jace(c),
        "back_timing" | "in_place" | "back_entry" => origins(c),
        "grant" | "grant_aura" | "zero" => granted(c),
        "infect" => infect(c),
        "loyalty_mana" => loyalty_mana(c),
        other => panic!("unexpected scenario {other}"),
    }
}
