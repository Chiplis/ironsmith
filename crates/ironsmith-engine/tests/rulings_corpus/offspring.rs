//! Test the subject's actual entry trigger after the additional cost was paid,
//! or announce its graveyard ability using the ordinary priority handler.
use super::*;
use ironsmith::{
    ChooseSpec, ConditionExpr, DecisionMaker, Effect, EffectContext, LegalAction, ManaSymbol,
    ObjectFilter, ObjectKind, OptionalCostsPaid, PlayerFilter, PriorityLoopState, PriorityResponse,
    StackEntry, Subtype, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::SelectOptionsContext,
    game_loop::{
        CastStage, GameLoopError, PendingCast, apply_decision_context_with_dm,
        apply_priority_response_with_dm, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};
use ironsmith_core::OptionalCostKind;

fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}

fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}

fn duplicate_cost(c: &Case, index: usize) {
    for request in [vec![(index, 2)], vec![(index, 1), (index, 1)]] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let mut state = PriorityLoopState::new(g.players_in_game());
        state.pending_cast = Some(PendingCast::new(
            id,
            Zone::Hand,
            A,
            Default::default(),
            CastStage::ChoosingOptionalCosts,
            None,
            vec![],
            ironsmith::CastingMethod::Normal,
            OptionalCostsPaid::from_costs(&c.def.optional_costs),
            None,
            id,
        ));
        let result = apply_priority_response_with_dm(
            &mut g,
            &mut TriggerQueue::new(),
            &mut state,
            &PriorityResponse::OptionalCosts(request),
            &mut First,
        );
        assert!(
            matches!(&result, Err(GameLoopError::ActionCancelled(msg))
            if msg.contains("nonrepeatable optional cost")),
            "duplicate offspring cost: {result:?}"
        );
        assert!(g.stack.is_empty());
    }
}

thread_local! {
    static HUMILITY: CardDefinition=super::subject(&serde_json::json!({"route":"humility","faces":["Humility"]})).remove(0);
}

fn paid(c: &Case, squad: bool, rule: &str, index: usize, count: u32) {
    let mut g = game();
    if rule == "removed" {
        HUMILITY.with(|h| g.create_object_from_definition(h, B, Zone::Battlefield));
    }
    let observer = CardDefinitionBuilder::new(CardId::new(), "Batch observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::enters_battlefield_one_or_more(ObjectFilter::default().token(), None),
            vec![Effect::gain_life(1)],
        )
        .build();
    let watch = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let cast = CardDefinitionBuilder::new(CardId::new(), "Cast observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    let cast_watch = g.create_object_from_definition(&cast, A, Zone::Battlefield);
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let sid = g.object(id).unwrap().stable_id;
    let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
    if count > 0 {
        paid.pay_times(index, count);
    }
    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
    let event = ironsmith::triggers::TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
        Default::default(),
    );
    assert_eq!(
        ironsmith::check_triggers(&g, &event)
            .iter()
            .filter(|e| e.source == cast_watch)
            .count(),
        1
    );
    if rule == "counter" {
        let mut ctx = EffectContext::new_default(g.new_object_id(), B);
        ironsmith::effects::execute_effect(
            &mut g,
            &Effect::counter(ChooseSpec::SpecificObject(id)),
            &mut ctx,
        )
        .unwrap();
        assert!(g.stack.is_empty());
    } else {
        resolve(&mut g, &mut First);
    }
    let source = g.find_object_by_stable_id(sid).unwrap();
    assert_eq!(
        g.object(source).unwrap().zone,
        if rule == "counter" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        }
    );
    let reference = c.def.optional_costs[index].cost_ref();
    let mut q = pending(&mut g);
    q.entries.retain(|e|e.source==source && matches!(
        &e.ability.intervening_if,Some(ConditionExpr::ThisSpellPaidLabel(label)) if *label==reference
    ));
    assert!(tokens(&g).is_empty());
    if count == 0 || matches!(rule, "counter" | "removed") {
        assert!(q.entries.is_empty(), "unexpected paid entry trigger");
        return;
    }
    assert_eq!(q.entries.len(), 1, "paid entry trigger");
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    if rule == "gone" {
        g.move_object_by_effect(source, Zone::Exile).unwrap();
        assert!(g.object(source).is_none());
    }
    resolve(&mut g, &mut First);
    let copies = tokens(&g);
    assert_eq!(copies.len(), count as usize);
    for &id in &copies {
        let obj = g.object(id).unwrap();
        assert_eq!(obj.name, c.def.card.name);
        assert_eq!(g.current_controller(id), Some(A));
        if !squad {
            assert_eq!((obj.power(), obj.toughness()), (Some(1), Some(1)));
        }
    }
    let after = pending(&mut g);
    assert!(
        !after.entries.iter().any(|e| e.source == cast_watch),
        "token was cast"
    );
    if rule == "multiple" || rule == "securitron" {
        assert_eq!(
            after.entries.iter().filter(|e| e.source == watch).count(),
            1,
            "one simultaneous entry"
        );
    }
    if rule == "securitron" {
        let mut q = TriggerQueue::new();
        for e in after
            .entries
            .into_iter()
            .filter(|e| e.source == source || copies.contains(&e.source))
        {
            q.add(e);
        }
        assert_eq!(q.entries.len(), 12);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        for _ in 0..12 {
            resolve(&mut g, &mut First);
        }
        for id in copies {
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 4);
        }
    }
}

