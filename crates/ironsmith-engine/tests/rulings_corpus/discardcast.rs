//! Distinguish discards as costs, optional discards on resolution and casts from other zones.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind, PlayerFilter,
    PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    events::BeginningOfUpkeepEvent,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .take(if self.0 {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|i| i.id)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if let DecisionContext::HybridChoice(pip) = &ctx {
            // Choose a funded colored half rather than failing payment
            // whenever the first alternative was not the one supplied.
            let pool = &g.player(A).unwrap().mana_pool;
            let option = pip.options.iter().find(|option| match option.symbol {
                ManaSymbol::Red => pool.red > 0,
                ManaSymbol::Black => pool.black > 0,
                _ => false,
            }).unwrap_or(&pip.options[0]);
            Some(PriorityResponse::HybridChoice(option.index))
        } else if !targets.is_empty() && matches!(&ctx, DecisionContext::Targets(_)) {
            Some(PriorityResponse::Targets(targets.to_vec()))
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(
    g: &mut GameState,
    p: PlayerId,
    d: &CardDefinition,
    x: u32,
    kick: bool,
    targets: &[Target],
) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick, targets);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
use super::myriad::fund as mana;
const BF: Zone = Zone::Battlefield;

fn named(route: &str, name: &str) -> CardDefinition {
    thread_local! {static CACHE:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=Default::default();}
    CACHE.with(|v| {
        v.borrow_mut()
            .entry(route.to_owned())
            .or_insert_with(|| subject(&json!({"route":route,"faces":[name]})).remove(0))
            .clone()
    })
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = spell(g, d, A, vec![]);
    let k = g.object(id).unwrap().stable_id;
    resolve(g, true);
    drain(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn ready(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = ready(g, x).expect("legal activation");
    perform(g, a, 0, false, &[]);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn sorcery(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn xspell() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Variable")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Blue,
            ManaSymbol::Blue,
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn empty(g: &GameState) {
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn origin(g: &GameState, z: Zone) {
    let e = g.stack.last().expect("new spell");
    assert!(!e.is_ability);
    assert_eq!(e.controller, A);
    assert_eq!(
        g.cast_origin_snapshot(e.object_id)
            .expect("completed cast")
            .zone,
        z
    );
}
fn event(g: &mut GameState, src: ObjectId, event: TriggerEvent) {
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == src {
            q.add(t);
        }
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
fn upkeep(g: &mut GameState, src: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(A), Default::default()),
    );
}
use Target::{Object as O, Player as P};
const LIB: Zone = Zone::Library;
fn later(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Island probe")
        .card_types(vec![CardType::Land])
        .build()
}
fn find(g: &GameState, z: Zone, n: &str) -> ObjectId {
    g.objects_in_zone(z)
        .into_iter()
        .find(|id| g.current_name(*id).as_deref() == Some(n))
        .unwrap_or_else(|| panic!("{n} missing in {z:?}"))
}
fn attempt(g: &mut GameState, id: ObjectId, x: u32) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("casting permission");
    perform(g, a, x, false, &[]);
}
fn action(g: &mut GameState, id: ObjectId, x: u32, mana: bool) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == id,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == id,
            _ => false,
        })
        .last()
        .expect("activation available");
    perform(g, a, x, false, &[]);
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn pass(g: &mut GameState, yes: bool) -> TriggerQueue {
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        answer(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Decide(yes),
        )
        .unwrap();
    }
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
const HAND: Zone = Zone::Hand;
fn discard(g: &mut GameState, p: PlayerId, n: i32, optional: bool) {
    let src = g.new_object_id();
    let e = Effect::discard_player(n, PlayerFilter::Specific(A), false);
    g.push_to_stack(StackEntry::ability(
        src,
        p,
        vec![if optional {
            Effect::may_player(PlayerFilter::Specific(A), vec![e])
        } else {
            e
        }],
    ));
    let mut q = pass(g, true);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn discount(c: &Case) {
    if c.id == 64313 {
        let mut g = game();
        let src = place(&mut g, &c.def);
        let id = put(&mut g, &body("Payment"), HAND);
        assert!(ready(&mut g, src).is_none());
        assert!(g.player(A).unwrap().hand.contains(&id));
        discard(&mut g, A, 1, false);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, src);
        resolve(&mut g, false);
        assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1);
        return;
    }
    for n in 0..=4 {
        let mut g = game();
        for _ in 0..n {
            put(&mut g, &land(), HAND);
        }
        if n > 0 {
            discard(&mut g, A, n, false);
        }
        for id in g.objects_in_zone(GY) {
            g.move_object_by_effect(id, EX).unwrap();
        }
        assert!(g.player(A).unwrap().graveyard.is_empty());
        let spell = put(&mut g, &c.def, HAND);
        if c.id == 3914 {
            assert!(
                !can(&mut g, spell, A),
                "discard condition never waives the hybrid mana payment"
            );
            mana(&mut g, "r");
            assert_eq!(can(&mut g, spell, A), n > 0);
            if n == 0 {
                continue;
            }
        } else {
            let cost = (5 - 2 * n).max(0) as u32;
            if cost > 0 {
                g.player_mut(A).unwrap().mana_pool.colorless = u64::from(cost - 1);
                assert!(!can(&mut g, spell, A));
            }
            g.player_mut(A).unwrap().mana_pool.colorless = u64::from(cost);
            assert!(can(&mut g, spell, A));
            if n > 0 {
                let mut h = g.clone();
                later(&mut h);
                h.player_mut(A).unwrap().mana_pool.colorless = u64::from(cost);
                assert!(!can(&mut h, spell, A));
            }
        }
        attempt(&mut g, spell, 0);
        if c.id == 3914 {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(
                g.current_name(g.stack[0].object_id).as_deref(),
                Some(c.name.as_str())
            );
        }
        empty(&g);
    }
}
fn cost(c: &Case) {
    let mut g = game();
    if c.id == 37516 {
        let x = place(&mut g, &c.def);
        put(&mut g, &boon("Too small", 1), HAND);
        assert!(ready(&mut g, x).is_none());
        let target = spell(&mut g, &boon("Cause", 2), B, vec![]);
        assert!(ready(&mut g, x).is_none());
        put(&mut g, &boon("Matches", 2), HAND);
        let a = ready(&mut g, x).unwrap();
        perform(&mut g, a, 2, false, &[O(target)]);
        find(&g, GY, "Matches");
        find(&g, HAND, "Too small");
        resolve(&mut g, true);
        assert!(g.stack.is_empty());
        find(&g, GY, "Cause");
        return;
    }
    if c.id == 75143 {
        mana(&mut g, "rr");
        let id = put(&mut g, &c.def, HAND);
        assert!(!can(&mut g, id, A));
        put(&mut g, &land(), HAND);
        attempt(&mut g, id, 0);
        assert_eq!(g.stack.len(), 1);
        find(&g, GY, "Island probe");
        return;
    }
    if c.id == 24065 || c.id == 25498 {
        for _ in 0..3 {
            put(&mut g, &land(), HAND);
        }
        let x = if c.id == 24065 {
            put(&mut g, &body("Drawn"), LIB);
            enter(&mut g, &c.def)
        } else {
            let x = place(&mut g, &c.def);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            x
        };
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.player(A).unwrap().hand.len(), 3);
        let base = g.current_power(x);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        if c.id == 24065 {
            find(&g, HAND, "Drawn");
        } else {
            assert_eq!(g.current_power(x), base.map(|n| n + 3));
        }
        return;
    }
    let x = place(&mut g, &c.def);
    g.remove_summoning_sickness(x);
    let target = creature(&mut g, "Target", 2, 7);
    match c.id {
        1397 => {
            put(&mut g, &body("Drawn"), LIB);
            {
                let d = CardDefinitionBuilder::new(CardId::new(), "Friend")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Ally])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                place(&mut g, &d);
                let h = put(&mut g, &land(), HAND);
                put(&mut g, &body("Second"), HAND);
                activate(&mut g, x);
                assert!(g.player(A).unwrap().hand.contains(&h));
                g.move_object_by_effect(h, EX).unwrap();
            }
            resolve(&mut g, false);
            find(&g, HAND, "Drawn");
            {
                find(&g, GY, "Second");
            }
        }
        69245 => {
            mana(&mut g, "b");
            put(&mut g, &body("Cost"), HAND);
            assert!(ready(&mut g, x).is_none());
            let older = put(&mut g, &body("Older"), GY);
            activate(&mut g, x);
            assert_eq!(g.stack[0].targets, vec![O(older)]);
            find(&g, GY, "Cost");
            resolve(&mut g, true);
            find(&g, HAND, "Older");
            find(&g, GY, "Cost");
        }
        41723 => {
            mana(&mut g, "r");
            put(&mut g, &land(), HAND);
            let a = ready(&mut g, x).unwrap();
            perform(&mut g, a, 0, false, &[O(target)]);
            find(&g, GY, "Island probe");
            resolve(&mut g, true);
            assert_eq!(g.damage_on(target), 0);
        }
        _ => {
            if c.id == 63042 {
                place(&mut g, &named("library-of-leng", "Library of Leng"));
            }
            mana(
                &mut g,
                match c.id {
                    56960 => "1",
                    40238 => "",
                    63098 => "2",
                    _ => "2",
                },
            );
            assert!(ready(&mut g, x).is_none());
            let id = put(&mut g, &land(), HAND);
            if c.id == 63098 {
                assert!(ready(&mut g, x).is_none());
                assert!(g.player(A).unwrap().hand.contains(&id));
                mana(&mut g, "r");
            }
            activate(&mut g, x);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].is_ability);
            find(&g, GY, "Island probe");
            assert!(g.player(A).unwrap().hand.is_empty());
            empty(&g);
        }
    }
}
fn opponent(c: &Case) {
    for cause in [A, B] {
        let mut g = game();
        place(&mut g, &named("plains", "Plains"));
        let x = put(
            &mut g,
            &c.def,
            if c.id == 1312 && cause == A {
                LIB
            } else {
                HAND
            },
        );
        if c.id == 1312 && cause == A {
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![Effect::mill_player(1, PlayerFilter::Specific(A))],
            ));
            let q = pass(&mut g, true);
            assert!(q.entries.is_empty());
            find(&g, GY, &c.name);
            continue;
        }
        let key = g.object(x).unwrap().stable_id;
        discard(&mut g, cause, 1, true);
        let moved = g.find_object_by_stable_id(key).unwrap();
        if cause == A {
            assert!(g.stack.is_empty());
            assert_eq!(g.object(moved).unwrap().zone, GY);
            continue;
        }
        if c.id == 17700 {
            assert!(g.battlefield.contains(&moved));
            assert_eq!(g.counter_count(moved, CounterType::PlusOnePlusOne), 2);
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].is_ability);
        assert_eq!(g.stack[0].controller, A);
        if c.id <= 1312 {
            resolve(&mut g, false);
            assert_eq!(tokens(&g).len(), 1);
        } else {
            let P(p) = g.stack[0].targets[0] else {
                panic!("player targeted")
            };
            resolve(&mut g, true);
            assert_eq!(g.player(p).unwrap().life, 16);
        }
    }
}
fn hand(c: &Case) {
    let mut g = game();
    match c.id {
        1168 => {
            for kick in [false, true] {
                let mut h = game();
                for _ in 0..3 {
                    h.create_object_from_definition(&land(), B, HAND);
                }
                mana(&mut h, if kick { "2br" } else { "2b" });
                cast(&mut h, A, &c.def, 0, kick, &[P(B)]);
                resolve(&mut h, true);
                assert_eq!(h.player(B).unwrap().hand.len(), 1);
                assert_eq!(h.player(B).unwrap().life, if kick { 17 } else { 20 });
            }
        }
        16404 | 16405 | 58796 | 58797 => {
            let src = place(&mut g, &c.def);
            let bat = c.id < 20000;
            if !bat {
                g.add_counters(src, CounterType::Charge, 2).unwrap();
            }
            mana(&mut g, if bat { "4b" } else { "4" });
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Draw);
            g.create_object_from_definition(&land(), B, HAND);
            assert!(ready(&mut g, src).is_some());
            let id = cast(&mut g, B, &boon("Response", 0), 0, false, &[]);
            let a = ready(&mut g, src).unwrap();
            perform(&mut g, a, 0, false, &[P(B)]);
            resolve(&mut g, true);
            assert!(g.player(B).unwrap().hand.is_empty());
            assert_eq!(g.stack[0].object_id, id);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 21);
        }
        17034 => {
            put(&mut g, &land(), HAND);
            discard(&mut g, B, 1, false);
            let id = put(&mut g, &c.def, GY);
            mana(&mut g, "1ub");
            assert!(!can(&mut g, id, A));
            put(&mut g, &body("Paid"), HAND);
            for _ in 0..2 {
                put(&mut g, &land(), LIB);
            }
            attempt(&mut g, id, 0);
            find(&g, GY, "Paid");
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 23);
            find(&g, EX, &c.name);
        }
        25123 | 25124 => {
            mana(&mut g, "2u");
            let d = put(&mut g, &c.def, HAND);
            assert!(!can(&mut g, d, A));
            g.create_object_from_definition(&land(), B, HAND);
            let x = spell(&mut g, &boon("Cause", 0), B, vec![]);
            g.player_mut(B).unwrap().mana_pool.colorless = 1;
            attempt(&mut g, d, 0);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, x);
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        51187 | 51188 => {
            let src = place(&mut g, &c.def);
            g.remove_summoning_sickness(src);
            if c.id == 51188 {
                place(&mut g, &named("rest-in-peace", "Rest in Peace"));
            }
            for n in 1..=4 {
                let d = CardDefinitionBuilder::new(CardId::new(), format!("Relic {n}"))
                    .card_types(vec![CardType::Artifact])
                    .mana_cost(ManaCost::from_generic(n))
                    .build();
                put(&mut g, &d, HAND);
                put(&mut g, &land(), LIB);
            }
            mana(&mut g, "4");
            activate(&mut g, src);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 4);
            for n in 1..=3 {
                find(&g, BF, &format!("Relic {n}"));
            }
            find(&g, if c.id == 51188 { EX } else { GY }, "Relic 4");
        }
        58004 => {
            put(&mut g, &land(), HAND);
            discard(&mut g, B, 1, false);
            put(&mut g, &boon("Unrelated", 1), GY);
            for _ in 0..3 {
                put(&mut g, &body("Drawn"), LIB);
            }
            let x = put(&mut g, &named("lonely-sandbar", "Lonely Sandbar"), HAND);
            mana(&mut g, "u");
            activate(&mut g, x);
            resolve(&mut g, true);
            mana(&mut g, "1r");
            cast(
                &mut g,
                A,
                &named("tormenting-voice", "Tormenting Voice"),
                0,
                false,
                &[],
            );
            resolve(&mut g, true);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 5);
            find(&g, HAND, "Lonely Sandbar");
            find(&g, HAND, "Island probe");
            find(&g, GY, "Unrelated");
            find(&g, GY, "Tormenting Voice");
        }
        68939 => {
            for _ in 0..3 {
                put(&mut g, &land(), LIB);
            }
            for _ in 0..2 {
                put(&mut g, &body("Old"), HAND);
            }
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, false, &[]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn retrace(c: &Case) {
    let mut g = game();
    let d = if c.id == 16167 {
        place(&mut g, &c.def);
        CardDefinitionBuilder::new(CardId::new(), "Druid")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Druid])
            .mana_cost(ManaCost::from_generic(1))
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    } else {
        c.def.clone()
    };
    if c.id == 27080 {
        creature(&mut g, "Recipient", 2, 3);
    }
    let x = put(&mut g, &d, GY);
    for _ in 0..5 {
        put(&mut g, &land(), LIB);
    }
    for _ in 0..2 {
        fund(&mut g, A, &d);
        put(&mut g, &land(), HAND);
    }
    attempt(&mut g, x, 0);
    let orig = g.stack[0].object_id;
    find(&g, GY, "Island probe");
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    if c.id == 16167 {
        cancel(&mut g, orig);
    } else {
        pass(&mut g, true);
        assert_eq!(g.turn.priority_player, Some(A));
    }
    if c.id == 76000 {
        assert_eq!(tokens(&g).len(), 1);
    }
    let id = find(&g, GY, &d.card.name);
    attempt(&mut g, id, 0);
    assert!(!g.objects_in_zone(GY).contains(&id));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().hand.len(), 0);
    empty(&g);
    if c.id == 76000 {
        resolve(&mut g, true);
        assert_eq!(tokens(&g).len(), 3);
    }
}
fn top(c: &Case) {
    let mut g = game();
    if c.id == 10472 {
        let faces = subject(
            &json!({"route":"cosima-god-of-the-voyage-the-omenkeel","faces":["Cosima, God of the Voyage","The Omenkeel"]}),
        );
        for d in &faces {
            g.register_linked_face_definition(d);
        }
        let id = put(&mut g, &faces[0], LIB);
        put(&mut g, &named("bonesplitter", "Bonesplitter"), GY);
        // The Omenkeel costs {1}{U}. Two colorless mana could never
        // distinguish permission to cast the back face from affordability.
        mana(&mut g, "1u");
        assert!(!can(&mut g, id, A));
        let illuminator = enter(&mut g, &c.def);
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), 1);
        assert!(
            g.get_exiled_with_source_links(illuminator)
                .contains(&g.exile[0])
        );
        let mut control = g.clone();
        let ordinary = put(&mut control, &body("Ordinary artifact"), LIB);
        assert!(can(&mut control, ordinary, A), "same-type front face");
        attempt(&mut g, id, 0);
        origin(&g, LIB);
        assert_eq!(
            g.current_name(g.stack[0].object_id).as_deref(),
            Some("The Omenkeel")
        );
        return;
    }
    let src = place(&mut g, &c.def);
    match c.id {
        25953 => {
            let id = put(&mut g, &named("dryad-arbor", "Dryad Arbor"), LIB);
            assert!(!can(&mut g, id, A));
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .contains(&LegalAction::PlayLand { land_id: id })
            );
            let id = put(&mut g, &body("Control"), LIB);
            mana(&mut g, "1");
            assert!(can(&mut g, id, A));
        }
        27086 => {
            let id = put(&mut g, &xspell(), LIB);
            mana(&mut g, "1uu");
            assert!(!can(&mut g, id, A));
            mana(&mut g, "1");
            let mut control = g.clone();
            let fixed = put(&mut control, &boon("Fixed", 4), LIB);
            assert!(can(&mut control, fixed, A), "fixed mana value four");
            attempt(&mut g, id, 2);
            origin(&g, LIB);
            assert_eq!(g.stack[0].x_value, Some(2));
            empty(&g);
        }
        34552 | 67399 | 67402 => {
            if c.id != 34552 {
                let host = creature(&mut g, "Host", 2, 4);
                use ironsmith::{EffectContext, EffectExecutor, effects::AttachToEffect};
                AttachToEffect::new(ChooseSpec::SpecificObject(host))
                    .execute(&mut g, &mut EffectContext::new_default(src, A))
                    .unwrap();
                g.refresh_continuous_state().unwrap();
                assert!(!g.current_is_creature(src));
                assert_eq!(
                    g.object(src).unwrap().attached_to,
                    Some(ironsmith::object::AttachmentTarget::Object(host))
                );
            }
            if c.id == 67399 {
                let id = put(&mut g, &boon("Gift", 1), LIB);
                mana(&mut g, "1");
                attempt(&mut g, id, 0);
                assert!(g.detach_object_from_current_target(src));
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 21);
            } else {
                let d = named("lonely-sandbar", "Lonely Sandbar");
                let id = put(&mut g, &d, LIB);
                mana(&mut g, "u");
                assert!(ready(&mut g, id).is_none());
                discard(&mut g, A, 1, false);
                assert_eq!(g.player(A).unwrap().library.last(), Some(&id));
                let hand = g.move_object_by_effect(id, HAND).unwrap();
                assert!(ready(&mut g, hand).is_some());
            }
        }
        _ => {
            if c.id == 4253 {
                creature(&mut g, "Low", 1, 2);
                creature(&mut g, "High", 5, 6);
            }
            mana(&mut g, "1");
            for flash in [false, true] {
                let mut h = g.clone();
                let builder = CardDefinitionBuilder::new(CardId::new(), "Top")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Ninja])
                    .power_toughness(PowerToughness::fixed(4, 4))
                    .mana_cost(ManaCost::from_generic(1));
                let d = if flash {
                    builder.flash().build()
                } else {
                    builder.build()
                };
                let id = put(&mut h, &d, LIB);
                assert!(can(&mut h, id, A));
                let mut stack = h.clone();
                spell(&mut stack, &boon("Obstacle", 0), B, vec![]);
                assert_eq!(can(&mut stack, id, A), flash);
                let mut foe = h.clone();
                foe.turn.active_player = B;
                assert_eq!(can(&mut foe, id, A), flash);
                attempt(&mut h, id, 0);
                origin(&h, LIB);
                empty(&h);
            }
            let bad = put(&mut g, &sorcery("Wrong type", 1), LIB);
            assert!(!can(&mut g, bad, A));
            if matches!(c.id, 68414 | 42148) {
                let id = put(&mut g, &body("Too small or wrong tribe"), LIB);
                assert!(!can(&mut g, id, A));
            }
        }
    }
}
fn library(c: &Case) {
    let mut g = game();
    match c.id {
        1031 | 64489 | 64491 => {
            let src = place(&mut g, &c.def);
            g.remove_summoning_sickness(src);
            let below = put(&mut g, &body("Outside"), LIB);
            for _ in 0..if c.id == 1031 { 5 } else { 3 } {
                put(&mut g, &land(), LIB);
            }
            put(&mut g, &sorcery("Chosen", 1), LIB);
            if c.id == 1031 {
                g.add_player_counters_with_source(A, CounterType::Energy, 6, None, None)
                    .unwrap();
            } else {
                mana(&mut g, "6rg");
            }
            action(&mut g, src, 0, false);
            resolve(&mut g, true);
            origin(&g, LIB);
            assert_eq!(g.player(A).unwrap().library.last(), Some(&below));
            assert_eq!(g.player(A).unwrap().life, 20);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        23042 | 23044 => {
            for _ in 0..3 {
                put(&mut g, &land(), LIB);
            }
            let id = put(&mut g, &c.def, LIB);
            mana(&mut g, "1u");
            assert!(!can(&mut g, id, A));
            if c.id == 23044 {
                place(&mut g, &named("garruk-s-horde", "Garruk's Horde"));
                attempt(&mut g, id, 0);
                origin(&g, LIB);
            } else {
                mana(&mut g, "2gu");
                cast(
                    &mut g,
                    A,
                    &named("bring-to-light", "Bring to Light"),
                    0,
                    false,
                    &[],
                );
                resolve(&mut g, true);
                origin(&g, EX);
            }
            resolve(&mut g, true);
            drain(&mut g);
            resolve(&mut g, true);
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if c.id == 23042 { 1 } else { 2 }
            );
        }
        37253 => {
            for d in [xspell(), named("lightning-bolt", "Lightning Bolt")] {
                let mut h = game();
                h.create_object_from_definition(&d, B, LIB);
                spell(&mut h, &c.def, A, vec![P(B)]);
                resolve(&mut h, true);
                origin(&h, LIB);
                let e = h.stack.last().unwrap();
                assert_eq!(h.object(e.object_id).unwrap().owner, B);
                if d.card.name == "Variable" {
                    assert_eq!(e.x_value.unwrap_or_default(), 0);
                } else {
                    assert_eq!(e.targets.len(), 1);
                }
                resolve(&mut h, true);
                assert_eq!(h.player(B).unwrap().graveyard.len(), 1);
            }
        }
        52090 | 52092 | 52093 => {
            if c.id == 52093 {
                let mut h = game();
                fund(&mut h, A, &c.def);
                cast(&mut h, A, &c.def, 0, false, &[]);
                assert_eq!(h.stack.len(), 1);
                let mut h = game();
                place(&mut h, &c.def);
                mana(&mut h, "b");
                cast(
                    &mut h,
                    A,
                    &named("village-rites", "Village Rites"),
                    0,
                    false,
                    &[],
                );
                assert_eq!(h.stack.len(), 1);
                assert!(h.battlefield.is_empty());
            }
            place(&mut g, &c.def);
            let d = if c.id == 52090 {
                land()
            } else {
                sorcery("Revealed", 1)
            };
            put(&mut g, &d, LIB);
            mana(&mut g, "2");
            let x = cast(&mut g, A, &boon("Cause", 2), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            if c.id == 52090 {
                find(&g, HAND, "Island probe");
            } else {
                origin(&g, LIB);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, x);
        }
        _ => unreachable!(),
    }
}
fn lock(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    let land_id =
        g.create_object_from_definition(&named("lonely-sandbar", "Lonely Sandbar"), B, HAND);
    let other = g.create_object_from_definition(&land(), B, HAND);
    let instant = g.create_object_from_definition(&boon("Gift", 1), B, HAND);
    let sorcery = g.create_object_from_definition(&sorcery("Slow", 1), B, HAND);
    mana(&mut g, "2");
    g.player_mut(B).unwrap().mana_pool.blue = 2;
    let cycling = |g: &mut GameState| {
        g.turn.priority_player = Some(B);
        ironsmith::compute_legal_actions(g, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==land_id))
    };
    assert!(cycling(&mut g));
    assert!(can(&mut g, instant, B));
    assert!(!can(&mut g, instant, A));
    upkeep(&mut g, src);
    resolve(&mut g, true);
    assert!(!cycling(&mut g));
    assert!(!can(&mut g, instant, B));
    assert!(can(&mut g, instant, A));
    assert!(!can(&mut g, sorcery, A));
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    assert!(can(&mut g, sorcery, A));
    attempt(&mut g, sorcery, 0);
    origin(&g, HAND);
    resolve(&mut g, true);
    g.turn.priority_player = Some(A);
    assert!(
        ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id })
    );
    perform(&mut g, LegalAction::PlayLand { land_id }, 0, false, &[]);
    assert!(g.is_tapped(find(&g, BF, "Lonely Sandbar")));
    g.turn.priority_player = Some(A);
    assert!(
        !ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: other })
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "discount" => discount(c),
        "cost" => cost(c),
        "discard" => hand(c),
        "opponent" => opponent(c),
        "retrace" => retrace(c),
        "top" => top(c),
        "library" => library(c),
        "lock" => lock(c),
        _ => unreachable!(),
    }
}
