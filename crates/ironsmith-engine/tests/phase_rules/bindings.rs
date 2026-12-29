use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::*,
    game_state::StackEntry,
    *,
};
use ironsmith_compiler_runtime::compile_to_runtime_definition as compile;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                r.legal_targets
                    .iter()
                    .take(r.max_targets.unwrap_or(r.min_targets))
            })
            .copied()
            .collect()
    }
}
fn fresh() -> GameState {
    GameState::new(vec!["A".into(), "B".into()], 20)
}
fn bear(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = compile("Bear", "Type: Creature — Bear\nPower/Toughness: 2/2", false).unwrap();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
}

#[test]
fn phase_rules_counter_on_it_counts_the_previous_target() {
    let mut g = fresh();
    let d = compile(
        "Count probe",
        concat!(
            "Type: Instant\n",
            "Put a +1/+1 counter on target creature. Then draw a card for each +1/+1 ",
            "counter on it.",
        ),
        false,
    )
    .unwrap();
    let x = bear(&mut g, A);
    g.create_object_from_definition(&d, A, Zone::Library);
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
    resolve(&mut g);
    assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
    assert_eq!(g.players[0].hand.len(), 1);
}

#[test]
fn phase_rules_damage_to_those_creatures_uses_blocked_set() {
    let mut g = fresh();
    let d = compile(
        "Choking Vines",
        concat!(
            "Type: Instant\n",
            "X target attacking creatures become blocked. Choking Vines deals 1 damage to ",
            "each of those creatures.",
        ),
        false,
    )
    .unwrap();
    let x = bear(&mut g, A);
    let y = bear(&mut g, A);
    let z = bear(&mut g, B);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut c = CombatState::default();
    g.combat = Some(c.clone());
    let attackers = [x, y].map(|creature| {
        g.remove_summoning_sickness(creature);
        AttackerDeclaration {
            creature,
            target: AttackTarget::Player(B),
        }
    });
    apply_attacker_declarations(&mut g, &mut c, &mut TriggerQueue::new(), &attackers).unwrap();
    g.combat = Some(c);
    let id = g.create_object_from_definition(&d, B, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(1);
    g.push_to_stack(
        StackEntry::new(id, B)
            .with_x(1)
            .with_targets(vec![Target::Object(x)]),
    );
    resolve(&mut g);
    assert_eq!([x, y, z].map(|i| g.damage_on(i)), [1, 0, 0]);
}

#[test]
fn phase_rules_conjure_duplicate_of_triggering_card() {
    let d = compile(
        "Dragonsoul Prodigy",
        concat!(
            "Type: Creature\n",
            "Power/Toughness: 2/2\n",
            "Whenever you cast your first Omen spell each turn, conjure a duplicate of ",
            "that card onto the battlefield. It gains haste. At the beginning of the next ",
            "end step, shuffle it into its owner's library.",
        ),
        false,
    )
    .unwrap();
    let mut g = fresh();
    let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let mut front = compile(
        "Omen Bear",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    let mut back = compile("Omen Rest", "Type: Sorcery — Omen\nYou gain 1 life.", false).unwrap();
    front.card.other_face = Some(back.card.id);
    back.card.other_face = Some(front.card.id);
    g.register_linked_face_definition(&front);
    g.register_linked_face_definition(&back);
    let spell = g.create_object_from_definition(&back, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    let event = triggers::TriggerEvent::new_with_provenance(
        events::SpellCastEvent::new(spell, A, Zone::Hand),
        Default::default(),
    );
    g.queue_trigger_event(Default::default(), event);
    let mut q = TriggerQueue::new();
    drain_pending_trigger_events(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yes).unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 2);
    let duplicate = g.battlefield[1];
    let creature = snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
        g.object(duplicate).unwrap(),
        &g,
    );
    assert_eq!(creature.name, "Omen Bear");
    assert!(creature.has_haste());
    resolve(&mut g);
    next_step(&mut g, Phase::Ending, Step::End);
    assert_eq!(g.battlefield, vec![source]);
}

#[test]
fn phase_rules_opposing_fighter_is_exiled() {
    let mut g = fresh();
    let d = compile(
        "Gut, Fanatical Priestess",
        concat!(
            "Type: Creature\n",
            "Power/Toughness: 2/2\n",
            "When Gut, Fanatical Priestess enters, up to one target creature you control ",
            "fights target creature you don't control. If the creature you don't control ",
            "would die this turn, exile it instead.",
        ),
        false,
    )
    .unwrap();
    bear(&mut g, B);
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    resolve(&mut g);
    let mut q = TriggerQueue::new();
    drain_pending_trigger_events(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yes).unwrap();
    resolve(&mut g);
    check_and_apply_sbas(&mut g, &mut q).unwrap();
    assert_eq!(g.exile.len(), 1);
    assert_eq!(g.object(g.exile[0]).unwrap().owner, B);
}

#[test]
fn phase_rules_spellbook_draft_never_silently_exiles_source() {
    let error = compile(
        "Arms Scavenger",
        concat!(
            "Type: Creature\n",
            "Power/Toughness: 2/2\n",
            "At the beginning of your upkeep, draft a card from this creature's spellbook, ",
            "then exile it. Until end of turn, you may play that card.\n",
            "Equip abilities you activate cost {1} less to activate.",
        ),
        false,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unsupported draft from a spellbook")
    );
}

#[test]
fn phase_rules_perpetual_grant_never_silently_loses_return() {
    let mut g = fresh();
    let x = bear(&mut g, A);
    let d = compile(
        "Brokers' Safeguard",
        concat!(
            "Type: Instant\n",
            "Exile target nonartifact creature you control. It perpetually gains \"This ",
            "creature enters with an additional shield counter on it.\" Then return that ",
            "card to the battlefield under its owner's control.",
        ),
        false,
    )
    .unwrap();
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    assert_ne!(g.battlefield[0], x);
    assert_eq!(g.counter_count(g.battlefield[0], CounterType::Shield), 1);
    let x = g.battlefield[0];
    let d = compile(
        "Blink",
        concat!(
            "Type: Instant\n",
            "Exile target creature you control, then return that card to the battlefield ",
            "under your control.",
        ),
        false,
    )
    .unwrap();
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    assert_ne!(g.battlefield[0], x);
    assert_eq!(g.counter_count(g.battlefield[0], CounterType::Shield), 1);
}

fn next_step(g: &mut GameState, phase: Phase, step: Step) {
    g.turn.phase = phase;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Yes).unwrap();
    resolve(g);
}

