use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, TextInputContext,
    },
    game_loop::{
        apply_blocker_declarations, execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    all: bool,
    reverse: bool,
    word: Option<&'static str>,
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.word.unwrap_or("Bear").to_owned()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut ids = c.items.iter().map(|v| v.0).collect::<Vec<_>>();
        if self.reverse {
            ids.reverse();
        }
        ids
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        if c.description.contains("prevention shield")
            && let Some(y) = self.choice
            && let Some(n) = g.current_name(y)
        {
            return if c.description.ends_with(&n) {
                c.max
            } else {
                c.min
            };
        }
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.all && c.max.unwrap_or(2) > 1 {
            return c
                .candidates
                .iter()
                .filter(|v| v.legal)
                .take(c.max.unwrap_or(usize::MAX))
                .map(|v| v.id)
                .collect();
        }
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone()
            && c.requirements.len() == 1
            && c.requirements[0].legal_targets.contains(&t)
        {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(word) = self.word
            && let Some(v) = c
                .options
                .iter()
                .find(|v| v.legal && v.description.to_lowercase().contains(&word.to_lowercase()))
        {
            return vec![v.index];
        }
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description.contains("return")
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
const BEAR: &str = "Runeclaw Bear";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b))
    );
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn entry(g: &mut GameState, c: &Case, t: Option<ObjectId>) -> ObjectId {
    let x = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, x, 1, t.map(Target::Object));
    x
}
fn combat(g: &mut GameState, x: ObjectId, t: Option<ObjectId>) {
    step(g, x, Step::BeginCombat, t)
}
fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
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

