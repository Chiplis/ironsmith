//! Extra combat sequencing, haste loss, and once-per-turn boast windows.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step, Subtype, Target,
    TriggerQueue, compute_legal_actions,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
#[derive(Default)]
struct Pay {
    no: bool,
    last: bool,
}
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no { c.min } else { c.min.max(1) });
        v
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c.items.iter().map(|o| o.0).collect();
        if self.last {
            v.reverse();
        }
        v
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pay {
            no: !yes,
            last: false,
        },
    )
    .unwrap()
    .expect_complete();
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pay::default()).unwrap();
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn ability(g: &GameState, id: ObjectId, triggered: bool, last: bool) -> StackEntry {
    let mut programs = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some(t.effects),
            AbilityKind::Activated(a) if !triggered => Some(a.effects),
            _ => None,
        });
    let program = if last {
        programs.last()
    } else {
        programs.next()
    }
    .unwrap();
    StackEntry::ability(id, A, program)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
use Zone::Battlefield as BF;
use ironsmith::{
    TriggerEvent, TurnRunner, TurnRunnerState, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn pop(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, true);
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    pop(g, StackEntry::new(s, A).with_targets(ts));
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build()
}
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
}
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget, AttackerInfo, CombatState,
    decision::SelectFirstDecisionMaker as First,
    events::{DamageEvent, DamageTarget, EventCause},
};
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
}
fn block(g: &mut GameState, att: ObjectId, b: ObjectId) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut combat,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: att,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(combat);
    expect(g, q, 1);
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g, s);
    assert_eq!(q.entries.len(), n, "initial trigger");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn damage(g: &mut GameState, s: ObjectId, t: DamageTarget, n: u32) {
    g.turn.step = Some(Step::CombatDamage);
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(s, t, n, true, EventCause::combat_damage(s)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
#[track_caller]
fn advance(g: &mut GameState, from: TurnRunnerState, to: TurnRunnerState) {
    let mut runner = TurnRunner::from_state_for_sync(from.clone());
    let mut q = TriggerQueue::new();
    runner.advance(g, &mut q).unwrap();
    assert_eq!(runner.state().sync_name(), to.sync_name(), "transition from {} on {:?}", from.sync_name(), g.turn.active_player);
}
fn etb(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let receipt = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut First)
        .unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    let t = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(receipt.original.into_result().unwrap().new_id, t);
    assert!(g.battlefield.contains(&t));
    t
}
fn main_start(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.phase = if first {
        Phase::FirstMain
    } else {
        Phase::NextMain
    };
    g.turn.step = None;
    g.mark_main_phase_started();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn expect(g: &mut GameState, q: TriggerQueue, n: usize) {
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn upkeep(g: &mut GameState, p: PlayerId, n: usize) {
    let q = part(g, p, Step::Upkeep);
    expect(g, q, n);
}
fn activation(g: &GameState, p: PlayerId, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
}
fn activate(g: &mut GameState, p: PlayerId, s: ObjectId) {
    let a = activation(g, p, s).expect("legal activation");
    act(g, p, a, &mut Pay::default()).unwrap();
    resolve(g, true);
}
use ironsmith::{
    AttackerDeclaration, ManaSymbol, StaticAbility, static_abilities::StaticAbilityId as Keyword,
};
fn opening(g: &mut GameState) -> TriggerQueue {
    let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::BeginCombat);
    let mut q = TriggerQueue::new();
    r.advance(g, &mut q).unwrap();
    assert!(matches!(r.state(), TurnRunnerState::BeginCombatPriority));
    q
}
fn start(g: &mut GameState, n: usize) {
    let q = opening(g);
    expect(g, q, n);
}
#[track_caller]
fn end(g: &mut GameState, to: TurnRunnerState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    advance(g, TurnRunnerState::EndCombatPriority, to);
}
fn attack(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let target = if g.turn.active_player == A { B } else { A };
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = xs
        .iter()
        .map(|&creature| AttackerDeclaration {
            creature,
            target: AttackTarget::Player(target),
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut Pay::default(),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn can(g: &GameState, x: ObjectId) -> bool {
    ironsmith::can_attack(g.object(x).unwrap(), g)
}
fn has(g: &GameState, x: ObjectId) -> bool {
    g.current_has_static_ability_id(x, Keyword::Haste)
}
fn attacking(g: &GameState, x: ObjectId) -> bool {
    g.combat
        .as_ref()
        .unwrap()
        .attackers
        .iter()
        .any(|a| a.creature == x)
}
fn landfall(g: &mut GameState, s: ObjectId) {
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![Land])
        .build();
    etb(g, &land);
    trigger(g, s, 1);
}
fn moraug(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    main_start(&mut g, true);
    let x = creature(&mut g, "Untap witness", 2, 3);
    g.tap(x);
    let first = c.id == 43581;
    if !first {
        advance(&mut g, FirstMainPriority, BeginCombat);
        start(&mut g, 0);
        end(&mut g, NextMain);
        main_start(&mut g, false);
    }
    let count = if first { 1 } else { 2 };
    for _ in 0..count {
        landfall(&mut g, s);
    }
    assert!(g.is_tapped(x));
    advance(
        &mut g,
        if first {
            FirstMainPriority
        } else {
            NextMainPriority
        },
        BeginCombat,
    );
    for i in 0..count {
        start(&mut g, 1);
        assert!(!g.is_tapped(x));
        g.tap(x);
        end(
            &mut g,
            if first || i + 1 < count {
                BeginCombat
            } else {
                EndStep
            },
        );
    }
    if first {
        start(&mut g, 0);
        assert!(g.is_tapped(x));
        end(&mut g, NextMain);
    }
}
fn count(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Attacker", 2, 3);
    g.remove_summoning_sickness(x);
    let late = c.id == 43582;
    let mut s = None;
    if !late {
        s = Some(g.create_object_from_definition(&c.def, A, BF));
    }
    start(&mut g, 0);
    let q = attack(&mut g, &[x]);
    expect(&mut g, q, 0);
    if late {
        assert_eq!(g.current_power(x), Some(2));
        s = Some(g.create_object_from_definition(&c.def, A, BF));
    }
    assert_eq!(g.current_power(x), Some(3));
    let y = creature(&mut g, "Incoming", 2, 3);
    g.set_summoning_sick(y);
    g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
        creature: y,
        target: AttackTarget::Player(B),
    });
    assert!(!g.creature_attacked_this_turn(y));
    assert_eq!(g.current_power(y), Some(2));
    for _ in 0..2 {
        damage(&mut g, x, DamageTarget::Player(B), 3);
        trigger(&mut g, s.unwrap(), 0);
        assert_eq!(g.current_power(x), Some(3));
    }
    end(&mut g, TurnRunnerState::NextMain);
    main_start(&mut g, false);
    landfall(&mut g, s.unwrap());
    advance(
        &mut g,
        TurnRunnerState::NextMainPriority,
        TurnRunnerState::BeginCombat,
    );
    start(&mut g, 1);
    assert!(!can(&g, y));
    change(&mut g, y, Modification::AddAbility(StaticAbility::haste()));
    assert!(can(&g, y));
    let q = attack(&mut g, &[x, y]);
    expect(&mut g, q, 0);
    assert_eq!(g.current_power(x), Some(4));
    assert_eq!(g.current_power(y), Some(3));
    leave(&mut g, s.unwrap(), Zone::Exile);
    assert_eq!(g.current_power(x), Some(2));
    assert_eq!(g.current_power(y), Some(2));
}
fn order(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    if c.id == 58007 {
        assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
    }
    let m = g.create_object_from_definition(
        &named("moraug-fury-of-akoum", "Moraug, Fury of Akoum"),
        A,
        BF,
    );
    main_start(&mut g, true);
    start(&mut g, 0);
    end(&mut g, NextMain);
    let q = main_start(&mut g, false);
    expect(&mut g, q, 1);
    landfall(&mut g, m);
    advance(&mut g, NextMainPriority, BeginCombat);
    start(&mut g, 1);
    end(&mut g, Untap);
}
fn multiple(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    g.remove_summoning_sickness(s);
    let block_id = g.create_object_from_definition(&body(), B, BF);
    start(&mut g, 0);
    for i in 0..3 {
        let q = attack(&mut g, &[s]);
        if c.id == 2630 {
            expect(&mut g, q, 0);
            if i < 2 {
                block(&mut g, s, block_id);
            }
        } else {
            if i < 2 {
                fund(&mut g, "5rr");
            }
            expect(&mut g, q, 1);
        }
        assert_eq!(g.is_tapped(s), i == 2);
        if i == 2 {
            end(&mut g, NextMain);
        } else {
            end(&mut g, BeginCombat);
            start(&mut g, 0);
        }
    }
}
fn wall(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    let x = creature(&mut g, "Carrier", 3, 3);
    g.remove_summoning_sickness(x);
    let equipment = matches!(c.id, 30856 | 30857);
    let twin = matches!(c.id, 30856 | 12413);
    let count = if twin { 2 } else { 1 };
    let mut ids = vec![x];
    let mut sources = vec![s];
    if twin {
        sources.push(g.create_object_from_definition(&c.def, A, BF));
    }
    for &t in &sources {
        if equipment {
            assert!(g.attach_object_to_target(t, AttachmentTarget::Object(x)));
        } else {
            g.remove_summoning_sickness(t);
            ids.push(t);
        }
    }
    start(&mut g, 0);
    let q = attack(&mut g, &ids);
    expect(&mut g, q, count);
    assert!(!g.is_tapped(x));
    if !twin {
        leave(&mut g, if equipment { x } else { s }, Zone::Graveyard);
    }
    for i in 0..count {
        end(&mut g, BeginCombat);
        start(&mut g, 0);
        if twin {
            assert_eq!(g.is_tapped(x), i > 0);
            g.tap(x);
        }
    }
    end(&mut g, NextMain);
}
fn zariel(c: &Case) {
    use TurnRunnerState::*;
    for legal in [false, true] {
        let (mut g, s) = setup(c);
        let n = if c.id == 76663 { 2 } else { 1 };
        let t = creature(&mut g, "Choice", 2, 3);
        for _ in 0..n {
            let e = ability(&g, s, false, true);
            pop(&mut g, e);
        }
        assert_eq!(g.command_zone.len(), n);
        start(&mut g, 0);
        g.tap(t);
        g.turn.step = Some(Step::EndCombat);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), n);
        if !legal {
            leave(&mut g, t, Zone::Hand);
        }
        for _ in 0..n {
            resolve(&mut g, true);
        }
        if legal {
            for i in 0..n {
                end(&mut g, BeginCombat);
                start(&mut g, 0);
                assert_eq!(g.is_tapped(t), i > 0);
                g.tap(t);
            }
        }
        end(&mut g, NextMain);
    }
}
fn fury(c: &Case) {
    use TurnRunnerState::*;
    for available in [false, true] {
        let (mut g, s) = setup(c);
        let x = creature(&mut g, "Host", 2, 2);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        let y = creature(&mut g, "Witness", 2, 2);
        g.tap(y);
        if !available {
            change(
                &mut g,
                y,
                Modification::AddAbility(StaticAbility::protection(
                    ironsmith::ability::ProtectionFrom::Color(ironsmith::ColorSet::RED),
                )),
            );
        }
        start(&mut g, 0);
        g.remove_summoning_sickness(x);
        let q = attack(&mut g, &[x]);
        expect(&mut g, q, 0);
        damage(&mut g, x, DamageTarget::Player(B), 2);
        trigger(&mut g, s, 1);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.battlefield.contains(&s), available);
        assert_eq!(g.is_tapped(y), !available);
        if available {
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            end(&mut g, BeginCombat);
            start(&mut g, 0);
        }
        end(&mut g, NextMain);
    }
}
fn extra(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    g.remove_summoning_sickness(s);
    start(&mut g, 0);
    let q = attack(&mut g, &[s]);
    if c.id == 27834 {
        expect(&mut g, q, 1);
    } else {
        expect(&mut g, q, 0);
        damage(&mut g, s, DamageTarget::Player(B), 4);
        trigger(&mut g, s, 1);
    }
    assert!(!g.is_tapped(s));
    end(&mut g, BeginCombat);
    start(&mut g, 0);
    let q = attack(
        &mut g,
        if c.id == 27834 {
            std::slice::from_ref(&s)
        } else {
            &[]
        },
    );
    expect(&mut g, q, 0);
    end(&mut g, NextMain);
}
fn savage(c: &Case) {
    use TurnRunnerState::*;
    let mut g = game();
    let x = creature(&mut g, "Observer", 2, 3);
    start(&mut g, 0);
    g.tap(x);
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    pop(
        &mut g,
        StackEntry::new(s, A).with_chosen_modes(Some(vec![1])),
    );
    assert!(!g.is_tapped(x));
    end(&mut g, BeginCombat);
    start(&mut g, 0);
    end(&mut g, NextMain);
}
fn haste_loss(c: &Case) {
    let mut g = game();
    let mut d = body();
    let mut z = BF;
    match c.id {
        1595 => d.card.card_types.push(Artifact),
        7465 | 12012 => d.card.subtypes = vec![Subtype::Sliver],
        25703 => d.card.subtypes = vec![Subtype::Satyr],
        30532 => d.card.subtypes = vec![Subtype::Rogue],
        48994 => {
            d.card.subtypes = vec![Subtype::Thopter];
            d.card.card_types.push(Artifact);
        }
        40989 => d.card.subtypes = vec![Subtype::Vampire],
        11805 => d.card.mana_cost = Some(ManaCost::from_symbols(vec![ManaSymbol::Red])),
        27742 => d.card.card_types = vec![Artifact],
        43078 => {
            d.card.subtypes = vec![Subtype::Mount];
            d.card.power_toughness = Some(PowerToughness::fixed(3, 3));
        }
        26469 => {
            d.card.card_types = vec![Instant];
            z = Zone::Graveyard;
            g.create_object_from_definition(&d, A, z);
        }
        _ => {}
    }
    let t = g.create_object_from_definition(&d, A, z);
    let s = if c.id == 36431 {
        etb(&mut g, &c.def)
    } else {
        g.create_object_from_definition(&c.def, A, BF)
    };
    let (x, grant) = if matches!(c.id, 11805 | 19704 | 26469 | 27742 | 40989 | 43078) {
        (s, t)
    } else {
        (t, s)
    };
    g.set_summoning_sick(x);
    if c.id == 43078 {
        activate(&mut g, A, x);
        assert!(g.current_has_card_type(x, Creature));
    }
    assert!(has(&g, x) && can(&g, x));
    let mut h = g.clone();
    leave(&mut h, grant, Zone::Exile);
    assert!(!has(&h, x) && !can(&h, x));
    start(&mut g, 0);
    let _q = attack(&mut g, &[x]);
    assert!(attacking(&g, x));
    leave(&mut g, grant, Zone::Exile);
    assert!(!has(&g, x));
    assert!(attacking(&g, x));
}
fn gear(c: &Case) {
    let (mut g, s) = setup(c);
    let x = creature(&mut g, "One", 2, 2);
    let y = creature(&mut g, "Two", 2, 2);
    for t in [x, y] {
        g.set_summoning_sick(t);
        assert!(!can(&g, t));
    }
    for (t, other) in [(x, y), (y, x)] {
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(t)));
        assert!(can(&g, t));
        assert!(!can(&g, other));
    }
}
fn tapper() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Tapper")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .taps_for(ManaSymbol::Green)
        .build()
}
fn tap_action(g: &GameState, id: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn tap_only(c: &Case) {
    let (mut g, s) = setup(c);
    let t = g.create_object_from_definition(&tapper(), A, BF);
    g.set_summoning_sick(t);
    assert!(!has(&g, t) && !can(&g, t));
    assert!(tap_action(&g, t));
    leave(&mut g, s, Zone::Exile);
    assert!(!tap_action(&g, t));
    g.remove_summoning_sickness(t);
    assert!(tap_action(&g, t) && can(&g, t));
}
fn sickness(c: &Case) {
    let mut g = game();
    let x = if c.id == 27933 {
        g.create_object_from_definition(&c.def, A, BF)
    } else {
        creature(&mut g, "Target", 2, 2)
    };
    g.set_summoning_sick(x);
    if c.id == 5115 {
        cast(&mut g, &c.def, vec![Target::Object(x)]);
    }
    let legal = |g: &GameState| {
        if c.id == 27933 {
            tap_action(g, x)
        } else {
            activation(g, A, x).is_some()
        }
    };
    assert!(!legal(&g));
    let mut h = g.clone();
    h.remove_summoning_sickness(x);
    assert!(legal(&h));
    change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
    assert!(legal(&g));
}
fn steal(c: &Case) {
    let mut g = game();
    let t = g.create_object_from_definition(&tapper(), B, BF);
    g.remove_summoning_sickness(t);
    if c.id == 10662 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        let d = CardDefinitionBuilder::new(CardId::new(), "Land")
            .card_types(vec![Land])
            .build();
        let l = g.create_object_from_definition(&d, A, BF);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(l)));
        let e = ability(&g, l, false, true).with_targets(vec![Target::Object(t)]);
        pop(&mut g, e);
    } else {
        let mut ts = vec![Target::Object(t)];
        if c.id == 17802 {
            ts.insert(0, Target::Player(A));
            use ironsmith::game_loop::{
                build_target_assignments, extract_target_requirements_from_program_with_modes,
            };
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let requirements = extract_target_requirements_from_program_with_modes(
                &g, c.def.spell_effect.as_ref().unwrap(), A, Some(spell), None,
            );
            let mut entry = StackEntry::new(spell, A).with_targets(ts);
            entry.target_assignments = build_target_assignments(&requirements, &entry.targets, 0).unwrap();
            pop(&mut g, entry);
        } else {
            cast(&mut g, &c.def, ts);
        }
    }
    assert_eq!(g.current_controller(t), Some(A));
    assert!(!has(&g, t) && !can(&g, t) && !tap_action(&g, t));
    change(&mut g, t, Modification::AddAbility(StaticAbility::haste()));
    assert!(can(&g, t) && tap_action(&g, t));
}
fn share(c: &Case) {
    for p in [A, B] {
        for grant in [true, false] {
            let (mut g, s) = setup(c);
            g.turn.active_player = p;
            let x = creature(&mut g, "New", 2, 2);
            let y = creature(&mut g, "Ally", 2, 2);
            let q = opening(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            if grant {
                change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
            }
            resolve(&mut g, true);
            assert_eq!(has(&g, s), grant);
            assert_eq!(has(&g, y), grant && c.id == 46397);
        }
    }
}
fn mass(c: &Case) {
    let mut g = game();
    let mut xs = vec![];
    for p in [A, B] {
        for tapped in [false, true] {
            let mut d = body();
            d.card.power_toughness = Some(PowerToughness::fixed(5, 5));
            let t = g.create_object_from_definition(&d, p, BF);
            if tapped {
                g.tap(t);
            }
            xs.push((t, p));
        }
    }
    if c.id == 55040 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        let e = ability(&g, s, false, true);
        pop(&mut g, e);
    } else {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        pop(
            &mut g,
            StackEntry::new(s, A).with_chosen_modes(Some(vec![0])),
        );
    }
    for &(x, _) in &xs {
        assert_eq!(g.current_controller(x), Some(A));
        assert!(has(&g, x) && can(&g, x) && !g.is_tapped(x));
    }
    next(&mut g);
    for (x, p) in xs {
        assert_eq!(g.current_controller(x), Some(p));
        assert!(!has(&g, x));
    }
}
fn olivia(c: &Case) {
    let (mut g, s) = setup(c);
    g.create_object_from_definition(&body(), A, Zone::Hand);
    let x = etb(&mut g, &body());
    trigger(&mut g, s, 1);
    assert!(has(&g, x));
    for _ in 0..2 {
        next(&mut g);
        assert!(!has(&g, x));
        assert!(g.current_has_subtype(x, Subtype::Vampire));
        assert_eq!(g.counter_count(x, Plus), 1);
    }
}
fn obzedat(c: &Case) {
    let (mut g, s) = setup(c);
    let k = g.object(s).unwrap().stable_id;
    let q = part(&mut g, A, Step::End);
    expect(&mut g, q, 1);
    assert_eq!(g.exile.len(), 1);
    next(&mut g);
    upkeep(&mut g, B, 0);
    next(&mut g);
    upkeep(&mut g, A, 1);
    let t = g.find_object_by_stable_id(k).unwrap();
    assert!(has(&g, t));
    next(&mut g);
    g.set_current_controller(t, B).unwrap();
    assert!(has(&g, t) && can(&g, t));
}
fn command(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    pop(
        &mut g,
        StackEntry::new(s, A).with_chosen_modes(Some(vec![0, 1])),
    );
    assert_eq!(g.battlefield.len(), 1);
    let x = g.battlefield[0];
    assert_eq!(g.current_power(x), Some(4));
    assert!(g.current_has_static_ability_id(x, Keyword::Indestructible) && has(&g, x));
    next(&mut g);
    assert_eq!(g.current_power(x), Some(3));
    assert!(!has(&g, x));
}
fn brag(c: &Case) {
    let mut g = game();
    let support = matches!(c.id, 6422 | 25103..=25107);
    let d = if support {
        named("axgard-braggart", "Axgard Braggart")
    } else {
        c.def.clone()
    };
    let cost = match c.id {
        8708 => "",
        18375 => "3b",
        21135 => "1b",
        59102 => "1",
        _ => "1w",
    };
    for _ in 0..2 {
        creature(&mut g, "Ally", 2, 2);
        g.create_object_from_definition(&body(), A, Zone::Graveyard);
    }
    if c.id == 59102 {
        let story = CardDefinitionBuilder::new(CardId::new(), "Story")
            .card_types(vec![Enchantment])
            .subtypes(vec![Subtype::Saga])
            .build();
        g.create_object_from_definition(&story, A, BF);
    }
    let x = g.create_object_from_definition(&d, A, BF);
    g.remove_summoning_sickness(x);
    let help = support
        .then(|| g.create_object_from_definition(&c.def, if c.id == 25107 { B } else { A }, BF));
    start(&mut g, 0);
    fund(&mut g, cost);
    assert!(activation(&g, A, x).is_none());
    if c.id == 25105 {
        let mut h = g.clone();
        h.turn.step = Some(Step::DeclareAttackers);
        let mut t = CombatState::default();
        t.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
        h.combat = Some(t);
        h.tap(x);
        assert!(activation(&h, A, x).is_none());
    }
    let q = attack(&mut g, &[x]);
    expect(&mut g, q, 0);
    assert!(activation(&g, A, x).is_some());
    if c.id == 25107 {
        g.set_current_controller(x, B).unwrap();
        g.turn.priority_player = Some(B);
        let pool = g.player(A).unwrap().mana_pool.clone();
        g.player_mut(B).unwrap().mana_pool = pool;
        assert!(activation(&g, B, x).is_some());
        return;
    }
    if c.id == 25103 {
        for st in [Step::DeclareBlockers, Step::CombatDamage, Step::EndCombat] {
            g.turn.step = Some(st);
            assert!(activation(&g, A, x).is_some());
        }
        for (phase, step) in [
            (Phase::NextMain, None),
            (Phase::Ending, Some(Step::End)),
            (Phase::Ending, Some(Step::Cleanup)),
        ] {
            g.turn.phase = phase;
            g.turn.step = step;
            assert!(activation(&g, A, x).is_some());
        }
    }
    if c.id == 4658 {
        g.untap(x);
    }
    let a = activation(&g, A, x).unwrap();
    act(&mut g, A, a, &mut Pay::default()).unwrap();
    if matches!(c.id, 25103..=25106) {
        let t = help.unwrap();
        if g.stack.len() == 1 {
            let q = pending(&mut g, t);
            stack(&mut g, q);
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack.last().unwrap().object_id, t);
        resolve(&mut g, true);
        assert_eq!(g.counter_count(t, Plus), 1);
        assert_eq!(g.counter_count(x, Plus), 0);
    }
    resolve(&mut g, true);
    if support || c.id == 4658 {
        assert_eq!(g.counter_count(x, Plus), 1);
        assert!(!g.is_tapped(x));
    }
    if c.id == 59102 {
        // Adding lore also triggers Sigurd independently from boasting.
        let q = pending(&mut g, x);
        stack(&mut g, q);
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
    }
    if matches!(c.id, 8708 | 18375 | 21135 | 25106 | 59102) {
        g.untap(x);
        g.combat = None;
        start(&mut g, 0);
        let q = attack(&mut g, &[x]);
        expect(&mut g, q, 0);
        fund(&mut g, cost);
        assert!(activation(&g, A, x).is_none());
    } else if c.id == 6422 {
        fund(&mut g, cost);
        activate(&mut g, A, x);
        assert_eq!(g.counter_count(x, Plus), 2);
        fund(&mut g, cost);
        assert!(activation(&g, A, x).is_none());
    }
}
fn medomai(c: &Case) {
    for extra in [false, true] {
        let (mut g, s) = setup(c);
        if extra {
            pop(
                &mut g,
                StackEntry::ability(
                    s,
                    A,
                    vec![Effect::extra_turn_player(PlayerFilter::Specific(B))],
                ),
            );
        }
        next(&mut g);
        assert_eq!(g.turn.active_player, B);
        g.set_current_controller(s, B).unwrap();
        change(&mut g, s, Modification::AddAbility(StaticAbility::haste()));
        assert_eq!(can(&g, s), !extra);
    }
}
fn aeon(c: &Case) {
    let third = PlayerId(2);
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    let s = g.create_object_from_definition(&c.def, A, BF);
    for p in [A, B] {
        pop(
            &mut g,
            StackEntry::ability(
                s,
                A,
                vec![Effect::extra_turn_player(PlayerFilter::Specific(p))],
            ),
        );
    }
    next(&mut g);
    assert_eq!(g.turn.active_player, B);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    activate(&mut g, A, s);
    next(&mut g);
    assert_eq!(g.turn.active_player, A);
    next(&mut g);
    assert_eq!(g.turn.active_player, third);
}
fn magosi(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    let enemy = vec![PlayerId(2), PlayerId(3)];
    g.enable_two_headed_giant(vec![vec![A, B], enemy.clone()])
        .unwrap();
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    let s = g.create_object_from_definition(&c.def, A, BF);
    g.add_counters(s, CounterType::Eon, 1).unwrap();
    let e = ability(&g, s, false, true);
    pop(&mut g, e);
    next(&mut g);
    let team = g.turn_players();
    assert!(team.len() == 2 && team.contains(&A) && team.contains(&B));
    next(&mut g);
    let team = g.turn_players();
    assert_eq!(team.len(), 2);
    assert!(enemy.iter().all(|p| team.contains(p)));
}
fn nexus(c: &Case) {
    for remove in [false, true] {
        let (mut g, keep) = setup(c);
        let other = g.create_object_from_definition(&c.def, A, BF);
        // The low-level SBA helper delegates the legend choice to its caller.
        let choices = ironsmith::rules::state_based::get_legend_rule_specs(&g);
        assert_eq!(choices.len(), 1);
        assert!(choices[0].1.legends.contains(&keep) && choices[0].1.legends.contains(&other));
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, keep).unwrap();
        assert_eq!(g.battlefield.len(), 1);
        assert_eq!(g.exile.len(), 1);
        assert_eq!(g.turn_store.extra_turns.len(), 1);
        if remove {
            let t = g.battlefield[0];
            leave(&mut g, t, Zone::Hand);
        }
        next(&mut g);
        assert_eq!(g.turn.active_player, if remove { A } else { B });
    }
}
fn seed(c: &Case) {
    for (p, blue) in [(A, true), (B, false), (B, true)] {
        let mut g = game();
        let mut d = body();
        d.card.card_types = vec![Instant];
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![if blue {
            ManaSymbol::Blue
        } else {
            ManaSymbol::Red
        }]));
        let x = g.create_object_from_definition(&d, p, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, p));
        let ev = TriggerEvent::new_with_provenance(
            ironsmith::events::SpellCastEvent::from_completed_cast(x, p, Zone::Hand, &g),
            Default::default(),
        );
        g.turn_store.turn_history.record_event(&ev, None, None);
        cast(&mut g, &c.def, vec![]);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.turn_store.extra_turns.len(), usize::from(p == B && blue));
    }
}
fn throttle(c: &Case) {
    use TurnRunnerState::*;
    for main in [false, true] {
        let mut g = game();
        let p = if main { B } else { A };
        g.turn.active_player = p;
        g.turn.priority_player = Some(p);
        let x = g.create_object_from_definition(&body(), p, BF);
        g.remove_summoning_sickness(x);
        main_start(&mut g, true);
        if !main {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
        }
        cast(&mut g, &c.def, vec![]);
        if !main {
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
        }
        advance(&mut g, FirstMainPriority, BeginCombat);
        let total = if main { 3 } else { 1 };
        for i in 0..total {
            start(&mut g, 1);
            assert!(!g.is_tapped(x));
            assert_eq!(g.turn.active_player, p);
            let q = attack(&mut g, &[x]);
            expect(&mut g, q, 0);
            end(&mut g, if i + 1 < total { BeginCombat } else { NextMain });
        }
        main_start(&mut g, false);
        if !main {
            let m = g.create_object_from_definition(
                &named("moraug-fury-of-akoum", "Moraug, Fury of Akoum"),
                A,
                BF,
            );
            landfall(&mut g, m);
            advance(&mut g, NextMainPriority, BeginCombat);
            let q = opening(&mut g);
            assert_eq!(q.entries.len(), 2);
        }
    }
}
fn assault(c: &Case) {
    use TurnRunnerState::*;
    for main in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(
            &named("battle-cry-goblin", "Battle Cry Goblin"),
            A,
            BF,
        );
        let t = creature(&mut g, "Support", 5, 6);
        g.remove_summoning_sickness(x);
        g.remove_summoning_sickness(t);
        main_start(&mut g, true);
        start(&mut g, 0);
        let q = attack(&mut g, &[x, t]);
        expect(&mut g, q, 1);
        if main {
            end(&mut g, NextMain);
            main_start(&mut g, false);
        }
        cast(&mut g, &c.def, vec![]);
        assert!(!g.is_tapped(x) && !g.is_tapped(t));
        if main {
            advance(&mut g, NextMainPriority, BeginCombat);
            start(&mut g, 0);
            let q = attack(&mut g, &[x, t]);
            expect(&mut g, q, 1);
        }
        end(&mut g, NextMain);
        main_start(&mut g, false);
        advance(&mut g, NextMainPriority, EndStep);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "moraug" => moraug(c),
        "count" => count(c),
        "order" => order(c),
        "multiple" => multiple(c),
        "wall" => wall(c),
        "zariel" => zariel(c),
        "fury" => fury(c),
        "extra" => extra(c),
        "savage" => savage(c),
        "haste_loss" => haste_loss(c),
        "gear" => gear(c),
        "tap_only" => tap_only(c),
        "sickness" => sickness(c),
        "steal" => steal(c),
        "share" => share(c),
        "mass" => mass(c),
        "olivia" => olivia(c),
        "obzedat" => obzedat(c),
        "command" => command(c),
        "brag" => brag(c),
        "medomai" => medomai(c),
        "aeon" => aeon(c),
        "magosi" => magosi(c),
        "nexus" => nexus(c),
        "seed" => seed(c),
        "throttle" => throttle(c),
        "assault" => assault(c),
        _ => unreachable!(),
    }
}
