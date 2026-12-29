//! Blood Curdle through Borderland Explorer.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
use ironsmith::{ChooseSpec, Effect, decisions::context::NumberContext};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    number: u32,
    last: bool,
    limit: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // As-enter copy choices use options, not target or object prompts.
        if c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(choice) = c.options.iter().find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![choice.index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn spell_named(g: &mut GameState, n: &str, t: Vec<Target>) {
    let s = place(g, &named(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t));
    solve(g);
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        place(g, &named("Forest"), p, z);
    }
}
fn direct(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    solve(g);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn die(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn filtered(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize) {
    q.entries.retain(|t| t.source == s);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
use Target::{Object as O, Player as P};
use ironsmith::game_loop::{execute_combat_damage_step, queue_combat_damage_triggers};
fn combat(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    let mut co = CombatState::default();
    co.attackers.push(ironsmith::AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
fn kicked(g: &mut GameState, c: &Case, targets: Vec<Target>, pay: bool) {
    let id = place(g, &c.def, A, Zone::Stack);
    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
    if pay {
        paid.pay_times(0, 1);
    }
    g.object_mut(id).unwrap().optional_costs_paid = paid;
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    solve(g);
}
use ironsmith::{TurnRunner, TurnRunnerState};
fn next_priority(g: &mut GameState, r: &mut TurnRunner, until: TurnRunnerState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    for _ in 0..7 {
        if r.state().sync_name() == until.sync_name() {
            return q;
        }
        r.advance(g, &mut q).unwrap();
    }
    panic!(
        "expected {}, got {}",
        until.sync_name(),
        r.state().sync_name()
    )
}
fn early(g: &mut GameState) -> (TurnRunner, TriggerQueue) {
    let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
    let q = next_priority(g, &mut r, TurnRunnerState::CombatDamageFirstStrikePriority);
    (r, q)
}
fn normal(g: &mut GameState, r: &mut TurnRunner) -> TriggerQueue {
    next_priority(g, r, TurnRunnerState::CombatDamageRegularPriority)
}
fn strike(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = if c.id == 7256 {
            place(&mut g, &c.def, A, BF)
        } else {
            test(&mut g, A, Creature)
        };
        let y = put(&mut g, "White Knight");
        let mut co = CombatState::default();
        for z in [x, y] {
            co.attackers.push(ironsmith::AttackerInfo {
                creature: z,
                target: AttackTarget::Player(B),
            });
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat = Some(co);
        let (mut r, _) = early(&mut g);
        assert_eq!(g.player(B).unwrap().life, 18);
        if c.id == 7256 {
            fill(&mut g, A, L, 3);
            direct(&mut g, x, Effect::draw(if alt { 2 } else { 1 }));
            triggers(&mut g, x, usize::from(alt));
            if alt {
                solve(&mut g);
            }
        } else {
            kicked(&mut g, c, vec![], alt);
        }
        assert_eq!(g.object_has_ability(x, &StaticAbility::first_strike()), alt);
        let n = g.current_power(x).unwrap();
        normal(&mut g, &mut r);
        assert_eq!(g.player(B).unwrap().life, 18 - n);
    }
}
fn blood(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 7119 { three() } else { game() };
        let mut dm = Pick::default();
        match c.id {
            7058 => {
                let x = test(&mut g, A, Creature);
                let k = g.object(x).unwrap().stable_id;
                let p = place(&mut g, &named("Banisher Priest"), B, H);
                let s = g.move_object_by_effect(p, BF).unwrap();
                triggers(&mut g, s, 1);
                solve(&mut g);
                let ex = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&ex));
                if alt {
                    test(&mut g, A, Creature);
                }
                spell(&mut g, c, vec![O(s)]);
                dm.last = alt;
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(y, CounterType::Menace), 1);
            }
            7083 => {
                let s = place(&mut g, &c.def, A, GY);
                fill(&mut g, A, L, 2);
                direct(&mut g, s, Effect::surveil(1));
                triggers(&mut g, s, 1);
                assert_eq!(g.player(A).unwrap().life, 20);
                if !alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert_eq!(g.player(A).unwrap().life, if alt { 17 } else { 20 });
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            7085 => {
                let x = place(&mut g, &c.def, A, BF);
                let (mut co, _) = declare(&mut g, x);
                let b = test(&mut g, B, Creature);
                co.blocked_attackers.insert(x);
                co.blockers.insert(x, vec![b]);
                g.turn.step = Some(Step::DeclareBlockers);
                g.combat = Some(co);
                if alt {
                    ironsmith::special_actions::perform_activate_mana_ability(
                        &mut g, A, x, 0, &mut First,
                    )
                    .unwrap();
                }
                assert_eq!(g.player(A).unwrap().mana_pool.black, u64::from(alt));
                if !alt {
                    let mut r =
                        TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
                    next_priority(&mut g, &mut r, TurnRunnerState::CombatDamageRegularPriority);
                }
                sba(&mut g);
                assert_eq!(g.damage_on(b), u32::from(!alt));
                assert!(!g.battlefield.contains(&x));
            }
            7090 => {
                let s = place(&mut g, &c.def, B, BF);
                let x = put(&mut g, "Adeline, Resplendent Cathar");
                let (co, q) = declare(&mut g, x);
                g.combat = Some(co);
                assert_eq!(q.entries.iter().filter(|t| t.source == s).count(), 1);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(g.player(A).unwrap().life, 19);
                triggers(&mut g, s, 0);
            }
            7119 => {
                let s = place(&mut g, &c.def, A, BF);
                if alt {
                    g.concede_game(B).unwrap();
                } else {
                    g.player_mut(B).unwrap().life = 0;
                    sba(&mut g);
                }
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(s, PLUS), 5);
            }
            7121 => {
                let x = place(&mut g, &named("Elvish Visionary"), A, GY);
                let k = g.object(x).unwrap().stable_id;
                let y = place(
                    &mut g,
                    &named(if alt { "Grizzly Bears" } else { "Serra Angel" }),
                    A,
                    GY,
                );
                let l = g.object(y).unwrap().stable_id;
                fill(&mut g, A, L, 2);
                spell(&mut g, c, vec![]);
                resolve_stack_entry_with(&mut g, &mut Aim(x))
                    .unwrap()
                    .expect_complete();
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(l).unwrap())
                );
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                let z = g.find_object_by_stable_id(k).unwrap();
                triggers(&mut g, z, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            7138 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = g.current_power(s).unwrap();
                let x = test(&mut g, B, Creature);
                spell_named(&mut g, "Pacifism", vec![O(x)]);
                let a = *g.battlefield.last().unwrap();
                assert_eq!(g.current_controller(a), Some(A));
                if alt {
                    g.set_current_controller(a, B).unwrap();
                }
                assert_eq!(g.current_power(s), Some(n + i32::from(!alt)));
                assert_eq!(g.object_has_ability(s, &StaticAbility::lifelink()), !alt);
            }
            7196 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Artifact);
                assert!(activate_action(&g, s).is_none());
                if alt {
                    direct(
                        &mut g,
                        s,
                        Effect::sacrifice(ironsmith::ObjectFilter::artifact(), 1),
                    );
                } else {
                    die(&mut g, x);
                }
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    solve(&mut g);
                    assert_eq!(g.counter_count(s, PLUS), 1);
                }
            }
            7215 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                g.add_counters(x, PLUS, 4).unwrap();
                let n = if alt { 2 } else { 1 };
                direct(
                    &mut g,
                    s,
                    Effect::put_counters(PLUS, n, ChooseSpec::SpecificObject(s)),
                );
                triggers(&mut g, s, n as usize);
                for _ in 0..n {
                    solve(&mut g);
                }
                assert_eq!(g.counter_count(x, PLUS), 4 - n as u32);
            }
            7222 => {
                let x = test(&mut g, B, Creature);
                if alt {
                    remove(&mut g, x);
                } else {
                    die(&mut g, x);
                }
                let s = enter(&mut g, &c.def, A);
                assert_eq!(g.counter_count(s, PLUS), u32::from(!alt));
            }
            _ => unreachable!(),
        }
    }
}
fn axe(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        let s = place(&mut g, &c.def, A, BF);
        match c.id {
            7232 => {
                let x = test(&mut g, A, Creature);
                attach(&mut g, s, x);
                if alt {
                    g.set_current_controller(x, B).unwrap();
                }
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !alt);
            }
            7235 => {
                let x = test(&mut g, A, Creature);
                attach(&mut g, s, x);
                let q = combat(&mut g, x, B);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                let copy = tokens(&g)[0];
                remove(&mut g, s);
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
                g.turn.priority_player = Some(A);
                fund(&mut g, "2");
                let a = activate_action(&g, copy).unwrap();
                act(&mut g, A, a, &mut Aim(x)).unwrap();
                solve(&mut g);
                stats(&g, x, 5, 6);
                let q = combat(&mut g, x, B);
                filtered(&mut g, q, copy, 1);
                solve(&mut g);
                assert_eq!(tokens(&g).len(), 2);
            }
            7255 => {
                let z = place(&mut g, &named("Forest"), A, H);
                if alt {
                    die(&mut g, z);
                }
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                if !alt {
                    die(&mut g, z);
                }
                filtered(&mut g, q, s, usize::from(alt));
                assert_eq!(g.stack.len(), usize::from(alt));
            }
            7266 => {
                fill(&mut g, A, L, 3);
                fund(&mut g, "2ub");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.counter_count(s, CounterType::Blood), 1);
                if alt {
                    g.turn.priority_player = Some(A);
                    let a = activate_action(&g, s).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    solve(&mut g);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 19 });
            }
            7296..=7298 => {
                direct(
                    &mut g,
                    s,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B)),
                );
                let d = named("Vampire Interloper");
                if c.id == 7298 {
                    if alt {
                        direct(&mut g, s, Effect::create_tokens(d, 1));
                    } else {
                        enter(&mut g, &d, A);
                    }
                    let x = *g.battlefield.last().unwrap();
                    assert_eq!(g.counter_count(x, PLUS), 0);
                    triggers(&mut g, s, 0);
                } else {
                    let d = if c.id == 7296 {
                        put(&mut g, "Vampire Interloper");
                        named("Phantasmal Image")
                    } else if alt {
                        named("Bloodrage Vampire")
                    } else {
                        d
                    };
                    let id = place(&mut g, &d, A, H);
                    fund(&mut g, "4ub");
                    let a = offered(&g, id).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack.len(), if c.id == 7296 { 1 } else { 2 });
                    if c.id == 7296 {
                        // Copy a Vampire with no bloodthirst of its own to isolate Bloodlord's cast trigger.
                        let v = *g.battlefield.iter().find(|&&v| v != s).unwrap();
                        resolve_stack_entry_with(&mut g, &mut Aim(v))
                            .unwrap()
                            .expect_complete();
                    } else {
                        while !g.stack.is_empty() {
                            choose(&mut g, &mut dm);
                        }
                    }
                    let x = *g.battlefield.last().unwrap();
                    if c.id == 7296 {
                        assert_eq!(g.current_name(x).as_deref(), Some("Vampire Interloper"));
                    }
                    assert_eq!(
                        g.counter_count(x, PLUS),
                        if c.id == 7296 {
                            0
                        } else if alt {
                            4
                        } else {
                            3
                        }
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn blue(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            7418 | 7419 => {
                let x = test(&mut g, B, Creature);
                if alt {
                    let s = place(&mut g, &c.def, A, BF);
                    attach(&mut g, s, x);
                }
                if c.id == 7418 {
                    place(&mut g, &named("Vigor"), B, BF);
                    spell_named(&mut g, "Lightning Bolt", vec![O(x)]);
                    assert_eq!(g.damage_on(x), 0);
                    assert_eq!(g.counter_count(x, PLUS), if alt { 0 } else { 3 });
                } else {
                    let y = put(&mut g, "Sheltering Ancient");
                    at(&mut g, Step::Upkeep);
                    choose(&mut g, &mut dm);
                    assert_eq!(g.battlefield.contains(&y), !alt);
                    assert_eq!(g.counter_count(x, PLUS), u32::from(!alt));
                }
            }
            7426 => {
                let x = place(&mut g, &named("Grizzly Bears"), A, GY);
                spell(&mut g, c, vec![]);
                if alt {
                    remove(&mut g, x);
                } else {
                    place(&mut g, &named("Serra Angel"), A, GY);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 22 });
            }
            7428 | 7429 => {
                let low = place(&mut g, &named("Jace Beleren"), B, BF);
                let high = place(&mut g, &named("Serra Angel"), B, BF);
                spell(&mut g, c, vec![P(B)]);
                if alt {
                    die(&mut g, high);
                }
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&low), !alt);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(
                    g.object(g.exile[0]).unwrap().name,
                    if alt { "Jace Beleren" } else { "Serra Angel" }
                );
            }
            7430 | 7431 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, A, Creature);
                let m = CounterType::MinusOneMinusOne;
                g.add_counters(x, m, if alt { 4 } else { 1 }).unwrap();
                die(&mut g, x);
                triggers(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                solve(&mut g);
                assert_eq!(g.counter_count(y, m), 1);
            }
            7435 => {
                place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                let a = put(&mut g, "Unholy Strength");
                attach(&mut g, a, x);
                change(&mut g, a, Modification::AddCardTypes(vec![Artifact]));
                assert!(g.current_has_subtype(a, Subtype::Equipment));
                stats(&g, x, 6, 7);
                fund(&mut g, "1");
                let z = activate_action(&g, a).unwrap();
                act(&mut g, A, z, &mut Aim(y)).unwrap();
                solve(&mut g);
                stats(&g, x, 3, 6);
                stats(&g, y, 6, 7);
                if alt {
                    change(&mut g, y, Modification::SetCardTypes(vec![Artifact]));
                    sba(&mut g);
                    assert!(!g.battlefield.contains(&a));
                }
            }
            7441 | 7442 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                attach(&mut g, s, x);
                let y = place(
                    &mut g,
                    &named(if c.id == 7441 {
                        "Mind Spring"
                    } else {
                        "Bone Splinters"
                    }),
                    B,
                    GY,
                );
                test(&mut g, B, Creature);
                let (co, mut q) = declare(&mut g, x);
                g.combat = Some(co);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(y)).unwrap();
                fund(&mut g, if alt { "3" } else { "2" });
                dm.number = 5;
                choose(&mut g, &mut dm);
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    assert_eq!(g.battlefield.contains(&x), c.id == 7441);
                }
            }
            7454 => {
                let mimic = put(&mut g, "Metallic Mimic");
                g.set_chosen_subtype(mimic, Subtype::Dinosaur);
                let d = named("Raptor Hatchling");
                if alt {
                    enter(&mut g, &c.def, A);
                }
                fill(&mut g, A, L, 3);
                let x = place(&mut g, &d, A, L);
                let k = g.object(x).unwrap().stable_id;
                if !alt {
                    place(&mut g, &c.def, A, L);
                } else {
                    fill(&mut g, A, L, 1);
                }
                let spell = place(&mut g, &named("Genesis Wave"), A, Zone::Stack);
                g.object_mut(spell).unwrap().x_value = Some(5);
                g.push_to_stack(StackEntry::new(spell, A).with_x(5));
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(y, PLUS), if alt { 2 } else { 1 });
            }
            7461 => {
                let x = test(&mut g, A, Creature);
                let (co, _) = declare(&mut g, x);
                g.combat = Some(co);
                test(&mut g, A, Creature);
                test(&mut g, B, Creature);
                if alt {
                    test(&mut g, B, Creature);
                }
                spell(&mut g, c, vec![]);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 24 } else { 23 });
                combat(&mut g, x, B);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
            _ => unreachable!(),
        }
    }
}
fn bog(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            7508 => {
                let x = put(&mut g, if alt { "Grizzly Bears" } else { "Serra Angel" });
                let donor = place(&mut g, &named("Vesuvan Shapeshifter"), A, GY);
                let o = place(&mut g, &c.def, A, Zone::Stack);
                let k = g.object(o).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(o, A));
                struct CopyBoth(ObjectId, ObjectId);
                impl DecisionMaker for CopyBoth {
                    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                        if let Some(option) = c.options.iter().find(|o| o.legal && o.object_id == Some(self.0)) {
                            return vec![option.index];
                        }
                        Aim(self.1).decide_options(g, c)
                    }
                    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                        Aim(self.1).decide_objects(g, c)
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                }
                resolve_stack_entry_with(&mut g, &mut CopyBoth(donor, x)).unwrap().expect_complete();
                g.refresh_continuous_state().unwrap();
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(x), g.current_name(y));
                assert!(g.set_face_down(y));
                fund(&mut g, "1u");
                use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, can_perform};
                assert!(
                    can_perform(
                        &SpecialAction::TurnFaceUp {
                            permanent_id: y,
                            method: TurnFaceUpMethod::TurnFaceUpAbility
                        },
                        &g,
                        A,
                        &mut First
                    )
                    .is_ok()
                );
            }
            7539 => {
                fill(&mut g, B, H, 6);
                kicked(&mut g, c, vec![P(B)], alt);
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if alt { 3 } else { 2 }
                );
            }
            7549 => {
                let s = place(&mut g, &c.def, A, BF);
                test(&mut g, A, Creature);
                test(&mut g, A, Creature);
                for _ in 0..if alt { 2 } else { 1 } {
                    g.turn.priority_player = Some(A);
                    let a = activate_action(&g, s).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    solve(&mut g);
                    stats(&g, s, 4, 4);
                    assert!(g.current_has_subtype(s, Subtype::Dragon));
                }
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if alt { 2 } else { 1 }
                );
            }
            7552 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                die(&mut g, s);
                triggers(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                if !alt {
                    assert_eq!(g.damage_on(x), 2);
                }
            }
            7555 => {
                let s = place(&mut g, &c.def, A, BF);
                let k = g.object(s).unwrap().stable_id;
                if alt {
                    g.add_counters(s, CounterType::Death, 1).unwrap();
                }
                die(&mut g, s);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                triggers(&mut g, s, 1);
                solve(&mut g);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if alt { Zone::Exile } else { BF }
                );
                if !alt {
                    assert_eq!(g.counter_count(y, CounterType::Death), 1);
                }
            }
            7603 => {
                let watcher = put(&mut g, "Knowledge and Power");
                let y = creature(&mut g, "Exchange", 0, 3);
                if alt {
                    change(
                        &mut g,
                        y,
                        Modification::AddAbility(
                            StaticAbility::die_roll_result_exchange_with_source_base_pt(
                                ironsmith::PlayerFilter::You,
                                Some(6),
                                "Exchange roll",
                            ),
                        ),
                    );
                }
                let x = test(&mut g, B, Creature);
                fill(&mut g, A, L, 5);
                g.force_next_die_roll(2);
                spell(&mut g, c, vec![O(x)]);
                choose(&mut g, &mut dm);
                assert_eq!(g.current_power(y), Some(if alt { 2 } else { 0 }));
                let q = pend(&mut g);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == watcher).count(),
                    usize::from(!alt)
                );
            }
            7616 => {
                place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let id = place(&mut g, &named("Bone Splinters"), A, L);
                if alt {
                    test(&mut g, A, Creature);
                }
                let a = offered(&g, id);
                assert_eq!(a.is_some(), alt);
                if let Some(z) = a {
                    act(&mut g, A, z, &mut Aim(x)).unwrap();
                    assert_eq!(g.player(A).unwrap().life, 19);
                    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                    solve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                }
            }
            7628 => {
                let s = place(&mut g, &c.def, A, BF);
                let t = place(&mut g, &c.def, B, BF);
                let x = test(&mut g, B, Creature);
                let n = if alt { 2 } else { 1 };
                g.push_to_stack(StackEntry::ability(
                    t,
                    B,
                    vec![Effect::put_counters(PLUS, n, ChooseSpec::SpecificObject(x))],
                ));
                solve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), n as u32);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(s, PLUS), n as u32);
                triggers(&mut g, t, 0);
            }
            7632 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                activate(&mut g, s, 0, Some(y));
                if alt {
                    activate(&mut g, s, 1, Some(x));
                }
                let (co, _) = declare(&mut g, x);
                g.combat = Some(co);
                assert_eq!(
                    ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), &g),
                    !alt
                );
            }
            7635 => {
                let a = test(&mut g, A, Creature);
                let x = test(&mut g, B, Creature);
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                if !alt {
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![Effect::sacrifice(ironsmith::ObjectFilter::creature(), 1)],
                    ));
                    resolve_stack_entry_with(&mut g, &mut Aim(a))
                        .unwrap()
                        .expect_complete();
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                let mut q = pend(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                assert_eq!(g.stack.len(), usize::from(alt));
                if alt {
                    solve(&mut g);
                    assert_eq!(g.damage_on(x), 3);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn bone(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 7759 { three() } else { game() };
        let mut dm = Pick::default();
        match c.id {
            7660 => {
                let x = creature(&mut g, "Strong", 4, 4);
                let y = test(&mut g, A, Creature);
                let bolt = place(&mut g, &named("Lightning Bolt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(bolt, B).with_targets(vec![P(A)]));
                let id = place(&mut g, &c.def, A, H);
                fund(&mut g, "r");
                let a = offered(&g, id).unwrap();
                act(&mut g, A, a, &mut Aim(bolt)).unwrap();
                if alt {
                    remove(&mut g, x);
                }
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve_stack_entry_with(&mut g, &mut Aim(y))
                    .unwrap()
                    .expect_complete();
                assert_ne!(g.stack[0].targets, vec![P(A)]);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            7699 | 7700 => {
                let n = if c.id == 7700 { 2 } else { 1 };
                for _ in 0..n {
                    place(&mut g, &c.def, A, BF);
                }
                let x = test(&mut g, B, Creature);
                if alt && n == 1 {
                    direct(&mut g, x, Effect::regenerate(ChooseSpec::SpecificObject(x), Until::EndOfTurn));
                    assert_eq!(g.effect_store.replacement_effects.effects().iter()
                    .filter(|effect| effect.source == x
                        && effect.matcher.as_ref().is_some_and(|matcher| matcher.is_regeneration_shield()))
                    .count(), 1);
                }
                g.add_counters(x, CounterType::Fuse, if alt { 5 } else { 4 })
                    .unwrap();
                let (entries, active) = ironsmith::triggers::check_state_triggers(&g, &[]);
                *g.effect_store.active_state_trigger_conditions = active;
                assert_eq!(entries.len(), n);
                let mut q = TriggerQueue::new();
                q.entries.extend(entries);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(g.player(B).unwrap().life, 20 - 4 * n as i32);
                assert_eq!(g.battlefield.contains(&x), alt && n == 1);
                if alt && n == 1 {
                    assert_eq!(g.counter_count(x, CounterType::Fuse), 0);
                }
            }
            7725 => {
                for n in 0..=2 {
                    let mut g = game();
                    for name in [
                        "Lightning Bolt",
                        if alt { "Divination" } else { "Counterspell" },
                        "Grizzly Bears",
                        "Forest",
                    ] {
                        place(&mut g, &named(name), A, L);
                    }
                    fill(&mut g, B, L, 4);
                    spell(&mut g, c, vec![]);
                    dm.limit = Some(n);
                    choose(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().hand.len(), n);
                    assert_eq!(g.exile.len(), 1);
                    assert_eq!(g.player(B).unwrap().graveyard.len(), 4);
                }
            }
            7727 => {
                let x = place(
                    &mut g,
                    &named(if alt { "Ivory Mask" } else { "Glorious Anthem" }),
                    B,
                    BF,
                );
                change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
                g.add_counters(x, PLUS, 3).unwrap();
                assigned_spell(&mut g, c, vec![O(x), P(A)]);
                solve(&mut g);
                assert_eq!(g.current_controller(x), Some(A));
                assert_eq!(g.player(A).unwrap().life, 18);
            }
            7743 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::indestructible()),
                );
                let v = put(&mut g, "Vampire Nighthawk");
                direct(
                    &mut g,
                    v,
                    Effect::deal_damage(if alt { 6 } else { 1 }, ChooseSpec::SpecificObject(x)),
                );
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.damage_on(x), if alt { 6 } else { 1 });
                activate(&mut g, s, 0, None);
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            7745 => {
                let x = test(&mut g, B, Creature);
                if alt {
                    g.tap(x);
                }
                spell(&mut g, c, vec![O(x)]);
                solve(&mut g);
                let a = *g.battlefield.last().unwrap();
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                g.tap(x);
                g.turn.active_player = B;
                ironsmith::turn::execute_untap_step(&mut g);
                assert!(g.is_tapped(x));
            }
            7752 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = if alt { 3 } else { 1 };
                fill(&mut g, A, L, 5);
                g.add_counters(s, PLUS, n).unwrap();
                g.add_counters(s, CounterType::MinusOneMinusOne, 12)
                    .unwrap();
                sba(&mut g);
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20 - n as i32);
                assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
            }
            7754 => {
                struct Order(bool, bool);
                impl DecisionMaker for Order {
                    fn decide_order(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::OrderContext,
                    ) -> Vec<ObjectId> {
                        assert!(c.private);
                        assert_eq!(c.player, A);
                        self.1 = true;
                        let mut v: Vec<_> = c.items.iter().map(|a| a.0).collect();
                        if self.0 {
                            v.reverse();
                        }
                        v
                    }
                }
                let x = place(&mut g, &named("Grizzly Bears"), A, GY);
                let y = place(&mut g, &named("Serra Angel"), A, GY);
                let keys = [x, y].map(|v| g.object(v).unwrap().stable_id);
                spell(&mut g, c, vec![O(x), O(y)]);
                assert_eq!(g.stack[0].targets.len(), 2);
                let mut order = Order(alt, false);
                resolve_stack_entry_with(&mut g, &mut order)
                    .unwrap()
                    .expect_complete();
                assert!(order.1);
                for k in keys {
                    assert!(
                        g.player(A)
                            .unwrap()
                            .library
                            .contains(&g.find_object_by_stable_id(k).unwrap())
                    );
                }
            }
            7755 => {
                let s = place(&mut g, &c.def, A, BF);
                let n = if alt { 2 } else { 1 };
                fill(&mut g, A, L, n);
                let bolt = place(&mut g, &named("Lightning Bolt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(bolt, B).with_targets(vec![P(A)]));
                stage(&mut g, s, false, 0, vec![]);
                resolve_stack_entry_with(&mut g, &mut Aim(bolt))
                    .unwrap()
                    .expect_complete();
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20);
                assert_eq!(g.exile.len(), n);
                assert!(g.player(A).unwrap().library.is_empty());
            }
            7759 => {
                let s = place(&mut g, &c.def, A, H);
                let x = test(&mut g, B, Creature);
                fund(&mut g, "b");
                assert!(offered(&g, s).is_none());
                if alt {
                    g.add_counters(x, CounterType::MinusOneMinusOne, 6).unwrap();
                }
                g.player_mut(B).unwrap().life = 0;
                sba(&mut g);
                g.turn.priority_player = Some(A);
                assert_eq!(offered(&g, s).is_some(), alt);
            }
            _ => unreachable!(),
        }
    }
}
fn book(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            7817 => {
                struct Piles(bool);
                impl DecisionMaker for Piles {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.player, B);
                        let cards = c.candidates.iter().filter(|o| o.legal).collect::<Vec<_>>();
                        assert_eq!(cards.len(), 2);
                        self.0 = true;
                        vec![cards[0].id]
                    }

                    fn decide_partition(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::PartitionContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.player, B);
                        assert_eq!(c.cards.len(), 2);
                        self.0 = true;
                        vec![c.cards[0].0]
                    }
                }
                let x = place(&mut g, &named("Grizzly Bears"), A, GY);
                let y = place(&mut g, &named("Serra Angel"), if alt { B } else { A }, GY);
                assigned_spell(&mut g, c, vec![O(x), O(y)]);
                let mut piles = Piles(false);
                resolve_stack_entry_with(&mut g, &mut piles)
                    .unwrap()
                    .expect_complete();
                assert!(piles.0, "the opponent must see both targeted cards");
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.current_controller(g.battlefield[0]), Some(A));
                assert_eq!(
                    g.player(A).unwrap().graveyard.len() + g.player(B).unwrap().graveyard.len(),
                    2
                );
            }
            7861 => {
                let s = place(&mut g, &c.def, A, BF);
                fund(&mut g, "2");
                g.player_mut(A).unwrap().life = if alt { 2 } else { 1 };
                let a = activate_action(&g, s);
                assert_eq!(a.is_some(), alt);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.player(A).unwrap().life, 0);
                }
            }
            7873 => {
                if alt {
                    place(&mut g, &c.def, A, BF);
                }
                let d = ironsmith_compiler_runtime::compile_to_runtime_definition(
                    "Exhaust witness",
                    "Type: Artifact\nExhaust — {2}: Draw a card.",
                    false,
                )
                .unwrap();
                let x = place(&mut g, &d, A, BF);
                fill(&mut g, A, L, 1);
                let a = activate_action(&g, x);
                assert_eq!(a.is_some(), alt);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    solve(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
            }
            7884 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = put(&mut g, "Forest");
                g.force_next_coin_flip(if alt {
                    ironsmith_core::CoinFace::Heads
                } else {
                    ironsmith_core::CoinFace::Tails
                });
                activate(&mut g, s, 0, None);
                assert_eq!(g.battlefield.contains(&s), !alt);
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert!(g.battlefield.contains(&y));
            }
            7897 | 7898 => {
                let x = test(&mut g, A, Creature);
                g.tap(x);
                let ds = super::subject(
                    &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                );
                for f in &ds {
                    g.register_linked_face_definition(f);
                }
                let y = place(&mut g, &ds[0], A, BF);
                spell(&mut g, c, vec![O(x)]);
                assert!(g.transform_permanent(y).unwrap());
                if alt {
                    put(&mut g, "Serra Angel");
                }
                solve(&mut g);
                let n = if alt { 5 } else { 1 };
                stats(&g, x, 3 + n, 6 + n);
                assert!(!g.is_tapped(x));
            }
            7912 | 7913 => {
                let x = place(
                    &mut g,
                    &named(if alt && c.id == 7913 {
                        "Wild Growth"
                    } else {
                        "Pacifism"
                    }),
                    A,
                    L,
                );
                let k = g.object(x).unwrap().stable_id;
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                if alt && c.id == 7912 {
                    remove(&mut g, s);
                }
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), !alt);
                if !alt {
                    assert_eq!(
                        g.object(y).unwrap().attached_to,
                        Some(AttachmentTarget::Object(s))
                    );
                }
            }
            7915 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = creature(&mut g, "Attacker", 2, if alt { 4 } else { 3 });
                let y = test(&mut g, B, Creature);
                let mut co = CombatState::default();
                for a in [s, x] {
                    co.attackers.push(ironsmith::AttackerInfo {
                        creature: a,
                        target: AttackTarget::Player(B),
                    });
                }
                co.blockers.insert(x, vec![y]);
                co.blocked_attackers.insert(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                g.combat = Some(co.clone());
                let e = execute_combat_damage_step(&mut g, &co, false);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &e, &mut q);
                sba(&mut g);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), alt);
                assert_eq!(g.counter_count(s, PLUS), 1);
                if alt {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
            7919 => {
                let x = place(&mut g, &named("Grizzly Bears"), A, H);
                if alt {
                    fill(&mut g, A, H, 2);
                }
                place(&mut g, &named("Serra Angel"), A, L);
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                choose(&mut g, &mut dm);
                assert!(g.player(A).unwrap().hand.contains(&x));
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if alt { 2 } else { 0 }
                );
            }
            7920 => {
                #[derive(Default)]
                struct PickSeats(Vec<PlayerId>);
                impl DecisionMaker for PickSeats {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        let x = c.candidates.iter().find(|x| x.legal).unwrap().id;
                        if g.object(x).unwrap().zone == H {
                            self.0.push(c.player);
                            assert!(
                                g.player(A).unwrap().graveyard.is_empty()
                                    && g.player(B).unwrap().graveyard.is_empty()
                            );
                        }
                        vec![x]
                    }
                }
                for p in [A, B] {
                    place(&mut g, &named("Grizzly Bears"), p, H);
                    place(&mut g, &named("Serra Angel"), p, H);
                    fill(&mut g, p, L, 1);
                }
                if alt {
                    g.turn.active_player = B;
                }
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                let mut pick = PickSeats::default();
                resolve_stack_entry_with(&mut g, &mut pick)
                    .unwrap()
                    .expect_complete();
                assert_eq!(pick.0, if alt { vec![B, A] } else { vec![A, B] });
                for p in [A, B] {
                    let pl = g.player(p).unwrap();
                    assert_eq!(pl.graveyard.len(), 1);
                    assert_eq!(pl.hand.len(), 2);
                    assert!(
                        pl.hand
                            .iter()
                            .any(|&x| g.object(x).unwrap().name == "Forest")
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    if matches!(c.id, 7256 | 7620) {
        return strike(c);
    }
    match c.scenario.as_str() {
        "blood" => blood(c),
        "axe" => axe(c),
        "blue" => blue(c),
        "bog" => bog(c),
        "bone" => bone(c),
        "book" => book(c),
        _ => unreachable!(),
    }
}

fn assigned_spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = place(g, &c.def, A, Zone::Stack);
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        None,
    );
    let mut e = StackEntry::new(s, A).with_targets(ts);
    e.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
