//! Discard via a resolving instruction vs an activation cost. Cycling also
//! exercises the normal hand-activation and trigger ordering paths.
use super::*;
use ironsmith::costs::Cost;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::effects::execute_effect;
use ironsmith::game_loop::{
    apply_decision_context_with_dm, apply_priority_response_with_dm, compute_legal_targets,
    put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
};
use ironsmith::triggers::Trigger;
use ironsmith::{
    Ability, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaSymbol,
    ObjectFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Target,
    TotalCost, TriggerQueue,
};

struct Decline;
impl DecisionMaker for Decline {}

fn mana(g: &mut GameState) {
    use ManaSymbol::*;
    for m in [Blue, Red, White, Black, Green, Colorless] {
        g.player_mut(A).unwrap().mana_pool.add(m, 8);
    }
}

fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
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
        // X prompts may report an unbounded maximum. Announce the intended
        // value explicitly instead of asking the generic chooser to maximize it.
        if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value)
        {
            progress = apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &PriorityResponse::XValue(1),
                &mut dm,
            )
            .unwrap();
            continue;
        }
        progress =
            apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_activation.is_none());
    try_drain_pending_trigger_events(g, &mut queue).unwrap();
    queue
}

fn discard_probe(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Discard observer")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::triggered(
            Trigger::you_discard_card(),
            vec![Effect::gain_life(1)],
        ))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}

fn madness(c: &Case, as_cost: bool) {
    let mut g = game();
    let key = c.scenario.as_str();
    let casting = matches!(key, "timing" | "counter");
    if casting {
        g.turn.active_player = B;
    }
    let watch = matches!(key, "discard_cost" | "mill").then(|| discard_probe(&mut g));
    let outlet = CardDefinitionBuilder::new(CardId::new(), "Outlet")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .with_activated(
            TotalCost::from_cost(Cost::discard(1, None)),
            vec![Effect::gain_life(3)],
        )
        .build();
    let source = g.create_object_from_definition(&outlet, A, Zone::Battlefield);
    if casting {
        let other = g.create_object_from_definition(&outlet, B, Zone::Battlefield);
        g.tap(other);
        g.create_object_from_definition(&outlet, B, Zone::Hand);
        for _ in 0..5 {
            g.create_object_from_definition(&outlet, A, Zone::Library);
        }
    }
    mana(&mut g);
    if key == "mill" {
        let library = g.create_object_from_definition(&c.def, A, Zone::Library);
        let identity = g.object(library).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::mill(1)]));
        resolve(&mut g, &mut SelectFirstDecisionMaker);
        let moved = g.find_object_by_stable_id(identity).unwrap();
        assert_eq!(g.object(moved).unwrap().zone, Zone::Graveyard);
        let mut queue = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut queue).unwrap();
        assert!(queue.entries.is_empty());
    }
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    let mut queue = if as_cost {
        activate(&mut g, source)
    } else {
        let mut q = TriggerQueue::new();
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::discard(1), Effect::gain_life(2)],
        ));
        resolve(&mut g, &mut SelectFirstDecisionMaker);
        assert_eq!(g.player(A).unwrap().life, 22);
        assert!(
            g.stack.is_empty(),
            "the trigger cannot interrupt resolution"
        );
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q
    };
    let exile = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(exile).unwrap().zone, Zone::Exile);
    assert!(g.is_madness_exiled(exile));
    // Completing the activation can already advance priority and stack its
    // triggers. Direct resolution leaves them queued. Compare at one boundary.
    put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut SelectFirstDecisionMaker).unwrap();
    let triggers = &g.stack[usize::from(as_cost)..];
    let trigger_count = |id| {
        triggers
            .iter()
            .filter(|e| e.object_id == id && e.is_ability)
            .count()
    };
    if let Some(w) = watch {
        assert_eq!(trigger_count(w), 1, "discard observer");
    }
    assert_eq!(trigger_count(exile), 1, "madness trigger above the outlet");
    if as_cost {
        assert_eq!(g.stack.len(), 2 + usize::from(watch.is_some()));
        assert_eq!(g.stack[0].object_id, source);
        assert_eq!(g.player(A).unwrap().life, 20);
    }
    if watch.is_none() {
        assert_eq!(g.stack.last().unwrap().object_id, exile);
        if casting {
            resolve(&mut g, &mut SelectFirstDecisionMaker);
            let spell = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
            assert_eq!(g.stack.last().unwrap().object_id, spell);
            assert!(!g.stack.last().unwrap().is_ability);
            if key == "counter" {
                let mut ctx = EffectContext::new_default(g.new_object_id(), B);
                execute_effect(
                    &mut g,
                    &Effect::counter(ChooseSpec::SpecificObject(spell)),
                    &mut ctx,
                )
                .unwrap();
                assert!(g.stack.is_empty());
                assert_eq!(
                    g.object(g.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
        } else {
            resolve(&mut g, &mut Decline);
            let gy = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(gy).unwrap().zone, Zone::Graveyard);
            if as_cost {
                assert_eq!(g.player(A).unwrap().life, 20);
                resolve(&mut g, &mut SelectFirstDecisionMaker);
                assert_eq!(g.player(A).unwrap().life, 23);
            }
            assert!(g.stack.is_empty());
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==gy))
            );
        }
    }
}

fn simple(name: &str, block: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap()
}

thread_local! {
    static PLAIN: CardDefinition = simple(
        "Plain cycler",
        "Mana cost: {3}\nType: Artifact\nCycling {1}",
    );
    static OBSERVER: CardDefinition = simple(
        "Cycling observer",
        "Type: Enchantment\nWhenever you cycle a card, you gain 1 life.",
    );
}

