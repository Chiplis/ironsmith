//! Separately triggered abilities make independent choices. A copied ability
//! retains announcements but leaves resolution choices to its controller.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, ObjectFilter, PlayerFilter, StackEntry, StaticAbility, Step, Subtype,
    Supertype, Target, TriggerQueue, Value, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    effect::ChoiceCount,
    effects::DealDistributedDamageEffect,
    game_loop::{
        execute_combat_damage_step, put_triggers_on_stack_with_dm, queue_combat_damage_triggers,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_state::{TargetAssignment, TargetDistribution},
    object::AttachmentTarget,
    triggers::Trigger,
};
struct Answer(bool);
impl DecisionMaker for Answer {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Answer(yes))
        .unwrap()
        .expect_complete();
}
fn life(g: &GameState) -> i32 {
    g.player(A).unwrap().life
}
fn optional() -> Effect {
    Effect::may(vec![Effect::gain_life(3)])
}
fn original(g: &mut GameState, m: &str) -> ObjectId {
    let builder = CardDefinitionBuilder::new(CardId::new(), "Echo source")
        .card_types(vec![CardType::Artifact])
        .supertypes(vec![Supertype::Legendary]);
    let spec = ChooseSpec::WithCount(Box::new(ChooseSpec::AnyTarget), ChoiceCount::exactly(2));
    let action = match m {
        "x" => Effect::gain_life(Value::X),
        "mode" => Effect::choose_one(vec![
            ironsmith_core::EffectMode::new("One", vec![Effect::gain_life(1)]),
            ironsmith_core::EffectMode::new("Three", vec![Effect::gain_life(3)]),
        ]),
        "optional" => optional(),
        "division" => Effect::new(DealDistributedDamageEffect::new(3, spec.clone())),
        _ => Effect::gain_life(3),
    };
    // Start with an ability on the stack, having already made the original announcements.
    let d = builder
        .with_trigger(Trigger::this_enters_battlefield(), vec![action.clone()])
        .build();
    let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let obj = g.object(src).unwrap();
    let mut e = StackEntry::ability(src, A, vec![action])
        .with_source_info(obj.stable_id, obj.name.to_string());
    if m == "x" {
        e.activation_cost_has_x = true;
        e.x_value = Some(3);
    } else {
        e = e
            .with_ability_index(0)
            .with_source_snapshot(ironsmith::UnifiedObjectSnapshot::from_object(obj, g));
        let event = ironsmith::events::EnterBattlefieldEvent::new(src, Zone::Hand);
        e = e.with_triggering_event(ironsmith::triggers::TriggerEvent::new(
            event,
            Default::default(),
        ));
    }
    if m == "mode" {
        e.chosen_modes = Some(vec![1]);
    }
    if m == "division" {
        e.targets = vec![Target::Player(A), Target::Player(B)];
        e.target_assignments = vec![TargetAssignment {
            spec: spec.clone(),
            range: 0..2,
        }];
        e.target_distributions = vec![TargetDistribution {
            spec,
            range: 0..2,
            allocations: vec![(Target::Player(A), 1), (Target::Player(B), 2)],
        }];
    }
    g.push_to_stack(e);
    src
}
fn activate_dynamo(g: &mut GameState, source: ObjectId, index: usize, target: ObjectId) {
    use ironsmith::{
        LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        decisions::context::TargetsContext,
        game_loop::{
            apply_decision_context_with_dm, apply_priority_response_with_dm,
            validate_stack_entry_targets,
        },
    };
    struct Pick(ObjectId);
    impl DecisionMaker for Pick {
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            let t = Target::Object(self.0);
            assert_eq!(c.requirements.len(), 1);
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        }
    }
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    let action = LegalAction::ActivateAbility {
        source,
        ability_index: index,
    };
    assert!(
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .contains(&action)
    );
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut dm = Pick(target);
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..12 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("missing activation choice")
        };
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_activation.is_none() && g.is_tapped(source));
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![Target::Object(target)]);
    let (targets, _, invalid) = validate_stack_entry_targets(g, &g.stack[1]).unwrap();
    assert!(
        !invalid && targets.len() == 1,
        "Dynamo target failed revalidation"
    );
}
fn copy(c: &Case, mode: &str) {
    let mut g = game();
    let src = original(&mut g, mode);
    let id = g.stack[0].target_id();
    let before = g.current_abilities(src).unwrap().len();
    let mut dynamo = None;
    let mut entry = if c.name.starts_with("Virtue of Knowledge") {
        let spell = g.create_object_from_definition(c.faces.last().unwrap(), A, Zone::Stack);
        StackEntry::new(spell, A)
    } else {
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let (index, prog) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .unwrap();
        if c.name == "The Peregrine Dynamo" {
            dynamo = Some((source, index));
            let AbilityKind::Activated(a) = &c.def.abilities[index].kind else {
                unreachable!()
            };
            let legal =
                ironsmith::game_loop::compute_legal_targets(&g, &a.choices[0], A, Some(source));
            assert!(
                legal.contains(&Target::Object(id)),
                "legendary noncommander trigger missing from Dynamo targets: {legal:?}"
            );
        }
        StackEntry::ability(source, A, prog).with_ability_index(index)
    };
    let copies = if c.name.starts_with("Gogo,") {
        entry.x_value = Some(2);
        2
    } else {
        1
    };
    if let Some((source, index)) = dynamo {
        activate_dynamo(&mut g, source, index, id);
    } else {
        g.push_to_stack(entry.with_targets(vec![Target::Object(id)]));
    }
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), copies + 1);
    assert_eq!(g.stack[0].target_id(), id);
    assert_eq!(g.current_abilities(src).unwrap().len(), before);
    for e in g.stack.iter().skip(1) {
        assert!(e.is_ability);
        assert_ne!(e.target_id(), id);
        assert_eq!(e.source_stable_id, Some(g.object(src).unwrap().stable_id));
        assert_eq!(e.chosen_modes, g.stack[0].chosen_modes);
        assert_eq!(e.x_value, g.stack[0].x_value);
        if mode == "division" {
            assert_eq!(e.targets, g.stack[0].targets);
            assert_eq!(
                e.target_distributions[0].allocations,
                g.stack[0].target_distributions[0].allocations
            );
        }
    }
    for n in 1..=copies + 1 {
        let accept = mode != "optional" || n == 1;
        resolve(&mut g, accept);
        if mode == "division" {
            assert_eq!(life(&g), 20 - n as i32);
            assert_eq!(g.player(B).unwrap().life, 20 - 2 * n as i32);
        } else {
            assert_eq!(
                life(&g),
                if mode == "optional" {
                    23
                } else {
                    20 + 3 * n as i32
                }
            );
        }
        if n <= copies {
            assert_eq!(g.stack[0].target_id(), id);
        }
    }
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn finish(g: &mut GameState, mut q: TriggerQueue, watch: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == watch);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), n);
    let before = life(g);
    for i in 0..n {
        resolve(g, i == 0);
        assert_eq!(life(g), before + 3);
    }
}
fn entry(c: &Case, m: &str, n: usize) {
    let mut g = game();
    let same = m == "same";
    if !same {
        for _ in 0..n {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
    }
    let filter = if m == "generic" {
        ObjectFilter::creature()
    } else {
        ObjectFilter::permanent()
    };
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Watcher")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(Trigger::enters_battlefield(filter, None), vec![optional()])
        .build();
    let watch = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Rookery")
        .card_types(vec![CardType::Artifact, CardType::Creature, CardType::Land])
        .subtypes(vec![Subtype::Wizard, Subtype::Bird])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::static_ability(
            StaticAbility::enters_with_counters(CounterType::PlusOnePlusOne, 1),
        ))
        .with_trigger(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(1)],
        )
        .build();
    let hand = g.create_object_from_definition(
        if same { &c.def } else { &d },
        if m == "outside" { B } else { A },
        Zone::Hand,
    );
    let stable = g.object(hand).unwrap().stable_id;
    let movement = ironsmith::effects::MoveToZoneEffect::new(
        ChooseSpec::SpecificObject(hand),
        Zone::Battlefield,
        false,
    );
    g.push_to_stack(StackEntry::ability(watch, A, vec![Effect::new(movement)]));
    resolve(&mut g, true);
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Battlefield);
    if m == "outside" {
        assert_eq!(g.controller_of(g.object(new).unwrap()), B);
    }
    let q = drain(&mut g);
    if m == "replacement" {
        assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 1);
    }
    if m == "self" || m == "outside" {
        let own = if m == "outside" {
            usize::from(n == 0 || !c.name.starts_with("Elesh Norn"))
        } else {
            n + 1
        };
        assert_eq!(q.entries.iter().filter(|e| e.source == new).count(), own);
    }
    finish(&mut g, q, watch, n + 1);
}
fn death(c: &Case, kind: &str, m: &str, n: usize) {
    let mut g = game();
    let trig = match m {
        "leave" => Trigger::leaves_battlefield(ObjectFilter::creature()),
        "generic" => Trigger::dies(ObjectFilter::artifact()),
        "both" => Trigger::dies(ObjectFilter::artifact()),
        _ => Trigger::dies(ObjectFilter::creature()),
    };
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Mourner")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_trigger(trig, vec![optional()])
        .build();
    let watch = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    let mut source = watch;
    for i in 0..n {
        // Model nonlegendary copies so the legend rule cannot generate
        // additional creature deaths while stacking the triggers.
        let mut d = c.def.clone();
        if i > 0 {
            d.card.supertypes.retain(|s| *s != Supertype::Legendary);
        }
        source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        if kind == "sword" {
            assert!(g.attach_object_to_target(source, AttachmentTarget::Object(watch)));
        }
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Fallen")
        .card_types(if m == "animated" {
            vec![CardType::Land]
        } else {
            vec![CardType::Creature, CardType::Artifact]
        })
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(2)])
        .build();

    let victim = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if m == "animated" {
        use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
        g.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                source,
                A,
                EffectTarget::Specific(victim),
                Modification::AddCardTypes(vec![CardType::Creature]),
            ));
        assert!(g.current_is_creature(victim));
    }
    if m == "both" {
        let src = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::destroy_all(ObjectFilter::creature())],
        ));
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&watch));
    } else {
        let dead = if m == "same" {
            source
        } else if kind == "sword" && m == "self" {
            watch
        } else {
            victim
        };
        g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
    }
    let q = drain(&mut g);
    if m == "self" && kind != "sword" {
        assert_eq!(
            q.entries.iter().filter(|e| e.source == victim).count(),
            n + 1
        );
    }
    finish(&mut g, q, watch, n + 1);
}
fn event(c: &Case, kind: &str, n: usize) {
    let mut g = game();
    let trigger = match kind {
        "gain" => Trigger::you_gain_life(),
        "draw" => Trigger::you_draw_card(),
        "hurt" => Trigger::is_dealt_damage(ChooseSpec::Source),
        "hit" => Trigger::this_deals_combat_damage_to_player(PlayerFilter::Any),
        "cast" => Trigger::spell_cast(None, PlayerFilter::You),
        _ => Trigger::this_attacks(),
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Scout")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![
            Subtype::Wolf,
            Subtype::Ninja,
            Subtype::Ally,
            Subtype::Elemental,
        ])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(2, 4))
        .with_trigger(trigger, vec![optional()])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    for _ in 0..n {
        let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Wizard's Staff" {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(id)));
        }
    }
    let mut q = TriggerQueue::new();
    match kind {
        "attack" => {
            g.remove_summoning_sickness(id);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            apply_attacker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[AttackerDeclaration {
                    creature: id,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.combat = Some(combat);
        }
        "hit" => {
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: id,
                target: AttackTarget::Player(B),
            });
            let events = execute_combat_damage_step(&mut g, &combat, false);
            queue_combat_damage_triggers(&mut g, &events, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        "cast" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Flare")
                .card_types(vec![CardType::Instant])
                .build();
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            let ev = ironsmith::triggers::TriggerEvent::new(
                ironsmith::events::SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
                Default::default(),
            );
            q.entries.extend(ironsmith::check_triggers(&g, &ev));
        }
        _ => {
            g.create_object_from_definition(&d, A, Zone::Library);
            let action = match kind {
                "draw" => Effect::draw(1),
                "gain" => Effect::gain_life(1),
                _ => Effect::deal_damage(1, ChooseSpec::SpecificObject(id)),
            };
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(src, A, vec![action]));
            resolve(&mut g, true);
            q = drain(&mut g);
        }
    }
    finish(&mut g, q, id, n + 1);
}
pub(super) fn run(c: &Case) {
    let (kind, m) = c.scenario.split_once(':').unwrap();
    if kind == "copy" {
        copy(c, m);
        return;
    }
    for &n in if m == "many" {
        &[0, 1, 2, 3][..]
    } else if m == "same" {
        &[1][..]
    } else {
        &[0, 1][..]
    } {
        match kind {
            "entry" => entry(c, m, n),
            "dies" | "sword" => death(c, kind, m, n),
            _ => event(c, kind, n),
        }
    }
}
