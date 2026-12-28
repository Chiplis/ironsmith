//! Death-trigger snapshots, repeated instances, and object identity after
//! zone changes. Grant-source rulings use a labeled permanent with the keyword.
use super::*;
use ironsmith::{
    AttackTarget, ChooseSpec, Effect, EffectContext, EffectExecutor, GameProgress, LegalAction,
    ManaSymbol, ObjectFilter, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype,
    Target, TriggerQueue, TurnRunner, TurnRunnerState, UnifiedObjectSnapshot, Until,
    combat_state::{declare_attackers, declare_blockers, is_blocked, is_unblocked, new_combat},
    continuous::{EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    effects::ApplyContinuousEffect,
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, check_and_apply_sbas,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    ApplyContinuousEffect::new(EffectTarget::Specific(id), m, Until::Forever)
        .execute(g, &mut EffectContext::new_default(id, A))
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn death(mut d: CardDefinition, rule: &str, undying: bool) {
    let mut g = game();
    let plus = CounterType::PlusOnePlusOne;
    let minus = CounterType::MinusOneMinusOne;
    let guard = if undying { plus } else { minus };
    if rule == "multiple" {
        let builder = CardDefinitionBuilder::new(CardId::new(), "Second instance");
        let extra = if undying {
            builder.undying()
        } else {
            builder.persist()
        }
        .build();
        d.abilities.extend(extra.abilities);
    }
    let id = if rule == "token" {
        d.card.is_token = true;
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    };
    let stable = g.object(id).unwrap().stable_id;
    let mut equipment = None;
    let cost_witness = if rule == "skaabs" {
        let body = CardDefinitionBuilder::new(CardId::new(), "Available exile price")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .build();
        Some(g.create_object_from_definition(&body, A, Zone::Graveyard))
    } else {
        None
    };
    let mut second = None;
    match rule {
        "identity" | "skaabs" => {
            g.tap(id);
            g.add_counters(id, if undying { minus } else { plus }, 1);
            let gear = CardDefinitionBuilder::new(CardId::new(), "Sword")
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![Subtype::Equipment])
                .build();
            let eq = g.create_object_from_definition(&gear, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(id)));
            equipment = Some(eq);
        }
        "artifact" => {
            change(
                &mut g,
                id,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            );
            assert!(!g.object_has_card_type(id, CardType::Creature));
        }
        "counter" => {
            let mut blocked = g.clone();
            blocked.add_counters(id, guard, 1);
            blocked.move_object_by_effect(id, Zone::Graveyard).unwrap();
            assert!(!gather(&mut blocked).entries.iter().any(|e| e.source == id));
        }
        "cancel" => {
            g.add_counters(id, plus, 1);
            g.add_counters(id, minus, 1);
            assert!(gather(&mut g).entries.is_empty());
            assert_eq!(
                (g.counter_count(id, plus), g.counter_count(id, minus)),
                (0, 0)
            );
        }
        "lethal" => {
            g.add_counters(id, plus, 1);
            g.add_counters(id, minus, 20);
        }
        "order" => {
            let other = g.create_object_from_definition(&d, B, Zone::Battlefield);
            second = Some(g.object(other).unwrap().stable_id);
            g.mark_damage(other, 100);
            g.mark_damage(id, 100);
        }
        "multiple" | "removed" | "token" => {}
        _ => unreachable!(),
    }
    if !matches!(rule, "lethal" | "order") {
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    }
    let q = gather(&mut g);
    if rule == "lethal" {
        assert!(!g.battlefield.contains(&id));
        assert!(!q.entries.iter().any(|e| e.source == id));
        let gy = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(gy).unwrap().zone, Zone::Graveyard);
    } else {
        assert_eq!(
            q.entries.len(),
            if matches!(rule, "order" | "multiple") {
                2
            } else {
                1
            }
        );
        stack(&mut g, q);
        if rule == "order" {
            assert_eq!(g.stack.last().unwrap().controller, B);
            resolve(&mut g);
            let other = g.find_object_by_stable_id(second.unwrap()).unwrap();
            assert!(g.battlefield.contains(&other));
            assert_eq!(g.current_controller(other), Some(B));
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
        }
        if rule == "removed" {
            let gy = g.find_object_by_stable_id(stable).unwrap();
            let ex = g.move_object_by_effect(gy, Zone::Exile).unwrap();
            g.move_object_by_effect(ex, Zone::Graveyard).unwrap();
        }
        resolve(&mut g);
        if rule == "token" {
            assert!(g.battlefield.is_empty());
            assert!(g.players[0].graveyard.is_empty());
        } else {
            let new = g.find_object_by_stable_id(stable).unwrap();
            assert_ne!(id, new);
            if rule == "removed" {
                assert_eq!(g.object(new).unwrap().zone, Zone::Graveyard);
            } else {
                assert!(g.battlefield.contains(&new));
                assert_eq!(g.counter_count(new, guard), 1);
                if rule == "multiple" {
                    resolve(&mut g);
                    assert_eq!(g.find_object_by_stable_id(stable), Some(new));
                    assert_eq!(g.counter_count(new, guard), 1);
                }
                if let Some(witness) = cost_witness {
                    assert_eq!(g.object(witness).unwrap().zone, Zone::Graveyard);
                    assert!(g.exile.is_empty());
                }
                if let Some(eq) = equipment {
                    assert_eq!(g.object(eq).unwrap().attached_to, None);
                    assert_eq!(g.counter_count(new, if undying { minus } else { plus }), 0);
                }
            }
        }
    }
}
fn mikaeus(d: &CardDefinition) {
    for human in [false, true] {
        let mut g = game();
        let lord = g.create_object_from_definition(d, A, Zone::Battlefield);
        let def = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![if human { Subtype::Human } else { Subtype::Elf }])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let id = g.create_object_from_definition(&def, A, Zone::Battlefield);
        let stable = g.object(id).unwrap().stable_id;
        assert_eq!(g.calculated_power(id), Some(if human { 2 } else { 3 }));
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
        g.mark_damage(id, 100);
        g.mark_damage(lord, 100);
        let q = gather(&mut g);
        assert_eq!(q.entries.len(), usize::from(!human));
        if !human {
            stack(&mut g, q);
            resolve(&mut g);
            let new = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&new));
            assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 1);
        }
    }
}
fn afterlife(d: &CardDefinition, n: usize) {
    let mut g = game();
    let blocker = g.create_object_from_definition(d, B, Zone::Battlefield);
    let body = CardDefinitionBuilder::new(CardId::new(), "Attacker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(20, 20))
        .haste()
        .build();
    let [first, second] =
        [0, 1].map(|_| g.create_object_from_definition(&body, A, Zone::Battlefield));
    let mut combat = new_combat();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    declare_attackers(
        &mut g,
        &mut combat,
        vec![
            (first, AttackTarget::Player(B)),
            (second, AttackTarget::Player(B)),
        ],
    )
    .unwrap();
    g.turn.step = Some(Step::DeclareBlockers);
    declare_blockers(&g, &mut combat, vec![(blocker, first)]).unwrap();
    assert!(is_blocked(&combat, first) && is_unblocked(&combat, second));
    g.combat = Some(combat);
    g.turn.step = Some(Step::CombatDamage);
    g.mark_damage(blocker, 20);
    let q = gather(&mut g);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, q);
    resolve(&mut g);
    let current = g.combat.as_ref().unwrap();
    assert!(current.block_declaration_complete && is_unblocked(current, second));
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&x| g.current_controller(x) == Some(B)
                && g.current_has_subtype(x, Subtype::Spirit))
            .count(),
        n
    );
}
fn activate(g: &mut GameState, source: ObjectId) -> TriggerQueue {
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source:s,..} if *s==source))
        .expect("activation must be available");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("activation stalled")
        };
        progress =
            apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_activation.is_none());
    try_drain_pending_trigger_events(g, &mut queue).unwrap();
    queue
}
fn move_with_replacement(g: &mut GameState, id: ObjectId, zone: Zone) {
    let src = g.new_object_id();
    execute_effect(
        g,
        &Effect::move_to_zone(ChooseSpec::SpecificObject(id), zone, false),
        &mut EffectContext::new_default(src, A),
    )
    .unwrap();
}
fn counter_top(g: &mut GameState) {
    let ability = g.stack.last().unwrap().target_id();
    let counter = CardDefinitionBuilder::new(CardId::new(), "Test Stifle")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::counter(ChooseSpec::target(
            ChooseSpec::Object(ObjectFilter::ability()),
        ))])
        .build();
    let spell = g.create_object_from_definition(&counter, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, B).with_targets(vec![Target::Object(ability)]));
    resolve(g);
    assert!(g.stack.is_empty());
}
fn unearth(d: &CardDefinition, rule: &str, price: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(d, A, Zone::Graveyard);
    let stable = g.object(id).unwrap().stable_id;
    for pip in price.bytes() {
        let sym = match pip {
            b'W' => ManaSymbol::White,
            b'U' => ManaSymbol::Blue,
            b'B' => ManaSymbol::Black,
            b'R' => ManaSymbol::Red,
            b'G' => ManaSymbol::Green,
            b'C' => ManaSymbol::Colorless,
            _ => unreachable!(),
        };
        g.player_mut(A).unwrap().mana_pool.add(sym, 1);
    }
    let _q = activate(&mut g, id);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack.last().unwrap().is_ability);
    if rule == "activation" {
        let mut countered = g.clone();
        counter_top(&mut countered);
        assert_eq!(countered.object(id).unwrap().zone, Zone::Graveyard);
    }
    if rule == "removed" {
        let mut removed = g.clone();
        let ex = removed.move_object_by_effect(id, Zone::Exile).unwrap();
        let again = removed.move_object_by_effect(ex, Zone::Graveyard).unwrap();
        resolve(&mut removed);
        assert_eq!(removed.object(again).unwrap().zone, Zone::Graveyard);
        assert!(removed.battlefield.is_empty());
    }
    resolve(&mut g);
    let perm = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&perm));
    if rule == "haste" {
        assert!(
            UnifiedObjectSnapshot::from_object_with_calculated_characteristics(
                g.object(perm).unwrap(),
                &g
            )
            .has_haste()
        );
        change(&mut g, perm, Modification::RemoveAllAbilities);
        assert!(
            !UnifiedObjectSnapshot::from_object_with_calculated_characteristics(
                g.object(perm).unwrap(),
                &g
            )
            .has_haste()
        );
    }
    if matches!(rule, "replacement" | "haste") {
        let mut away = g.clone();
        move_with_replacement(&mut away, perm, Zone::Hand);
        let now = away.find_object_by_stable_id(stable).unwrap();
        assert_eq!(away.object(now).unwrap().zone, Zone::Exile);
        if rule == "replacement" {
            move_with_replacement(&mut g, perm, Zone::Exile);
            let ex = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
            let next = g.move_object_by_effect(ex, Zone::Battlefield).unwrap();
            assert_ne!(perm, next);
            move_with_replacement(&mut g, next, Zone::Hand);
            let final_id = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(final_id).unwrap().zone, Zone::Hand);
        }
    }
    if matches!(rule, "delayed" | "haste") {
        if d.card.name == "Hell's Thunder" && rule == "delayed" {
            // Its own end-step sacrifice would also trigger. Verify both
            // triggers, then remove the printed ability on the test branch
            // to isolate unearth's independently created delayed exile.
            let mut control = g.clone();
            try_drain_pending_trigger_events(&mut control, &mut TriggerQueue::new()).unwrap();
            let mut both = TriggerQueue::new();
            TurnRunner::from_state_for_sync(TurnRunnerState::EndStep)
                .advance(&mut control, &mut both)
                .unwrap();
            assert_eq!(both.entries.len(), 2);
            change(&mut g, perm, Modification::RemoveAllAbilities);
        }
        // Isolate the delayed exile from unrelated enters triggers.
        try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new()).unwrap();
        let mut q = TriggerQueue::new();
        TurnRunner::from_state_for_sync(TurnRunnerState::EndStep)
            .advance(&mut g, &mut q)
            .unwrap();
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, q);
        let mut countered = g.clone();
        resolve(&mut g);
        let ex = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
        counter_top(&mut countered);
        assert!(countered.battlefield.contains(&perm));
        countered.turn.turn_number += 1;
        countered.turn.active_player = B;
        let mut later = TriggerQueue::new();
        TurnRunner::from_state_for_sync(TurnRunnerState::EndStep)
            .advance(&mut countered, &mut later)
            .unwrap();
        assert!(later.entries.is_empty());
        move_with_replacement(&mut countered, perm, Zone::Hand);
        let now = countered.find_object_by_stable_id(stable).unwrap();
        assert_eq!(countered.object(now).unwrap().zone, Zone::Exile);
    }
}
pub(super) fn run(c: &Case) {
    let mut fields = c.scenario.trim_start_matches("shared:").split(':');
    let kind = fields.next().unwrap();
    let d = if c.scenario.starts_with("shared:") {
        let (route, name) = match kind {
            "persist" => ("kitchen-finks", "Kitchen Finks"),
            "undying" => ("young-wolf", "Young Wolf"),
            "afterlife" => ("imperious-oligarch", "Imperious Oligarch"),
            "unearth" => ("dregscape-zombie", "Dregscape Zombie"),
            _ => unreachable!(),
        };
        super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
    } else {
        c.def.clone()
    };
    match kind {
        "persist" | "undying" => death(d, fields.next().unwrap(), kind == "undying"),
        "afterlife" => afterlife(&d, fields.next().unwrap().parse().unwrap()),
        "mikaeus" => mikaeus(&d),
        "unearth" => unearth(&d, fields.next().unwrap(), fields.next().unwrap()),
        _ => unreachable!(),
    }
}
