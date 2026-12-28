//! Trigger and spell resolution with witnesses for retained combat state, ability
//! permissions, untap replacements and airbend casting permissions.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, Effect, LegalAction,
    ManaCost, ManaSymbol, OptionalCostsPaid, PriorityLoopState, PriorityResponse, StackEntry, Step,
    Target, TriggerQueue,
    combat_state::{is_attacking, is_blocking},
    cost::TotalCost,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        extract_target_requirements_from_program_with_modes, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId,
    triggers::Trigger,
    turn::execute_untap_step,
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn effect(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn count(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|e| e.source == id).count()
}
fn press(g: &mut GameState, p: PlayerId, action: LegalAction) {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    g.turn.priority_player = Some(p);
    let mut dm = SelectFirstDecisionMaker;
    let depth = g.stack.len();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..16 {
        if g.stack.len() > depth
            && state.pending_cast.is_none()
            && state.pending_activation.is_none()
        {
            return;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("no completed action: {progress:?}");
        };
        if let ironsmith::decisions::context::DecisionContext::Number(n) = &ctx {
            if n.is_x_value && n.max > 0 {
                progress = apply_priority_response_with_dm(
                    g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm,
                ).expect("airbend offered X=1 and rejected the selection");
                continue;
            }
        }
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    panic!("action did not finish");
}
pub(super) fn prepare(c: &Case, g: &mut GameState, id: ObjectId) {
    let alt = match c.scenario.as_str() {
        "shared:animate" => Some(("lyev-skyknight", "Lyev Skyknight")),
        "shared:airland" => Some(("aang-airbending-master", "Aang, Airbending Master")),
        _ => None,
    };
    let d = alt.map(|(route, name)| subject(&json!({"route":route,"faces":[name]})).remove(0));
    let d = d.as_ref().unwrap_or(&c.def);
    let name = d.card.name.as_str();
    let spell = d.spell_effect.is_some();
    let src = g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let (mut entry, program) = if let Some(program) = &d.spell_effect {
        (StackEntry::new(src, A), program)
    } else {
        let (i, p) = d
            .abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| match &a.kind {
                AbilityKind::Triggered(t) if name != "Najeela, the Blade-Blossom" => {
                    Some((i, &t.effects))
                }
                AbilityKind::Activated(t) if name != "New Prahv Guildmage" || i == 1 => {
                    Some((i, &t.effects))
                }
                _ => None,
            })
            .unwrap();
        (
            StackEntry::ability(src, A, p.clone())
                .with_ability_index(i)
                .with_source_info(g.object(src).unwrap().stable_id, name.to_owned()),
            p,
        )
    };
    if matches!(
        name,
        "Tax Collector" | "Airbender's Reversal" | "Appa, Loyal Sky Bison" | "Blessed Alliance"
    ) {
        entry.chosen_modes = Some(vec![1]);
    }
    if name == "Stall for Time" {
        let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(src).unwrap().optional_costs_paid = paid.clone();
        entry = entry.with_optional_costs_paid(paid);
    }
    g.refresh_continuous_state().unwrap();
    let req = extract_target_requirements_from_program_with_modes(
        g,
        program,
        A,
        Some(src),
        entry.chosen_modes.as_deref(),
    );
    if !req.is_empty() {
        if name == "Whirlwind Technique" {
            entry.targets.push(Target::Player(A));
        }
        assert!(
            req.last()
                .unwrap()
                .legal_targets
                .contains(&Target::Object(id)),
            "witness must be targetable"
        );
        entry.targets.push(Target::Object(id));
        entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    }
    g.push_to_stack(entry);
    resolve(g);
}
fn witness() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .with_ability(Ability::activated(
            TotalCost::free(),
            vec![Effect::gain_life(1)],
        ))
        .with_ability(Ability::mana(
            TotalCost::from_costs(vec![Cost::tap()]),
            vec![ManaSymbol::Green],
        ))
        .with_trigger(Trigger::becomes_tapped(), vec![Effect::gain_life(2)])
        .flying()
        .build()
}
fn activations(g: &mut GameState, id: ObjectId) -> (bool, bool) {
    g.turn.priority_player = Some(B);
    let a = ironsmith::compute_legal_actions(g, B).unwrap();
    (
        a.iter()
            .any(|x| matches!(x,LegalAction::ActivateAbility{source,..} if *source==id)),
        a.iter()
            .any(|x| matches!(x,LegalAction::ActivateManaAbility{source,..} if *source==id)),
    )
}
fn combat(g: &mut GameState, attacker: ObjectId, defender: PlayerId, blocker: Option<ObjectId>) {
    let mut state = CombatState::default();
    state.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(defender),
    });
    if let Some(id) = blocker {
        state.blockers.insert(attacker, vec![id]);
    }
    g.combat = Some(state);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
}
fn detain(c: &Case, k: &str) {
    for blocked in [true, false] {
        let mut g = game();
        let control = creature(&mut g, "Opponent", 2, 2);
        let id = g.create_object_from_definition(&witness(), B, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        g.create_object_from_definition(&c.def, A, Zone::Library);
        assert_eq!(activations(&mut g, id), (true, true));
        assert!(g.can_attack(id) && g.can_block(id));
        if k == "combat" {
            if blocked {
                combat(&mut g, control, B, Some(id));
            } else {
                g.turn.active_player = B;
                combat(&mut g, id, A, None);
            }
        }
        if k == "pending" {
            press(
                &mut g,
                B,
                LegalAction::ActivateAbility {
                    source: id,
                    ability_index: 0,
                },
            );
        }
        g.turn.priority_player = Some(A);
        prepare(c, &mut g, id);
        assert!(!g.can_attack(id) && !g.can_block(id));
        assert!(!g.can_activate_abilities_of(id));
        assert!(
            g.can_attack(control) && g.can_block(control) && g.can_activate_abilities_of(control)
        );
        assert_eq!(activations(&mut g, id), (false, false));
        match k {
            "combat" => {
                let state = g.combat.as_ref().unwrap();
                assert_eq!(is_attacking(state, id), !blocked);
                assert_eq!(is_blocking(state, id), blocked);
            }
            "passive" => {
                assert!(g.current_has_static_ability_id(id, StaticAbilityId::Flying));
                effect(&mut g, control, Effect::tap(ChooseSpec::SpecificObject(id)));
                assert_eq!(count(&mut g, id), 1);
            }
            "pending" => {
                assert_eq!(g.stack.len(), 1);
                let before = g.player(B).unwrap().life;
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, before + 1);
            }
            _ => {}
        }
        if k != "combat" {
            break;
        }
    }
}
fn animate(c: &Case) {
    let mut g = game();
    let idol = subject(&json!({"route":"guardian-idol","faces":["Guardian Idol"]})).remove(0);
    let id = g.create_object_from_definition(&idol, B, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let p = idol
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    g.push_to_stack(StackEntry::ability(id, B, p));
    assert!(!g.current_is_creature(id));
    prepare(c, &mut g, id);
    assert!(!g.can_activate_abilities_of(id));
    resolve(&mut g);
    assert!(g.current_is_creature(id));
    assert!(!g.can_attack(id) && !g.can_block(id));
}
fn air(c: &Case, k: &str) {
    let mut g = game();
    let mut types = vec![CardType::Creature];
    let mut cost = vec![ManaSymbol::Generic(6)];
    if k == "airland" {
        types.push(CardType::Land);
    }
    if k == "airbend_x" {
        cost.push(ManaSymbol::X);
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Airbend witness")
        .card_types(types)
        .power_toughness(PowerToughness::fixed(4, 5))
        .mana_cost(ManaCost::from_symbols(cost))
        .build();
    let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
    if matches!(
        c.name.as_str(),
        "Appa, Loyal Sky Bison" | "Appa, Steadfast Guardian" | "Airbender's Reversal"
    ) {
        g.set_current_controller(id, A).unwrap();
    }
    for _ in 0..3 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    let stable = g.object(id).unwrap().stable_id;
    prepare(c, &mut g, id);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.exile.contains(&x));
    let action = |g: &GameState, p| {
        ironsmith::compute_legal_actions(g, p)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
    };
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    assert!(action(&g, A).is_none());
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    g.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    assert!(action(&g, B).is_none());
    g.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    if k == "airland" {
        assert!(action(&g, B).is_none());
        assert!(
            !ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::PlayLand{land_id,..} if *land_id==x))
        );
        return;
    }
    let cast = action(&g, B).expect("owner can cast for two");
    if k == "airbend_x" {
        g.player_mut(B)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
    }
    press(&mut g, B, cast);
    assert_eq!(
        g.player(B).unwrap().mana_pool.total(),
        u32::from(k == "airbend_x")
    );
    let entry = g.stack.last().unwrap();
    assert_eq!(g.object(entry.object_id).unwrap().stable_id, stable);
    assert_eq!(entry.x_value.unwrap_or(0), 0);
    resolve(&mut g);
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.current_controller(new), Some(B));
    let again = g.move_object_by_effect(new, Zone::Exile).unwrap();
    g.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    assert!(
        !ironsmith::compute_legal_actions(&g, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==again))
    );
}

