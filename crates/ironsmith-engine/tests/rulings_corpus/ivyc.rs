//! In Thrall to the Pit through Innocent Bystander.
use super::myriad::{act, fund};
use super::*;
use ironsmith::ability::ActivatedAbilityRuntimeExt;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CastingMethod, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DistributeContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, execute_combat_damage_step,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(Some(c.total), self.number);
        assert_eq!(c.targets.len(), usize::from(self.target.is_some()));
        c.targets.iter().map(|candidate| {
            assert_eq!(Some(&candidate.target), self.target.as_ref());
            (candidate.target.clone(), c.total)
        }).collect()
    }

    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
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
    } else if s == Step::Upkeep {
        Phase::Beginning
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
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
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
fn library(g: &mut GameState) {
    for _ in 0..6 {
        give(g, BEAR, Zone::Library);
    }
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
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
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    q
}
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn fresh(g: &mut GameState, s: ObjectId, t: Option<Target>) {
    let q = pending(g);
    stack(g, q, s, 1, t);
}
fn kind(g: &GameState, s: Subtype) -> Vec<ObjectId> {
    g.objects_in_zone(BF)
        .into_iter()
        .filter(|&x| g.current_has_subtype(x, s))
        .collect()
}
fn actual(g: &mut GameState, z: ObjectId, dm: &mut Pick) {
    let a = actions(g, z).into_iter().next().expect("cast available");
    act(g, A, a, dm).unwrap();
}
const GY: Zone = Zone::Graveyard;
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
}
fn hit_object(g: &mut GameState, x: ObjectId, y: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(y))],
    ));
    pop(g);
}
fn all(g: &mut GameState, mut q: TriggerQueue) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn drain(g: &mut GameState) {
    for _ in 0..12 {
        if g.stack.is_empty() {
            break;
        }
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn phase(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    all(g, q);
}
fn choose(y: ObjectId) -> Pick {
    Pick {
        target: Some(Target::Object(y)),
        choice: Some(y),
        ..Default::default()
    }
}
fn decline() -> Pick {
    Pick {
        decline: true,
        ..Default::default()
    }
}
fn discard(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, GY).unwrap()
}
fn spell(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Hand)
}
fn before(c: &Case) {
    let mut g = game();
    match c.id {
        32661 => {
            let y = add(&mut g, BEAR, B);
            phase(&mut g, Step::End);
            let z = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(z).unwrap().optional_costs_paid = paid.clone();
            let mut e = StackEntry::new(z, A).with_targets(vec![Target::Object(y)]);
            e.optional_costs_paid = paid;
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            g.turn.active_player = B;
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(y), Some(B));
            phase(&mut g, Step::End);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert!(g.battlefield.contains(&y));
        }
        32673 => {
            let y = bear(&mut g);
            let z = spell(&mut g, c);
            fund(&mut g, "uu");
            assert!(!actions(&g, z).is_empty());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(actions(&g, z).is_empty());
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            actual(&mut g, z, &mut choose(y));
            pop(&mut g);
            assert!(g.current_has_subtype(y, Subtype::Clue));
        }
        32678 | 32684 => {
            for n in if c.id == 32678 { 4..=4 } else { 1..=3 } {
                let mut h = game();
                let y = add(&mut h, BEAR, B);
                h.tap(y);
                let x = permanent(&mut h, c);
                if n > 1 {
                    h.add_counters(x, CounterType::Lore, n - 1).unwrap();
                }
                h.take_pending_trigger_events();
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut h, x, 1, &mut q)
                    .unwrap();
                try_drain_pending_trigger_events(&mut h, &mut q).unwrap();
                stack(&mut h, q, x, 1, (n == 4).then_some(Target::Object(y)));
                if n == 4 {
                    assert_eq!(h.stack[0].targets, vec![Target::Object(y)]);
                    change(&mut h, y, Modification::ChangeController(A));
                    pop(&mut h);
                    assert!(h.is_tapped(y));
                } else {
                    pop(&mut h);
                    let w = kind(&h, Subtype::Wraith);
                    assert_eq!(w.len(), 1);
                    assert_eq!(h.current_ring_bearer(A), Some(w[0]));
                }
            }
        }
        32685 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            let z = give(&mut g, "Giant Growth", Zone::Hand);
            fund(&mut g, "g");
            actual(&mut g, z, &mut choose(y));
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert!(g.stack.is_empty());
            pt(&mut g, y, 2, 2);
        }
        32687 => {
            struct Keep(Vec<ObjectId>);
            impl DecisionMaker for Keep {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    c.candidates
                        .iter()
                        .filter(|v| v.legal && self.0.contains(&v.id))
                        .map(|v| v.id)
                        .take(c.max.unwrap_or(4))
                        .collect()
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept && !self.0.is_empty()
                }
            }
            for mask in 0..4 {
                let mut h = game();
                let mut keep = vec![];
                for (i, n) in ["Forest", BEAR, "Shock", "Shock"].into_iter().enumerate() {
                    let y = give(&mut h, n, Zone::Library);
                    if mask & (1 << i) != 0 {
                        keep.push(y);
                    }
                }
                let keys = keep
                    .iter()
                    .map(|&y| h.object(y).unwrap().stable_id)
                    .collect::<Vec<_>>();
                let z = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.push_to_stack(StackEntry::new(z, A));
                resolve_stack_entry_with(&mut h, &mut Keep(keep))
                    .unwrap()
                    .expect_complete();
                assert_eq!(hand(&h), keys.len());
                for k in keys {
                    assert!(
                        h.player(A)
                            .unwrap()
                            .hand
                            .contains(&h.find_object_by_stable_id(k).unwrap())
                    );
                }
                assert_eq!(h.player(A).unwrap().graveyard.len(), 5 - hand(&h));
            }
        }
        32695 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            change(&mut g, y, Modification::ChangeController(A));
            assert!(pending(&mut g).entries.is_empty());
            pt(&mut g, y, 2, 2);
            let z = play(&mut g, &d(BEAR), &[], Pick::default());
            fresh(&mut g, x, None);
            pop(&mut g);
            pt(&mut g, z, 4, 2);
        }
        32704 => {
            let x = permanent(&mut g, c);
            let y = play(
                &mut g,
                &d("Barrin, Tolarian Archmage"),
                &[],
                Pick::default(),
            );
            fresh(&mut g, x, None);
            fund(&mut g, "1");
            pop(&mut g);
            let t = g
                .battlefield
                .iter()
                .copied()
                .find(|&z| z != x && z != y)
                .unwrap();
            let mut q = pending(&mut g);
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(q.entries.iter().filter(|v| v.source == t).count(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert!(g.stack.iter().any(|e| e.object_id == t));
        }
        32714 | 32715 | 32718 | 32719 | 32722 => {
            let x = permanent(&mut g, c);
            let cmd = matches!(c.id, 32718 | 32722);
            if cmd {
                g.set_commander(x);
                g.player_mut(A).unwrap().add_commander(x);
            }
            let a = give(&mut g, "Kami of the Hunt", GY);
            let k = g.object(a).unwrap().stable_id;
            let y = discard(&mut g, x);
            let t = if c.id == 32714 { y } else { a };
            if cmd {
                apply_state_based_actions_with(&mut g, &mut Pick::default()).unwrap();
                assert_eq!(g.command_zone.len(), 1);
            }
            fresh(&mut g, x, Some(Target::Object(t)));
            assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
            if !cmd {
                assert!(g.player(A).unwrap().graveyard.contains(&y));
            }
            if c.id == 32719 {
                let mut h = g.clone();
                resolve(&mut h, decline());
                assert!(h.player(A).unwrap().graveyard.contains(&y));
                assert!(h.player(A).unwrap().graveyard.contains(&a));
            }
            resolve(
                &mut g,
                if c.id == 32715 {
                    decline()
                } else {
                    Pick::default()
                },
            );
            assert_eq!(g.exile.len(), usize::from(matches!(c.id, 32714 | 32719)));
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                if c.id == 32719 { Zone::Hand } else { GY }
            );
            assert!(g.battlefield.is_empty());
        }
        _ => unreachable!(),
    }
}
struct Order(bool);
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.contains("Jace Beleren"))
        {
            return vec![o.index];
        }
        if self.0 && c.description.to_lowercase().contains("replacement") {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
}
fn creatures(c: &Case) {
    let mut g = game();
    match c.id {
        32736 => {
            let t = add(&mut g, "Hill Giant", B);
            let x = permanent(&mut g, c);
            let y = give(&mut g, BEAR, GY);
            begin(&mut g, x);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            struct Pay(ObjectId);
            impl DecisionMaker for Pay {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                    assert!(c.max <= 2, "X exceeds available evidence");
                    c.max
                }
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(c.candidates.iter().any(|v| v.id == self.0 && v.legal));
                    vec![self.0]
                }
            }
            resolve_stack_entry_with(&mut g, &mut Pay(y))
                .unwrap()
                .expect_complete();
            assert_eq!(g.exile.len(), 1);
            fresh(&mut g, x, None);
            pop(&mut g);
            assert_eq!(g.damage_on(t), 2);
        }
        32741 => {
            let x = add(&mut g, "Shivan Dragon", A);
            g.tap(x);
            let z = spell(&mut g, c);
            fund(&mut g, "r");
            actual(&mut g, z, &mut choose(x));
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            pop(&mut g);
            assert!(g.is_tapped(x));
        }
        32748 => {
            let a = bear(&mut g);
            let b = add(&mut g, BEAR, B);
            for p in [A, B] {
                g.player_mut(p).unwrap().life = 1;
            }
            play(&mut g, &c.def, &[], Pick::default());
            for x in [a, b] {
                assert_eq!(g.damage_on(x), 1);
            }
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().life, 0);
            }
            sba(&mut g);
            for p in [A, B] {
                assert!(!g.player(p).unwrap().is_in_game());
            }
        }
        32829 | 32830 => {
            let y = bear(&mut g);
            let z = spell(&mut g, c);
            let k = g.object(z).unwrap().stable_id;
            fund(&mut g, "2w");
            let a=actions(&g,z).into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method:CastingMethod::Alternative(i),..} if c.def.alternative_casts[*i].is_bestow())).unwrap();
            act(&mut g, A, a, &mut choose(y)).unwrap();
            pop(&mut g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(x).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert!(!g.current_is_creature(x));
            let n = if c.id == 32829 {
                discard(&mut g, x);
                1
            } else {
                play(&mut g, &d("Planar Cleansing"), &[], Pick::default());
                2
            };
            all(&mut g, TriggerQueue::new());
            assert_eq!(g.stack.len(), n);
            drain(&mut g);
            assert_eq!(kind(&g, Subtype::Spirit).len(), n);
        }
        32836 | 32967 => {
            let y = bear(&mut g);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            library(&mut g);
            play(&mut g, &d("Planar Cleansing"), &[], Pick::default());
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.battlefield.contains(&y), c.id == 32836);
            if c.id == 32967 {
                fresh(&mut g, y, None);
                pop(&mut g);
                assert_eq!(hand(&g), 1);
            }
        }
        32851 | 32852 => {
            library(&mut g);
            let mut dm = Pick::default();
            let count = if c.id == 32851 { 3 } else { 1 };
            struct All;
            impl DecisionMaker for All {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    c.candidates
                        .iter()
                        .filter(|v| v.legal)
                        .take(c.max.unwrap_or(2))
                        .map(|v| v.id)
                        .collect()
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
            }
            for _ in 0..2 {
                give(&mut g, "Flying Men", Zone::Hand);
            }
            let z = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = g.object(z).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(z, A));
            resolve_stack_entry_with(&mut g, &mut All)
                .unwrap()
                .expect_complete();
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(hand(&g), 0);
            assert_eq!(g.counter_count(x, CounterType::Flying), 1);
            fresh(&mut g, x, None);
            if c.id == 32851 {
                g.add_counters(x, P, 2).unwrap();
            }
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(hand(&g), count);
        }
        32858 | 32859 => {
            let x = bear(&mut g);
            play(&mut g, &c.def, &[x], Pick::default());
            let b = add(&mut g, BEAR, B);
            begin(&mut g, x);
            block(&mut g, &[(b, x)]);
            g.turn.step = Some(Step::CombatDamage);
            let co = g.combat.clone().unwrap();
            let p =
                ironsmith::game_loop::next_combat_damage_assignment_prompt(&g, &co, false, None)
                    .unwrap();
            if c.id == 32858 {
                let mut h = g.clone();
                p.record(&mut h, &[(Target::Object(b), 2), (Target::Player(B), 3)]);
                hit(&mut h, false);
                assert!(matches!(h.player(B).unwrap().life, 15 | 20));
            }
            p.record(&mut g, &[(Target::Player(B), 5)]);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 15);
            assert_eq!(g.damage_on(b), 0);
            assert_eq!(g.damage_on(x), 2);
        }
        32923 => {
            for n in ["Forest", BEAR, "Shock", "Sol Ring"] {
                give(&mut g, n, GY);
            }
            let w = add(&mut g, "Jace Beleren", B);
            g.add_counters(w, CounterType::Loyalty, 3).unwrap();
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, None);
            resolve_stack_entry_with(&mut g, &mut Order(false))
                .unwrap()
                .expect_complete();
            let t = kind(&g, Subtype::Ooze)
                .into_iter()
                .find(|&z| z != x)
                .unwrap();
            assert_eq!(
                ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), t),
                Some(&AttackTarget::Planeswalker(w))
            );
        }
        32936 | 32937 => {
            let y = bear(&mut g);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            let k = g.object(x).unwrap().stable_id;
            let t = bear(&mut g);
            change(
                &mut g,
                t,
                Modification::AddAbility(if c.id == 32936 {
                    StaticAbility::shroud()
                } else {
                    StaticAbility::protection(ironsmith::ability::ProtectionFrom::Color(
                        ironsmith::ColorSet::RED,
                    ))
                }),
            );
            discard(&mut g, y);
            sba(&mut g);
            fresh(&mut g, x, None);
            assert!(g.stack[0].targets.is_empty());
            pop(&mut g);
            let z = g.find_object_by_stable_id(k).unwrap();
            if c.id == 32936 {
                assert_eq!(
                    g.object(z).unwrap().attached_to,
                    Some(AttachmentTarget::Object(t))
                );
            } else {
                assert_eq!(g.object(z).unwrap().zone, GY);
            }
        }
        _ => unreachable!(),
    }
}
fn infernal(c: &Case) {
    let mut g = game();
    match c.id {
        32947 => {
            let x = permanent(&mut g, c);
            for _ in 0..2 {
                add(&mut g, "Swamp", A);
            }
            step(&mut g, x, Step::Upkeep, None);
            resolve(&mut g, decline());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            assert!(!g.is_tapped(x));
            assert_eq!(g.current_controller(x), Some(A));
        }
        32948 => {
            for take in [false, true] {
                let mut h = game();
                let x = permanent(&mut h, c);
                step(&mut h, x, Step::Upkeep, None);
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(x),
                        decline: !take,
                        ..Default::default()
                    },
                );
                assert!(h.is_tapped(x));
                assert_eq!(h.current_controller(x), Some(if take { B } else { A }));
            }
        }
        32950..=32952 => {
            let y = bear(&mut g);
            for _ in 0..2 {
                add(&mut g, "Swamp", A);
            }
            let z = spell(&mut g, c);
            fund(&mut g, "1b");
            let n = u32::from(c.id == 32951);
            let mut dm = Pick {
                number: Some(n),
                target: (n > 0).then_some(Target::Object(y)),
                decline: n == 0,
                ..Default::default()
            };
            actual(&mut g, z, &mut dm);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(hand(&g), n as usize);
            assert_eq!(kind(&g, Subtype::Swamp).len(), 2 - n as usize);
            assert_eq!(g.stack[0].targets.len(), n as usize);
            pop(&mut g);
            assert_eq!(g.damage_on(y), n);
        }
        32974 => {
            for gone in [false, true] {
                let mut h = game();
                let x = permanent(&mut h, c);
                let k = h.object(x).unwrap().stable_id;
                begin(&mut h, x);
                step(&mut h, x, Step::End, None);
                if gone {
                    discard(&mut h, x);
                }
                pop(&mut h);
                let z = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    h.object(z).unwrap().zone,
                    if gone { GY } else { Zone::Library }
                );
            }
        }
        32978..=32980 => {
            let x = bear(&mut g);
            let y = add(&mut g, BEAR, if c.id == 32979 { A } else { B });
            let z = spell(&mut g, c);
            fund(&mut g, "r");
            let hurt = |h: &mut GameState, id| {
                let p = h.current_controller(id).unwrap();
                h.push_to_stack(StackEntry::ability(
                    id,
                    p,
                    vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A))],
                ));
                pop(h);
            };
            hurt(&mut g, x);
            hurt(&mut g, x);
            assert!(actions(&g, z).is_empty());
            hurt(&mut g, y);
            assert_eq!(g.player(A).unwrap().life, 17);
            actual(&mut g, z, &mut choose(y));
            pop(&mut g);
            assert_eq!(g.damage_on(y), 4);
        }
        32983..=32985 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 13).unwrap();
            pt(&mut g, x, 19, 19);
            let t = creature(&mut g, "Damage witness", 1, 50);
            if c.id == 32984 {
                let mut h = g.clone();
                h.add_counters(x, P, 1).unwrap();
                pt(&mut h, x, 20, 20);
                assert!(pending(&mut h).entries.is_empty());
                activate(&mut h, x, 0, "r", None);
                pop(&mut h);
                pt(&mut h, x, 21, 20);
                assert!(pending(&mut h).entries.is_empty());
            }
            for i in 1..=if c.id == 32983 { 2 } else { 1 } {
                activate(&mut g, x, 0, "r", None);
                assert!(g.stack.last().unwrap().targets.is_empty());
                pop(&mut g);
                assert_eq!(g.current_power(x), Some(20));
                fresh(&mut g, x, Some(Target::Object(t)));
                assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
                pop(&mut g);
                assert_eq!(g.damage_on(t), i * 20);
                if c.id == 32983 && i == 1 {
                    g.remove_counters(x, P, 1, None, None);
                    assert_eq!(g.current_power(x), Some(19));
                }
            }
        }
        32995 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Library);
            let k = g.object(s).unwrap().stable_id;
            g.create_object_from_definition(&d(BEAR), B, Zone::Library);
            let x = add(&mut g, "Ghoulcaller's Bell", A);
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(y).unwrap().zone, GY);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            fresh(&mut g, y, None);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        _ => unreachable!(),
    }
}
fn twins(g: &mut GameState, x: ObjectId, y: ObjectId) {
    for z in [x, y] {
        g.remove_summoning_sickness(z);
    }
    attack(g, &[x, y]);
}
fn talent(g: &mut GameState, c: &Case) {
    let x = permanent(g, c);
    assert!(g.set_class_level(x, 3));
    g.refresh_continuous_state().unwrap();
}
fn final_group(c: &Case) {
    let mut g = game();
    match c.id {
        33021 | 33022 => {
            let x = bear(&mut g);
            let y = bear(&mut g);
            let s = play(&mut g, &c.def, &[x], Pick::default());
            let a = add(&mut g, BEAR, B);
            let b = add(&mut g, BEAR, B);
            begin(&mut g, x);
            let q = block(&mut g, &[(a, x), (b, x)]);
            all(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            if c.id == 33022 {
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(y)));
            }
            drain(&mut g);
            phase(&mut g, Step::EndCombat);
            drain(&mut g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
            phase(&mut g, Step::End);
            drain(&mut g);
            assert_eq!(g.counter_count(x, P), 2);
            assert_eq!(g.counter_count(y, P), 0);
        }
        33036 => {
            let a = add(&mut g, BEAR, B);
            let b = add(&mut g, "Hill Giant", B);
            for z in [a, b] {
                let x = play(&mut g, &c.def, &[z], Pick::default());
                fresh(&mut g, x, None);
                pop(&mut g);
            }
            let mut results = vec![];
            for reverse in [false, true] {
                let mut h = g.clone();
                let z = h.create_object_from_definition(&d("Flying Men"), A, Zone::Stack);
                let key = h.object(z).unwrap().stable_id;
                h.push_to_stack(StackEntry::new(z, A));
                resolve_stack_entry_with(&mut h, &mut Order(reverse))
                    .unwrap()
                    .expect_complete();
                h.refresh_continuous_state().unwrap();
                results.push(
                    h.current_power(h.find_object_by_stable_id(key).unwrap())
                        .unwrap(),
                );
            }
            results.sort();
            assert_eq!(results, vec![2, 3]);
        }
        33067 | 33103 => {
            library(&mut g);
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Mistblade Shinobi", A);
            let t = add(&mut g, if c.id == 33067 { "Hill Giant" } else { BEAR }, B);
            let k = g.object(t).unwrap().stable_id;
            let other = if c.id == 33067 { y } else { bear(&mut g) };
            twins(&mut g, x, other);
            block(&mut g, &[(t, if c.id == 33067 { x } else { other })]);
            let q = hit(&mut g, false);
            sba(&mut g);
            if c.id == 33067 {
                assert!(!g.battlefield.contains(&x));
                stack(&mut g, q, x, 1, None);
                pop(&mut g);
                assert_eq!(hand(&g), 1);
            } else {
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(z).unwrap().zone, GY);
                stack(&mut g, q, x, 1, Some(Target::Object(z)));
                pop(&mut g);
                let v = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(v).unwrap().zone, BF);
                assert_eq!(g.current_controller(v), Some(A));
            }
        }
        33096 => {
            let x = permanent(&mut g, c);
            let y = g.create_token_object_from_definition(
                &ironsmith::cards::tokens::powerstone_token_definition(),
                A,
                BF,
            );
            let z = give(&mut g, "Dark Ritual", Zone::Hand);
            for id in [y, x] {
                let i=g.current_abilities(id).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(v) if v.is_runtime_mana_ability(&g,id,A))).unwrap();
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g, A, id, i, &mut First,
                )
                .unwrap();
            }
            assert_eq!(g.player(A).unwrap().mana_pool.black, 1);
            actual(&mut g, z, &mut Pick::default());
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.black, 3);
        }
        33110 | 33111 => {
            let s = permanent(&mut g, c);
            let x = add(&mut g, "Flying Men", A);
            begin(&mut g, x);
            block(&mut g, &[]);
            let set = |n: i32| Modification::SetPowerToughness {
                power: n.into(),
                toughness: n.into(),
                sublayer: ironsmith::continuous::PtSublayer::Setting,
            };
            if c.id == 33111 {
                change(&mut g, x, set(2));
                g.add_counters(x, P, 1).unwrap();
                boost(&mut g, x);
                change(&mut g, x, Modification::SwitchPowerToughness);
            }
            activate(&mut g, s, 0, "2ub", None);
            pop(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            if c.id == 33110 {
                pt(&mut g, x, 4, 1);
            } else {
                pt(&mut g, x, 5, 8);
                change(&mut g, x, set(7));
                pt(&mut g, x, 11, 11);
            }
        }
        33120 => {
            let x = add(&mut g, "Colossal Dreadmaw", A);
            begin(&mut g, x);
            block(&mut g, &[]);
            for def in [&d("Mending Hands"), &c.def] {
                let z = g.create_object_from_definition(def, B, Zone::Stack);
                let mut e = StackEntry::new(z, B);
                if def.card.name == "Mending Hands" {
                    e.targets.push(Target::Player(B));
                }
                g.push_to_stack(e);
                pop(&mut g);
            }
            let mut results = vec![];
            for reverse in [false, true] {
                let mut h = g.clone();
                h.turn.step = Some(Step::CombatDamage);
                let co = h.combat.clone().unwrap();
                ironsmith::game_loop::execute_combat_damage_step_with_dm(
                    &mut h,
                    &co,
                    false,
                    &mut Order(reverse),
                );
                assert_eq!(h.player(B).unwrap().life, 20);
                results.push(kind(&h, Subtype::Inkling).len());
            }
            results.sort();
            assert_eq!(results, vec![2, 6]);
        }
        33139 => {
            talent(&mut g, c);
            let x = play(&mut g, &d("Arcbound Worker"), &[], Pick::default());
            assert_eq!(g.counter_count(x, P), 2);
            let z = g.create_object_from_definition(&d("Arcbound Worker"), B, Zone::Stack);
            let k = g.object(z).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(z, B));
            pop(&mut g);
            assert_eq!(
                g.counter_count(g.find_object_by_stable_id(k).unwrap(), P),
                1
            );
        }
        33140 => {
            talent(&mut g, c);
            add(&mut g, "Hardened Scales", A);
            let x = bear(&mut g);
            let mut results = vec![];
            for reverse in [false, true] {
                let mut h = g.clone();
                let z = h.create_object_from_definition(&d("Battlegrowth"), A, Zone::Stack);
                h.push_to_stack(StackEntry::new(z, A).with_targets(vec![Target::Object(x)]));
                resolve_stack_entry_with(&mut h, &mut Order(reverse))
                    .unwrap()
                    .expect_complete();
                results.push(h.counter_count(x, P));
            }
            results.sort();
            assert_eq!(results, vec![3, 4]);
        }
        33144 => {
            for one in [false, true] {
                let mut h = game();
                if one {
                    bear(&mut h);
                }
                let s = spell(&mut h, c);
                fund(&mut h, "b");
                actual(&mut h, s, &mut Pick::default());
                pop(&mut h);
                assert!(h.battlefield.is_empty());
                assert_eq!(h.player(A).unwrap().graveyard.len(), 1 + usize::from(one));
                assert!(h.player(B).unwrap().graveyard.is_empty());
            }
        }
        33147 => {
            for separate in [false, true] {
                let mut h = game();
                let x = permanent(&mut h, c);
                let y = bear(&mut h);
                h.add_counters(x, P, 4).unwrap();
                if separate {
                    hit_object(&mut h, y, x, 1);
                    hit_object(&mut h, y, x, 2);
                } else {
                    hit_object(&mut h, y, x, 3);
                }
                let q = pending(&mut h);
                stack(&mut h, q, x, usize::from(!separate), None);
                drain(&mut h);
                assert_eq!(kind(&h, Subtype::Clue).len(), usize::from(!separate));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "before" => before(c),
        "creatures" => creatures(c),
        "infernal" => infernal(c),
        "final" => final_group(c),
        _ => unreachable!(),
    }
}
