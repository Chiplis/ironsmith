//! Distinguish copies of the catalog spell and triggers on the catalog permanent
//! from representative_* probes, which test only the shared copy rule. Fixtures
//! start after spell announcement. They do not test how the copy instruction arose.
use super::*;
use ironsmith::decisions::context::{BooleanContext, TargetsContext};
use ironsmith::effect::EffectId;
use ironsmith::events::{BecomesTargetedEvent, SpellCastEvent};
use ironsmith::game_loop::{apply_priority_response_with_dm, resolve_stack_entry};
use ironsmith::game_state::TargetAssignment;
use ironsmith::triggers::{Trigger, TriggerEvent};
use ironsmith::{
    Ability, ChooseSpec, DecisionMaker, Effect, ManaSymbol, ObjectKind, OptionalCostsPaid,
    PlayerFilter, StackEntry, Target, TriggerQueue, check_triggers,
};

fn copy(g: &mut GameState, source: ObjectId, spell: ObjectId, count: i32) {
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::copy_spell_n(
            ChooseSpec::SpecificObject(spell),
            count,
        )],
    ));
    resolve_stack_entry(g).unwrap();
    assert_eq!(g.stack.len(), 1 + count as usize);
    assert_eq!(g.stack[0].object_id, spell);
    for entry in &g.stack[1..] {
        assert_ne!(entry.object_id, spell);
        assert_eq!(
            g.object(entry.object_id).unwrap().kind,
            ObjectKind::SpellCopy
        );
    }
}

fn named(c: &Case, face: &CardDefinition) {
    let mut g = game();
    for linked in &c.faces {
        g.register_linked_face_definition(linked);
    }
    let source = creature(&mut g, "Copying source", 2, 2);
    let spell = g.create_object_from_definition(face, A, Zone::Stack);
    let mut entry = StackEntry::new(spell, A);
    let rule = c.scenario.as_str();
    match rule {
        "selected_mode" => entry.chosen_modes = Some(vec![1]),
        "command_modes" => entry.chosen_modes = Some(vec![1, 2]),
        "confluence_modes" => entry.chosen_modes = Some(vec![0, 1, 1]),
        "adamant" | "converge" => {
            let pool = &mut g.object_mut(spell).unwrap().mana_spent_to_cast;
            if rule == "adamant" {
                pool.add(ManaSymbol::Blue, 3);
            } else {
                pool.add(ManaSymbol::Green, 1);
                pool.add(ManaSymbol::White, 1);
            }
        }
        "addendum" => {
            entry.optional_costs_paid.main_phase_caster = Some(A);
            g.object_mut(spell).unwrap().optional_costs_paid = entry.optional_costs_paid.clone();
        }
        "split_half" | "independent_counters" => {}
        _ => panic!("invalid subject probe"),
    }
    g.push_to_stack(entry);
    copy(
        &mut g,
        source,
        spell,
        if rule == "independent_counters" { 2 } else { 1 },
    );
    let duplicate = g.stack[1].object_id;
    match rule {
        "split_half" => {
            assert_eq!(c.faces.len(), 2);
            assert_ne!(c.faces[0].card.name, c.faces[1].card.name);
            for id in [spell, duplicate] {
                assert_eq!(g.current_name(id).as_deref(), Some(face.card.name.as_str()));
            }
        }
        "adamant" | "converge" => {
            assert!(g.object(spell).unwrap().mana_spent_to_cast.total() > 0);
            assert_eq!(g.object(duplicate).unwrap().mana_spent_to_cast.total(), 0);
        }
        "addendum" => {
            assert_eq!(g.stack[0].optional_costs_paid.main_phase_caster, Some(A));
            assert_eq!(g.stack[1].optional_costs_paid.main_phase_caster, None);
            assert_eq!(
                g.object(duplicate)
                    .unwrap()
                    .optional_costs_paid
                    .main_phase_caster,
                None
            );
        }
        "independent_counters" => {
            let other = g.stack[2].object_id;
            for (victim, remaining) in [(spell, vec![duplicate, other]), (duplicate, vec![other])] {
                g.push_to_stack(StackEntry::ability(
                    source,
                    A,
                    vec![Effect::counter(ChooseSpec::SpecificObject(victim))],
                ));
                resolve_stack_entry(&mut g).unwrap();
                assert_eq!(
                    g.stack.iter().map(|e| e.object_id).collect::<Vec<_>>(),
                    remaining
                );
            }
        }
        _ => {
            assert!(g.stack[0].chosen_modes.is_some());
            assert_eq!(g.stack[1].chosen_modes, g.stack[0].chosen_modes);
        }
    }
}