fn cycling(c: &Case) {
    let mut g = game();
    let key = c.scenario.as_str();
    let no_target = key == "no_creature";
    let card = if key == "observe" {
        PLAIN.with(Clone::clone)
    } else {
        c.def.clone()
    };
    let watcher = match key {
        "observe" => Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield)),
        "type" => {
            Some(OBSERVER.with(|def| g.create_object_from_definition(def, A, Zone::Battlefield)))
        }
        _ => None,
    };
    let other = CardDefinitionBuilder::new(CardId::new(), "Other card")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .flying()
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    g.create_object_from_definition(&other, A, Zone::Library);
    if !no_target {
        g.create_object_from_definition(&other, A, Zone::Battlefield);
        let opponent = g.create_object_from_definition(&other, B, Zone::Battlefield);
        // Nimble Obstructionist needs an opposing ability, not just a spell.
        if c.name == "Nimble Obstructionist" {
            g.push_to_stack(StackEntry::ability(opponent, B, vec![Effect::gain_life(1)]));
        }
        // Give counter, bounce and graveyard triggers legal objects.
        g.create_object_from_definition(&other, B, Zone::Graveyard);
        let spell = g.create_object_from_definition(&other, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, B));
    }
    let hand = g.create_object_from_definition(&card, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    // SelectFirstDecisionMaker maximizes X. Fund exactly X=1 so payment
    // enumeration never explores a 48-mana pool on these cycling costs.
    let x_cost = match card.card.name.as_str() {
        "Rampaging War Mammoth" => Some((ManaSymbol::Red, 3)),
        "Shark Typhoon" => Some((ManaSymbol::Blue, 2)),
        _ => None,
    };
    if let Some((pip, generic)) = x_cost {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.add(pip, 1);
        pool.add(ManaSymbol::Colorless, generic);
    } else {
        mana(&mut g);
    }
    if key == "type" {
        let ban = CardDefinitionBuilder::new(CardId::new(), "Cycling prohibition")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(StaticAbility::players_cant_cycle()))
            .build();
        let mut blocked = g.clone();
        blocked.create_object_from_definition(&ban, B, Zone::Battlefield);
        assert!(
            !ironsmith::compute_legal_actions(&blocked, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==hand))
        );
    }
    let base = g.stack.len();
    let mut q = activate(&mut g, hand);
    let gy = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(gy).unwrap().zone, Zone::Graveyard);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    // Agonasaur Rex's "up to one" allows an empty target list. Other
    // mandatory targeting triggers cannot be stacked without a creature.
    let optional = no_target && c.name == "Agonasaur Rex";
    let has_trigger = key != "activated" && (!no_target || optional);
    assert_eq!(
        g.stack.len(),
        base + 1 + usize::from(has_trigger),
        "cycling and its triggers"
    );
    assert!(g.stack[base].is_ability);
    if x_cost.is_some() {
        assert_eq!(g.stack[base].x_value, Some(1), "cycling X");
        assert_eq!(g.stack[base + 1].x_value, Some(1), "cycle trigger X");
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
    assert!(g.player(A).unwrap().hand.is_empty());
    let activation = g.stack[base].target_id();
    let targets = |g: &GameState, filter: ObjectFilter| {
        compute_legal_targets(g, &ChooseSpec::target(ChooseSpec::Object(filter)), B, None)
    };
    assert!(targets(&g, ObjectFilter::activated_ability()).contains(&Target::Object(activation)));
    assert!(!targets(&g, ObjectFilter::spell()).contains(&Target::Object(activation)));
    if let Some(id) = watcher {
        assert_eq!(
            g.stack[base + 1].object_id,
            id,
            "cycling observer triggered once"
        );
    }
    if matches!(key, "ordered" | "independent" | "observe" | "no_creature") {
        if has_trigger {
            assert_eq!(g.stack.len(), base + 2, "trigger above cycling");
            let triggered = g.stack.last().unwrap();
            assert!(triggered.is_ability);
            if optional {
                assert!(triggered.targets.is_empty());
            }
            let tid = triggered.target_id();
            assert_ne!(tid, activation);
            assert!(!targets(&g, ObjectFilter::spell()).contains(&Target::Object(tid)));
            // The discarded card is no longer the object that activated
            // cycling. Resolve a targeting instant through the stack so the
            // engine retains the exact trigger identity at announcement.
            let stifle = CardDefinitionBuilder::new(CardId::new(), "Stifle probe")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
                .build();
            let response = g.create_object_from_definition(&stifle, B, Zone::Stack);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                stifle.spell_effect.as_ref().unwrap(),
                B,
                Some(response),
                None,
            );
            assert_eq!(req.len(), 1);
            assert!(
                req[0].legal_targets.contains(&Target::Object(tid)),
                "Stifle must target the cycle trigger"
            );
            let mut entry = StackEntry::new(response, B).with_targets(vec![Target::Object(tid)]);
            entry.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &entry.targets, 0).unwrap();
            g.push_to_stack(entry);
            resolve(&mut g, &mut SelectFirstDecisionMaker);
        }
        assert_eq!(g.stack.len(), base + 1);
        assert_eq!(g.stack.last().unwrap().target_id(), activation);
        resolve(&mut g, &mut SelectFirstDecisionMaker);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "discard_cost" | "priority" => madness(c, true),
        "routes" => {
            madness(c, false);
            madness(c, true);
        }
        "mill" | "during" | "decline" | "timing" | "counter" => madness(c, false),
        "activated" | "type" | "ordered" | "independent" | "observe" | "no_creature" => cycling(c),
        _ => panic!("unknown discard case {}", c.id),
    }
}
