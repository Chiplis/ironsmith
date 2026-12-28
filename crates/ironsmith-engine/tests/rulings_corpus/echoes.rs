//! Distinguish a spell, its cast triggers, and independently resolving copies.
use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction,
    ManaCost, ManaSymbol, ObjectKind, PlayerFilter, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Supertype, Target, TriggerQueue,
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
fn double(g: &mut GameState) {
    place(g, &named("anointed-procession", "Anointed Procession"));
    g.refresh_continuous_state().unwrap();
}
fn check_copy(g: &GameState, i: usize, p: PlayerId) {
    let e = &g.stack[i];
    assert_eq!(e.controller, p);
    assert!(!e.is_ability);
    assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
}
fn watch(c: &Case) {
    for created in [true, false] {
        let mut g = game();
        stock(&mut g);
        let src = place(&mut g, &c.def);
        g.refresh_continuous_state().unwrap();
        if created {
            let donor = place(&mut g, &body("Probe"));
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(donor))],
            ));
        } else {
            let x = spell(&mut g, &body("Probe"), A, vec![]);
            copy(&mut g, x, 1);
        }
        pass(&mut g, false);
        let n = if created && matches!(c.id, 5248 | 63313) {
            2
        } else {
            1
        };
        assert_eq!(tokens(&g).len(), n);
        assert!(
            tokens(&g)
                .iter()
                .all(|id| g.current_controller(*id) == Some(A))
        );
        if !created {
            resolve(&mut g, false);
        }
        match c.id {
            20011 => {
                g.remove_summoning_sickness(src);
                activate(&mut g, src);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(created));
            }
            66403 => {
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(tokens(&g).len(), 1 + usize::from(created));
            }
            _ => {}
        }
    }
}
fn casualty(c: &Case) {
    for pay in [false, true] {
        let mut g = game();
        stock(&mut g);
        let victim = if c.id == 28901 {
            Some(g.create_object_from_definition(&body("Victim"), B, BF))
        } else {
            None
        };
        let fodder = creature(&mut g, "Payment", 4, 4);
        let spare = creature(&mut g, "Spare", 4, 4);
        let ob = matches!(c.id, 46162..=46167);
        let cut = matches!(c.id, 14936..=14939);
        let ashad = matches!(c.id, 3782..=3785);
        let d = if ob || cut || victim.is_some() {
            mana(
                &mut g,
                if ob {
                    "1br"
                } else if cut {
                    "2bb"
                } else {
                    "b"
                },
            );
            c.def.clone()
        } else {
            place(&mut g, &c.def);
            if ashad {
                CardDefinitionBuilder::new(CardId::new(), "Relic")
                    .card_types(vec![CardType::Artifact])
                    .mana_cost(ManaCost::new())
                    .build()
            } else {
                boon("Gain", 0)
            }
        };
        let ts = victim.into_iter().map(O).collect::<Vec<_>>();
        let orig = cast(
            &mut g,
            A,
            &d,
            if cut {
                2
            } else if ob && pay {
                4
            } else {
                0
            },
            pay,
            &ts,
        );
        assert_eq!(
            [fodder, spare]
                .iter()
                .filter(|id| !g.battlefield.contains(id))
                .count(),
            usize::from(pay)
        );
        for _ in 0..3 {
            if !g.stack.last().unwrap().is_ability {
                break;
            }
            resolve(&mut g, false);
        }
        assert_eq!(g.stack.len(), 1 + usize::from(pay));
        assert_eq!(g.stack[0].object_id, orig);
        if !pay {
            continue;
        }
        check_copy(&g, 1, A);
        if cut {
            assert_eq!(g.stack[1].x_value, Some(2));
        }
        assert_eq!(g.stack[1].targets, ts);
        resolve(&mut g, false);
        if ashad && g.stack.last().unwrap().is_ability {
            resolve(&mut g, false);
        }
        assert_eq!(g.stack.last().unwrap().object_id, orig);
        if ob || ashad {
            let t = tokens(&g);
            assert_eq!(t.len(), 1);
            if ob {
                assert_eq!(g.counter_count(t[0], CounterType::Loyalty), 4);
                assert!(!g.current_has_supertype(t[0], Supertype::Legendary));
            }
        } else {
            assert_eq!(g.player(A).unwrap().life, if cut { 18 } else { 21 });
            if cut {
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            if let Some(v) = victim {
                assert_eq!(g.damage_on(v), 1);
            }
        }
        resolve(&mut g, false);
        if cut {
            assert_eq!(g.player(A).unwrap().hand.len(), 4);
            assert_eq!(g.player(A).unwrap().life, 16);
        } else if let Some(v) = victim {
            assert_eq!(g.damage_on(v), 4);
            assert_eq!(g.player(A).unwrap().life, 24);
        } else if ob {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|id| g.current_name(**id).as_deref() == Some(c.name.as_str()))
                    .count(),
                2
            );
        } else if !ashad {
            assert_eq!(g.player(A).unwrap().life, 22);
        }
    }
}
fn multiple(c: &Case) {
    for valid in [false, true] {
        let mut g = game();
        let ally = creature(&mut g, "Ally", 2, 2);
        let foe = g.create_object_from_definition(&body("Other"), B, BF);
        let t = if !valid {
            O(foe)
        } else if c.id == 10546 {
            P(A)
        } else {
            O(ally)
        };
        let d = named("forked-bolt", "Forked Bolt");
        let orig = spell(&mut g, &d, B, vec![P(B), t]);
        let act = if matches!(c.id, 10546 | 25363) {
            let x = place(&mut g, &c.def);
            g.remove_summoning_sickness(x);
            if c.id == 25363 {
                mana(&mut g, "u");
            }
            ready(&mut g, x)
        } else {
            mana(
                &mut g,
                match c.id {
                    31125 => "wu",
                    36338 => "1u",
                    52572 => "w",
                    70127 => "u",
                    _ => unreachable!(),
                },
            );
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        };
        assert_eq!(act.is_some(), valid);
        if let Some(a) = act {
            perform(&mut g, a, 0, false, &[O(orig)]);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(orig)]);
            resolve(&mut g, false);
            assert!(g.stack.is_empty());
        }
    }
}
fn result(c: &Case) {
    let mut g = game();
    stock(&mut g);
    double(&mut g);
    if matches!(c.id, 63014 | 63021 | 58545 | 65785) {
        prior(&mut g);
    }
    if c.id == 58556 {
        g.create_object_from_definition(&body("Probe"), A, Zone::Graveyard);
        enter(&mut g, &c.def);
        resolve(&mut g, true);
        check_copy(&g, 0, A);
        resolve(&mut g, false);
        assert_eq!(tokens(&g).len(), 1);
        return;
    }
    let src = match c.id {
        24123 | 24124 | 24129 => {
            let x = enter(&mut g, &c.def);
            resolve(&mut g, true);
            Some(x)
        }
        65785 => None,
        _ => Some(place(&mut g, &c.def)),
    };
    if c.id == 1492 {
        for d in [
            boon("Instant", 0),
            CardDefinitionBuilder::new(CardId::new(), "Sorcery")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build(),
        ] {
            for n in [2, 1] {
                cast(&mut g, A, &d, 0, false, &[]);
                assert_eq!(g.stack.len(), n);
                for _ in 0..n {
                    resolve(&mut g, false);
                }
            }
        }
    }
    if matches!(c.id, 23803 | 23806) {
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: src.unwrap(),
            target: AttackTarget::Player(B),
        });
        g.combat = Some(combat);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
    }
    if c.id == 41631 {
        g.increase_speed(A, 4);
        assert!(g.has_max_speed(A));
    }
    if c.id == 44111 {
        g.add_counters(src.unwrap(), CounterType::Indestructible, 1)
            .unwrap();
    }
    let x = if matches!(c.id, 47643 | 65515) { 2 } else { 0 };
    let mut ts = vec![];
    let d = match c.id {
        65785 | 58545 | 44111 | 24124 => {
            let host = creature(&mut g, "Host", 2, 2);
            ts.push(O(host));
            if c.id == 65785 {
                mana(&mut g, "3w");
                c.def.clone()
            } else {
                mana(&mut g, "w");
                named("holy-strength", "Holy Strength")
            }
        }
        _ => {
            let st = match c.id {
                1490 | 1492 => Subtype::Otter,
                70846 => Subtype::Eldrazi,
                _ => Subtype::Bird,
            };
            mana(
                &mut g,
                match c.id {
                    41631 => "1",
                    70846 | 47643 | 65515 => "2",
                    _ => "0",
                },
            );
            CardDefinitionBuilder::new(CardId::new(), "Probe")
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .subtypes(vec![st])
                .mana_cost(if x == 0 {
                    ManaCost::new()
                } else {
                    ManaCost::from_symbols(vec![ManaSymbol::X])
                })
                .power_toughness(PowerToughness::fixed(3, 3))
                .flash()
                .build()
        }
    };
    let orig = cast(&mut g, A, &d, x, false, &ts);
    if c.id == 44111 {
        activate(&mut g, src.unwrap());
    }
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack[1].is_ability);
    if matches!(c.id, 23806 | 24129) {
        let mut h = g.clone();
        cancel(&mut h, orig);
        resolve(&mut h, true);
        check_copy(&h, 0, A);
        resolve(&mut h, false);
        assert_eq!(tokens(&h).len(), 1);
    }
    resolve(&mut g, true);
    let n = match c.id {
        44111 => 3,
        59280 => 2,
        _ => 1,
    };
    assert_eq!(g.stack.len(), n + 1);
    for i in (1..=n).rev() {
        check_copy(&g, i, if c.id == 59280 && i == 2 { B } else { A });
        assert_eq!(g.stack[i].targets, ts);
        if x > 0 {
            assert_eq!(g.stack[i].x_value, Some(x));
        }
        resolve(&mut g, false);
        assert_eq!(tokens(&g).len(), n + 1 - i);
    }
    assert_eq!(g.stack[0].object_id, orig);
    resolve(&mut g, false);
    assert_eq!(tokens(&g).len(), n);
    if c.id == 1492 {
        cast(&mut g, A, &d, 0, false, &[]);
        assert_eq!(g.stack.len(), 1);
    }
}
fn troi(c: &Case) {
    let mut g = game();
    stock(&mut g);
    double(&mut g);
    g.turn.active_player = B;
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    g.create_object_from_definition(&body("Opponent"), B, Zone::Hand);
    let src = place(&mut g, &c.def);
    g.remove_summoning_sickness(src);
    activate(&mut g, src);
    let observer = watcher(&mut g);
    let q = pass(&mut g, true);
    assert_eq!(
        q.entries.iter().filter(|e| e.source == observer).count()
            + g.stack
                .iter()
                .filter(|e| e.is_ability && e.object_id == observer)
                .count(),
        1
    );
    while g.stack.last().is_some_and(|e| e.is_ability) {
        resolve(&mut g, false);
    }
    assert_eq!(g.stack.len(), 2);
    check_copy(&g, 1, A);
    assert_eq!(g.stack[0].controller, B);
    let orig = g.stack[0].object_id;
    for removed in [false, true] {
        let mut h = g.clone();
        if removed {
            cancel(&mut h, orig);
        }
        resolve(&mut h, false);
        let ids = tokens(&h);
        assert_eq!(ids.len(), 1);
        assert_eq!(h.current_controller(ids[0]), Some(A));
        assert_eq!(h.stack.len(), usize::from(!removed));
    }
}
fn banish(c: &Case) {
    for removed in [false, true] {
        let mut g = game();
        let host = place(&mut g, &body("Artifact"));
        mana(&mut g, "4wu");
        let id = cast(&mut g, A, &c.def, 0, false, &[O(host)]);
        assert_eq!(g.stack.len(), 2);
        if removed {
            cancel(&mut g, id);
        }
        resolve(&mut g, false);
        check_copy(&g, usize::from(!removed), A);
        resolve(&mut g, false);
        assert_eq!(tokens(&g).len(), 1);
        assert_eq!(g.stack.len(), usize::from(!removed));
    }
}
fn only(c: &Case) {
    let mag = matches!(c.id, 22178..=22184);
    let feather = matches!(c.id, 23152..=23160);
    let hero = matches!(c.id, 25264..=25269);
    let golem = matches!(c.id, 49885..=49892);
    let aura = matches!(c.id, 23153 | 23158 | 25264 | 25269);
    let third = PlayerId(2);
    let mut g = if mag {
        let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        h.turn.active_player = A;
        h.turn.priority_player = Some(A);
        h.turn.turn_number = 2;
        h.turn.phase = Phase::FirstMain;
        h.turn.step = None;
        h
    } else {
        game()
    };
    let src = place(&mut g, &c.def);
    let d = CardDefinitionBuilder::new(CardId::new(), "Other")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Golem])
        .power_toughness(PowerToughness::fixed(4, 4))
        .build();
    let main = if mag {
        g.create_object_from_definition(&d, B, BF)
    } else if hero {
        place(&mut g, &d)
    } else {
        src
    };
    let spell = if aura {
        mana(&mut g, "w");
        named("holy-strength", "Holy Strength")
    } else {
        mana(&mut g, "ub");
        named("agony-warp", "Agony Warp")
    };
    let ts = vec![O(main); if aura { 1 } else { 2 }];
    if mag {
        let mut h = g.clone();
        cast(&mut h, A, &spell, 0, false, &ts);
        assert_eq!(h.stack.len(), 1);
    }
    let mut expected = vec![];
    if !hero {
        for _ in 0..if mag { 1 } else { 2 } {
            expected.push(g.create_object_from_definition(&d, if mag { third } else { A }, BF));
        }
    }
    if golem {
        let bad = CardDefinitionBuilder::new(CardId::new(), "Untouchable")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Golem])
            .power_toughness(PowerToughness::fixed(4, 4))
            .shroud()
            .build();
        place(&mut g, &bad);
    }
    if feather {
        mana(&mut g, "4");
    }
    if !aura {
        let mut h = g.clone();
        let other = if hero {
            creature(&mut h, "Second", 3, 3)
        } else {
            expected[0]
        };
        cast(&mut h, A, &spell, 0, false, &[O(main), O(other)]);
        assert_eq!(h.stack.len(), 1, "two distinct recipients");
    }
    let orig = cast(&mut g, A, &spell, 0, false, &ts);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, orig);
    if c.id == 22178 {
        let mut h = g.clone();
        h.move_object_by_effect(expected[0], Zone::Graveyard)
            .unwrap();
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), 1);
    }
    if c.id == 22183 {
        let mut h = g.clone();
        cancel(&mut h, orig);
        assert_eq!(
            h.stack.len(),
            1,
            "Magmarch trigger survives countering the original"
        );
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), 1, "Magmarch should copy the countered spell");
        check_copy(&h, 0, A);
        assert_eq!(h.stack[0].targets, vec![O(expected[0]); 2]);
    }
    let observer = watcher(&mut g);
    if mag {
        resolve(&mut g, true);
    } else {
        let q = pass(&mut g, true);
        assert!(!q.entries.iter().any(|e| e.source == observer));
    }
    if hero {
        expected = tokens(&g);
        assert_eq!(expected.len(), 1);
    }
    assert_eq!(g.stack.len(), expected.len() + 1);
    for i in 1..g.stack.len() {
        check_copy(&g, i, A);
        let t = &g.stack[i].targets;
        let j = expected
            .iter()
            .position(|id| *t == vec![O(*id); ts.len()])
            .expect("all occurrences retargeted to one other creature");
        expected.remove(j);
    }
    assert!(expected.is_empty());
    if aura {
        double(&mut g);
    }
    let before = tokens(&g).len();
    let n = g.stack.len() - 1;
    for _ in 0..n {
        resolve(&mut g, false);
    }
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, orig);
    if aura {
        assert_eq!(tokens(&g).len(), before + n);
    }
    resolve(&mut g, false);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "only" => only(c),
        "banish" => banish(c),
        "troi" => troi(c),
        "casualty" => casualty(c),
        "result" => result(c),
        "multiple" => multiple(c),
        "watch" => watch(c),
        _ => unreachable!(),
    }
}