struct NewTargets(Vec<Target>);
impl DecisionMaker for NewTargets {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        !self.0.is_empty()
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.min_targets)
                .sum::<usize>(),
            2
        );
        assert_eq!(
            ctx.requirements
                .iter()
                .map(|r| r.max_targets.unwrap())
                .sum::<usize>(),
            2
        );
        self.0.clone()
    }
}

// The production priority path collects both effect outcomes and deferred events.
fn copy_observed(
    g: &mut GameState,
    source: ObjectId,
    spell: ObjectId,
    count: i32,
    targets: Option<Vec<Target>>,
) -> TriggerQueue {
    let mut effects = vec![Effect::with_id(
        0,
        Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), count),
    )];
    if targets.is_some() {
        effects.push(Effect::may_choose_new_targets(EffectId(0)));
    }
    g.push_to_stack(StackEntry::ability(source, A, effects));
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let mut dm = NewTargets(targets.unwrap_or_default());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut queue,
            &mut state,
            &ironsmith::PriorityResponse::PriorityAction(ironsmith::LegalAction::PassPriority),
            &mut dm,
        )
        .unwrap();
    }
    assert_eq!(g.stack.len(), 1 + count as usize);
    assert_eq!(
        g.object(g.stack[1].object_id).unwrap().kind,
        ObjectKind::SpellCopy
    );
    queue
}

fn observer(c: &Case) {
    for kind in [CardType::Instant, CardType::Sorcery, CardType::Artifact] {
        let mut g = game();
        let observer = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let source = creature(&mut g, "Copying source", 2, 2);
        let def = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![kind])
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let spell = g.create_object_from_definition(&def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
            Default::default(),
        );
        let expected = usize::from(kind != CardType::Artifact);
        assert_eq!(
            check_triggers(&g, &event)
                .iter()
                .filter(|t| t.source == observer)
                .count(),
            expected,
            "cast event"
        );
        let n = if c.scenario == "magecraft_multiple" {
            3
        } else {
            1
        };
        let queue = copy_observed(&mut g, source, spell, n, None);
        assert_eq!(
            queue
                .entries
                .iter()
                .filter(|t| t.source == observer)
                .count(),
            expected * n as usize,
            "copy events"
        );
    }
}

fn witness(key: &str) -> CardDefinition {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static CACHE:RefCell<HashMap<String,CardDefinition>>=RefCell::new(HashMap::new());
    }
    CACHE.with(|cache|cache.borrow_mut().entry(key.into()).or_insert_with(||{
        let block=match key {
            "representative_x"=>"Mana cost: {X}{W}\nType: Instant\nYou gain X life.",
            "representative_modes"=>"Mana cost: {W}\nType: Instant\nChoose one —\n• You gain 2 life.\n• You gain 7 life.",
            "representative_costs"=>"Mana cost: {W}\nType: Instant\nKicker {1}\nYou gain 2 life. If this spell was kicked, you gain 7 life instead.",
            "representative_targets"|"heroic"=>"Mana cost: {W}\nType: Instant\nTap up to two target creatures.",
            _=>"Mana cost: {W}\nType: Instant\nYou gain 3 life.",
        };
        ironsmith_compiler_runtime::compile_to_runtime_definition("Copy witness",block,false).unwrap()
    }).clone())
}