struct Mode(usize, usize);
impl DecisionMaker for Mode {
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        self.1 += 1;
        assert_eq!(ctx.options.len(), 2);
        vec![self.0]
    }
}
fn fabricate(c: &Case, amount: u32, gone: bool) {
    for choice in [0, 1] {
        let mut dm = Mode(choice, 0);
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let sid = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g, &mut dm);
        let permanent = g.find_object_by_stable_id(sid).unwrap();
        let mut q = pending(&mut g);
        q.entries.retain(|e| e.source == permanent);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(dm.1, 0, "early mode choice");
        assert_eq!(g.counter_count(permanent, CounterType::PlusOnePlusOne), 0);
        assert!(tokens(&g).is_empty());
        let removed = gone && choice == 0;
        if removed {
            g.move_object_by_effect(permanent, Zone::Exile).unwrap();
        }
        resolve(&mut g, &mut dm);
        assert!(g.stack.is_empty());
        if !removed {
            assert_eq!(dm.1, 1);
            assert_eq!(
                g.counter_count(permanent, CounterType::PlusOnePlusOne),
                if choice == 0 { amount } else { 0 }
            );
        }
        let servos = tokens(&g);
        assert_eq!(
            servos.len(),
            if removed || choice == 1 {
                amount as usize
            } else {
                0
            }
        );
        for id in servos {
            assert!(g.current_has_subtype(id, Subtype::Servo));
        }
    }
}

fn action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
}
fn grave(c: &Case, key: &str, cost: &str) {
    let mut g = game();
    let source = creature(&mut g, "Mill source", 2, 2);
    let library = g.create_object_from_definition(&c.def, A, Zone::Library);
    let sid = g.object(library).unwrap().stable_id;
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    for ch in cost.trim_end_matches('d').chars() {
        use ManaSymbol::*;
        let (pip, n) = match ch {
            'U' => (Blue, 1),
            'B' => (Black, 1),
            'W' => (White, 1),
            'R' => (Red, 1),
            'G' => (Green, 1),
            n => (Colorless, n.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(pip, n);
    }
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::mill(1)]));
    for _ in 0..2 {
        apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    let id = g.find_object_by_stable_id(sid).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.turn.priority_player, Some(A));
    assert!(g.stack.is_empty());
    if cost.ends_with('d') {
        assert!(action(&g, id).is_none(), "cannot discard itself");
        let d = CardDefinitionBuilder::new(CardId::new(), "Discard cost")
            .card_types(vec![CardType::Artifact])
            .build();
        g.create_object_from_definition(&d, A, Zone::Hand);
    }
    let activate = action(&g, id).expect("graveyard activation");
    if key == "priority" {
        let mut combat = g.clone();
        combat.turn.phase = Phase::Combat;
        combat.turn.step = Some(ironsmith::Step::BeginCombat);
        assert!(action(&combat, id).is_none(), "sorcery timing");
    }
    let mut progress = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(activate),
        &mut First,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("activation stalled")
        };
        progress =
            apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut First).unwrap();
    }
    assert!(state.pending_activation.is_none());
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
    assert_eq!(
        g.object(g.find_object_by_stable_id(sid).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
    assert!(g.player(A).unwrap().hand.is_empty());
    assert!(tokens(&g).is_empty());
}

pub(super) fn run(c: &Case) {
    let (key, arg) = c.scenario.split_once(':').unwrap();
    match key {
        "squad" | "offspring" => {
            let squad = key == "squad";
            let kind = if squad {
                OptionalCostKind::Squad
            } else {
                OptionalCostKind::Offspring
            };
            let i = c
                .def
                .optional_costs
                .iter()
                .position(|cost| cost.kind == kind)
                .expect("copy cost");
            if arg == "once" {
                duplicate_cost(c, i);
            }
            let count = if squad { 3 } else { 1 };
            paid(c, squad, "control", i, 0);
            paid(c, squad, "control", i, count);
            if !matches!(arg, "once" | "uncast") {
                paid(c, squad, arg, i, count);
            }
        }
        "gone" | "fabricate" => fabricate(c, arg.parse().unwrap(), key == "gone"),
        "priority" | "discard" | "exile" => grave(c, key, arg),
        _ => panic!("unknown copy scenario"),
    }
}
