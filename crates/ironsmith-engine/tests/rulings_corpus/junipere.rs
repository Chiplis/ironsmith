//! Fifth Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    resolution::ResolutionProgram as Program,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const ST: Zone = Zone::Stack;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(n: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(2).build(), p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn invalid(g: &GameState) -> bool {
    validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn program(g: &GameState, s: ObjectId, i: usize) -> (StackEntry, Program) {
    let o = g.object(s).unwrap();
    if o.zone == ST {
        return (
            StackEntry::new(s, A),
            o.spell_effect.as_deref().unwrap().clone(),
        );
    }
    let mut choices = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Triggered(t) => Some((j, t.effects.clone())),
            AbilityKind::Activated(t) => Some((j, t.effects.clone())),
            _ => None,
        });
    let (j, p) = if i == usize::MAX {
        choices.last()
    } else {
        choices.nth(i)
    }
    .expect("ability");
    (
        StackEntry::ability(s, A, p.clone())
            .with_source_info(o.stable_id, o.name.to_string())
            .with_ability_index(j),
        p,
    )
}
fn announce(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    refresh(g);
    let (mut e, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    for t in &ts {
        assert!(
            r.iter().any(|q| q.legal_targets.contains(t)),
            "missing legal target {t:?}"
        );
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    assert!(!invalid(g), "legal initially");
}
use ironsmith::{
    LegalAction, compute_legal_actions,
    decisions::context::{NumberContext, SelectObjectsContext},
    game_loop::execute_combat_damage_step,
};
struct Choice {
    ts: Vec<Target>,
    yes: bool,
    x: u32,
}
impl DecisionMaker for Choice {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.ts.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(if self.yes {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|o| o.id)
            .collect()
    }
}
fn pop_as(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Choice {
            ts: vec![],
            yes,
            x: 4,
        },
    )
    .unwrap()
    .expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    pop_as(g, true)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn damage(g: &mut GameState, s: ObjectId, attacker: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(B),
    });
    execute_combat_damage_step(g, &t, false);
    let mut q = pending(g, s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: vec![],
            yes: true,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1).build(), p, Zone::Library);
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectKind, Supertype,
    decision::BlockerDeclaration,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers,
    },
};
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    for x in g.battlefield.clone() {
        g.remove_summoning_sickness(x);
    }
    refresh(g);
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, ts: Vec<Target>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts,
            yes: true,
            x: 2,
        },
    )
    .unwrap();
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn activations(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn effect(g: &mut GameState, id: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    pop(g);
}
use Zone::{Hand as H, Library as L};
use ironsmith::{
    Ability, ColorSet, continuous::PtSublayer, decisions::context::SelectOptionsContext,
    events::SpellCastEvent, object::AttachmentTarget, triggers::TriggerEvent,
};
const C: PlayerId = PlayerId(2);
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn = game().turn;
    g
}
fn move_to(g: &mut GameState, x: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(x, z).unwrap()
}
fn arrive(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, H);
    move_to(g, x, BF)
}
fn trigger(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let q = pending(g, s);
    stack(g, q, s, 1, ts)
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn cast(g: &mut GameState, x: ObjectId) {
    let a = offer(g, x).unwrap();
    act(g, A, a, &mut First).unwrap()
}
fn phase(g: &mut GameState, p: Phase, t: Step) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn all(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId) {
    effect(g, s, A, Effect::deal_damage(1, Obj(x)))
}
fn typ(t: CardType) -> CardDefinition {
    body(1).card_types(vec![t]).build()
}
use ChooseSpec::SpecificObject as Obj;
use ironsmith::ManaSymbol;
fn pref(ts: Vec<Target>) -> Choice {
    Choice {
        yes: true,
        x: 1,
        ts,
    }
}
fn caster(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, ST);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(x, p, H, g),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
    x
}
fn sub(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(2).subtypes(vec![t]).build(), p, BF)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn single(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    announce(g, s, i, ts);
    pop(g)
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("unstable state")
}
fn front(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, ST)
}
fn finish(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    refresh(g)
}
fn key(g: &GameState, x: ObjectId) -> ironsmith::ids::StableId {
    g.object(x).unwrap().stable_id
}
fn returned(g: &GameState, k: ironsmith::ids::StableId) -> ObjectId {
    g.find_object_by_stable_id(k).unwrap()
}
fn endstep(g: &mut GameState) {
    let mut q = phase(g, Phase::Ending, Step::End);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap()
}
fn early(c: &Case) {
    let mut g = game();
    match c.id {
        37858 => {
            let x = unit(&mut g, A);
            let y = g.create_object_from_definition(&body(8).build(), B, BF);
            stock(&mut g, A, 1);
            let s = front(&mut g, c);
            single(&mut g, s, 0, vec![O(x)]);
            assert_eq!(g.players[0].hand.len(), 1);
            hit(&mut g, x, y);
            sba(&mut g);
            assert_eq!(g.players[1].graveyard.len(), 1)
        }
        37864 | 37865 => {
            let s = put(&mut g, c);
            g.add_counters(s, CounterType::Named("ingenuity".into()), 2)
                .unwrap();
            let x = g.create_object_from_definition(&typ(Artifact), A, H);
            assert!(offer(&g, x).is_none());
            announce(&mut g, s, 1, vec![]);
            let take = c.id == 37864;
            pop_as(&mut g, take);
            assert_eq!(g.stack.len(), usize::from(take));
            assert_eq!(g.players[0].hand.contains(&x), !take);
            if !take {
                assert!(offer(&g, x).is_none())
            } else {
                pop(&mut g);
                assert_eq!(g.battlefield.len(), 2)
            }
        }
        37873..=37875 => {
            let x = unit(&mut g, A);
            let k = key(&g, x);
            let s = front(&mut g, c);
            let a = g.create_object_from_definition(&named("pacifism", "Pacifism"), B, BF);
            let e = g.create_object_from_definition(&named("bonesplitter", "Bonesplitter"), A, BF);
            attach(&mut g, a, x);
            attach(&mut g, e, x);
            g.add_counters(x, PLUS, 2).unwrap();
            let w = named("soul-warden", "Soul Warden");
            let wa = g.create_object_from_definition(&w, A, BF);
            let wb = g.create_object_from_definition(&w, B, BF);
            let wy = g.create_object_from_definition(
                &named("wyll-blade-of-frontiers", "Wyll, Blade of Frontiers"),
                A,
                BF,
            );
            g.force_next_die_roll(19);
            g.force_next_die_roll(1);
            single(&mut g, s, 0, vec![]);
            assert!(g.stack.is_empty());
            assert_eq!(g.exile.len(), 3);
            assert!(g.battlefield.contains(&wb));
            if c.id == 37873 {
                all(&mut g);
                assert_eq!(g.stack.len(), 5);
                let order: Vec<_> = g.stack.iter().map(|e| e.controller).collect();
                assert_eq!(order, [A, A, B, B, B]);
                pop(&mut g);
                assert_eq!(g.players[1].life, 21);
                assert_eq!(g.players[0].life, 20)
            } else if c.id == 37874 {
                sba(&mut g);
                assert!(!g.battlefield.contains(&a));
                assert!(g.battlefield.contains(&e));
                assert!(g.object(e).unwrap().attached_to.is_none());
                assert_eq!(g.counter_count(returned(&g, k), PLUS), 0)
            } else {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(!q.entries.iter().any(|v| v.source == wy || v.source == wa));
                assert_eq!(q.entries.iter().filter(|v| v.source == wb).count(), 3)
            }
        }
        37889 => {
            let s = put(&mut g, c);
            for z in [L, GY] {
                let x = g.create_object_from_definition(&body(2).build(), A, z);
                effect(
                    &mut g,
                    s,
                    B,
                    Effect::move_to_zone(Obj(x), Zone::Exile, false),
                );
                trigger(&mut g, s, vec![]);
                pop(&mut g)
            }
            assert_eq!(g.counter_count(s, PLUS), 2)
        }
        37904 | 37905 => {
            let x = unit(&mut g, A);
            let y = unit(&mut g, B);
            let k = key(&g, x);
            let l = key(&g, y);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![O(x), O(y)]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 2);
            let z = unit(&mut g, A);
            if c.id == 37905 {
                super::prepare::copy_as(&mut g, s, z)
            }
            effect(&mut g, z, A, Effect::move_to_zone(Obj(s), GY, false));
            all(&mut g);
            for _ in 0..3 {
                if !g.stack.is_empty() {
                    pop(&mut g);
                    all(&mut g)
                }
            }
            assert!(g.exile.is_empty());
            assert_eq!(g.counter_count(returned(&g, k), PLUS), 2);
            assert_eq!(g.counter_count(returned(&g, l), PLUS), 0);
            assert_eq!(g.counter_count(z, PLUS), 0)
        }
        37911 => {
            for n in [0, 1] {
                let mut g = game();
                for _ in 0..n {
                    g.create_object_from_definition(&named("swamp", "Swamp"), A, BF);
                }
                let x = g.create_object_from_definition(&c.def, A, H);
                let k = key(&g, x);
                let f = unit(&mut g, A);
                effect(
                    &mut g,
                    f,
                    A,
                    Effect::put_onto_battlefield(Obj(x), false, ironsmith::PlayerFilter::You),
                );
                assert_eq!(g.battlefield.contains(&returned(&g, k)), n == 1);
                assert_eq!(g.players[0].graveyard.len(), 1)
            }
        }
        37913 => {
            let xs = [unit(&mut g, A), unit(&mut g, A)];
            let keys = xs.map(|x| key(&g, x));
            for x in xs {
                g.add_counters(x, PLUS, 1).unwrap();
                change(&mut g, x, Modification::AddAbility(StaticAbility::flying()))
            }
            attack(&mut g, &xs.map(|x| (x, At::Player(B))));
            let s = g.create_object_from_definition(&c.faces[1], A, ST);
            single(&mut g, s, 0, xs.map(O).to_vec());
            for (x, k) in xs.into_iter().zip(keys) {
                let y = returned(&g, k);
                assert_ne!(x, y);
                assert!(g.battlefield.contains(&y));
                assert!(!g.object_has_ability(y, &StaticAbility::flying()));
                assert_eq!(g.counter_count(y, PLUS), 0);
                assert!(
                    ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), y)
                        .is_none()
                )
            }
        }
        37945 => {
            let mut g = three();
            let s = put(&mut g, c);
            unit(&mut g, A);
            fund(&mut g, "1");
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.players[0].life, 21);
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().life, 19)
            }
        }
        37954..=37956 => {
            let s = put(&mut g, c);
            let d = if c.id == 37954 {
                g.create_object_from_definition(&named("swamp", "Swamp"), B, BF);
                named("lake-of-the-dead", "Lake of the Dead")
            } else {
                named("forest", "Forest")
            };
            let x = g.create_object_from_definition(&d, B, H);
            let k = key(&g, x);
            struct Choose(Vec<PlayerId>);
            impl DecisionMaker for Choose {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.options.iter().filter(|o| o.legal).count() >= 2 {
                        self.0.push(c.player)
                    }
                    First.decide_options(g, c)
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    First.decide_objects(g, c)
                }
            }
            let mut dm = Choose(vec![]);
            g.push_to_stack(StackEntry::ability(
                s,
                B,
                vec![Effect::put_onto_battlefield(
                    Obj(x),
                    false,
                    ironsmith::PlayerFilter::You,
                )],
            ));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            if c.id == 37954 {
                assert!(dm.0.contains(&B));
                assert_eq!(g.players[1].graveyard.len(), 2)
            }
            assert_eq!(g.object(returned(&g, k)).unwrap().zone, GY);
            assert_eq!(g.players[1].mana_pool.total(), 0)
        }
        37962 => {
            let s = put(&mut g, c);
            for _ in 0..2 {
                g.create_object_from_definition(&typ(Land), A, H);
            }
            effect(&mut g, s, A, Effect::discard(1));
            all(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.players[1].life, 20);
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut pref(vec![P(B)])).unwrap();
            pop(&mut g);
            assert_eq!(g.players[1].life, 18)
        }
        37983 | 38043 | 38044 => {
            let s = front(&mut g, c);
            let zero = c.id == 37983;
            if zero {
                g.create_object_from_definition(&named("mountain", "Mountain"), A, BF);
            } else {
                unit(&mut g, A);
            }
            announce(&mut g, s, 0, vec![P(B)]);
            assert_eq!(g.battlefield.len(), 1);
            if !zero {
                unit(&mut g, A);
                unit(&mut g, A);
            }
            pop_as(&mut g, !zero);
            assert_eq!(g.players[1].life, if zero { 20 } else { 17 });
            assert_eq!(g.battlefield.len(), usize::from(zero))
        }
        37988 => {
            let x = g.create_object_from_definition(&body(6).build(), B, BF);
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "3rw");
            let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==s)).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Choice {
                    ts: vec![O(x)],
                    yes: true,
                    x: 3,
                },
            )
            .unwrap();
            assert_eq!(g.stack[0].x_value, Some(3));
            pop(&mut g);
            assert_eq!(g.damage_on(x), 3);
            assert_eq!(g.players[0].life, 23)
        }
        37993 => {
            let s = put(&mut g, c);
            fund(&mut g, "u");
            assert_eq!(activations(&g, s).len(), 1);
            change(&mut g, s, Modification::ChangeController(B));
            assert!(activations(&g, s).is_empty());
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
            let a = compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        38000 => {
            for wait in [false, true] {
                let mut g = three();
                let s = arrive(&mut g, c);
                trigger(&mut g, s, vec![P(C)]);
                if wait {
                    pop(&mut g)
                }
                move_to(&mut g, s, GY);
                all(&mut g);
                pop(&mut g);
                assert_eq!(g.players[2].life, if wait { 20 } else { 26 });
                assert_eq!(g.players[0].life, 20);
                assert_eq!(g.players[1].life, 20);
                if !wait {
                    pop(&mut g);
                    assert_eq!(g.players[2].life, 20)
                }
            }
        }
        38026 => {
            let s = put(&mut g, c);
            g.add_counters(s, CounterType::Quest, 5).unwrap();
            let i = g.create_object_from_definition(
                &body(2)
                    .card_types(vec![Instant, CardType::Kindred])
                    .subtypes(vec![Subtype::Dragon])
                    .build(),
                A,
                L,
            );
            let t = g.create_object_from_definition(
                &body(6).subtypes(vec![Subtype::Dragon]).build(),
                A,
                H,
            );
            let k = key(&g, t);
            let x = g.create_object_from_definition(&named("mountain", "Mountain"), A, H);
            move_to(&mut g, x, BF);
            trigger(&mut g, s, vec![]);
            finish(&mut g);
            assert!(g.battlefield.contains(&returned(&g, k)));
            assert!(g.players[0].library.contains(&i));
            assert!(!g.battlefield.contains(&s))
        }
        38040 => {
            let x = g.create_object_from_definition(
                &body(3).protection_from(ColorSet::BLACK).build(),
                A,
                GY,
            );
            let k = key(&g, x);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            finish(&mut g);
            sba(&mut g);
            all(&mut g);
            if !g.stack.is_empty() {
                pop(&mut g)
            }
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&returned(&g, k)));
            assert_eq!(g.players[0].graveyard.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        38049 => {
            for held in [false, true] {
                let mut g = game();
                stock(&mut g, A, 4);
                if held {
                    g.create_object_from_definition(&body(2).build(), A, H);
                }
                let s = front(&mut g, c);
                announce(&mut g, s, 0, vec![]);
                pop_as(&mut g, false);
                assert!(g.players[0].hand.is_empty());
                assert_eq!(g.players[0].library.len(), 4 + usize::from(held));
                g.next_turn();
                let mut q = step(&mut g, B, Step::Upkeep);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), usize::from(held));
                if held {
                    pop(&mut g)
                }
                assert_eq!(g.players[0].hand.len(), if held { 2 } else { 0 })
            }
        }
        38058 => {
            let s = put(&mut g, c);
            let t = unit(&mut g, A);
            effect(&mut g, s, A, Effect::gain_life(3));
            let q = phase(&mut g, Phase::Ending, Step::End);
            stack(&mut g, q, s, 1, vec![]);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].targets.is_empty());
            pop(&mut g);
            assert_eq!(g.counter_count(t, PLUS), 0)
        }
        38070 | 38071 => {
            let d = named("mind-spring", "Mind Spring");
            fund(&mut g, "2uuuu");
            if c.id == 38070 {
                let x = g.create_object_from_definition(&d, A, H);
                let a = offer(&g, x).unwrap();
                act(
                    &mut g,
                    A,
                    a,
                    &mut Choice {
                        x: 0,
                        yes: true,
                        ts: vec![],
                    },
                )
                .unwrap();
                pop(&mut g)
            }
            let s = put(&mut g, c);
            g.add_counters(s, CounterType::Study, 2).unwrap();
            let x = g.create_object_from_definition(&d, A, H);
            let a = offer(&g, x).unwrap();
            act(&mut g, A, a, &mut pref(vec![])).unwrap();
            assert_eq!(g.stack.len(), if c.id == 38070 { 1 } else { 2 });
            if c.id == 38071 {
                assert_eq!(g.stack.last().unwrap().object_id, s);
                let spell = g.stack[0].object_id;
                effect(&mut g, s, B, Effect::counter(Obj(spell)));
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                assert_eq!(g.counter_count(tokens(&g)[0], PLUS), 2)
            }
        }
        38075 => {
            let s = put(&mut g, c);
            let v = g.create_object_from_definition(
                &named(
                    "vial-smasher-gleeful-grenadier",
                    "Vial Smasher, Gleeful Grenadier",
                ),
                A,
                BF,
            );
            let x = g.create_object_from_definition(&body(1).build(), B, GY);
            let k = key(&g, x);
            effect(
                &mut g,
                s,
                A,
                Effect::put_onto_battlefield(Obj(x), false, ironsmith::PlayerFilter::You),
            );
            assert!(g.current_has_subtype(returned(&g, k), Subtype::Mercenary));
            trigger(&mut g, v, vec![P(B)]);
            pop(&mut g);
            assert_eq!(g.players[1].life, 19)
        }
        38077 => {
            let s = put(&mut g, c);
            stock(&mut g, B, 7);
            let q = step(&mut g, A, Step::Upkeep);
            stack(&mut g, q, s, 1, vec![P(B)]);
            for t in [Subtype::Mercenary, Subtype::Rogue, Subtype::Wizard] {
                sub(&mut g, A, t);
            }
            pop(&mut g);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(g.players[1].library.len(), 4)
        }
        38105 => {
            let k = g.create_object_from_definition(
                &named("kyoki-sanity-s-eclipse", "Kyoki, Sanity's Eclipse"),
                A,
                BF,
            );
            g.create_object_from_definition(&typ(Land), B, H);
            let x = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "r");
            let a = offer(&g, x).unwrap();
            act(&mut g, A, a, &mut pref(vec![P(B)])).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, k);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            pop(&mut g);
            assert_eq!(g.players[1].life, 17)
        }
        38106 => {
            for combat in [false, true] {
                let mut g = game();
                let t = unit(&mut g, A);
                if combat {
                    attack(&mut g, &[(t, At::Player(B))]);
                }
                let x = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "3rr");
                cast(&mut g, x);
                pop(&mut g);
                assert_eq!(g.damage_on(t), if combat { 2 } else { 0 })
            }
        }
        38112 => {
            let xs = [A, B].map(|p| g.create_object_from_definition(&body(6).build(), p, BF));
            let lands = [A, A].map(|p| g.create_object_from_definition(&typ(Land), p, BF));
            let s = front(&mut g, c);
            single(&mut g, s, 0, lands.map(O).to_vec());
            for x in xs {
                assert_eq!(g.damage_on(x), 4)
            }
            assert!(lands.iter().all(|i| !g.battlefield.contains(i)))
        }
        38119..=38121 => {
            let s = put(&mut g, c);
            let t = g.create_object_from_definition(&body(8).build(), B, BF);
            let doom = CounterType::Doom;
            g.add_counters(s, doom, if c.id == 38121 { 1 } else { 3 })
                .unwrap();
            sba(&mut g);
            all(&mut g);
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&s));
            if c.id == 38120 {
                effect(&mut g, s, A, Effect::sacrifice_source());
                all(&mut g);
                assert!(g.stack.is_empty());
                assert_eq!(g.damage_on(t), 0)
            } else {
                let q = step(&mut g, B, Step::Upkeep);
                stack(&mut g, q, s, 1, vec![]);
                if c.id == 38119 {
                    pop_as(&mut g, false);
                    all(&mut g);
                    assert!(!g.battlefield.contains(&s));
                    assert_eq!(g.stack.len(), 1);
                    pop(&mut g);
                    assert_eq!(g.damage_on(t), 6)
                } else {
                    struct Flood(bool);
                    impl DecisionMaker for Flood {
                        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                            assert_eq!(c.player, B);
                            self.0 && c.can_accept
                        }
                        fn decide_options(
                            &mut self,
                            g: &GameState,
                            c: &SelectOptionsContext,
                        ) -> Vec<usize> {
                            assert_eq!(c.player, B);
                            First.decide_options(g, c)
                        }
                    }
                    let mut h = g.clone();
                    resolve_stack_entry_with(&mut h, &mut Flood(false))
                        .unwrap()
                        .expect_complete();
                    assert_eq!(h.counter_count(s, doom), 1);
                    resolve_stack_entry_with(&mut g, &mut Flood(true))
                        .unwrap()
                        .expect_complete();
                    assert_ne!(g.counter_count(s, doom), 1)
                }
            }
        }
        38123 | 38125 => {
            let t = if c.id == 38123 {
                put(&mut g, c)
            } else {
                let x = front(&mut g, c);
                let k = key(&g, x);
                g.push_to_stack(StackEntry::new(x, A));
                finish(&mut g);
                returned(&g, k)
            };
            let mut legal = 0;
            for n in [1, 2] {
                let d = body(1).mana_cost(ManaCost::from_generic(n)).build();
                let s = g.create_object_from_definition(&d, B, BF);
                hit(&mut g, s, t);
                let allowed = ironsmith::game_loop::compute_legal_targets(
                    &g,
                    &ChooseSpec::target_creature(),
                    B,
                    Some(s),
                );
                if allowed.contains(&O(t)) {
                    legal += 1
                }
            }
            let expected = if c.id == 38123 { 2 } else { 1 };
            assert_eq!(legal, expected);
            assert_eq!(g.damage_on(t), expected)
        }
        38131 => {
            let s = put(&mut g, c);
            let n = g.calculated_power(s).unwrap();
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            assert_eq!(g.calculated_power(s), Some(n + 1))
        }
        38136 => {
            for i in 0..2 {
                let mut g = game();
                let s = put(&mut g, c);
                let t = unit(&mut g, B);
                let w = sub(&mut g, A, Subtype::Wizard);
                attach(&mut g, s, w);
                g.remove_summoning_sickness(w);
                let a = activations(&g, w);
                assert_eq!(a.len(), 2);
                act(&mut g, A, a[i].clone(), &mut pref(vec![O(t)])).unwrap();
                pop(&mut g);
                assert_eq!(g.damage_on(t), 1 + i as u32)
            }
        }
        38141 | 38142 => {
            let x = g.create_token_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Small")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build(),
                B,
                BF,
            );
            let y = g.create_token_object_from_definition(
                &body(6).mana_cost(ManaCost::from_generic(6)).build(),
                B,
                BF,
            );
            let t = unit(&mut g, A);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert!(!g.can_activate_abilities_of(x));
            assert!(g.can_activate_abilities_of(y));
            change(&mut g, x, Modification::ChangeController(A));
            change(&mut g, t, Modification::ChangeController(B));
            assert!(!g.can_activate_abilities_of(x));
            assert!(g.can_activate_abilities_of(t))
        }
        _ => unreachable!(),
    }
}
fn variable(g: &mut GameState, s: ObjectId, i: usize, t: ObjectId, n: u32) {
    let (mut e, p) = program(g, s, i);
    e.x_value = Some(n);
    g.object_mut(s).unwrap().x_value = Some(n);
    e.targets = vec![O(t)];
    let r = reqs(g, &p, A, Some(s), None);
    e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    pop(g)
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        38188 | 38189 => {
            let s = put(&mut g, c);
            let t = g.create_object_from_definition(
                &named("basking-rootwalla", "Basking Rootwalla"),
                A,
                BF,
            );
            g.add_counters(t, PLUS, 3).unwrap();
            change(&mut g, t, Modification::AddAbility(StaticAbility::flying()));
            let x = move_to(&mut g, t, GY);
            variable(&mut g, s, 1, x, 1);
            assert_eq!(g.current_name(s).as_deref(), Some(c.name.as_str()));
            assert_eq!(g.calculated_power(s), Some(1));
            assert!(!g.object_has_ability(s, &StaticAbility::flying()));
            assert!(g.current_has_supertype(s, Supertype::Legendary));
            if c.id == 38188 {
                fund(&mut g, "4gg");
                let a = activations(&g, s);
                assert_eq!(a.len(), 2);
                let action = a
                    .into_iter()
                    .find(|a| {
                        matches!(
                            a,
                            LegalAction::ActivateAbility {
                                ability_index: 0,
                                ..
                            }
                        )
                    })
                    .unwrap();
                act(&mut g, A, action, &mut First).unwrap();
                pop(&mut g);
                assert_eq!(g.calculated_power(s), Some(3));
                assert_eq!(activations(&g, s).len(), 1);
                let copy = activations(&g, s).remove(0);
                act(&mut g, A, copy, &mut pref(vec![O(x)])).unwrap();
                pop(&mut g);
                assert_eq!(activations(&g, s).len(), 2)
            }
        }
        38205 | 38206 => {
            let s = put(&mut g, c);
            let d = body(2)
                .with_trigger(
                    ironsmith::triggers::Trigger::this_enters_battlefield(),
                    vec![Effect::gain_life(2)],
                )
                .build();
            let t = g.create_object_from_definition(&d, A, BF);
            change(&mut g, t, Modification::AddAbility(StaticAbility::flying()));
            g.add_counters(t, PLUS, 3).unwrap();
            let x = move_to(&mut g, t, GY);
            variable(&mut g, s, 2, x, 1);
            let y = tokens(&g)[0];
            assert_eq!(g.calculated_power(y), Some(4));
            assert_eq!(g.calculated_toughness(y), Some(4));
            assert_eq!(g.current_colors(y), Some(ColorSet::BLACK));
            assert!(g.current_has_subtype(y, Subtype::Zombie));
            assert!(!g.object_has_ability(y, &StaticAbility::flying()));
            trigger(&mut g, y, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].life, 22)
        }
        38242 => {
            let s = put(&mut g, c);
            let d = body(2)
                .subtypes(vec![Subtype::Treefolk])
                .mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::X,
                    ManaSymbol::Green,
                ]))
                .build();
            let x = g.create_object_from_definition(&d, A, L);
            let k = key(&g, x);
            let q = step(&mut g, A, Step::Upkeep);
            stack(&mut g, q, s, 1, vec![]);
            finish(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, returned(&g, k));
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            assert!(g.players[0].hand.is_empty())
        }
        38273 => {
            let x = unit(&mut g, A);
            let y = unit(&mut g, B);
            change(&mut g, x, Modification::ChangeController(B));
            change(&mut g, y, Modification::ChangeController(A));
            let t = g.create_token_object_from_definition(&body(1).build(), A, BF);
            change(&mut g, t, Modification::ChangeController(B));
            let s = front(&mut g, c);
            let (_, p) = program(&g, s, 0);
            let r = reqs(&g, &p, A, Some(s), None);
            assert!(!r[0].legal_targets.contains(&O(y)));
            single(&mut g, s, 0, vec![O(x), O(t)]);
            sba(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(g.battlefield.contains(&y));
            assert!(!g.battlefield.contains(&t))
        }
        38282..=38284 => {
            let s = put(&mut g, c);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            let n = g.calculated_power(s).unwrap();
            let x = g.create_object_from_definition(&body(1).build(), A, H);
            let t = move_to(&mut g, x, BF);
            assert!(g.is_summoning_sick(t));
            assert!(!g.is_tapped(t));
            pop(&mut g);
            assert!(g.is_tapped(t));
            assert_eq!(g.calculated_power(s), Some(n + 1));
            let y = unit(&mut g, A);
            assert!(!g.is_tapped(y));
            assert!(pending(&mut g, s).entries.is_empty());
            assert!(activations(&g, s).is_empty())
        }
        38332 | 38333 => {
            let s = put(&mut g, c);
            let p = if c.id == 38332 { A } else { B };
            let x = sub(&mut g, p, Subtype::Sliver);
            let mut ds = vec![(x, At::Player(if p == A { B } else { A }))];
            g.turn.active_player = p;
            g.turn.priority_player = Some(p);
            if p == A {
                change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Wizard]));
                ds.push((s, At::Player(B)))
            }
            let q = attack(&mut g, &ds);
            stack(&mut g, q, s, usize::from(p == A), vec![]);
            if p == A {
                pop(&mut g)
            }
            assert_eq!(g.players[0].life, 20);
            assert_eq!(g.players[1].life, if p == A { 19 } else { 20 })
        }
        38342 => {
            for buff in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = unit(&mut g, B);
                g.add_counters(s, CounterType::Treasure, 2).unwrap();
                let a = activations(&g, s).remove(0);
                act(&mut g, A, a, &mut pref(vec![O(x)])).unwrap();
                assert_eq!(g.players[0].graveyard.len(), 1);
                if buff {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                assert_eq!(invalid(&g), buff);
                pop(&mut g);
                assert_eq!(g.current_controller(x), Some(if buff { B } else { A }));
                assert_eq!(g.players[0].graveyard.len(), 1)
            }
        }
        38361 => {
            let s = put(&mut g, c);
            let q = phase(&mut g, Phase::Combat, Step::BeginCombat);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            let t = tokens(&g)[0];
            assert!(g.object_has_ability(t, &StaticAbility::haste()));
            g.tap(t);
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            apply_attacker_declarations_with_dm(
                &mut g,
                &mut co,
                &mut TriggerQueue::new(),
                &[],
                &mut First,
            )
            .unwrap();
            assert!(co.attackers.is_empty())
        }
        38370 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let k = key(&g, x);
            fund(&mut g, "rw");
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.exile.len(), 2);
            g.mark_combat_phase_started();
            let mut q = phase(&mut g, Phase::Combat, Step::BeginCombat);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            let y = returned(&g, k);
            assert!(g.battlefield.contains(&y));
            assert!(g.object_has_ability(y, &StaticAbility::haste()))
        }
        38372 => {
            for n in [2, 3] {
                let mut g = game();
                for d in &c.faces {
                    g.register_linked_face_definition(d)
                }
                let s = put(&mut g, c);
                let ds =
                    [unit(&mut g, A), unit(&mut g, A), unit(&mut g, A)].map(|x| (x, At::Player(B)));
                let q = attack(&mut g, &ds[..n]);
                stack(&mut g, q, s, usize::from(n == 3), vec![]);
                if n == 2 {
                    let y = unit(&mut g, A);
                    g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
                        creature: y,
                        target: At::Player(B),
                    });
                    assert!(pending(&mut g, s).entries.is_empty())
                } else {
                    pop(&mut g)
                }
                assert_eq!(g.current_has_card_type(s, Land), n == 3)
            }
        }
        38374 => {
            let x = unit(&mut g, B);
            let y = g.create_token_object_from_definition(&body(1).build(), B, BF);
            let t = g.create_token_object_from_definition(&body(1).build(), A, BF);
            let s = front(&mut g, c);
            single(&mut g, s, 0, vec![O(x)]);
            assert_eq!(g.exile.len(), 2);
            assert!(!g.battlefield.contains(&y));
            assert!(g.battlefield.contains(&t))
        }
        38401 => {
            let s = put(&mut g, c);
            set(&mut g, s, 6);
            let x = g.create_object_from_definition(&body(5).build(), A, BF);
            let y = g.create_object_from_definition(&body(6).build(), A, BF);
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert!(!g.battlefield.contains(&s));
            pop(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            assert!(!g.object_has_ability(y, &StaticAbility::indestructible()))
        }
        38406 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(
                &body(4)
                    .card_types(vec![Artifact, Creature])
                    .with_ability(Ability::static_ability(StaticAbility::vigilance()))
                    .build(),
                A,
                BF,
            );
            g.add_counters(x, PLUS, 2).unwrap();
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::trample()),
            );
            move_to(&mut g, x, L);
            single(&mut g, s, 1, vec![]);
            let t = tokens(&g)[0];
            assert_eq!(g.calculated_power(t), Some(0));
            assert_eq!(g.calculated_toughness(t), Some(2));
            assert!(g.current_has_subtype(t, Subtype::Thopter));
            assert!(g.object_has_ability(t, &StaticAbility::vigilance()));
            assert!(g.object_has_ability(t, &StaticAbility::flying()));
            assert!(!g.object_has_ability(t, &StaticAbility::trample()))
        }
        38477 => {
            for n in [1, 2] {
                let mut g = game();
                let s = put(&mut g, c);
                for _ in 0..n {
                    unit(&mut g, A);
                }
                let q = phase(&mut g, Phase::Combat, Step::BeginCombat);
                stack(&mut g, q, s, usize::from(n == 2), vec![]);
                unit(&mut g, A);
                if n == 2 {
                    pop(&mut g)
                } else {
                    assert!(pending(&mut g, s).entries.is_empty())
                }
                assert_eq!(g.players[0].life, if n == 2 { 21 } else { 20 })
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=38044 => early(c),
        ..=38142 => middle(c),
        _ => late(c),
    }
}
