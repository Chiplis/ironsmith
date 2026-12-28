//! Distinguish a spell, its cast triggers, and independently resolving copies.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target,
    TotalCost, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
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
fn cancel(g: &mut GameState, id: ObjectId) {
    let who = creature(g, "Intervention", 1, 2);
    g.push_to_stack(StackEntry::ability(
        who,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    // The countered spell and its surviving on-cast trigger share a source.
    assert!(!g.stack.iter().any(|e| !e.is_ability && e.object_id == id));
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
fn copy(g: &mut GameState, x: ObjectId, n: i32) -> TriggerQueue {
    let src = creature(g, "Copy", 1, 2);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(x), n)],
    ));
    let q = pass(g, true);
    assert_eq!(g.stack.len(), 1 + n as usize);
    assert_eq!(g.stack[0].object_id, x);
    for e in &g.stack[1..] {
        assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
    }
    q
}
fn prior(g: &mut GameState) {
    let id = cast(g, A, &boon("Earlier", 0), 0, false, &[]);
    cancel(g, id);
}
fn watcher(g: &mut GameState) -> ObjectId {
    place(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Watcher")
            .card_types(vec![CardType::Artifact])
            .with_trigger(
                Trigger::spell_cast(None, PlayerFilter::Any),
                vec![Effect::gain_life(1)],
            )
            .build(),
    )
}
fn stock(g: &mut GameState) {
    for p in [A, B] {
        for _ in 0..7 {
            g.create_object_from_definition(&body("Library card"), p, Zone::Library);
        }
    }
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
use Target::{Object as O, Player as P};
fn check_copy(g: &GameState, i: usize, p: PlayerId) {
    let e = &g.stack[i];
    assert_eq!(e.controller, p);
    assert!(!e.is_ability);
    assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
const GY: Zone = Zone::Graveyard;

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
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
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
const LIB: Zone = Zone::Library;
const HAND: Zone = Zone::Hand;
fn spellcard() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Kicked")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .kicker(TotalCost::from_cost(ironsmith::costs::Cost::life(2)))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn cast_top(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    if c.id == 51955 {
        g.set_class_level(src, 3);
    }
    if c.id == 52457 {
        g.set_chosen_creature_type(src, Subtype::Wizard);
    }
    if c.id == 41541 {
        let id = put(&mut g, &named("wild-guess", "Wild Guess"), LIB);
        mana(&mut g, "rr");
        assert!(!can(&mut g, id, A));
        put(&mut g, &boon("Discard", 1), HAND);
        attempt(&mut g, id, 0);
        assert!(g.player(A).unwrap().hand.is_empty());
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        assert_eq!(g.stack.len(), 2);
        return;
    }
    for flash in [false, true] {
        let mut h = g.clone();
        let mut b =
            CardDefinitionBuilder::new(CardId::new(), "Top").mana_cost(ManaCost::from_generic(1));
        if c.id == 25677 {
            b = b
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![Subtype::Equipment]);
        } else {
            b = b
                .card_types(vec![CardType::Creature])
                .subtypes(vec![if c.id == 37433 {
                    Subtype::Dragon
                } else {
                    Subtype::Wizard
                }])
                .power_toughness(PowerToughness::fixed(3, 4));
        }
        let d = if flash { b.flash().build() } else { b.build() };
        let id = put(&mut h, &d, LIB);
        mana(&mut h, "1");
        assert!(can(&mut h, id, A));
        let mut waiting = h.clone();
        spell(&mut waiting, &boon("Older", 0), B, vec![]);
        assert_eq!(can(&mut waiting, id, A), flash);
        h.turn.active_player = B;
        assert_eq!(can(&mut h, id, A), flash);
        h.turn.active_player = A;
        attempt(&mut h, id, 0);
        assert_eq!(
            h.cast_origin_snapshot(h.stack[0].object_id).unwrap().zone,
            LIB
        );
    }
}
fn cast_count(c: &Case) {
    let mut g = game();
    stock(&mut g);
    match c.id {
        9758 => {
            let src = place(&mut g, &c.def);
            prior(&mut g);
            let x = cast(&mut g, A, &boon("Second", 0), 0, false, &[]);
            let q = copy(&mut g, x, 1);
            assert!(q.entries.is_empty());
            resolve(&mut g, false);
            resolve(&mut g, false);
            cast(&mut g, A, &boon("Third", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
        }
        57373 | 71695 => {
            let src = place(&mut g, &c.def);
            g.remove_summoning_sickness(src);
            mana(&mut g, "r");
            assert!(ready(&mut g, src).is_none());
            for i in 1..=if c.id == 57373 { 1 } else { 3 } {
                let id = cast(&mut g, A, &boon("Earlier", 0), 0, false, &[]);
                if c.id == 57373 {
                    assert!(ready(&mut g, src).is_some());
                }
                cancel(&mut g, id);
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert_eq!(ready(&mut g, src).is_some(), c.id == 57373 || i >= 3);
            }
        }
        62317 => {
            place(&mut g, &c.def);
            cast(&mut g, A, &boon("First", 0), 0, false, &[]);
            cast(&mut g, B, &boon("Second", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 4);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().hand.len(), 0);
        }
        43990 | 43991 => {
            prior(&mut g);
            place(&mut g, &c.def);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            prior(&mut g);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 2);
        }
        60785 | 60790 | 60792 => {
            let src = place(&mut g, &c.def);
            g.set_class_level(src, 3);
            let x = cast(&mut g, A, &boon("First", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            if c.id == 60785 {
                resolve(&mut g, true);
                let q = copy(&mut g, x, 1);
                assert!(q.entries.is_empty());
                resolve(&mut g, true);
                resolve(&mut g, true);
                cast(&mut g, A, &boon("Second", 0), 0, false, &[]);
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 17);
            } else {
                cancel(&mut g, x);
                prior(&mut g);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 16);
            }
        }
        65142 => {
            put(&mut g, &c.def, GY);
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, false, &[]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        _ => {
            for more in [false, true] {
                let mut h = g.clone();
                let x = creature(&mut h, "Recipient", 2, 9);
                if more && c.id != 60041 {
                    prior(&mut h);
                }
                fund(&mut h, A, &c.def);
                let ts = if c.id == 39396 { vec![] } else { vec![O(x)] };
                cast(&mut h, A, &c.def, 0, false, &ts);
                if more && c.id == 60041 {
                    prior(&mut h);
                }
                resolve(&mut h, true);
                if c.id == 68352 {
                    assert_eq!(h.damage_on(x), if more { 3 } else { 2 });
                } else {
                    assert_eq!(
                        h.player(A).unwrap().hand.len(),
                        usize::from(more) + usize::from(c.id == 39396)
                    );
                }
            }
        }
    }
}
fn last_known(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    let p = if c.id == 72445 { B } else { A };
    let d = match c.id {
        2185 | 68913 => {
            if c.id == 68913 {
                place(
                    &mut g,
                    &named("goblin-electromancer", "Goblin Electromancer"),
                );
                boon("Reduced", 3)
            } else {
                CardDefinitionBuilder::new(CardId::new(), "Reduced")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Horror])
                    .mana_cost(ManaCost::from_generic(3))
                    .power_toughness(PowerToughness::fixed(3, 4))
                    .build()
            }
        }
        37522 => named("opt", "Opt"),
        56153 => {
            for _ in 0..7 {
                put(&mut g, &body("Hand"), HAND);
            }
            named("maro", "Maro")
        }
        56154 => {
            mana(&mut g, "7g");
            cast(
                &mut g,
                A,
                &named("hungering-hydra", "Hungering Hydra"),
                7,
                false,
                &[],
            );
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, false);
            assert_eq!(g.stack.len(), 0);
            return;
        }
        _ => boon("Large", 5),
    };
    if matches!(c.id, 2185 | 68913) {
        mana(&mut g, "2");
    } else {
        fund(&mut g, p, &d);
    }
    let x = cast(&mut g, p, &d, 0, false, &[]);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, src);
    cancel(&mut g, x);
    if c.id == 56153 {
        for id in g.objects_in_zone(HAND) {
            g.move_object_by_effect(id, GY).unwrap();
        }
    }
    resolve(&mut g, true);
    match c.id {
        2185 => assert_eq!(g.player(B).unwrap().life, 19),
        68913 => assert_eq!(g.player(A).unwrap().life, 17),
        37522 => assert_eq!(g.player(A).unwrap().life, 21),
        38393 => assert_eq!(tokens(&g).len(), 1),
        56153 => assert_eq!(g.player(B).unwrap().life, 16),
        72445 => assert_eq!(g.current_power(src), Some(5)),
        _ => unreachable!(),
    }
}
fn program(g: &mut GameState, id: ObjectId, active: bool, index: usize) {
    let (i, p) = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if active => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !active => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .expect("printed program");
    g.push_to_stack(StackEntry::ability(id, A, p).with_ability_index(i));
    resolve(g, true);
}
fn delayed(c: &Case) {
    for targeted in [false, true] {
        let mut g = game();
        let mut expected = 1;
        match c.id {
            528 | 533 => {
                let src = place(&mut g, &c.def);
                g.add_counters(src, CounterType::Charge, 3).unwrap();
                activate(&mut g, src);
                resolve(&mut g, true);
                g.move_object_by_effect(src, GY).unwrap();
            }
            21530 => {
                let src = place(&mut g, &c.def);
                action(&mut g, src, 0, true);
                assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
            }
            10874 | 10878 | 10880 | 51810 | 51811 => {
                let src = enter(&mut g, &c.def);
                program(&mut g, src, true, 1);
                g.move_object_by_effect(src, GY).unwrap();
            }
            63801 | 67229 => {
                let src = place(&mut g, &c.def);
                let chapter = if c.id == 63801 && !targeted { 1 } else { 2 };
                if chapter == 2 && c.id == 63801 {
                    expected = 2;
                }
                // Produce a real lore-counter event. Chapter III of
                // Cerberus schedules one trigger that makes two copies.
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(
                    &mut g,
                    src,
                    chapter + 1,
                    &mut q,
                )
                .unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                q.entries.retain(|e| {
                    e.source == src
                        && e.ability
                            .trigger
                            .saga_chapters()
                            .is_some_and(|ns| ns.contains(&(chapter + 1)))
                });
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, true);
                g.move_object_by_effect(src, GY).unwrap();
            }
            _ => {
                if c.id == 31657 && targeted {
                    let id = creature(&mut g, "Attacker", 2, 3);
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::DeclareAttackers);
                    g.remove_summoning_sickness(id);
                    ironsmith::apply_attacker_declarations(
                        &mut g,
                        &mut ironsmith::CombatState::default(),
                        &mut TriggerQueue::new(),
                        &[ironsmith::AttackerDeclaration {
                            creature: id,
                            target: ironsmith::AttackTarget::Player(B),
                        }],
                    )
                    .unwrap();
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    expected = 2;
                }
                let id = spell(&mut g, &c.def, A, vec![]);
                if matches!(c.id, 70301 | 70302) {
                    g.stack.last_mut().unwrap().chosen_modes = Some(vec![0]);
                }
                resolve(&mut g, true);
                assert!(!g.stack.iter().any(|e| e.object_id == id));
            }
        }
        let id = if targeted {
            let d = named("lightning-bolt", "Lightning Bolt");
            fund(&mut g, A, &d);
            cast(&mut g, A, &d, 0, false, &[P(B)])
        } else {
            cast(&mut g, A, &spellcard(), 0, true, &[])
        };
        assert_eq!(g.stack.len(), 1 + if c.id == 63801 { 1 } else { expected });
        if c.id == 533 {
            let mut h = g.clone();
            cancel(&mut h, id);
            resolve(&mut h, false);
            check_copy(&h, 0, A);
            resolve(&mut h, false);
            assert!(h.stack.is_empty());
        }
        let watch = watcher(&mut g);
        let mut nfor = 0;
        for _ in 0..8 {
            if g.stack.len() <= 1 {
                break;
            }
            let i = g.stack.len() - 1;
            if g.stack[i].is_ability {
                let q = pass(&mut g, false);
                assert!(!q.entries.iter().any(|e| e.source == watch));
            } else {
                check_copy(&g, i, A);
                assert_eq!(g.stack[i].targets, g.stack[0].targets);
                if !targeted {
                    assert!(g.stack[i].optional_costs_paid.was_kicked());
                }
                nfor += 1;
                resolve(&mut g, false);
            }
            assert!(nfor <= expected);
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(nfor, expected);
        assert_eq!(g.stack[0].object_id, id);
        if targeted {
            assert_eq!(g.player(B).unwrap().life, 20 - 3 * expected as i32);
        } else {
            assert_eq!(g.player(A).unwrap().life, 18 + expected as i32);
        }
    }
}
fn kicker(c: &Case) {
    let mut g = game();
    stock(&mut g);
    if matches!(c.id, 50993 | 50997) {
        for other in [false, true] {
            let mut h = g.clone();
            let x = place(&mut h, &c.def);
            h.add_counters(x, CounterType::Quest, if other { 2 } else { 1 })
                .unwrap();
            let d = named("think-twice", "Think Twice");
            if c.id == 50993 {
                put(&mut h, &d, GY);
                if other {
                    put(&mut h, &d, GY);
                }
                let card = *h.player(A).unwrap().graveyard.first().unwrap();
                mana(&mut h, "2u");
                attempt(&mut h, card, 0);
                assert_eq!(h.stack.len(), if other { 3 } else { 1 });
            } else {
                put(&mut h, &d, GY);
                mana(&mut h, "1u");
                cast(&mut h, A, &d, 0, false, &[]);
                assert_eq!(h.stack.len(), if other { 3 } else { 2 });
                if !other {
                    resolve(&mut h, true);
                    assert_eq!(h.counter_count(x, CounterType::Quest), 2);
                    assert_eq!(h.stack.len(), 1);
                }
            }
        }
        return;
    }
    if c.id == 13275 {
        place(&mut g, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Kicked creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 3))
            .mana_cost(ManaCost::new())
            .kicker(TotalCost::from_cost(ironsmith::costs::Cost::life(2)))
            .build();
        let x = cast(&mut g, A, &d, 0, true, &[]);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, true);
        let q = copy(&mut g, x, 1);
        assert!(q.entries.is_empty());
        assert!(g.stack[1].optional_costs_paid.was_kicked());
        resolve(&mut g, true);
        let ids = tokens(&g);
        assert_eq!(ids.len(), 1);
        assert!(g.object(ids[0]).unwrap().optional_costs_paid.was_kicked());
        return;
    }
    let src = if c.id == 32788 {
        None
    } else {
        Some(place(&mut g, &c.def))
    };
    if c.id == 14709 {
        assert!(
            g.attach_object_to_target(src.unwrap(), ironsmith::object::AttachmentTarget::Player(A))
        );
    }
    let d = if c.id == 41635 {
        g.increase_speed(A, 4);
        mana(&mut g, "3");
        CardDefinitionBuilder::new(CardId::new(), "Engine")
            .card_types(vec![CardType::Artifact])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X]))
            .kicker(TotalCost::from_cost(ironsmith::costs::Cost::life(2)))
            .build()
    } else {
        spellcard()
    };
    let id = cast(&mut g, A, &d, if c.id == 41635 { 2 } else { 0 }, true, &[]);
    match c.id {
        32788 => {
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, false, &[O(id)]);
        }
        37067 | 59062 => {
            let x = src.unwrap();
            g.remove_summoning_sickness(x);
            if c.id == 37067 {
                resolve(&mut g, true);
                g.add_counters(x, CounterType::PlusOnePlusOne, 3).unwrap();
                mana(&mut g, "2");
            } else {
                let wizard = CardDefinitionBuilder::new(CardId::new(), "Assistant")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Wizard])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                place(&mut g, &wizard);
                mana(&mut g, "1u");
            }
            action(&mut g, x, 0, false);
        }
        _ => {}
    }
    assert_eq!(g.stack.len(), 2);
    let w = watcher(&mut g);
    let q = pass(&mut g, true);
    assert!(!q.entries.iter().any(|e| e.source == w));
    check_copy(&g, 1, if matches!(c.id, 14709 | 31180) { B } else { A });
    assert!(g.stack[1].optional_costs_paid.was_kicked());
    assert_eq!(g.player(A).unwrap().life, 18);
    if c.id == 41635 {
        assert_eq!(g.stack[1].x_value, Some(2));
    }
}
fn original(c: &Case) {
    let mut g = game();
    if matches!(c.id, 12485 | 75449 | 68023 | 68989) {
        prior(&mut g);
    }
    let host = creature(&mut g, "Target", 2, 6);
    let mut ts = vec![O(host)];
    let mut n = 1;
    match c.id {
        12485 | 75449 => {
            let d = if c.id == 12485 {
                named("wing-shards", "Wing Shards")
            } else {
                c.def.clone()
            };
            fund(&mut g, A, &d);
            ts = vec![P(B)];
            let id = cast(&mut g, A, &d, 0, false, &ts);
            if c.id == 12485 {
                spell(&mut g, &c.def, B, vec![O(id)]);
                resolve(&mut g, false);
                assert_eq!(g.stack[0].controller, B);
                ts = g.stack[0].targets.clone();
            }
        }
        39892 | 40559 => {
            if c.id == 39892 {
                spell(&mut g, &boon("Life", 0), A, vec![]);
                resolve(&mut g, false);
            } else {
                let dead = creature(&mut g, "Dead", 1, 1);
                g.move_object_by_effect(dead, GY).unwrap();
            }
            fund(&mut g, A, &c.def);
            cast(&mut g, A, &c.def, 0, false, &ts);
            if c.id == 39892 {
                g.move_object_by_effect(host, GY).unwrap();
            }
        }
        32783 => {
            let x = spell(
                &mut g,
                &named("lightning-bolt", "Lightning Bolt"),
                A,
                ts.clone(),
            );
            let v = put(&mut g, &c.def, GY);
            mana(&mut g, "3rr");
            attempt(&mut g, v, 0);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            n = 2;
        }
        70840 | 70848 => {
            place(&mut g, &c.def);
            spell(
                &mut g,
                &named("lightning-bolt", "Lightning Bolt"),
                A,
                ts.clone(),
            );
            let d = CardDefinitionBuilder::new(CardId::new(), "Eldrazi")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Eldrazi])
                .mana_cost(ManaCost::new())
                .power_toughness(PowerToughness::fixed(2, 2))
                .flash()
                .build();
            mana(&mut g, "2");
            cast(&mut g, A, &d, 0, false, &[]);
        }
        _ => {
            place(&mut g, &c.def);
            let d = named("agony-warp", "Agony Warp");
            ts.push(O(host));
            fund(&mut g, A, &d);
            cast(&mut g, A, &d, 0, false, &ts);
        }
    }
    let base = if matches!(c.id, 70840 | 70848) { 2 } else { 1 };
    assert_eq!(g.stack.len(), base + 1);
    let observer = watcher(&mut g);
    let q = pass(&mut g, matches!(c.id, 40559 | 70840 | 70848));
    assert!(!q.entries.iter().any(|e| e.source == observer));
    assert_eq!(g.stack.len(), base * 2 + n - 1);
    for i in base..g.stack.len() {
        check_copy(&g, i, A);
    }
    assert_eq!(
        g.stack[base..].iter().filter(|e| e.targets == ts).count(),
        n
    );
}
fn immediate(c: &Case) {
    let mut g = game();
    match c.id {
        15327 | 34748 => {
            let d = sorcery("Borrowed", 1);
            if c.id == 34748 {
                for _ in 0..5 {
                    g.create_object_from_definition(&d, B, LIB);
                }
            } else {
                put(&mut g, &d, GY);
            }
            enter(&mut g, &c.def);
            assert_eq!(g.stack.len(), 1);
            let mut h = g.clone();
            resolve(&mut h, false);
            mana(&mut h, "2");
            assert!(h.stack.is_empty());
            for id in h.objects_in_zone(GY) {
                assert!(!can(&mut h, id, A));
            }
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].controller, A);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        18502 => {
            stock(&mut g);
            enter(&mut g, &c.def);
            assert_eq!(g.stack.len(), 1);
            let mut h = g.clone();
            resolve(&mut h, true);
            assert!(h.player(A).unwrap().hand.is_empty());
            let d = named("opt", "Opt");
            fund(&mut g, A, &d);
            let id = cast(&mut g, A, &d, 0, false, &[]);
            cancel(&mut g, id);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        19778 | 19779 => {
            let x = creature(&mut g, "Lethal", 2, 2);
            put(&mut g, &named("giant-growth", "Giant Growth"), HAND);
            let id = put(&mut g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A).with_x(2).with_targets(vec![O(x)]));
            let mut h = g.clone();
            h.move_object_by_effect(x, GY).unwrap();
            resolve(&mut h, true);
            assert!(h.stack.is_empty());
            assert_eq!(h.player(A).unwrap().hand.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 2);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&x));
        }
        23726 | 23731 => {
            let a = put(&mut g, &boon("Instant", 1), GY);
            let b = put(&mut g, &sorcery("Sorcery", 1), GY);
            let id = put(&mut g, &c.def, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(id, A)
                    .with_x(10)
                    .with_targets(vec![O(a), O(b)]),
            );
            let watch = watcher(&mut g);
            let q = pass(&mut g, true);
            assert_eq!(
                q.entries.iter().filter(|t| t.source == watch).count()
                    + g.stack
                        .iter()
                        .filter(|e| e.is_ability && e.object_id == watch)
                        .count(),
                2
            );
            let entries = g.stack.iter().filter(|e| !e.is_ability).collect::<Vec<_>>();
            assert_eq!(entries.len(), 6);
            for (i, e) in entries.iter().enumerate() {
                assert_eq!(
                    g.object(e.object_id).unwrap().kind == ObjectKind::SpellCopy,
                    i >= 2
                );
            }
            for name in ["Instant", "Sorcery"] {
                assert_eq!(
                    entries
                        .iter()
                        .filter(|e| g.current_name(e.object_id).as_deref() == Some(name))
                        .count(),
                    3
                );
            }
        }
        63586 => {
            let x = creature(&mut g, "Existing", 2, 2);
            let id = spell(&mut g, &body("Unresolved"), B, vec![]);
            enter(&mut g, &c.def);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(id)]);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&x));
            assert!(g.stack.is_empty());
            assert_eq!(g.player(B).unwrap().library.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn sacrifice(c: &Case) {
    let mut g = game();
    stock(&mut g);
    let mut ts = vec![];
    match c.id {
        22884 => {
            creature(&mut g, "Payment", 2, 2);
            let d = CardDefinitionBuilder::new(CardId::new(), "Other")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 3))
                .build();
            for _ in 0..2 {
                g.create_object_from_definition(&d, B, BF);
            }
            g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Wrong")
                    .card_types(vec![CardType::Artifact])
                    .build(),
                B,
                BF,
            );
        }
        65978 => {
            creature(&mut g, "Payment", 4, 3);
        }
        _ => {
            for i in 1..=2 {
                put(&mut g, &boon("Payment", i), HAND);
                ts.push(O(creature(&mut g, "Victim", 2, 8)));
            }
        }
    }
    fund(&mut g, A, &c.def);
    let x = cast(
        &mut g,
        A,
        &c.def,
        if c.id == 44394 { 2 } else { 0 },
        false,
        &ts,
    );
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        if c.id == 44394 { 2 } else { 1 }
    );
    copy(&mut g, x, 1);
    assert_eq!(g.stack[1].targets, ts);
    for i in 1..=2 {
        resolve(&mut g, true);
        match c.id {
            22884 => {
                assert_eq!(g.player(B).unwrap().graveyard.len(), i);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&id| g.current_name(id).as_deref() == Some("Wrong"))
                );
            }
            65978 => assert_eq!(tokens(&g).len(), 4 * i),
            _ => {
                for t in &ts {
                    let O(v) = t else { unreachable!() };
                    assert_eq!(g.damage_on(*v), 3 * i as u32);
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "top" => cast_top(c),
        "cast_count" => cast_count(c),
        "last_known" => last_known(c),
        "delayed" => delayed(c),
        "kicker" => kicker(c),
        "original" => original(c),
        "immediate" => immediate(c),
        "sacrifice" => sacrifice(c),
        _ => unreachable!(),
    }
}
