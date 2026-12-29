//! Bending, delayed transformation, linked-face identity, and source changes.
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
use Zone::Battlefield as BF;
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
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackEventTarget, AttackTarget, AttackerInfo, CombatState,
    decision::SelectFirstDecisionMaker as First,
    events::{CreatureAttackedEvent, DamageEvent, DamageTarget, EventCause},
};
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
}
fn combat(g: &mut GameState, att: ObjectId, def: PlayerId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: att,
        target: AttackTarget::Player(def),
    });
    g.combat = Some(t);
    let ev = TriggerEvent::new_with_provenance(
        CreatureAttackedEvent::new(att, AttackEventTarget::Player(def)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g, s);
    assert_eq!(q.entries.len(), n, "initial trigger");
    stack(g, q);
    // State-based actions can kill a 0/0 earthbent land under
    // Solemnity, putting its return trigger on the stack as well.
    assert_eq!(g.stack.iter().filter(|e| e.object_id == s).count(), n);
    for _ in 0..g.stack.len() {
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
fn supply(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(), p, Zone::Library);
    }
}
fn etb(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let receipt = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut First)
        .unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    let landed = receipt.original.into_result().unwrap().new_id;
    let t = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(landed, t);
    assert!(g.battlefield.contains(&t));
    t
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
use ironsmith::{Ability, ChooseSpec, ColorSet, ManaSymbol, StaticAbility, TriggerEvent};
fn face(c: &Case, g: &GameState, id: ObjectId, back: bool) {
    assert_eq!(
        g.current_name(id).as_deref(),
        Some(c.faces[back as usize].card.name.as_str())
    );
}
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test land")
        .card_types(vec![Land])
        .build()
}
fn bend(g: &mut GameState, key: usize, mana: bool) {
    match key {
        4475 => {
            let x = creature(g, "Breeze", 2, 2);
            cast(
                g,
                &named("airbending-lesson", "Airbending Lesson"),
                vec![Target::Object(x)],
            );
            assert!(!g.battlefield.contains(&x));
        }
        4476 => {
            let x = g.create_object_from_definition(&land(), A, BF);
            cast(
                g,
                &named("earthbending-lesson", "Earthbending Lesson"),
                vec![Target::Object(x)],
            );
            assert!(g.current_has_card_type(x, Creature));
            assert_eq!(g.counter_count(x, Plus), if mana { 4 } else { 0 });
        }
        4478 => {
            let x = g.create_object_from_definition(
                &named("ruthless-waterbender", "Ruthless Waterbender"),
                A,
                BF,
            );
            let old = g.current_power(x).unwrap();
            if mana {
                fund(g, "2");
            } else {
                creature(g, "Helper", 1, 2);
            }
            let a = activation(g, A, x).unwrap();
            act(g, A, a, &mut Pay::default()).unwrap();
            // Aang's trigger is above the waterbend activation and
            // resolves before the original +1/+1 effect.
            if g.stack.len() > 1 {
                assert_eq!(g.stack.len(), 2);
                let before = g.player(A).unwrap().hand.len();
                resolve(g, true);
                assert_eq!(g.player(A).unwrap().hand.len(), before + 1);
            }
            resolve(g, true);
            assert_eq!(g.current_power(x), Some(old + 1));
            assert_eq!(
                g.battlefield.iter().filter(|&&t| g.is_tapped(t)).count(),
                if mana { 0 } else { 2 }
            );
        }
        _ => unreachable!(),
    }
}
fn aang(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        supply(&mut g, A, 12);
        if c.id == 4480 {
            bend(&mut g, 4475, true);
            bend(&mut g, 4476, true);
            if yes {
                bend(&mut g, 4478, true);
            }
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 4476 && !yes {
            g.create_object_from_definition(&named("solemnity", "Solemnity"), A, BF);
        }
        if matches!(c.id, 4477 | 4480) {
            combat(&mut g, s, B);
            let q = pending(&mut g, s);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, q);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 0);
            if !yes && c.id == 4477 {
                g.stack.pop().unwrap();
                trigger(&mut g, s, 0);
                continue;
            }
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 2);
        } else if c.id == 4475 && !yes {
            let x = g.create_token_object_from_definition(&body(), A, BF);
            cast(
                &mut g,
                &named("airbending-lesson", "Airbending Lesson"),
                vec![Target::Object(x)],
            );
            assert!(!g.battlefield.contains(&x));
        } else {
            bend(&mut g, c.id, yes);
        }
        let n = g.player(A).unwrap().hand.len();
        assert!(g.stack.is_empty());
        face(c, &g, s, false);
        if c.id == 4478 {
            assert_eq!(n, 1);
            assert!(pending(&mut g, s).entries.is_empty());
            continue;
        }
        trigger(&mut g, s, 1);
        assert_eq!(g.player(A).unwrap().hand.len(), n + 1);
        face(c, &g, s, c.id == 4480 && yes);
    }
}
fn unagi(c: &Case) {
    for n in [1, 2, 3] {
        let (mut g, s) = setup(c);
        supply(&mut g, A, 4);
        supply(&mut g, B, 4);
        let x = g.create_object_from_definition(&body(), B, BF);
        pop(
            &mut g,
            StackEntry::ability(x, B, vec![Effect::draw(n), Effect::gain_life(1)]),
        );
        assert_eq!(g.player(B).unwrap().hand.len(), n as usize);
        assert_eq!(g.player(B).unwrap().life, 21);
        assert!(g.player(A).unwrap().hand.is_empty());
        trigger(&mut g, s, usize::from(n >= 2));
        assert_eq!(g.player(A).unwrap().hand.len(), if n >= 2 { 2 } else { 0 });
    }
}
fn chandra(c: &Case) {
    for n in [1, 2, 3] {
        for player in [true, false] {
            let (mut g, s) = setup(c);
            let k = g.object(s).unwrap().stable_id;
            let victim = creature(&mut g, "Witness", 3, 6);
            let target = if player {
                ChooseSpec::SpecificPlayer(B)
            } else {
                ChooseSpec::SpecificObject(victim)
            };
            pop(
                &mut g,
                StackEntry::ability(s, A, vec![Effect::deal_damage(n, target)]),
            );
            trigger(&mut g, s, 0);
            face(c, &g, s, false);
            assert!(!g.is_tapped(s));
            g.remove_summoning_sickness(s);
            let e = ability(&g, s, false, false).with_targets(vec![Target::Player(B)]);
            g.tap(s);
            pop(&mut g, e);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(x != s, n >= 2);
            face(c, &g, x, n >= 2);
            assert_eq!(g.player(B).unwrap().life, 19 - if player { n } else { 0 });
            assert_eq!(
                g.counter_count(x, CounterType::Loyalty),
                if n >= 2 { 4 } else { 0 }
            );
        }
    }
}
fn emblem(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let third = PlayerId(2);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let s = g.create_object_from_definition(&c.faces[1], A, BF);
    g.add_counters(s, CounterType::Loyalty, 8).unwrap();
    if c.id == 10812 {
        g.create_object_from_definition(&named("the-wanderer", "The Wanderer"), B, BF);
    }
    let e = ability(&g, s, false, true);
    pop(&mut g, e);
    for p in [B, third] {
        let prevented = p == B && c.id == 10812;
        assert_eq!(g.player(p).unwrap().life, if prevented { 20 } else { 14 });
        let es: Vec<_> = g
            .command_zone
            .iter()
            .copied()
            .filter(|&x| g.object(x).unwrap().owner == p)
            .collect();
        assert_eq!(es.len(), !prevented as usize);
        for e in es {
            assert_eq!(g.current_colors(e), Some(ColorSet::COLORLESS));
        }
    }
    if c.id == 10809 {
        g.leave_game(A).unwrap();
        assert_eq!(g.command_zone.len(), 2);
    }
    let q = part(&mut g, third, Step::Upkeep);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    assert_eq!(g.player(third).unwrap().life, 11);
}
fn grist(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let k = g.object(s).unwrap().stable_id;
        fund(&mut g, "g");
        let dead = g.create_object_from_definition(&body(), A, Zone::Graveyard);
        leave(&mut g, dead, BF);
        let q = pending(&mut g, s);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if gone {
            leave(&mut g, s, Zone::Graveyard);
        }
        resolve(&mut g, true);
        let x = g.find_object_by_stable_id(k).unwrap();
        assert_ne!(s, x);
        if gone {
            assert_eq!(g.object(x).unwrap().zone, Zone::Graveyard);
            continue;
        }
        face(c, &g, x, true);
        assert_eq!(g.counter_count(x, CounterType::Loyalty), 3);
        if c.id == 28927 {
            assert!(activation(&g, A, x).is_some());
            g.push_to_stack(StackEntry::ability(x, A, vec![Effect::gain_life(1)]));
            assert!(activation(&g, A, x).is_none());
            resolve(&mut g, true);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            assert!(activation(&g, A, x).is_none());
        }
    }
}
fn insects(c: &Case) {
    let (mut g, s) = setup(c);
    assert!(g.transform_permanent(s).unwrap());
    g.add_counters(s, CounterType::Loyalty, 7).unwrap();
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Elf])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White]))
        .power_toughness(PowerToughness::fixed(5, 5))
        .with_ability(Ability::static_ability(StaticAbility::flying()))
        .build();
    let x = g.create_object_from_definition(&d, A, BF);
    g.add_counters(x, Plus, 4).unwrap();
    leave(&mut g, x, Zone::Graveyard);
    let y = g.create_object_from_definition(
        &named("elvish-visionary", "Elvish Visionary"),
        A,
        Zone::Graveyard,
    );
    supply(&mut g, A, 2);
    let e = ability(&g, s, false, true);
    pop(&mut g, e);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    assert!(g.player(A).unwrap().graveyard.contains(&y));
    assert_eq!(g.battlefield.len(), 3);
    for t in g.battlefield.clone() {
        if t == s {
            continue;
        }
        assert!(g.current_has_subtype(t, Subtype::Insect));
        assert!(!g.current_has_subtype(t, Subtype::Elf));
        assert_eq!(
            g.current_colors(t),
            Some(ColorSet::BLACK.union(ColorSet::GREEN))
        );
        assert_eq!(g.current_power(t), Some(1));
        assert_eq!(g.current_toughness(t), Some(1));
        assert_eq!(g.counter_count(t, Plus), 0);
        if g.current_name(t).as_deref() == Some("Elvish Visionary") {
            trigger(&mut g, t, 1);
        } else {
            assert_eq!(g.current_name(t).as_deref(), Some("Witness"));
            assert!(g.current_has_static_ability_id(
                t,
                ironsmith::static_abilities::StaticAbilityId::Flying
            ));
            if c.id == 28926 {
                use ironsmith::{EffectContext, EffectExecutor, effects::CreateTokenCopyEffect};
                let copy = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(t))
                    .execute(&mut g, &mut EffectContext::new_default(s, A))
                    .unwrap()
                    .first_output_object()
                    .unwrap();
                assert!(g.current_has_subtype(copy, Subtype::Insect));
                assert!(!g.current_has_subtype(copy, Subtype::Elf));
                assert_eq!(
                    g.current_colors(copy),
                    Some(ColorSet::BLACK.union(ColorSet::GREEN))
                );
            }
        }
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}
fn equipment(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let t = creature(&mut g, "Carrier", 2, 4);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(t)));
        combat(&mut g, t, B);
        g.tap(t);
        assert!(!g.is_tapped(s));
        damage(&mut g, t, DamageTarget::Player(B), 3);
        let q = pending(&mut g, s);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if gone {
            leave(&mut g, t, Zone::Graveyard);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
        }
        resolve(&mut g, true);
        face(c, &g, s, true);
        assert!(!g.is_tapped(s));
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert_eq!(g.object(s).unwrap().attached_to, None);
    }
}
fn combat_flip(c: &Case) {
    let (mut g, s) = setup(c);
    let k = g.object(s).unwrap().stable_id;
    if c.id == 12865 {
        let crew = creature(&mut g, "Crew", 5, 5);
        activate(&mut g, A, s);
        assert!(g.is_tapped(crew));
        assert!(g.current_has_card_type(s, Creature));
    }
    combat(&mut g, s, B);
    g.tap(s);
    let q = pending(&mut g, s);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    if c.id == 12747 {
        let e = ability(&g, s, false, false);
        pop(&mut g, e);
        face(c, &g, s, true);
    }
    resolve(&mut g, true);
    if c.id == 12865 {
        g.turn.step = Some(Step::EndCombat);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        let x = g.find_object_by_stable_id(k).unwrap();
        assert_ne!(x, s);
        face(c, &g, x, true);
        assert!(!g.is_tapped(x));
        assert!(g.current_has_card_type(x, Land));
    } else {
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.mark_main_phase_started();
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        let pool = &g.player(A).unwrap().mana_pool;
        assert_eq!(pool.red, 1);
        assert_eq!(pool.total(), 1);
    }
}
fn seizer(c: &Case) {
    for mode in 0..4 {
        let (mut g, s) = setup(c);
        let x = g.create_object_from_definition(&body(), B, BF);
        combat(&mut g, s, B);
        damage(&mut g, s, DamageTarget::Player(B), 1);
        let q = pending(&mut g, s);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
        if mode == 1 {
            leave(&mut g, x, Zone::Exile);
        }
        let moved = if mode == 2 {
            Some(leave(&mut g, s, Zone::Hand))
        } else {
            None
        };
        resolve(&mut g, mode != 3);
        if let Some(t) = moved {
            assert!(g.player(A).unwrap().hand.contains(&t));
            assert_eq!(g.current_controller(x), Some(B));
        } else {
            face(c, &g, s, mode == 0);
            assert_eq!(
                g.object(s).unwrap().attached_to,
                (mode == 0).then_some(AttachmentTarget::Object(x))
            );
            if mode != 1 {
                assert_eq!(g.current_controller(x), Some(if mode == 0 { A } else { B }));
            }
        }
    }
}
fn skin(c: &Case) {
    let (mut g, s) = setup(c);
    let key = g.object(s).unwrap().stable_id;
    let x = g.create_object_from_definition(&body(), B, BF);
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    leave(&mut g, x, Zone::Graveyard);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    let y = g.find_object_by_stable_id(key).unwrap();
    face(c, &g, y, true);
    assert_eq!(g.current_controller(y), Some(A));
    assert!(g.battlefield.contains(&y));
}
fn bolas(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let key = g.object(s).unwrap().stable_id;
        fund(&mut g, "4ubr");
        let a = activation(&g, A, s).unwrap();
        act(&mut g, A, a, &mut Pay::default()).unwrap();
        if gone {
            leave(&mut g, s, Zone::Hand);
        }
        resolve(&mut g, true);
        let y = g.find_object_by_stable_id(key).unwrap();
        assert_ne!(s, y);
        assert_eq!(
            g.object(y).unwrap().zone,
            if gone { Zone::Hand } else { BF }
        );
        face(c, &g, y, !gone);
    }
}
fn linked(c: &Case) {
    for pay in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let t = g.create_object_from_definition(&land(), A, Zone::Library);
        let key = g.object(t).unwrap().stable_id;
        let s = if c.id == 29439 {
            let s = etb(&mut g, &c.def);
            trigger(&mut g, s, 1);
            s
        } else {
            let s = g.create_object_from_definition(&c.def, A, BF);
            g.remove_summoning_sickness(s);
            if pay {
                fund(&mut g, "4uu");
            }
            let a = activation(&g, A, s).unwrap();
            act(&mut g, A, a, &mut Pay::default()).unwrap();
            assert!(g.exile.is_empty());
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            resolve(&mut g, true);
            s
        };
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert!(g.exile.contains(&ex));
        assert!(g.player(A).unwrap().hand.is_empty());
        if c.id == 29439 && pay {
            fund(&mut g, "2urw");
            activate(&mut g, A, s);
        }
        face(c, &g, s, pay);
        g.turn.priority_player = Some(A);
        let action = LegalAction::PlayLand { land_id: ex };
        let allowed = compute_legal_actions(&g, A).unwrap().contains(&action);
        assert_eq!(allowed, pay || c.id == 29439);
        if allowed {
            act(&mut g, A, action, &mut Pay::default()).unwrap();
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
    }
}
fn clues(c: &Case) {
    let (mut g, s) = setup(c);
    let clue = CardDefinitionBuilder::new(CardId::new(), "Clue")
        .card_types(vec![Artifact])
        .subtypes(vec![Subtype::Clue])
        .build();
    for _ in 0..2 {
        let x = g.create_object_from_definition(&clue, A, BF);
        pop(
            &mut g,
            StackEntry::ability(x, A, vec![Effect::sacrifice_source()]),
        );
    }
    let q = pending(&mut g, s);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 2);
    for _ in 0..2 {
        resolve(&mut g, true);
        face(c, &g, s, true);
    }
}
fn nissa(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    for _ in 0..7 {
        g.create_object_from_definition(&land(), A, BF);
    }
    let s = etb(&mut g, &c.def);
    let k = g.object(s).unwrap().stable_id;
    trigger(&mut g, s, 1);
    face(c, &g, s, false);
    etb(&mut g, &land());
    trigger(&mut g, s, 1);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_ne!(s, x);
    face(c, &g, x, true);
}
fn study(c: &Case) {
    for yes in [false, true] {
        let (mut g, s) = setup(c);
        let mut d = body();
        if c.id == 113 {
            g.create_object_from_definition(&named("rest-in-peace", "Rest in Peace"), A, BF);
            if yes {
                d.card.card_types = vec![Instant];
            }
        } else {
            for _ in 0..if yes { 7 } else { 6 } {
                g.create_object_from_definition(&body(), A, Zone::Graveyard);
            }
        }
        g.create_object_from_definition(&d, A, Zone::Library);
        let q = part(&mut g, A, Step::Upkeep);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        if c.id == 113 {
            assert!(g.player(A).unwrap().graveyard.is_empty());
            assert_eq!(g.exile.len(), 1);
        } else {
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        face(c, &g, s, yes);
    }
}
fn olag(c: &Case) {
    let (mut g, s) = setup(c);
    g.create_object_from_definition(&body(), A, Zone::Exile);
    assert!(g.transform_permanent(s).unwrap());
    face(c, &g, s, true);
    assert_eq!(g.current_power(s), Some(4));
    assert_eq!(g.current_toughness(s), Some(4));
    assert_eq!(g.counter_count(s, Plus), 0);
}
fn procession(c: &Case) {
    let (mut g, s) = setup(c);
    let mut targets = vec![];
    for _ in 0..4 {
        let t = creature(&mut g, "Victim", 2, 2);
        targets.push(g.object(t).unwrap().stable_id);
        // Each activation remembers the transform count at announcement.
        // Constructing a bare stack program bypasses that activation step.
        let index = g.current_abilities(s).unwrap().iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_))).unwrap();
        let e = ability(&g, s, false, false)
            .with_ability_index(index)
            .with_source_snapshot(ironsmith::UnifiedObjectSnapshot::from_object(g.object(s).unwrap(), &g))
            .with_targets(vec![Target::Object(t)]);
        g.push_to_stack(e);
    }
    for n in 1..=4 {
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), n);
        assert_eq!(
            g.get_exiled_with_source_links(s).len(),
            n,
            "exiled through activation {n}"
        );
        assert_eq!(
            g.current_name(s).as_deref(),
            Some(c.faces[usize::from(n >= 3)].card.name.as_str()),
            "after activation {n}"
        );
    }
    for _ in 0..4 {
        let e = ability(&g, s, false, true);
        pop(&mut g, e);
    }
    for k in targets {
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(k).unwrap())
        );
    }
}
fn ballista(c: &Case) {
    for day in [true, false] {
        let (mut g, s) = setup(c);
        g.set_daytime(day);
        face(c, &g, s, !day);
        let x = creature(&mut g, "Attacker", 1, 1);
        let y = g.create_object_from_definition(&body(), B, BF);
        let can =
            |g: &GameState| ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g);
        assert!(can(&g));
        let e = ability(&g, s, false, false).with_targets(vec![Target::Object(y)]);
        g.push_to_stack(e);
        if day {
            g.set_daytime(false);
        }
        resolve(&mut g, true);
        if !day {
            g.set_daytime(true);
        }
        face(c, &g, s, day);
        assert_eq!(can(&g), day);
    }
}
fn leech(c: &Case) {
    let (mut g, s) = setup(c);
    g.set_daytime(true);
    assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
    g.set_daytime(false);
    face(c, &g, s, true);
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(g.object(s).unwrap().attached_to.is_none());
}
fn discount(c: &Case) {
    let (mut g, s) = setup(c);
    let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_generic(4))
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Hand);
    g.create_object_from_definition(
        &named("sphere-of-resistance", "Sphere of Resistance"),
        B,
        BF,
    );
    for back in [false, true] {
        if back {
            assert!(g.transform_permanent(s).unwrap());
        }
        let o = g.object(x).unwrap();
        let cost = o.mana_cost_owned().unwrap();
        assert_eq!(cost.mana_value(), 4);
        let effective = ironsmith::decision::calculate_effective_mana_cost(&g, A, o, &cost);
        assert_eq!(effective.mana_value(), if back { 0 } else { 5 });
    }
}
fn night(c: &Case) {
    for hex in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        g.set_daytime(false);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let k = g.object(s).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(B)]));
        if hex {
            g.create_object_from_definition(
                &named("leyline-of-sanctity", "Leyline of Sanctity"),
                B,
                BF,
            );
        }
        resolve(&mut g, true);
        let x = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(
            g.object(x).unwrap().zone,
            if hex { Zone::Graveyard } else { BF }
        );
        face(c, &g, x, !hex);
        assert!(g.object(x).unwrap().attached_to.is_none());
    }
}
fn incubate(c: &Case) {
    for prior in [false, true] {
        let mut g = game();
        if c.id == 64097 {
            if prior {
                creature(&mut g, "Victim", 2, 2);
            }
            cast(&mut g, &c.def, vec![]);
            assert_eq!(g.battlefield.len(), 1);
            let t = g.battlefield[0];
            assert!(g.current_has_subtype(t, Subtype::Incubator));
            assert_eq!(g.counter_count(t, Plus), u32::from(prior));
            fund(&mut g, "2");
            activate(&mut g, A, t);
            assert!(g.current_has_card_type(t, Creature));
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(g.battlefield.contains(&t), prior);
        } else {
            if prior {
                let x = g.new_object_id();
                pop(
                    &mut g,
                    StackEntry::ability(x, A, vec![Effect::incubate(4, 1)]),
                );
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            pop(
                &mut g,
                StackEntry::new(s, A).with_chosen_modes(Some(vec![1])),
            );
            assert_eq!(g.battlefield.len(), 1 + usize::from(prior));
            let creatures: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| g.current_has_card_type(x, Creature))
                .collect();
            assert_eq!(creatures.len(), 1);
            assert_eq!(
                g.counter_count(creatures[0], Plus),
                if prior { 4 } else { 2 }
            );
        }
    }
}
fn mana_tap(c: &Case) {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentFailure, ManaPaymentRequest, plan_first_mana_payment},
        special_actions::perform_activate_mana_ability,
    };
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, B, BF);
    let cost = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Static(s) => s
                .ward_cost()?
                .mana_cost()
                .filter(|m| m.has_waterbend_obligation()),
            _ => None,
        })
        .expect("waterbend ward");
    let r = ManaPaymentRequest::new(A, s, PaymentReason::Effect, cost.clone());
    let helper = CardDefinitionBuilder::new(CardId::new(), "Engine")
        .card_types(vec![Artifact])
        .taps_for(ManaSymbol::Colorless)
        .build();
    let x = g.create_object_from_definition(&helper, A, BF);
    fund(&mut g, "2");
    perform_activate_mana_ability(&mut g, A, x, 0, &mut First).unwrap();
    assert!(g.is_tapped(x));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
    assert!(matches!(
        plan_first_mana_payment(&g, &r),
        Err(ManaPaymentFailure::NoLegalPlan)
    ));
    g.untap(x);
    assert!(plan_first_mana_payment(&g, &r).is_ok());
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "aang" => aang(c),
        "discount" => discount(c),
        "waterbend" => super::convoke::run(c),
        "waterbend_limit" => super::convoke::run(c),
        "mana_tap" => mana_tap(c),
        "waterbend_fresh" => super::convoke::run(c),
        "unagi" => unagi(c),
        "chandra" => chandra(c),
        "emblem" => emblem(c),
        "grist" => grist(c),
        "insects" => insects(c),
        "equipment" => equipment(c),
        "combat_flip" => combat_flip(c),
        "seizer" => seizer(c),
        "skin" => skin(c),
        "bolas" => bolas(c),
        "linked" => linked(c),
        "clues" => clues(c),
        "nissa" => nissa(c),
        "study" => study(c),
        "olag" => olag(c),
        "procession" => procession(c),
        "ballista" => ballista(c),
        "leech" => leech(c),
        "night" => night(c),
        "incubate" => incubate(c),
        _ => unreachable!(),
    }
}