fn targeting(c: &Case) {
    for alternate in [false, true] {
        let mut g = game();
        let hero = if c.scenario == "heroic" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        } else {
            creature(&mut g, "Kept", 2, 2)
        };
        let old = creature(&mut g, "Old", 2, 2);
        let new = creature(&mut g, "New", 2, 2);
        let source = creature(&mut g, "Source", 2, 2);
        let subject = g.create_object_from_definition(&witness(&c.scenario), A, Zone::Stack);
        let targets = vec![Target::Object(hero), Target::Object(old)];
        let mut original = StackEntry::new(subject, A).with_targets(targets.clone());
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            g.object(subject).unwrap().spell_effect.as_deref().unwrap(),
            A,
            Some(subject),
            None,
        )
        .pop()
        .unwrap();
        for t in &targets {
            assert!(req.legal_targets.contains(t));
        }
        original.target_assignments.push(TargetAssignment {
            spec: req.spec,
            range: 0..2,
        });
        g.push_to_stack(original);
        if c.scenario == "heroic" {
            let cast = TriggerEvent::new_with_provenance(
                SpellCastEvent::from_completed_cast(subject, A, Zone::Hand, &g),
                Default::default(),
            );
            assert!(
                check_triggers(&g, &cast).iter().any(|t| t.source == hero),
                "cast targeting heroic creature"
            );
            let changed = TriggerEvent::new_with_provenance(
                BecomesTargetedEvent::from_stack_entry(Target::Object(hero), &g.stack[0]),
                Default::default(),
            );
            assert!(
                !check_triggers(&g, &changed)
                    .iter()
                    .any(|t| t.source == hero),
                "retargeting alone"
            );
        }
        let replacement = vec![Target::Object(hero), Target::Object(new)];
        let queue = copy_observed(
            &mut g,
            source,
            subject,
            1,
            Some(if alternate {
                replacement.clone()
            } else {
                vec![]
            }),
        );
        assert!(
            !queue.entries.iter().any(|t| t.source == hero),
            "copy is not a cast"
        );
        assert_eq!(g.stack[0].targets, targets);
        assert_eq!(
            g.stack[1].targets,
            if alternate { replacement } else { targets }
        );
        resolve_stack_entry(&mut g).unwrap();
        assert!(g.is_tapped(hero));
        assert_eq!(g.is_tapped(old), !alternate);
        assert_eq!(g.is_tapped(new), alternate);
    }
}

fn representative(key: &str) {
    let def = witness(key);
    for alternate in [false, true] {
        let mut g = game();
        let source = creature(&mut g, "Copier", 2, 2);
        let spell = g.create_object_from_definition(&def, B, Zone::Stack);
        let mut entry = StackEntry::new(spell, B);
        let n = if alternate { 7 } else { 2 };
        let gain = match key {
            "representative_x" => {
                entry.x_value = Some(n);
                n as i32
            }
            "representative_modes" => {
                entry.chosen_modes = Some(vec![usize::from(alternate)]);
                n as i32
            }
            "representative_costs" => {
                let mut receipt = OptionalCostsPaid::from_costs(&def.optional_costs);
                if alternate {
                    receipt.pay_times(0, 1);
                }
                g.object_mut(spell).unwrap().optional_costs_paid = receipt.clone();
                entry.optional_costs_paid = receipt;
                n as i32
            }
            "representative_not_cast" | "representative_controller" => 3,
            _ => panic!("unsupported copy probe"),
        };
        g.push_to_stack(entry);
        let mut observe = |name: &str, trigger| {
            let d = CardDefinitionBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::triggered(trigger, vec![Effect::gain_life(1)]))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        let cast_watch = observe("Cast watcher", Trigger::spell_cast(None, PlayerFilter::You));
        let copy_watch = observe(
            "Copy watcher",
            Trigger::spell_copied(None, PlayerFilter::You),
        );
        let queue = copy_observed(&mut g, source, spell, 1, None);
        assert!(!queue.entries.iter().any(|t| t.source == cast_watch));
        assert_eq!(
            queue
                .entries
                .iter()
                .filter(|t| t.source == copy_watch)
                .count(),
            1
        );
        assert_eq!(g.stack[1].controller, A);
        assert_eq!(g.stack[1].x_value, g.stack[0].x_value);
        assert_eq!(g.stack[1].chosen_modes, g.stack[0].chosen_modes);
        if key == "representative_costs" {
            assert_eq!(g.stack[1].optional_costs_paid.was_kicked(), alternate);
        }
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.player(A).unwrap().life, 20 + gain);
        assert_eq!(g.player(B).unwrap().life, 20);
        assert_eq!(g.stack[0].object_id, spell);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.player(B).unwrap().life, 20 + gain);
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "split_half" => {
            assert_eq!(c.faces.len(), 2);
            for face in &c.faces {
                named(c, face);
            }
        }
        "magecraft" | "magecraft_multiple" => observer(c),
        "heroic" | "representative_targets" => targeting(c),
        key if key.starts_with("representative_") => representative(key),
        _ => named(c, &c.def),
    }
}
