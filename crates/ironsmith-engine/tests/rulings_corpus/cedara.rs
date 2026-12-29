//! Named cases from Breeches through Butcher of the Horde.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    events::{BeginningOfUpkeepEvent, DamageEvent, DamageTarget, EventCause},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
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
        let response = if !targets.is_empty() && matches!(&ctx, DecisionContext::Targets(_)) {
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
fn hit(g: &mut GameState, src: ObjectId, by: ObjectId, t: DamageTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(by, t, 2, true, EventCause::combat_damage(by)),
            Default::default(),
        ),
    );
}
fn attack(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.priority_player = Some(p);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = ironsmith::CombatState::default();
    let targets = [ironsmith::AttackerDeclaration {
        creature: x,
        target: ironsmith::AttackTarget::Player(if p == B { A } else { B }),
    }];
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &targets,
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn typed(st: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Typed")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![st])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
fn cast_subject(g: &mut GameState, c: &Case, targets: &[Target]) -> ObjectId {
    fund(g, A, &c.def);
    cast(g, A, &c.def, 0, false, targets)
}
fn breeches(c: &Case) {
    let mut seen = [false; 2];
    for seed in 1..=32 {
        let mut g = game();
        g.set_random_seed(seed);
        let src = place(&mut g, &c.def);
        let art = place(&mut g, &body("Fuel"));
        cast(&mut g, A, &boon("Earlier", 0), 0, false, &[]);
        resolve(&mut g, true);
        let d = named("lightning-bolt", "Lightning Bolt");
        mana(&mut g, "r");
        let id = cast(&mut g, A, &d, 0, false, &[P(B)]);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        assert!(g.stack[1].targets.is_empty());
        let mut h = g.clone();
        let q = pass(&mut h, false);
        assert!(q.entries.is_empty());
        assert_eq!(h.stack.len(), 1);
        assert!(h.battlefield.contains(&art));
        let q = pass(&mut g, true);
        stack(&mut g, q);
        assert!(!g.battlefield.contains(&art));
        assert_eq!(g.stack.len(), 2);
        assert!(g.stack[1].is_ability);
        let targets = g.stack[1].targets.clone();
        if targets.is_empty() {
            seen[0] = true;
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Artifact])
                .with_trigger(
                    ironsmith::triggers::Trigger::spell_cast(None, ironsmith::PlayerFilter::Any),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let w = place(&mut g, &watcher);
            let q = pass(&mut g, false);
            assert!(!q.entries.iter().any(|t| t.source == w));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(
                g.object(g.stack[1].object_id).unwrap().kind,
                ObjectKind::SpellCopy
            );
            assert_eq!(g.stack[1].targets, vec![P(B)]);
            resolve(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 17);
        } else {
            seen[1] = true;
            assert_eq!(targets.len(), 1);
            let p = targets[0];
            resolve(&mut g, true);
            match p {
                P(player) => assert_eq!(
                    g.player(player).unwrap().life,
                    if player == A { 20 } else { 19 }
                ),
                O(v) => assert_eq!(g.damage_on(v), 1),
            }
        }
        assert_eq!(g.stack[0].object_id, id);
        if seen == [true, true] {
            break;
        }
    }
    assert_eq!(seen, [true, true]);
}
fn breena_attack(c: &Case) {
    // Flying, draw and counters are separate parts. Remove Breena in response.
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.write_life_total(B, 24);
    let src = place(&mut g, &c.def);
    let third = PlayerId(2);
    g.turn.active_player = third;
    change(
        &mut g,
        src,
        Modification::SetCardTypes(vec![CardType::Enchantment]),
    );
    let x = g.create_object_from_definition(&typed(Subtype::Warrior), third, BF);
    g.create_object_from_definition(&land(), third, LIB);
    let q = attack(&mut g, x, third);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].targets.is_empty());
    g.move_object_by_effect(src, GY).unwrap();
    let mut h = g.clone();
    resolve(&mut h, true);
    assert_eq!(h.player(third).unwrap().hand.len(), 1);
    let late = creature(&mut g, "Late", 1, 1);
    resolve(&mut g, true);
    assert_eq!(g.counter_count(late, PLUS), 2);
}
fn triggers(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    match c.id {
        8488 => {
            let x = creature(&mut g, "Borrower", 2, 2);
            cast(&mut g, A, &boon("Cause", 0), 0, false, &[]);
            assert!(g.stack.iter().any(|e| e.is_ability && e.object_id == x));
            g.move_object_by_effect(src, GY).unwrap();
            while g.stack.len() > 1 {
                resolve(&mut g, true);
            }
            assert_eq!(g.current_power(x), Some(3));
        }
        8617 => {
            let mut d = body("Both");
            d.card.subtypes = vec![Subtype::Phyrexian];
            mana(&mut g, "1");
            cast(&mut g, A, &d, 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
        }
        8632 => {
            g.remove_summoning_sickness(src);
            g.tap(src);
            let x = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::create_tokens(typed(Subtype::Knight), 2)],
            ));
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            for _ in 0..2 {
                resolve(&mut g, true);
                assert!(!g.is_tapped(src));
                activate(&mut g, src);
                resolve(&mut g, true);
            }
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        8647 => {
            g.move_object_by_effect(src, EX).unwrap();
            g.turn.active_player = B;
            cast_subject(&mut g, c, &[]);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            let id = find(&g, BF, &c.name);
            assert_eq!(g.counter_count(id, PLUS), 0);
            cast(&mut g, A, &boon("Second", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(id, PLUS), 1);
        }
        8742 => {
            g.set_current_controller(src, B).unwrap();
            let (entries, active) = ironsmith::triggers::check_state_triggers(&g, &[]);
            assert_eq!(entries.len(), 1);
            *g.effect_store.active_state_trigger_conditions = active;
            let mut q = TriggerQueue::new();
            for t in entries {
                q.add(t);
            }
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert!(
                ironsmith::triggers::check_state_triggers(&g, &[])
                    .0
                    .is_empty()
            );
            let mut h = g.clone();
            h.stack.pop();
            assert_eq!(
                ironsmith::triggers::check_state_triggers(&h, &[]).0.len(),
                1
            );
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 13);
            assert!(!g.battlefield.contains(&src));
        }
        8788 => {
            let x = g.create_object_from_definition(&typed(Subtype::Sliver), B, BF);
            hit(&mut g, src, x, DamageTarget::Player(A));
            assert_eq!(g.stack[0].controller, A);
            let mut h = g.clone();
            resolve(&mut h, false);
            assert!(tokens(&h).is_empty());
            struct SliverChoice(bool);
            impl DecisionMaker for SliverChoice {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    assert_eq!(c.player, B);
                    self.0 = true;
                    true
                }
            }
            let mut chooser = SliverChoice(false);
            resolve_stack_entry_with(&mut g, &mut chooser)
                .unwrap()
                .expect_complete();
            assert!(chooser.0);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.current_controller(tokens(&g)[0]), Some(B));
        }
        8792 => {
            g.move_object_by_effect(src, GY).unwrap();
            drain(&mut g);
            if !g.stack.is_empty() {
                resolve(&mut g, false);
            }
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            g.turn_store.end_steps_started_this_turn += 1;
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().life, 19);
            find(&g, HAND, &c.name);
        }
        8807 => {
            let x = creature(&mut g, "Dealer", 2, 2);
            hit(&mut g, src, x, DamageTarget::Object(src));
            let mut h = g.clone();
            resolve(&mut h, false);
            assert!(tokens(&h).is_empty());
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 2);
        }
        8945 => {
            put(&mut g, &land(), LIB);
            let mut h = g.clone();
            h.turn.phase = Phase::Beginning;
            h.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
            assert!(q.entries.is_empty());
            let x = creature(&mut g, "Large", 7, 7);
            upkeep(&mut g, src);
            h = g.clone();
            h.move_object_by_effect(x, GY).unwrap();
            resolve(&mut h, true);
            assert!(h.player(A).unwrap().hand.is_empty());
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        8964 => {
            put(&mut g, &land(), HAND);
            upkeep(&mut g, src);
            put(&mut g, &land(), HAND);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        9108 => {
            let x = place(&mut g, &named("llanowar-elves", "Llanowar Elves"));
            g.remove_summoning_sickness(x);
            action(&mut g, x, 0, true);
            assert!(g.stack.is_empty());
            let v = place(&mut g, &named("prodigal-sorcerer", "Prodigal Sorcerer"));
            g.remove_summoning_sickness(v);
            activate(&mut g, v);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 19);
        }
        9144 => {
            g.move_object_by_effect(src, EX).unwrap();
            for _ in 0..3 {
                put(&mut g, &land(), GY);
            }
            cast_subject(&mut g, c, &[]);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            let x = find(&g, BF, &c.name);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(x, PLUS), 2);
            assert!(g.player(A).unwrap().graveyard.is_empty());
            assert!(g.stack.is_empty());
        }
        _ => unreachable!(),
    }
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        8510 => {
            g.create_object_from_definition(&named("elvish-visionary", "Elvish Visionary"), B, LIB);
            put(&mut g, &land(), LIB);
            spell(&mut g, &c.def, A, vec![P(B)]);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            let x = find(&g, BF, "Elvish Visionary");
            assert_eq!(g.current_controller(x), Some(A));
            assert_eq!(g.stack[0].controller, A);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        8604 => {
            let x = put(&mut g, &named("sol-ring", "Sol Ring"), GY);
            spell(&mut g, &c.def, A, vec![O(x)]);
            g.stack[0].chosen_modes = Some(vec![1]);
            resolve(&mut g, true);
            let x = find(&g, BF, "Sol Ring");
            assert_eq!(g.current_power(x), Some(3));
            assert!(g.current_has_static_ability_id(x, K::Flying));
            g.remove_summoning_sickness(x);
            action(&mut g, x, 0, true);
            assert!(g.is_tapped(x));
        }
        8715 => {
            let id = put(&mut g, &c.def, HAND);
            fund(&mut g, A, &c.def);
            assert!(!can(&mut g, id, A));
            place(&mut g, &body("Legal"));
            assert!(can(&mut g, id, A));
        }
        8725 => {
            let x = g.create_object_from_definition(&typed(Subtype::Warrior), B, BF);
            g.turn.active_player = B;
            attack(&mut g, x, B);
            spell(&mut g, &c.def, A, vec![O(x)]);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.current_controller(tokens(&g)[0]), Some(A));
        }
        8854 => {
            mana(&mut g, "1");
            let x = cast(&mut g, A, &body("Countered"), 0, false, &[]);
            cancel(&mut g, x);
            let no = find(&g, GY, "Countered");
            let ok = place(&mut g, &body("Died"));
            let yes = g.move_object_by_effect(ok, GY).unwrap();
            let s = put(&mut g, &c.def, HAND);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                None,
            );
            assert!(req[0].legal_targets.contains(&O(yes)));
            assert!(!req[0].legal_targets.contains(&O(no)));
        }
        8952 | 8953 => {
            let x = place(&mut g, &body("Attacker"));
            attack(&mut g, x, A);
            cast_subject(&mut g, c, &[O(x)]);
            resolve(&mut g, true);
            let (n, k) = if c.id == 8952 {
                (2, K::Indestructible)
            } else {
                (3, K::Trample)
            };
            assert_eq!(g.current_power(x), Some(2 + n));
            assert_eq!(g.current_toughness(x), Some(3 + n));
            assert!(g.current_has_static_ability_id(x, k));
        }
        9052 => {
            let x = creature(&mut g, "Survivor", 2, 9);
            put(&mut g, &land(), GY);
            cast_subject(&mut g, c, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 6);
            for delay in [false, true] {
                let mut h = g.clone();
                if delay {
                    later(&mut h);
                }
                h.move_object_by_effect(x, GY).unwrap();
                drain(&mut h);
                assert_eq!(h.stack.len(), usize::from(!delay));
                if !delay {
                    resolve(&mut h, true);
                }
                assert_eq!(h.player(A).unwrap().graveyard.is_empty(), !delay);
            }
        }
        9074 => {
            place(
                &mut g,
                &named("narset-parter-of-veils", "Narset, Parter of Veils"),
            );
            for p in [A, B] {
                for _ in 0..4 {
                    g.create_object_from_definition(&land(), p, LIB);
                }
                for _ in 0..3 {
                    g.create_object_from_definition(&land(), p, HAND);
                }
            }
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
        }
        _ => unreachable!(),
    }
}
fn delver(g: &mut GameState) -> CardDefinition {
    let defs = subject(
        &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
    );
    for d in &defs {
        g.register_linked_face_definition(d);
    }
    defs[0].clone()
}
struct Last;
impl DecisionMaker for Last {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        vec![c.options.iter().rfind(|o| o.legal).unwrap().index]
    }
}
fn activation(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let src = place(&mut g, &c.def);
    g.remove_summoning_sickness(src);
    match c.id {
        8579 | 9163 => {
            mana(&mut g, "1");
            creature(&mut g, "Fuel", 1, 1);
            action(&mut g, src, 0, false);
            let mut h = g.clone();
            resolve(&mut g, true);
            resolve_stack_entry_with(&mut h, &mut Last)
                .unwrap()
                .expect_complete();
            if c.id == 8579 {
                assert_eq!(g.current_power(src), Some(4));
                assert_eq!(h.current_power(src), Some(2));
            } else {
                assert!(g.current_has_static_ability_id(src, K::Vigilance));
                assert!(h.current_has_static_ability_id(src, K::Haste));
                assert!(!g.current_has_static_ability_id(src, K::Haste));
            }
        }
        8710 => {
            let d = delver(&mut g);
            let x = place(&mut g, &d);
            assert!(g.transform_permanent(x).unwrap());
            attack(&mut g, src, A);
            let a = ready(&mut g, src).unwrap();
            perform(&mut g, a, 0, false, &[P(B)]);
            assert!(!g.battlefield.contains(&x));
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        8944 => {
            for _ in 0..8 {
                place(&mut g, &land());
            }
            let d = CardDefinitionBuilder::new(CardId::new(), "Unique")
                .card_types(vec![CardType::Land])
                .supertypes(vec![ironsmith::Supertype::Legendary])
                .build();
            place(&mut g, &d);
            put(&mut g, &d, HAND);
            activate(&mut g, src);
            resolve(&mut g, true);
            assert!(g.is_flipped(src));
        }
        9061 => {
            let x = place(&mut g, &named("grizzly-bears", "Grizzly Bears"));
            let y = place(&mut g, &named("kor-firewalker", "Kor Firewalker"));
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
            g.remove_summoning_sickness(x);
            g.refresh_continuous_state().unwrap();
            let a = ready(&mut g, x).unwrap();
            perform(&mut g, a, 0, false, &[O(y)]);
            assert_eq!(g.stack[0].object_id, x);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(y), 2);
        }
        9136 => {
            mana(&mut g, "1");
            creature(&mut g, "Fuel", 1, 5);
            for _ in 0..5 {
                put(&mut g, &land(), LIB);
            }
            activate(&mut g, src);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 25);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn permission(c: &Case) {
    let mut g = game();
    match c.id {
        8610 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Expensive")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(6))
                .additional_cost(ironsmith::TotalCost::from_cost(
                    ironsmith::costs::Cost::life(1),
                ))
                .kicker(ironsmith::TotalCost::from_cost(
                    ironsmith::costs::Cost::life(2),
                ))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            for _ in 0..5 {
                put(&mut g, &d, LIB);
            }
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            assert!(!g.stack.is_empty());
            assert!(g.stack.iter().all(|e| e.optional_costs_paid.was_kicked()));
            assert_eq!(g.player(A).unwrap().life, 20 - 3 * g.stack.len() as i32);
        }
        8738 => {
            let src = put(&mut g, &c.def, GY);
            place(&mut g, &typed(Subtype::Warrior));
            mana(&mut g, "2ugg");
            assert!(can(&mut g, src, A));
            g.turn.active_player = B;
            assert!(!can(&mut g, src, A));
            g.turn.active_player = A;
            spell(&mut g, &boon("Pending", 0), B, vec![]);
            assert!(!can(&mut g, src, A));
        }
        8830 => {
            let src = place(&mut g, &c.def);
            let x = creature(&mut g, "Victim", 1, 1);
            let d = named("chain-assassination", "Chain Assassination");
            action(&mut g, src, 0, true);
            assert!(g.is_tapped(src));
            // Reserve one generic pip of the printed cost for Headquarters.
            // No combat damage this turn. Only the normal cost can be paid.
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            for pip in d.card.mana_cost.as_ref().unwrap().pips() {
                let (symbol, n) = match pip[0] {
                    ManaSymbol::Generic(n) => (ManaSymbol::Colorless, u32::from(n) - 1),
                    sym => (sym, 1),
                };
                g.player_mut(A).unwrap().mana_pool.add(symbol, n);
            }
            let mut control = game();
            let victim = creature(&mut control, "Victim", 1, 1);
            fund(&mut control, A, &d);
            cast(&mut control, A, &d, 0, false, &[O(victim)]);
            cast(&mut g, A, &d, 0, false, &[O(x)]);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x));
        }
        8873 => {
            put(&mut g, &land(), LIB);
            enter(&mut g, &c.def);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            let x = find(&g, EX, "Island probe");
            let y = put(&mut g, &land(), HAND);
            let acts = ironsmith::compute_legal_actions(&g, A).unwrap();
            assert!(acts.contains(&LegalAction::PlayLand { land_id: y }));
            assert!(!acts.contains(&LegalAction::PlayLand { land_id: x }));
        }
        9105 => {
            let d = delver(&mut g);
            put(&mut g, &d, LIB);
            for distinct in [true, false] {
                let mut h = g.clone();
                let other = if distinct { land() } else { d.clone() };
                put(&mut h, &other, LIB);
                enter(&mut h, &c.def);
                resolve(&mut h, true);
                // CR 701.23b allows a partial result for a stated-quality
                // hidden search. Two identical fronts yield exactly one card
                // here, which the opponent must put into our hand.
                let player = h.player(A).unwrap();
                assert_eq!(player.hand.len(), 1);
                assert_eq!(player.graveyard.len(), usize::from(distinct));
                assert_eq!(player.library.len(), usize::from(!distinct));
                if !distinct {
                    assert_eq!(h.current_name(player.hand[0]).as_deref(), Some("Delver of Secrets"));
                    assert_eq!(h.current_name(player.library[0]).as_deref(), Some("Delver of Secrets"));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn combat(c: &Case) {
    let mut g = game();
    if c.id == 8870 {
        let x = enter(&mut g, &c.def);
        assert_eq!(g.stack[0].targets, vec![O(x)]);
        resolve(&mut g, true);
        assert!(g.current_has_static_ability_id(x, K::DoubleStrike));
        assert!(g.current_has_static_ability_id(x, K::Lifelink));
        later(&mut g);
        assert!(!g.current_has_static_ability_id(x, K::DoubleStrike));
        let q = attack(&mut g, x, A);
        stack(&mut g, q);
        resolve(&mut g, true);
        assert!(g.current_has_static_ability_id(x, K::DoubleStrike));
        assert!(g.current_has_static_ability_id(x, K::Lifelink));
        return;
    }
    let x = place(&mut g, &c.def);
    let p = g.current_power(x).unwrap();
    match c.id {
        8849 => {
            let y = g.create_object_from_definition(&c.def, B, BF);
            g.refresh_continuous_state().unwrap();
            for v in [x, y] {
                assert_eq!(g.current_power(v), Some(p + 2));
                assert!(g.current_has_static_ability_id(v, K::Haste));
            }
        }
        8962 => {
            let mut h = g.clone();
            assert!(attack(&mut h, x, A).entries.is_empty());
            let v = place(&mut g, &typed(Subtype::Warrior));
            let q = attack(&mut g, x, A);
            stack(&mut g, q);
            let mut h = g.clone();
            h.move_object_by_effect(v, GY).unwrap();
            resolve(&mut h, true);
            assert!(!h.current_has_static_ability_id(x, K::FirstStrike));
            resolve(&mut g, true);
            g.move_object_by_effect(v, GY).unwrap();
            assert!(g.current_has_static_ability_id(x, K::FirstStrike));
        }
        9002 => {
            let v = creature(&mut g, "Other", 2, 2);
            let mut d = body("Animated");
            d.card.card_types.push(CardType::Land);
            let l = place(&mut g, &d);
            g.remove_summoning_sickness(v);
            g.remove_summoning_sickness(l);
            attack(&mut g, x, A);
            spell(
                &mut g,
                &named("savage-beating", "Savage Beating"),
                A,
                vec![],
            );
            g.stack[0].chosen_modes = Some(vec![1]);
            resolve(&mut g, true);
            assert_eq!(g.turn_store.additional_phases, vec![Phase::Combat]);
            hit(&mut g, x, x, DamageTarget::Player(B));
            resolve(&mut g, true);
            assert_eq!(
                g.turn_store.additional_phases,
                vec![Phase::Combat, Phase::Combat]
            );
            for free in [false, true] {
                g.turn.step = Some(Step::EndCombat);
                ironsmith::turn::advance_phase(&mut g).unwrap();
                assert_eq!(g.turn.phase, Phase::Combat);
                g.turn.step = Some(Step::DeclareAttackers);
                assert!(ironsmith::can_attack(g.object(l).unwrap(), &g));
                assert_eq!(ironsmith::can_attack(g.object(v).unwrap(), &g), free);
            }
        }
        9083 => {
            let v = place(&mut g, &typed(Subtype::Dinosaur));
            let q = attack(&mut g, x, A);
            stack(&mut g, q);
            g.move_object_by_effect(v, GY).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.current_power(x), Some(p + 1));
        }
        9155 => {
            let mut d = typed(Subtype::Rogue);
            d.card.subtypes.push(Subtype::Snake);
            place(&mut g, &d);
            let q = attack(&mut g, x, A);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.current_power(x), Some(p + 1));
        }
        9157 | 9158 => {
            let many: Vec<_> = (0..=p)
                .map(|_| (O(g.create_object_from_definition(&body("Other"), B, BF)), 1))
                .collect();
            attack(&mut g, x, A);
            let prompt = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                &g,
                g.combat.as_ref().unwrap(),
                false,
                None,
            )
            .expect("unblocked damage may be divided");
            assert_eq!(prompt.source, x);
            prompt
                .validate(&g, &[(P(B), p as u32 - 1), many[0]])
                .unwrap();
            assert!(prompt.validate(&g, &[]).is_err());
            assert!(prompt.validate(&g, &many).is_err());
        }
        _ => unreachable!(),
    }
}
use ironsmith::{
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn forge(c: &Case) {
    let mut g = game();
    let x = place(&mut g, &c.def);
    let red = named("prodigal-pyromancer", "Prodigal Pyromancer");
    if c.id == 9124 {
        activate(&mut g, x);
        assert!(g.stack[0].targets.is_empty());
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    let src = if c.id == 9122 {
        spell(&mut g, &red, B, vec![])
    } else {
        g.create_object_from_definition(&red, B, BF)
    };
    let stable = g.object(src).unwrap().stable_id;
    activate(&mut g, x);
    assert!(g.stack.last().unwrap().targets.is_empty());
    resolve(&mut g, true);
    if c.id == 9122 {
        resolve(&mut g, true);
    }
    let src = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&src));
    for white in [false, true] {
        let mut h = g.clone();
        if white {
            change(
                &mut h,
                src,
                Modification::SetColors(ironsmith::ColorSet::WHITE),
            );
        }
        assert_eq!(
            h.current_colors(src),
            Some(if white {
                ironsmith::ColorSet::WHITE
            } else {
                ironsmith::ColorSet::RED
            })
        );
        h.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
        ));
        resolve(&mut h, true);
        assert_eq!(h.player(A).unwrap().life, if white { 18 } else { 20 });
    }
}
struct All;
impl DecisionMaker for All {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        assert_eq!(c.max, 3);
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.max)
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn modes(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Study")
        .card_types(vec![CardType::Sorcery])
        .subtypes(vec![Subtype::Lesson])
        .build();
    for _ in 0..4 {
        put(&mut g, &d, GY);
    }
    let l = place(&mut g, &land());
    let id = spell(&mut g, &c.def, A, vec![]);
    let stable = g.object(id).unwrap().stable_id;
    resolve(&mut g, true);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut All).unwrap();
    let mut picks = g.stack[0].chosen_modes.clone().unwrap();
    picks.sort();
    assert_eq!(picks, vec![0, 1, 2]);
    resolve(&mut g, true);
    assert_eq!(
        g.counter_count(g.find_object_by_stable_id(stable).unwrap(), PLUS),
        3
    );
    assert_eq!(g.counter_count(l, PLUS), 3);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "breeches" => breeches(c),
        "breena" => breena_attack(c),
        "trigger" => triggers(c),
        "spell" => spells(c),
        "activation" => activation(c),
        "permission" => permission(c),
        "attack" => combat(c),
        "forge" => forge(c),
        "modes" => modes(c),
        _ => unreachable!(),
    }
}