fn stun(c: &Case, k: &str) {
    for tapped in [true, false] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Stun witness")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .with_ability(Ability::activated(
                TotalCost::from_costs(vec![Cost::untap()]),
                vec![Effect::gain_life(1)],
            ))
            .with_trigger(Trigger::becomes_untapped(), vec![Effect::gain_life(3)])
            .build();
        let owner = if c.name == "Dreamdew Entrancer" && tapped {
            A
        } else {
            B
        };
        let id = g.create_object_from_definition(&d, owner, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        if tapped {
            g.tap(id);
        }
        let artifact = CardDefinitionBuilder::new(CardId::new(), "Control")
            .card_types(vec![CardType::Artifact])
            .build();
        let src = g.create_object_from_definition(&artifact, A, Zone::Battlefield);
        for _ in 0..4 {
            g.create_object_from_definition(&artifact, A, Zone::Library);
        }
        if k == "fear" {
            g.tap(id);
            g.add_counters(id, CounterType::Stun, 1);
            let f = g.create_object_from_definition(
                &c.def,
                if tapped { A } else { B },
                Zone::Battlefield,
            );
            g.refresh_continuous_state().unwrap();
            effect(&mut g, f, Effect::untap(ChooseSpec::SpecificObject(id)));
            assert_eq!(g.counter_count(id, CounterType::Stun), u32::from(tapped));
            assert!(g.is_tapped(id));
            continue;
        }
        prepare(c, &mut g, id);
        let mut n = match c.name.as_str() {
            "Dreamdew Entrancer" | "Freeze in Place" | "Impede Momentum" | "Tranquilize" => 3,
            "Lodestone Needle // Guidestone Compass" | "Involuntary Cooldown" => 2,
            _ => 1,
        };
        assert_eq!(g.counter_count(id, CounterType::Stun), n);
        assert!(g.is_tapped(id));
        if c.name == "Dreamdew Entrancer" {
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if owner == A { 2 } else { 0 }
            );
        }
        if k == "already" {
            continue;
        }
        if n == 1 {
            g.add_counters(id, CounterType::Stun, 1);
            n += 1;
        }
        assert_eq!(count(&mut g, id), 0);
        if k == "untap_cost" {
            let action = LegalAction::ActivateAbility {
                source: id,
                ability_index: 0,
            };
            g.turn.priority_player = Some(B);
            assert!(
                ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .contains(&action)
            );
            press(&mut g, B, action);
            assert_eq!(g.counter_count(id, CounterType::Stun), n - 1);
            assert!(g.is_tapped(id));
            let life = g.player(B).unwrap().life;
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, life + 1);
            continue;
        }
        for i in (0..=n).rev() {
            if i == n && k == "untap_step" {
                g.turn.active_player = B;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                execute_untap_step(&mut g);
            } else {
                effect(&mut g, src, Effect::untap(ChooseSpec::SpecificObject(id)));
            }
            assert_eq!(g.counter_count(id, CounterType::Stun), i.saturating_sub(1));
            assert_eq!(g.is_tapped(id), i != 0);
            assert_eq!(count(&mut g, id), usize::from(i == 0));
        }
    }
}
fn tap_trigger(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let other = creature(&mut g, "Helper", 2, 2);
    g.refresh_continuous_state().unwrap();
    assert!(!ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)));
    assert_eq!(count(&mut g, id), 0);
    effect(&mut g, other, Effect::tap(ChooseSpec::SpecificObject(id)));
    assert!(g.is_tapped(id));
    assert_eq!(count(&mut g, id), 1);
    effect(&mut g, other, Effect::tap(ChooseSpec::SpecificObject(id)));
    assert_eq!(count(&mut g, id), 0);
}
fn attacker(c: &Case) {
    let mut g = game();
    let id = creature(&mut g, "Attacker", 3, 3);
    g.remove_summoning_sickness(id);
    combat(&mut g, id, B, None);
    g.tap(id);
    assert!(is_attacking(g.combat.as_ref().unwrap(), id));
    prepare(c, &mut g, id);
    assert!(!g.is_tapped(id));
    let state = g.combat.as_ref().unwrap();
    assert!(is_attacking(state, id));
    assert_eq!(state.attackers[0].target, AttackTarget::Player(B));
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match key {
        "airbend" | "airbend_x" | "airland" => air(c, key),
        "improvise" => improvise(c),
        "animate" => animate(c),
        "passive" | "activate" | "pending" | "combat" | "blocking" => detain(c, key),
        "stun" | "untap_step" | "untap_cost" | "already" | "fear" => stun(c, key),
        "tap_trigger" => tap_trigger(c),
        "attacker" => attacker(c),
        _ => unreachable!(),
    }
}

