//! Loyalty activation, effects on the stack, and planeswalkers that become creatures.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step, Subtype, Target, TriggerQueue,
    compute_legal_actions,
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
    AttackTarget, CombatState,
    events::{DamageEvent, DamageTarget, EventCause},
};
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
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
fn expect(g: &mut GameState, q: TriggerQueue, n: usize) {
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn activation(g: &GameState, p: PlayerId, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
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
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
use CounterType::Loyalty;
use ironsmith::ChooseSpec;
fn qty(g: &GameState, s: ObjectId) -> u32 {
    g.counter_count(s, Loyalty)
}
fn set(g: &mut GameState, s: ObjectId, n: u32) {
    let old = qty(g, s);
    if old < n {
        g.add_counters(s, Loyalty, n - old).unwrap();
    } else if old > n {
        g.remove_counters(s, Loyalty, old - n, None, None).unwrap();
    }
    assert_eq!(qty(g, s), n);
}
fn walker(g: &mut GameState, p: PlayerId, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Planeswalker])
        .loyalty(3)
        .build();
    let s = g.create_object_from_definition(&d, p, BF);
    set(g, s, n);
    s
}
fn pw(c: &Case, n: u32) -> (GameState, ObjectId) {
    let (mut g, s) = setup(c);
    set(&mut g, s, n);
    (g, s)
}
fn choose(g: &mut GameState, s: ObjectId, index: usize) {
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
        .nth(index)
        .unwrap();
    let a=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==s&&*ability_index==i)).expect("activation offered");
    act(g, A, a, &mut Pay::default()).unwrap();
    assert!(!g.stack.is_empty());
}
fn shoot(g: &mut GameState, t: ObjectId, n: i32) {
    let x = g.create_object_from_definition(&body(), B, BF);
    pop(
        g,
        StackEntry::ability(
            x,
            B,
            vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(t))],
        ),
    );
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(), p, Zone::Library);
    }
}
fn lethal(c: &Case) {
    let mut g = game();
    let s = walker(&mut g, A, 3);
    match c.id {
        7984 => {
            let t = g.create_object_from_definition(&c.def, A, Zone::Stack);
            pop(
                &mut g,
                StackEntry::new(t, A).with_chosen_modes(Some(vec![1])),
            );
        }
        30797 => cast(&mut g, &c.def, vec![]),
        _ => {
            g.create_object_from_definition(&c.def, A, BF);
        }
    }
    if c.id != 41554 {
        assert!(g.current_has_static_ability_id(s, Keyword::Indestructible));
    }
    shoot(&mut g, s, 2);
    assert_eq!(qty(&g, s), 1);
    shoot(&mut g, s, 1);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(!g.battlefield.contains(&s));
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        if matches!(c.id, 30797 | 7984) { 2 } else { 1 }
    );
}
fn empty(c: &Case) {
    let (mut g, s) = pw(c, 4);
    choose(&mut g, s, 0);
    assert!(g.stack.last().unwrap().targets.is_empty());
    let n = if c.id == 44410 { 6 } else { 5 };
    assert_eq!(qty(&g, s), n);
    resolve(&mut g, false);
    assert_eq!(qty(&g, s), n);
    assert!(activation(&g, A, s).is_none());
    assert!(g.player(A).unwrap().hand.is_empty());
}
fn threshold(c: &Case) {
    let (mut g, s) = pw(c, 6);
    let _ = creature(&mut g, "Target", 2, 3);
    assert!(g.current_has_card_type(s, Planeswalker));
    if c.id == 28291 {
        choose(&mut g, s, 0);
        assert_eq!(g.stack.len(), 1);
    } else {
        g.add_counters(s, Loyalty, 1).unwrap();
        assert!(activation(&g, A, s).is_some());
    }
    assert_eq!(qty(&g, s), 7);
    assert!(g.current_has_card_type(s, Creature));
    assert!(!g.current_has_card_type(s, Planeswalker));
    assert_eq!(g.current_power(s), Some(7));
    shoot(&mut g, s, 2);
    assert_eq!(qty(&g, s), 7);
    assert_eq!(g.damage_on(s), 2);
    set(&mut g, s, 6);
    assert!(g.current_has_card_type(s, Planeswalker));
    assert!(!g.current_has_card_type(s, Creature));
}
fn leave_at_zero(c: &Case) {
    for stays in [false, true] {
        let paid = if c.id == 65282 { 8 } else { 2 };
        let (mut g, s) = pw(c, paid + u32::from(stays));
        let k = g.object(s).unwrap().stable_id;
        if c.id == 25981 {
            for _ in 0..2 {
                g.create_object_from_definition(&body(), B, BF);
            }
        }
        if c.id == 46173 {
            library(&mut g, B, 3);
            g.create_object_from_definition(&body(), B, BF);
        }
        choose(
            &mut g,
            s,
            match c.id {
                65282 => 2,
                25981 => 1,
                _ => 0,
            },
        );
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert_eq!(g.battlefield.contains(&s), stays);
        resolve(&mut g, true);
        match c.id {
            3452 => {
                let x = g.battlefield.iter().copied().find(|&x| x != s).unwrap();
                assert_eq!(g.counter_count(x, Plus), u32::from(stays));
            }
            25981 => {
                assert_eq!(g.battlefield.len(), 3 + usize::from(stays));
                if stays {
                    assert_eq!(qty(&g, s), 2);
                }
            }
            46173 => {
                assert_eq!(g.player(B).unwrap().hand.len(), 2);
                if stays {
                    trigger(&mut g, s, 2);
                } else {
                    let mut q = TriggerQueue::new();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    assert!(q.entries.is_empty());
                }
                assert_eq!(g.player(B).unwrap().life, if stays { 18 } else { 20 });
            }
            65282 => {
                assert_eq!(g.command_zone.len(), 1);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.is_empty());
            }
            _ => unreachable!(),
        }
        let x = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(
            g.object(x).unwrap().zone,
            if stays { BF } else { Zone::Graveyard }
        );
    }
}
fn counters(c: &Case) {
    let (mut g, s) = setup(c);
    if c.id == 10781 {
        set(&mut g, s, 4);
    }
    let mut d = body();
    d.card.card_types.push(Planeswalker);
    let dual = g.create_object_from_definition(&d, A, BF);
    set(&mut g, dual, 3);
    let t = walker(&mut g, A, 4);
    if c.id == 8727 {
        let q = part(&mut g, A, Step::End);
        expect(&mut g, q, 1);
        assert_eq!(g.counter_count(dual, Plus), 1);
        assert_eq!(qty(&g, dual), 4);
        assert_eq!(qty(&g, t), 5);
        assert_eq!(g.counter_count(t, Plus), 0);
    } else {
        let ch = g.create_object_from_definition(&named("chandra-nalaar", "Chandra Nalaar"), A, BF);
        set(&mut g, ch, 4);
        choose(&mut g, s, 0);
        resolve(&mut g, true);
        assert_eq!(qty(&g, s), 5);
        assert_eq!(qty(&g, ch), 5);
        assert_eq!(qty(&g, t), 4);
        assert_eq!(qty(&g, dual), 3);
        assert!(activation(&g, A, ch).is_some());
    }
}
fn response(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let p = if c.id == 66787 {
            walker(&mut g, B, 4)
        } else {
            g.create_object_from_definition(&body(), B, BF)
        };
        let a = walker(&mut g, A, 2);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(p)]));
        if gone || c.id != 57872 {
            leave(&mut g, a, Zone::Hand);
        }
        let b = if gone && c.id == 57874 {
            None
        } else {
            Some(walker(&mut g, A, 3))
        };
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&p));
        if c.id != 66787 {
            assert_eq!(g.exile.len(), 1);
        }
        if let Some(b) = b {
            if g.battlefield.contains(&a) {
                assert!(matches!((qty(&g, a), qty(&g, b)), (4, 3) | (2, 5)));
            } else {
                assert_eq!(qty(&g, b), 5);
            }
        }
    }
}
fn trigger_order(c: &Case) {
    let (mut g, s) = setup(c);
    let old = creature(&mut g, "Before", 2, 2);
    let x = if c.id == 1298 {
        s
    } else {
        g.create_object_from_definition(
            &named("elspeth-sun-s-champion", "Elspeth, Sun's Champion"),
            A,
            BF,
        )
    };
    set(&mut g, x, 5);
    if c.id == 20087 {
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    }
    if c.id == 74625 {
        library(&mut g, A, 2);
        choose(&mut g, x, 1);
    } else {
        choose(&mut g, x, 0);
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().object_id, s);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    match c.id {
        1298 => {
            let t = g
                .battlefield
                .iter()
                .copied()
                .find(|&t| t != x && t != old)
                .unwrap();
            assert_eq!(g.current_power(t), Some(2));
            resolve(&mut g, true);
            assert_eq!(g.current_power(t), Some(3));
            assert!(has(&g, t));
        }
        20087 => {
            assert_eq!(g.current_power(old), Some(4));
            assert!(g.current_has_static_ability_id(old, Keyword::Vigilance));
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 6);
            for &t in &g.battlefield {
                if t != x && t != s && t != old {
                    assert_eq!(g.current_power(t), Some(1));
                    assert!(!g.current_has_static_ability_id(t, Keyword::Vigilance));
                }
            }
        }
        _ => {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            resolve(&mut g, true);
        }
    }
}
fn chain(c: &Case) {
    for used in [false, true] {
        let (mut g, s) = setup(c);
        let x = g.create_object_from_definition(&named("jace-beleren", "Jace Beleren"), A, BF);
        set(&mut g, x, 4);
        library(&mut g, A, 3);
        library(&mut g, B, 3);
        match c.id {
            66655 => {
                if used {
                    choose(&mut g, x, 0);
                    resolve(&mut g, true);
                }
                leave(&mut g, x, Zone::Graveyard);
                let q = part(&mut g, A, Step::End);
                expect(&mut g, q, !used as usize);
                assert_eq!(g.player(A).unwrap().life, if used { 20 } else { 18 });
            }
            31264 => {
                assert!(activation(&g, A, x).is_some());
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                assert!(activation(&g, A, x).is_none());
                leave(&mut g, s, Zone::Graveyard);
                assert!(activation(&g, A, x).is_some());
            }
            34756 => {
                if used {
                    choose(&mut g, x, 0);
                    resolve(&mut g, true);
                }
                let old = qty(&g, x);
                let e = ability(&g, s, false, 0).with_targets(vec![Target::Object(x)]);
                pop(&mut g, e);
                assert_eq!(qty(&g, x), old + 1);
                assert_eq!(activation(&g, A, x).is_some(), !used);
            }
            36120 => {
                set(&mut g, s, 4);
                choose(&mut g, x, if used { 3 } else { 0 });
                resolve(&mut g, true);
                assert!(activation(&g, A, x).is_none());
                assert!(activation(&g, A, s).is_some());
                assert_eq!(qty(&g, x), 6);
            }
            _ => unreachable!(),
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    let s = g.create_object_from_definition(&c.faces[1], A, BF);
    set(&mut g, s, 4);
    assert!(!g.current_has_card_type(s, Creature));
    assert!(g.current_has_card_type(s, Planeswalker));
    assert!(activation(&g, A, s).is_none());
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(1)]));
    assert!(activation(&g, A, s).is_none());
    resolve(&mut g, true);
    choose(&mut g, s, 0);
    resolve(&mut g, true);
    assert!(activation(&g, A, s).is_none());
}
fn basri(c: &Case) {
    if c.id == 5460 {
        let (mut g, s) = pw(c, 7);
        choose(&mut g, s, 2);
        resolve(&mut g, true);
        start(&mut g, 1);
        let t = g.battlefield.iter().copied().find(|&x| x != s).unwrap();
        assert!(g.current_has_subtype(t, Subtype::Soldier));
        assert!(!can(&g, t));
        change(&mut g, t, Modification::AddAbility(StaticAbility::haste()));
        assert!(can(&g, t));
        return;
    }
    for n in [0, 2] {
        let (mut g, s) = pw(c, 4);
        choose(&mut g, s, 1);
        resolve(&mut g, true);
        let mut ids = vec![g.create_token_object_from_definition(&body(), A, BF)];
        for _ in 0..n {
            ids.push(creature(&mut g, "Attacker", 2, 2));
        }
        for &x in &ids {
            g.remove_summoning_sickness(x);
        }
        start(&mut g, 0);
        let q = attack(&mut g, &ids);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), usize::from(n > 0));
        if n > 0 {
            if c.id == 5461 {
                leave(&mut g, ids[1], Zone::Exile);
            }
            if c.id == 5459 {
                g.create_object_from_definition(&named("ghostly-prison", "Ghostly Prison"), B, BF);
            }
            resolve(&mut g, true);
        }
        let tokens: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| g.current_has_subtype(x, Subtype::Soldier))
            .collect();
        assert_eq!(tokens.len(), n);
        for t in tokens {
            assert!(g.is_tapped(t) && attacking(&g, t));
            assert!(!g.creature_attacked_this_turn(t));
        }
    }
}
fn jaya(c: &Case) {
    for zero in [false, true] {
        let (mut g, s) = pw(c, 5);
        if c.id == 35047 {
            library(&mut g, A, 3);
            g.create_object_from_definition(&body(), A, Zone::Hand);
            choose(&mut g, s, 1);
            assert!(g.player(A).unwrap().graveyard.is_empty());
            resolve(&mut g, !zero);
            assert_eq!(g.player(A).unwrap().graveyard.len(), !zero as usize);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), if zero { 3 } else { 2 });
        } else {
            choose(&mut g, s, 0);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            for ty in [Creature, Instant, Sorcery, Instant] {
                let mut d = body();
                d.card.card_types = vec![ty];
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![ManaSymbol::Red]));
                let t = g.create_object_from_definition(&d, A, Zone::Hand);
                let offer = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==t));
                if ty == Creature {
                    assert!(offer.is_none());
                } else {
                    act(&mut g, A, offer.expect("Jaya mana"), &mut Pay::default()).unwrap();
                    resolve(&mut g, true);
                }
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
}
fn fiery(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = pw(c, 4);
        let mut d = body();
        d.card.power_toughness = Some(PowerToughness::fixed(2, 8));
        let t = g.create_object_from_definition(&d, B, BF);
        choose(&mut g, s, 2);
        resolve(&mut g, true);
        if gone {
            leave(&mut g, s, Zone::Exile);
        }
        let x = creature(&mut g, "A", 2, 3);
        let y = creature(&mut g, "B", 2, 3);
        for z in [x, y] {
            g.remove_summoning_sickness(z);
        }
        for (ids, marked) in [(vec![x, y], 2), (vec![x], 3)] {
            g.untap(x);
            start(&mut g, 0);
            let q = attack(&mut g, &ids);
            expect(&mut g, q, 1);
            assert_eq!(g.damage_on(t), marked);
            g.combat = None;
        }
    }
}
fn spellcopy(c: &Case) {
    for red in [false, true] {
        let (mut g, s) = pw(c, 9);
        choose(&mut g, s, 3);
        resolve(&mut g, true);
        assert_eq!(g.command_zone.len(), 1);
        let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![if c.id == 35062 { Sorcery } else { Instant }])
            .mana_cost(ManaCost::from_symbols(vec![if red {
                ManaSymbol::Red
            } else {
                ManaSymbol::Blue
            }]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let key = g.object(id).unwrap().stable_id;
        g.turn.priority_player = Some(A);
        super::myriad::fund(&mut g, if red { "r" } else { "u" });
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .expect("cast probe");
        super::myriad::act(&mut g, A, a, &mut Pay::default()).unwrap();
        let spell = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.stack[0].object_id, spell);
        assert_eq!(g.stack.len(), if red { 2 } else { 1 });
        if !red {
            continue;
        }
        if c.id == 35058 {
            let source = g.create_object_from_definition(&body(), B, BF);
            pop(
                &mut g,
                StackEntry::ability(
                    source,
                    B,
                    vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
                ),
            );
            assert_eq!(g.stack.len(), 1);
        }
        resolve(&mut g, true);
        let remaining = if c.id == 35058 { 0 } else { 1 };
        assert_eq!(g.stack.len(), 2 + remaining);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.is_empty());
        let before = g.player(A).unwrap().life;
        for _ in 0..2 {
            assert_ne!(g.stack.last().unwrap().object_id, spell);
            resolve(&mut g, true);
        }
        assert_eq!(g.stack.len(), remaining);
        assert_eq!(g.player(A).unwrap().life, before + 2);
        if remaining == 1 {
            assert_eq!(g.stack[0].object_id, spell);
        }
    }
}
fn oko(c: &Case) {
    let (mut g, s) = pw(c, 5);
    let ring = matches!(c.id, 46602 | 46603);
    let d = if c.id == 46602 {
        named("elvish-visionary", "Elvish Visionary")
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Tapper")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(3, 5))
            .taps_for(ManaSymbol::Green)
            .build()
    };
    let x = g.create_object_from_definition(&d, A, BF);
    g.add_counters(x, Plus, 2).unwrap();
    g.set_summoning_sick(s);
    let k = g.object(s).unwrap().stable_id;
    if ring {
        let q = opening(&mut g);
        stack(&mut g, q);
    } else {
        choose(&mut g, s, 1);
    }
    assert_eq!(g.stack.len(), 1);
    if c.id == 46606 {
        leave(&mut g, x, Zone::Hand);
        resolve(&mut g, true);
        assert!(g.current_has_card_type(s, Planeswalker));
        shoot(&mut g, s, 1);
        assert_eq!(qty(&g, s), 4);
        return;
    }
    resolve(&mut g, true);
    assert_eq!(g.find_object_by_stable_id(k), Some(s));
    assert!(g.current_has_card_type(s, Creature));
    assert!(!g.current_has_card_type(s, Planeswalker));
    assert_eq!(g.current_power(s), Some(if c.id == 46602 { 1 } else { 3 }));
    assert_eq!(g.counter_count(s, Plus), 0);
    assert!(pending(&mut g, s).entries.is_empty());
    if c.id == 46605 {
        assert!(!can(&g, s));
        let tap = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==s))
        };
        assert!(!tap(&g));
        g.remove_summoning_sickness(s);
        assert!(can(&g, s) && tap(&g));
    }
    if c.id == 46603 {
        assert!(activation(&g, A, s).is_none());
        assert!(g.current_has_static_ability_id(s, Keyword::Hexproof));
    }
    shoot(&mut g, s, 1);
    assert_eq!(qty(&g, s), 5);
    assert_eq!(g.damage_on(s), u32::from(ring));
    next(&mut g);
    assert!(g.current_has_card_type(s, Planeswalker));
}
fn trick(c: &Case) {
    match c.id {
        46564 => {
            let mut g = game();
            let x = g.create_object_from_definition(
                &named("oko-the-trickster", "Oko, the Trickster"),
                A,
                Zone::Library,
            );
            let k = g.object(x).unwrap().stable_id;
            cast(&mut g, &c.def, vec![]);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        _ => {
            let mut g = game();
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = g.create_object_from_definition(&c.def, A, BF);
            set(&mut g, s, 4);
            let t = creature(&mut g, "Ally", 1, 4);
            choose(&mut g, s, 0);
            resolve(&mut g, true);
            assert!(g.current_has_subtype(t, Subtype::Vampire));
            assert!(g.transform_permanent(s).unwrap());
            assert!(g.current_has_subtype(t, Subtype::Elf));
            leave(&mut g, s, Zone::Exile);
            next(&mut g);
            assert!(
                g.current_has_subtype(t, Subtype::Vampire)
                    && g.current_has_subtype(t, Subtype::Elf)
            );
        }
    }
}
fn mark(c: &Case) {
    let (mut g, s) = pw(c, 5);
    let e = ability(&g, s, false, 0).with_targets(vec![Target::Player(B)]);
    g.push_to_stack(e);
    leave(&mut g, s, Zone::Exile);
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 21);
    assert_eq!(g.player(B).unwrap().life, 19);
}
fn jace(c: &Case) {
    for yes in [false, true] {
        let (mut g, s) = pw(c, 5);
        library(&mut g, A, 6);
        library(&mut g, B, 4);
        if c.id == 34836 {
            for _ in 0..if yes { 20 } else { 19 } {
                g.create_object_from_definition(&body(), A, Zone::Graveyard);
            }
        }
        let target = if c.id == 34827 { A } else { B };
        let k = g
            .player(A)
            .unwrap()
            .library
            .iter()
            .rev()
            .take(3)
            .map(|&x| g.object(x).unwrap().stable_id)
            .collect::<Vec<_>>();
        let e = ability(&g, s, false, usize::from(c.id == 34836))
            .with_targets(vec![Target::Player(target)]);
        g.push_to_stack(e);
        resolve(&mut g, true);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            match c.id {
                34836 if yes => 3,
                _ => 1,
            }
        );
        if c.id == 34827 {
            for key in &k[..2] {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(*key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(k[2]).unwrap())
                    .unwrap()
                    .zone,
                Zone::Hand
            );
        }
    }
}
fn dovin(c: &Case) {
    let (mut g, s) = pw(c, 5);
    if c.id == 18022 {
        choose(&mut g, s, 0);
        resolve(&mut g, true);
        let x = creature(&mut g, "First", 2, 2);
        let y = creature(&mut g, "Second", 4, 4);
        g.turn.phase = Phase::Combat;
        damage(&mut g, x, DamageTarget::Player(B), 2);
        damage(&mut g, y, DamageTarget::Player(B), 4);
        let q = pending(&mut g, s);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 2);
        for n in [7, 8] {
            resolve(&mut g, true);
            assert_eq!(qty(&g, s), n);
        }
    } else {
        let mut d = body();
        if c.id == 18023 {
            d.card.card_types = vec![Land];
        }
        let x = g.create_object_from_definition(&d, B, BF);
        choose(&mut g, s, 0);
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        resolve(&mut g, true);
        leave(&mut g, s, Zone::Exile);
        if c.id == 18025 {
            shoot(&mut g, x, 1);
            assert_eq!(g.damage_on(x), 0);
        }
        pop(
            &mut g,
            StackEntry::ability(
                x,
                B,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
            ),
        );
        assert_eq!(g.player(A).unwrap().life, 20);
    }
}
fn resolution(c: &Case) {
    for yes in [false, true] {
        let (mut g, s) = pw(c, 5);
        match c.id {
            31712 => {
                creature(&mut g, "Small", 1, 2);
                choose(&mut g, s, 0);
                if yes {
                    creature(&mut g, "Large", 1, 7);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if yes { 27 } else { 22 });
            }
            45543 => {
                choose(&mut g, s, 0);
                if yes {
                    set(&mut g, s, 3);
                }
                resolve(&mut g, true);
                let x = g.battlefield.iter().copied().find(|&t| t != s).unwrap();
                set(&mut g, s, 8);
                let expected = if yes { 3 } else { 6 };
                assert_eq!(g.current_power(x), Some(expected));
                assert_eq!(g.current_toughness(x), Some(expected));
            }
            45574 => {
                let mut d = body();
                d.card.card_types = vec![Land];
                let t = g.create_object_from_definition(&d, A, BF);
                g.tap(t);
                choose(&mut g, s, 0);
                resolve(&mut g, true);
                if yes {
                    leave(&mut g, s, Zone::Exile);
                }
                next(&mut g);
                assert!(g.current_has_card_type(t, Creature));
                assert!(g.current_has_card_type(t, Land));
                assert!(has(&g, t) && !g.is_tapped(t));
                assert_eq!(g.current_power(t), Some(3));
            }
            56170 => {
                choose(&mut g, s, 0);
                resolve(&mut g, true);
                assert!(
                    g.current_has_card_type(s, Creature)
                        && !g.current_has_card_type(s, Planeswalker)
                );
                if yes {
                    shoot(&mut g, s, 2);
                }
                assert_eq!(qty(&g, s), 6);
                next(&mut g);
                assert!(g.current_has_card_type(s, Planeswalker));
                assert_eq!(qty(&g, s), 6);
            }
            35788 => {
                library(&mut g, A, 3);
                let t = yes.then(|| creature(&mut g, "Target", 2, 2));
                choose(&mut g, s, 0);
                assert_eq!(g.stack[0].targets.len(), usize::from(yes));
                if let Some(t) = t {
                    leave(&mut g, t, Zone::Exile);
                }
                resolve(&mut g, true);
                assert_eq!(qty(&g, s), 6);
                assert_eq!(g.player(A).unwrap().graveyard.len(), !yes as usize);
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 3 } else { 2 });
            }
            _ => unreachable!(),
        }
    }
}
fn compel(c: &Case) {
    for x in [true, false] {
        for gone in [true, false] {
            let mut g = game();
            let s = if x {
                walker(&mut g, A, 2)
            } else {
                creature(&mut g, "Fight", 2, 2)
            };
            let t = g.create_object_from_definition(&body(), B, BF);
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(spell, A)
                    .with_chosen_modes(Some(vec![usize::from(x)]))
                    .with_targets(vec![Target::Object(s), Target::Object(t)]),
            );
            if gone {
                leave(&mut g, s, Zone::Exile);
            } else {
                g.add_counters(s, if x { Loyalty } else { Plus }, 2)
                    .unwrap();
            }
            resolve(&mut g, true);
            assert_eq!(g.damage_on(t), if gone { 0 } else { 4 });
        }
    }
}
fn tyvar(c: &Case) {
    let (mut g, s) = pw(c, 5);
    let mut d = body();
    d.card.subtypes = vec![Subtype::Elf];
    let x = g.create_object_from_definition(&d, A, BF);
    g.remove_summoning_sickness(x);
    let mana = |s| {
        compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==s))
    };
    assert!(!mana(s));
    assert!(mana(x));
}
fn machinations(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&named("jace-beleren", "Jace Beleren"), A, BF);
    set(&mut g, s, 5);
    library(&mut g, A, 5);
    library(&mut g, B, 4);
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    assert!(activation(&g, A, s).is_none());
    cast(&mut g, &c.def, vec![]);
    assert!(activation(&g, A, s).is_some());
    choose(&mut g, s, 0);
    resolve(&mut g, true);
    assert!(activation(&g, A, s).is_none());
}
fn all_targets(c: &Case) {
    let (mut g, s) = pw(c, 6);
    for p in [A, B] {
        for _ in 0..2 {
            let x = g.create_object_from_definition(&body(), p, BF);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::hexproof()),
            );
        }
    }
    choose(&mut g, s, 2);
    assert!(g.stack[0].targets.is_empty());
    resolve(&mut g, true);
    for p in [A, B] {
        assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
    }
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
    },
};
fn action(g: &mut GameState, a: LegalAction, x: u32) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..36 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("action interrupted")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(x), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
    );
    stack(g, q);
}
fn x_cost(c: &Case) {
    for n in [0, 2, 4] {
        let mut g = game();
        let s = if c.id == 10753 {
            g.create_object_from_definition(&c.def, A, BF)
        } else {
            g.create_object_from_definition(&named("chandra-nalaar", "Chandra Nalaar"), A, BF)
        };
        set(&mut g, s, 4);
        let t = creature(&mut g, "Target", 1, 10);
        if c.id != 10753 {
            let src = g.create_object_from_definition(&c.def, A, BF);
            if c.id == 35055 || c.id == 35056 {
                g.turn.phase = Phase::Combat;
                damage(&mut g, src, DamageTarget::Player(B), 3);
                trigger(&mut g, src, 1);
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
            } else {
                fund(&mut g, "1");
            }
        }
        let index = g
            .current_abilities(s)
            .unwrap()
            .iter()
            .enumerate()
            .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
            .nth(1)
            .unwrap();
        let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==s&&*ability_index==index)).unwrap();
        action(&mut g, a, n);
        assert_eq!(qty(&g, s), 4 - n);
        assert_eq!(g.damage_on(t), 0);
        if c.id != 10753 {
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            let cancel = matches!(c.id, 35056 | 10773) && n == 2;
            if cancel {
                g.stack.remove(0);
            }
            resolve(&mut g, true);
            assert_eq!(g.damage_on(t), n);
            if cancel {
                assert!(g.stack.is_empty());
                continue;
            }
        }
        resolve(&mut g, true);
        assert_eq!(g.damage_on(t), if c.id == 10753 { n } else { 2 * n });
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lethal" => lethal(c),
        "empty" => empty(c),
        "threshold" => threshold(c),
        "leave_at_zero" => leave_at_zero(c),
        "counters" => counters(c),
        "response" => response(c),
        "trigger_order" => trigger_order(c),
        "chain" => chain(c),
        "timing" => timing(c),
        "basri" => basri(c),
        "jaya" => jaya(c),
        "fiery" => fiery(c),
        "spellcopy" => spellcopy(c),
        "oko" => oko(c),
        "trick" => trick(c),
        "mark" => mark(c),
        "jace" => jace(c),
        "dovin" => dovin(c),
        "resolution" => resolution(c),
        "compel" => compel(c),
        "tyvar" => tyvar(c),
        "machinations" => machinations(c),
        "all_targets" => all_targets(c),
        "x_cost" => x_cost(c),
        _ => unreachable!(),
    }
}