fn begin(g: &mut GameState, x: ObjectId) {
    g.remove_summoning_sickness(x);
    attack(g, &[x]);
}
fn hit(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
use ironsmith::ObjectKind;
const GY: Zone = Zone::Graveyard;
const LIB: Zone = Zone::Library;
fn pick(x: ObjectId) -> Pick {
    Pick {
        choice: Some(x),
        target: Some(Target::Object(x)),
        ..Default::default()
    }
}
fn simple(g: &mut GameState, d: &CardDefinition, ts: &[ObjectId]) -> ObjectId {
    play(g, d, ts, Pick::default())
}
fn can(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==x)
        })
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&d("Island"), p, z);
    }
}
fn put(g: &mut GameState, x: ObjectId, n: usize) {
    let q = pending(g);
    stack(g, q, x, n, None);
}
use ironsmith::StaticAbility;
fn start(g: &mut GameState, x: ObjectId, trig: bool, i: usize, ts: &[ObjectId]) {
    let mut e = ability(g, x, trig, i);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    g.push_to_stack(e);
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn upkeep(g: &mut GameState, x: ObjectId, n: usize) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.mark_upkeep_began(A);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, n, None);
}
fn attackers_ready(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    for &x in ids {
        g.remove_summoning_sickness(x);
    }
    attack(g, ids)
}
use Target::{Object as O, Player as Pl};
use Zone::Hand;
use ironsmith::{ChooseSpec, Subtype};
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn all(g: &mut GameState) {
    for _ in 0..16 {
        if g.stack.is_empty() {
            break;
        }
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn queue(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, x: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("castable");
    act(g, A, a, dm).unwrap();
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn roll(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.refresh_continuous_state().unwrap();
}
fn effect(g: &mut GameState, x: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    pop(g);
}
struct ChooseOrder(bool, PlayerId, bool);
impl DecisionMaker for ChooseOrder {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let opts: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        if opts.len() == 2 {
            assert_eq!(c.player, self.1);
            self.2 = true;
            return vec![opts[usize::from(self.0)].index];
        }
        First.decide_options(g, c)
    }
}
fn enemy(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.active_player = B;
    g.mark_combat_phase_started();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds: Vec<_> = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(A),
            }
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    q
}
fn arch(c: &Case) {
    let g = &mut game();
    match c.id {
        3029 => {
            let y = bear(g);
            let x = simple(g, &c.def, &[]);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(g, &mut q);
            stack(g, q, x, 1, Some(O(y)));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            pop(g);
            assert_eq!(g.counter_count(x, P), 3);
            assert_eq!(g.counter_count(y, P), 0);
        }
        3046 | 3048 => {
            let y = add(g, "Ornithopter", A);
            let z = add(g, "Memnite", A);
            let a = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "4wu");
            cast(g, a, &mut Pick::default());
            let k = g
                .object(g.stack.last().unwrap().object_id)
                .unwrap()
                .stable_id;
            pop(g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.counter_count(x, P), 2);
            g.add_counters(x, P, 3).unwrap();
            leave(g, x);
            let q = pending(g);
            stack(g, q, x, 1, Some(O(y)));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            pop(g);
            assert_eq!(g.counter_count(y, P), 5);
            assert_eq!(g.counter_count(z, P), 0);
        }
        3072 => {
            let x = g.create_object_from_definition(&c.def, A, GY);
            let k = g.object(x).unwrap().stable_id;
            let s = simple(g, &d("Zombify"), &[x]);
            let y = g.find_object_by_stable_id(k).unwrap();
            let q = pending(g);
            stack(g, q, y, 1, Some(O(s)));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(s)]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        3085 => {
            let x = permanent(g, c);
            let y = bear(g);
            start(g, x, false, 1, &[y]);
            pop(g);
            out(g, x);
            roll(g);
            pt(g, y, 4, 4);
            assert!(
                g.current_has_subtype(y, Subtype::Angel)
                    && g.object_has_ability(y, &StaticAbility::flying())
            );
            let a = g.move_object_by_effect(y, Zone::Exile).unwrap();
            let b = g.move_object_by_effect(a, BF).unwrap();
            pt(g, b, 2, 2);
            assert!(!g.current_has_subtype(b, Subtype::Angel));
        }
        3097 => {
            struct Kick;
            impl DecisionMaker for Kick {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.min == 0 {
                        return c
                            .options
                            .iter()
                            .filter(|o| o.legal)
                            .take(c.max)
                            .map(|o| o.index)
                            .collect();
                    }
                    First.decide_options(g, c)
                }
            }
            for (cost, n) in [("2wwbb", 1), ("2wwrr", 1), ("2wwbr", 2), ("2wwbbrr", 2)] {
                let g = &mut game();
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(g, cost);
                cast(g, x, &mut Kick);
                let p = &g.stack[0].optional_costs_paid;
                assert!(p.times_paid(0) <= 1 && p.times_paid(1) <= 1);
                assert_eq!(p.times_paid(0) + p.times_paid(1), n, "{cost}");
            }
        }
        3109 | 3110 => {
            let s = permanent(g, c);
            upkeep(g, s, 1);
            if c.id == 3110 {
                out(g, s);
            }
            pop(g);
            assert!(!g.battlefield.contains(&s));
            let ts = tokens(g);
            assert_eq!(ts.len(), 1);
            assert!(g.current_has_subtype(ts[0], Subtype::Zombie));
            assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                usize::from(c.id == 3109)
            );
        }
        3116 => {
            let x = permanent(g, c);
            g.create_object_from_definition(&c.def, B, BF);
            g.tap(x);
            let mut states = vec![];
            for rev in [false, true] {
                let mut h = g.clone();
                let y = h.create_object_from_definition(&d(BEAR), B, Hand);
                let mut dm = ChooseOrder(rev, B, false);
                let z = h
                    .move_object_with_etb_processing_with_dm(y, BF, &mut dm)
                    .unwrap()
                    .original
                    .into_result()
                    .unwrap()
                    .new_id;
                assert!(dm.2);
                states.push(h.is_tapped(z));
            }
            assert_ne!(states[0], states[1]);
        }
        3117 | 3119 => {
            let x = bear(g);
            g.remove_summoning_sickness(x);
            let mut sources = vec![];
            for i in 1..=if c.id == 3117 { 2 } else { 1 } {
                let s = permanent(g, c);
                attach(g, s, x);
                g.add_counters(s, CounterType::Arrow, i).unwrap();
                sources.push(s);
            }
            let z = add(g, "Craw Wurm", B);
            enemy(g, &[z]);
            g.turn.priority_player = Some(A);
            let mut amounts = vec![];
            for i in 0..sources.len() {
                let mut h = g.clone();
                activate(&mut h, x, i, "", Some(z));
                pop(&mut h);
                amounts.push(h.damage_on(z));
                for (j, &s) in sources.iter().enumerate() {
                    assert_eq!(h.counter_count(s, CounterType::Arrow), 1 + j as u32);
                }
            }
            amounts.sort();
            assert_eq!(amounts, if c.id == 3117 { vec![1, 2] } else { vec![1] });
        }
        3223 => {
            for free in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                let y = give(g, "Mind Spring", GY);
                if free {
                    g.set_saddled_until_end_of_turn(x);
                }
                begin(g, x);
                block(g, &[]);
                let q = hit(g, false);
                stack(g, q, x, 1, Some(O(y)));
                pop(g);
                g.combat = None;
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                fund(g, "3uu");
                cast(
                    g,
                    y,
                    &mut Pick {
                        number: Some(3),
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack[0].x_value.unwrap_or(0), if free { 0 } else { 3 });
            }
        }
        3249 => {
            for p in [B, C] {
                let g = &mut three();
                let x = permanent(g, c);
                let a = add(g, BEAR, B);
                let b = add(g, BEAR, p);
                let mut q = attackers_ready(g, &[x]);
                struct Pair(ObjectId, ObjectId);
                impl DecisionMaker for Pair {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![O(self.0), O(self.1)]
                    }
                }
                put_triggers_on_stack_with_dm(g, &mut q, &mut Pair(a, b)).unwrap();
                pop(g);
                assert!(!g.can_block(a) && !g.can_block(b));
            }
        }
        3282 => {
            for remove in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                step(g, x, Step::End, None);
                if remove {
                    leave(g, x);
                }
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!remove));
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(remove));
            }
        }
        3283 => {
            let x = g.create_object_from_definition(&c.def, A, GY);
            let k = g.object(x).unwrap().stable_id;
            for _ in 0..3 {
                let s = give(g, "Opt", Hand);
                fill(g, A, LIB, 2);
                fund(g, "u");
                cast(g, s, &mut Pick::default());
                pop(g);
            }
            combat(g, x, None);
            pop(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            attack(g, &[y]);
            assert!(g.is_tapped(y));
        }
        _ => unreachable!(),
    }
}
fn argoth(c: &Case) {
    let g = &mut game();
    match c.id {
        3302 | 3303 => {
            let s = permanent(g, c);
            let y = add(g, "Myr Sire", A);
            g.remove_summoning_sickness(s);
            if c.id == 3303 {
                let z = add(g, "Ornithopter", B);
                let a = add(g, "Leyline of Sanctity", B);
                g.refresh_continuous_state().unwrap();
                activate(g, s, 0, "", Some(z));
                assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
                pop(g);
                assert!(g.battlefield.contains(&a) && !g.battlefield.contains(&z));
            } else {
                let x = give(g, "Ichor Wellspring", LIB);
                let k = g.object(x).unwrap().stable_id;
                activate(g, s, 0, "", Some(y));
                resolve(g, pick(x));
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&z));
                let q = pending(g);
                assert_eq!(q.entries.len(), 2);
                assert!(
                    q.entries.iter().any(|e| e.source == y)
                        && q.entries.iter().any(|e| e.source == z)
                );
                queue(g, q);
                assert_eq!(g.stack.len(), 2);
            }
        }
        3357 | 3358 => {
            let s = permanent(g, c);
            let x = add(
                g,
                if c.id == 3357 {
                    BEAR
                } else {
                    "Elvish Visionary"
                },
                A,
            );
            g.add_counters(x, P, 2).unwrap();
            change(g, x, Modification::AddAbility(StaticAbility::flying()));
            let z = g.move_object_by_effect(x, GY).unwrap();
            fill(g, A, LIB, 1);
            combat(g, s, Some(z));
            pop(g);
            let t = tokens(g)[0];
            pt(g, t, 5, 5);
            assert_eq!(g.counter_count(t, P), 0);
            assert!(!g.object_has_ability(t, &StaticAbility::flying()));
            assert!(g.current_has_subtype(t, Subtype::Demon));
            if c.id == 3358 {
                put(g, t, 1);
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
        3361 => {
            let s = permanent(g, c);
            let x = bear(g);
            let y = add(g, "Craw Wurm", B);
            g.tap(x);
            g.tap(y);
            fund(g, "3");
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                .unwrap();
            act(g, A, a, &mut Pick::default()).unwrap();
            assert!(g.stack.last().unwrap().targets.contains(&O(y)));
            pop(g);
            assert_eq!(g.damage_on(x), 6);
            assert_eq!(g.damage_on(y), 2);
        }
        3382 => {
            let x = simple(g, &c.def, &[]);
            let a = add(g, BEAR, B);
            let b = add(g, BEAR, B);
            let q = enemy(g, &[a, b]);
            stack(g, q, x, 1, None);
            pop(g);
            assert_eq!(g.counter_count(x, CounterType::Oil), 3);
        }
        3385 => {
            let x = add(g, "Sol Ring", A);
            fill(g, A, LIB, 1);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "2u");
            cast(g, s, &mut pick(x));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        3390 => {
            let x = permanent(g, c);
            let y = bear(g);
            attach(g, x, y);
            let z = add(g, "Forest", A);
            let q = attackers_ready(g, &[y]);
            stack(g, q, x, 1, Some(O(z)));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
            pop(g);
            assert!(!g.battlefield.contains(&z));
        }
        3391 => {
            let x = permanent(g, c);
            let y = give(g, "Island", Hand);
            upkeep(g, x, 1);
            resolve(g, pick(y));
            let q = pending(g);
            queue(g, q);
            assert!(g.stack.is_empty() && g.battlefield.contains(&x));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        3406 | 3411 => {
            let front = d("Titania, Voice of Gaea");
            let back = d("Titania, Gaea Incarnate");
            for def in [&front, &c.def, &back] {
                g.register_linked_face_definition(def);
            }
            let x = g.create_object_from_definition(&front, A, BF);
            let y = permanent(g, c);
            let z = add(g, "Island", A);
            fill(g, A, GY, 4);
            upkeep(g, x, 1);
            pop(g);
            assert!(!g.battlefield.contains(&y));
            let t = *g
                .battlefield
                .iter()
                .find(|&&i| g.current_name(i).as_deref() == Some("Titania, Gaea Incarnate"))
                .expect("melded Titania");
            put(g, t, 1);
            pop(g);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            for i in 1..=if c.id == 3406 { 1 } else { 2 } {
                activate(g, t, 0, "3g", Some(z));
                pop(g);
                assert_eq!(g.counter_count(z, P), 4 * i);
            }
            roll(g);
            assert!(
                g.current_has_card_type(z, CardType::Land)
                    && g.current_has_subtype(z, Subtype::Elemental)
            );
            assert_eq!(g.current_power(z), Some(if c.id == 3406 { 4 } else { 8 }));
        }
        3415 => {
            let x = permanent(g, c);
            let y = give(g, "Anthem of Rakdos", Hand);
            g.move_object_by_effect(y, BF).unwrap();
            put(g, x, 0);
            let z = give(g, "Fervor", Hand);
            fund(g, "2r");
            cast(g, z, &mut Pick::default());
            assert_eq!(g.stack.last().unwrap().object_id, x);
        }
        3420 => {
            struct Sac(Vec<PlayerId>, bool);
            impl DecisionMaker for Sac {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    if self.0.last() != Some(&c.player) {
                        self.0.push(c.player);
                    }
                    self.1 && c.player == B && c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if self.0.last() != Some(&c.player) {
                        self.0.push(c.player);
                    }
                    if self.1 && c.player == B {
                        First.decide_objects(g, c)
                    } else {
                        vec![]
                    }
                }
            }
            for yes in [false, true] {
                let g = &mut three();
                for p in [A, B, C] {
                    add(g, "Forest", p);
                }
                let x = entry(g, c, None);
                let mut dm = Sac(vec![], yes);
                resolve_stack_entry_with(g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, vec![A, B, C]);
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(yes));
                assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(yes));
            }
        }
        3426 => {
            let x = permanent(g, c);
            g.add_counters(x, CounterType::Verse, 3).unwrap();
            let y = give(g, "Opt", Hand);
            fund(g, "u");
            cast(
                g,
                y,
                &mut Pick {
                    target: Some(Pl(B)),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.last().unwrap().object_id, x);
            out(g, x);
            pop(g);
            assert_eq!(life(g, B), 17);
        }
        3438 => {
            let x = permanent(g, c);
            fund(g, "uu");
            for n in 1..=2 {
                let s = give(g, "Opt", Hand);
                cast(g, s, &mut Pick::default());
                assert_eq!(g.stack.last().unwrap().object_id, x);
                assert_eq!(g.stack.len(), n * 2);
            }
        }
        3440 => {
            let x = permanent(g, c);
            add(g, "Bruvac the Grandiloquent", B);
            for n in [BEAR, "Sol Ring"] {
                give(g, n, LIB);
            }
            activate(g, x, 0, "", None);
            pop(g);
            let ids = g.player(A).unwrap().graveyard.clone();
            assert_eq!(ids.len(), 2);
            fund(g, "2g");
            for y in ids {
                assert!(can(g, y));
            }
        }
        _ => unreachable!(),
    }
}
fn arm(c: &Case) {
    let g = &mut game();
    match c.id {
        3443 => {
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let x = permanent(g, c);
            start(g, x, false, 1, &[]);
            pop(g);
            assert_eq!(g.current_name(x).unwrap(), "Arlinn, Embraced by the Moon");
            assert!(!g.current_has_subtype(x, Subtype::Werewolf));
            let z = add(g, "Immerwolf", A);
            simple(g, &d("Moonmist"), &[]);
            assert_eq!(g.current_name(x).unwrap(), "Arlinn, Embraced by the Moon");
            assert!(g.battlefield.contains(&z));
        }
        3463 | 3465 => {
            let g = &mut three();
            let x = add(g, "Thermo-Alchemist", A);
            let a = bear(g);
            let b = add(g, BEAR, B);
            let z = add(g, BEAR, C);
            simple(g, &c.def, &[]);
            if c.id == 3463 {
                start(g, x, false, 0, &[]);
                pop(g);
                assert_eq!((life(g, B), life(g, C)), (19, 19));
                let q = pending(g);
                stack(g, q, x, 2, None);
                all(g);
                assert!(!g.battlefield.contains(&b) && !g.battlefield.contains(&z));
            } else {
                change(g, x, Modification::ChangeController(B));
                effect(
                    g,
                    x,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
                );
                put(g, x, 1);
                assert!(g.stack.last().unwrap().targets.iter().all(|&v| v == O(a)));
                pop(g);
                assert!(!g.battlefield.contains(&a));
            }
        }
        3467 => {
            for n in [1, 2] {
                let g = &mut game();
                let x = permanent(g, c);
                let y = bear(g);
                attach(g, x, y);
                for _ in 0..2 {
                    give(g, "Siren Stormtamer", LIB);
                }
                begin(g, y);
                block(g, &[]);
                let q = hit(g, false);
                stack(g, q, x, 1, None);
                struct Pirates(usize);
                impl DecisionMaker for Pirates {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 == 1 && c.can_accept
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c.options.iter().find(|o| {
                            o.legal
                                && o.description.to_lowercase().contains(if self.0 == 1 {
                                    "pirate"
                                } else {
                                    "two"
                                })
                        }) {
                            return vec![o.index];
                        }
                        First.decide_options(g, c)
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        // The engine can combine both discard branches into one 1–2 card prompt.
                        if c.max == Some(2) && c.min == 1 {
                            c.candidates
                                .iter()
                                .filter(|v| v.legal)
                                .take(self.0)
                                .map(|v| v.id)
                                .collect()
                        } else if self.0 == 2 && c.min == 0 && c.max == Some(1) {
                            vec![]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                }
                resolve_stack_entry_with(g, &mut Pirates(n))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().graveyard.len(), n);
                assert_eq!(g.player(A).unwrap().hand.len(), 2 - n);
            }
        }
        3511 | 3515 | 3518 | 3520 => {
            let x = permanent(g, c);
            let y = add(g, "Craw Wurm", B);
            let a = give(g, "Sol Ring", Hand);
            give(g, "Memnite", Hand);
            attackers(g, x, &[x]);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(g, pick(a));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            let q = pending(g);
            queue(g, q);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            pt(g, y, 6, 4);
            if c.id == 3511 {
                boost(g, y);
                pop(g);
                pt(g, y, 7, 5);
            } else if c.id == 3518 {
                give(g, "Sol Ring", GY);
                pop(g);
                pt(g, y, 3, 1);
                give(g, "Sol Ring", GY);
                pt(g, y, 3, 1);
            } else {
                pop(g);
                pt(g, y, 4, 2);
            }
        }
        3532 => {
            for late in [false, true] {
                let g = &mut game();
                let early = (!late).then(|| add(g, "Colossal Dreadmaw", A));
                let s = entry(g, c, None);
                out(g, s);
                if let Some(x) = early {
                    out(g, x);
                } else {
                    add(g, "Colossal Dreadmaw", A);
                }
                pop(g);
                assert_eq!(life(g, A), if late { 23 } else { 20 });
            }
        }
        3541 => {
            let y = add(g, "Bonesplitter", A);
            let x = entry(g, c, Some(y));
            pop(g);
            assert_eq!(
                g.object(y).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            let z = add(g, "Short Sword", A);
            let q = attackers_ready(g, &[x]);
            stack(g, q, x, 1, Some(O(z)));
            pop(g);
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
        3565 => {
            for gone in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                let y = bear(g);
                for n in ["Holy Strength", "Bonesplitter"] {
                    let a = add(g, n, A);
                    attach(g, a, y);
                }
                attackers(g, x, &[y]);
                if gone {
                    out(g, y);
                    sba(g);
                }
                pop(g);
                let t = tokens(g);
                assert_eq!(t.len(), if gone { 1 } else { 2 });
                let equip = *t
                    .iter()
                    .find(|&&id| g.current_has_subtype(id, Subtype::Equipment))
                    .unwrap();
                assert_eq!(
                    g.object(equip).unwrap().attached_to,
                    (!gone).then_some(AttachmentTarget::Object(y))
                );
            }
        }
        3631 | 3632 => {
            let from_hand = c.id == 3631;
            let mut keys = vec![];
            for _ in 0..2 {
                let x =
                    g.create_object_from_definition(&c.def, A, if from_hand { Hand } else { GY });
                keys.push(g.object(x).unwrap().stable_id);
            }
            let dm = Pick {
                all: true,
                ..Default::default()
            };
            if from_hand {
                let s = add(g, "Myojin of Life's Web", A);
                g.add_counters(s, CounterType::Divinity, 1).unwrap();
                activate(g, s, 0, "", None);
                resolve(g, dm);
            } else {
                give(g, "Sol Ring", Hand);
                play(g, &d("Living Death"), &[], dm);
            }
            for k in keys {
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.counter_count(x, P), 1);
            }
        }
        3641 => {
            for late in [false, true] {
                let g = &mut game();
                let early = (!late).then(|| add(g, "Vampire Nighthawk", A));
                fill(g, B, Hand, 2);
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A));
                if let Some(y) = early {
                    out(g, y);
                } else {
                    add(g, "Vampire Nighthawk", A);
                }
                pop(g);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(
                    (life(g, A), life(g, B)),
                    if late { (22, 18) } else { (20, 20) }
                );
            }
        }
        _ => unreachable!(),
    }
}
fn snow(g: &mut GameState, x: ObjectId, n: usize) {
    for _ in 0..(n + 2) {
        let land = add(g, "Snow-Covered Island", A);
        let a = ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==land))
            .unwrap();
        act(g, A, a, &mut First).unwrap();
    }
    activate(g, x, n, "", None);
    pop(g);
}
fn ash(c: &Case) {
    let g = &mut game();
    match c.id {
        3660 => {
            let x = permanent(g, c);
            let s = give(g, "Sol Ring", Hand);
            assert!(can(g, s));
            let y = give(g, "Memnite", LIB);
            let k = g.object(y).unwrap().stable_id;
            activate(g, x, 0, "1u", None);
            pop(g);
            assert_eq!(g.class_level(x), 2);
            put(g, x, 1);
            pop(g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            activate(g, x, 1, "5u", None);
            pop(g);
            assert_eq!(g.class_level(x), 3);
            let a = add(g, "Ornithopter", A);
            step(g, x, Step::End, Some(a));
            pop(g);
            assert_eq!(tokens(g).len(), 1);
        }
        3676 => {
            for present in [false, true] {
                let g = &mut game();
                fill(g, A, LIB, 2);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                if present {
                    add(g, "Sol Ring", A);
                }
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), if present { 2 } else { 1 });
            }
        }
        3714 | 3715 => {
            let x = permanent(g, c);
            g.set_class_level(x, 3);
            let y = add(g, "Prodigal Sorcerer", A);
            let z = add(g, "Craw Wurm", B);
            g.refresh_continuous_state().unwrap();
            if c.id == 3715 {
                effect(
                    g,
                    y,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(z)),
                );
                assert_eq!(g.damage_on(z), 3);
                assert!(g.creature_was_damaged_by_source_this_turn(z, y));
                assert!(!g.creature_was_damaged_by_source_this_turn(z, x));
            } else {
                effect(
                    g,
                    z,
                    B,
                    Effect::prevent_damage(1, ChooseSpec::SpecificObject(z), Until::EndOfTurn),
                );
                let mut amounts = vec![];
                for rev in [false, true] {
                    let mut h = g.clone();
                    h.push_to_stack(StackEntry::ability(
                        y,
                        A,
                        vec![Effect::deal_damage(1, ChooseSpec::SpecificObject(z))],
                    ));
                    let mut dm = ChooseOrder(rev, B, false);
                    resolve_stack_entry_with(&mut h, &mut dm)
                        .unwrap()
                        .expect_complete();
                    assert!(dm.2);
                    amounts.push(h.damage_on(z));
                }
                amounts.sort();
                assert_eq!(amounts, vec![0, 2]);
            }
        }
        3728 => {
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "7bbb");
            assert!(can(g, s));
            let z = give(g, "Soul Warden", Hand);
            fund(g, "w");
            let x = add(g, "Nevermore", B);
            g.set_chosen_named_option(x, "Mind Flayer, the Shadow".into());
            g.refresh_continuous_state().unwrap();
            assert!(can(g, z));
            assert!(!can(g, s));
        }
        3731 => {
            let x = simple(g, &c.def, &[]);
            let y = bear(g);
            g.mark_damage(x, 2);
            sba(g);
            assert!(g.battlefield.contains(&x));
            activate(g, x, 0, "1", Some(y));
            assert_eq!(g.counter_count(x, CounterType::Indestructible), 0);
            sba(g);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.counter_count(y, P), 0);
            pop(g);
            assert_eq!(g.counter_count(y, P), 1);
        }
        3734 => {
            let x = permanent(g, c);
            g.remove_summoning_sickness(x);
            let mut knights = vec![];
            for _ in 0..5 {
                knights.push(add(g, "White Knight", A));
            }
            let y = add(g, BEAR, B);
            fund(g, "b");
            g.refresh_continuous_state().unwrap();
            assert!(!g.is_tapped(x));
            let a = action(g, x, 1)
                .expect("Aryel should be able to choose X=2 and target Runeclaw Bear");
            let mut dm = pick(y);
            dm.number = Some(2);
            act(g, A, a, &mut dm).unwrap();
            assert_eq!(knights.iter().filter(|&&k| g.is_tapped(k)).count(), 2);
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.battlefield.contains(&y));
            boost(g, y);
            pop(g);
            assert!(g.battlefield.contains(&y));
            assert_eq!(knights.iter().filter(|&&k| g.is_tapped(k)).count(), 2);
        }
        3750 | 3752 | 3753 => {
            let x = permanent(g, c);
            snow(g, x, 0);
            pt(g, x, 2, 3);
            if c.id == 3750 {
                let y = add(g, BEAR, B);
                begin(g, x);
                block(g, &[(y, x)]);
                snow(g, x, 1);
                assert!(g.object_has_ability(x, &StaticAbility::flying()));
                assert!(ironsmith::is_blocked(g.combat.as_ref().unwrap(), x));
                hit(g, false);
                assert_eq!(life(g, B), 20);
                assert_eq!(g.damage_on(y), 4);
            } else {
                snow(g, x, 1);
                if c.id == 3752 {
                    snow(g, x, 1);
                    assert_eq!(g.counter_count(x, CounterType::Flying), 2);
                    snow(g, x, 2);
                    snow(g, x, 2);
                    pt(g, x, 8, 8);
                    fill(g, A, LIB, 2);
                    begin(g, x);
                    block(g, &[]);
                    let q = hit(g, false);
                    stack(g, q, x, 2, None);
                    all(g);
                    assert_eq!(g.player(A).unwrap().hand.len(), 2);
                } else {
                    roll(g);
                    pt(g, x, 4, 4);
                    assert!(g.current_has_subtype(x, Subtype::Angel));
                    let a = g.move_object_by_effect(x, Zone::Exile).unwrap();
                    let b = g.move_object_by_effect(a, BF).unwrap();
                    pt(g, b, 1, 1);
                    assert!(!g.current_has_subtype(b, Subtype::Warrior));
                }
            }
        }
        3771 => {
            let w = add(g, "Bishop of Wings", A);
            let s = permanent(g, c);
            let x = give(g, BEAR, GY);
            let k = g.object(x).unwrap().stable_id;
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 3, &mut q).unwrap();
            q.entries.retain(|e| {
                e.ability
                    .trigger
                    .saga_chapters()
                    .is_some_and(|ns| ns.contains(&3))
            });
            stack(g, q, s, 1, Some(O(x)));
            pop(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            for t in [Subtype::Bear, Subtype::Angel, Subtype::Warrior] {
                assert!(g.current_has_subtype(y, t));
            }
            assert!(g.object_has_ability(y, &StaticAbility::flying()));
            put(g, w, 1);
            pop(g);
            assert_eq!(life(g, A), 24);
        }
        3832 | 3833 | 3838 => {
            let s = permanent(g, c);
            let x = if c.id == 3833 {
                fill(g, B, Hand, 1);
                g.create_token_object_from_definition(&d(BEAR), B, BF)
            } else {
                add(g, BEAR, B)
            };
            start(g, s, false, 1, &[x]);
            pop(g);
            sba(g);
            assert_eq!(g.exile.len(), 1);
            let y = g.exile[0];
            assert!(!g.is_face_down(y));
            assert_eq!(
                g.current_name(y).unwrap(),
                if c.id == 3833 { "Island" } else { BEAR }
            );
            assert!(g.player(B).unwrap().hand.is_empty());
        }
        3839 => {
            let s = permanent(g, c);
            let x = g.create_object_from_definition(&d(BEAR), B, Zone::Exile);
            start(g, s, false, 2, &[]);
            resolve(g, pick(x));
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].controller, A);
            assert_eq!(g.current_name(g.stack[0].object_id).unwrap(), BEAR);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "arch" => arch(c),
        "argoth" => argoth(c),
        "arm" => arm(c),
        "ash" => ash(c),
        _ => unreachable!(),
    }
}