// Test payment for one generic pip in isolation. This handles spells with
// variable costs without enumerating the other ways to pay for the entire spell.
fn improvise(c: &Case) {
    use ironsmith::decision::spell_has_improvise;
    use ironsmith::mana_payment::{
        ManaPaymentExecution, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    };
    let mut g = game();
    let grant = c.name == "Inspiring Statuary";
    let (artifact, source) = if grant {
        let artifact = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Nonartifact spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]))
            .build();
        (
            artifact,
            g.create_object_from_definition(&d, A, Zone::Stack),
        )
    } else {
        let d =
            subject(&json!({"route":"akroma-s-memorial","faces":["Akroma's Memorial"]})).remove(0);
        (
            g.create_object_from_definition(&d, A, Zone::Battlefield),
            g.create_object_from_definition(&c.def, A, Zone::Stack),
        )
    };
    let id = creature(&mut g, "Observer", 2, 2);
    let check = |g: &GameState| {
        assert!(spell_has_improvise(g, g.object(source).unwrap()));
        if !grant {
            assert!(g.current_has_static_ability_id(id, StaticAbilityId::Flying));
        }
    };
    g.refresh_continuous_state().unwrap();
    check(&g);
    let req = ManaPaymentRequest::new(
        A,
        source,
        ironsmith::costs::PaymentReason::CastSpell,
        ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]),
    );
    let plan = plan_first_mana_payment(&g, &req).unwrap();
    assert_eq!(
        execute_mana_payment_plan(&mut g, &req, &plan, &mut SelectFirstDecisionMaker).unwrap(),
        ManaPaymentExecution::Paid
    );
    assert!(g.is_tapped(artifact));
    g.refresh_continuous_state().unwrap();
    check(&g);
    assert!(plan_first_mana_payment(&g, &req).is_err());
    g.move_object_by_effect(artifact, Zone::Graveyard).unwrap();
    g.refresh_continuous_state().unwrap();
    if grant {
        assert!(!spell_has_improvise(&g, g.object(source).unwrap()));
    } else {
        assert!(!g.current_has_static_ability_id(id, StaticAbilityId::Flying));
    }
}