#[test]
fn phase_rules_granted_delayed_tap_keeps_creature_target() {
    let mut g = fresh();
    let d = compile(
        "Foo Bar",
        concat!(
            "Type: Artifact — Equipment\n",
            "Equipped creature has \"{1}: Tap target creature. At the beginning of the next ",
            "end step, you may tap Foo Bar. If you do, untap that creature.\"\n",
            "Equip {1}",
        ),
        false,
    )
    .unwrap();
    let host = bear(&mut g, A);
    let grantor = g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert!(g.attach_object_to_target(grantor, object::AttachmentTarget::Object(host)));

    g.refresh_continuous_state().unwrap();
    g.players[0].mana_pool.blue = 1;
    let action = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==host))
        .unwrap();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        &mut g,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut Yes,
    )
    .unwrap();
    use decision::GameProgress;
    use decisions::context::DecisionContext;
    for _ in 0..16 {
        let GameProgress::NeedsDecisionCtx(context) = progress else {
            break;
        };
        if matches!(context, DecisionContext::Priority(_)) {
            break;
        }
        progress =
            apply_decision_context_with_dm(&mut g, &mut queue, &mut state, &context, &mut Yes)
                .unwrap();
    }
    resolve(&mut g);
    assert!(g.is_tapped(host));
    next_step(&mut g, Phase::Ending, Step::End);
    assert!(g.is_tapped(grantor));
    assert!(!g.is_tapped(host));
}

#[test]
fn phase_rules_aura_and_attacker_return_together() {
    let mut g = fresh();
    let d = compile(
        "Meandered Towershell",
        concat!(
            "Type: Enchantment — Aura\n",
            "Enchant creature\n",
            "Enchanted creature has islandwalk and \"Whenever this creature attacks, exile ",
            "it and Meandered Towershell. Return it to the battlefield under your control ",
            "tapped and attacking at the beginning of the declare attackers step on your ",
            "next turn, then return Meandered Towershell to the battlefield under its ",
            "owner's control attached to that creature.\"",
        ),
        false,
    )
    .unwrap();
    let host = bear(&mut g, A);
    let grantor = g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert!(g.attach_object_to_target(grantor, object::AttachmentTarget::Object(host)));

    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut c = CombatState::default();
    g.combat = Some(c.clone());
    g.remove_summoning_sickness(host);
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        &mut g,
        &mut c,
        &mut q,
        &[AttackerDeclaration {
            creature: host,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(c);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yes).unwrap();
    resolve(&mut g);
    assert_eq!(g.exile.len(), 2);
    g.turn.turn_number += 2;
    g.combat = Some(CombatState::default());
    next_step(&mut g, Phase::Combat, Step::DeclareAttackers);
    assert_eq!(g.battlefield.len(), 2);
    let returned = g.battlefield[0];
    assert!(g.is_tapped(returned));
    assert!(combat_state::is_attacking(
        g.combat.as_ref().unwrap(),
        returned
    ));
    assert_eq!(g.current_controller(g.battlefield[1]), Some(B));
    assert_eq!(
        g.object(g.battlefield[1]).unwrap().attached_to,
        Some(object::AttachmentTarget::Object(returned))
    );
}
