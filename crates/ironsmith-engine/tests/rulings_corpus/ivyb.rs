//! Ice Floe through In Search of Greatness.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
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
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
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

const M: CounterType = CounterType::MinusOneMinusOne;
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
fn dies(g: &mut GameState, x: ObjectId) {
    let k = g.object(x).unwrap().stable_id;
    sba(g);
    assert_eq!(
        g.object(g.find_object_by_stable_id(k).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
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
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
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
fn cast_p(g: &mut GameState, p: PlayerId, z: ObjectId, t: Option<Target>) {
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z))
        .unwrap();
    act(
        g,
        p,
        a,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
fn untap(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
    g.refresh_continuous_state().unwrap();
}
fn ice(c: &Case) {
    let mut g = game();
    let y = add(&mut g, BEAR, B);
    match c.id {
        32082 | 32085 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(y);
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut q,
                &[AttackerDeclaration {
                    creature: y,
                    target: AttackTarget::Player(A),
                }],
            )
            .unwrap();
            g.combat = Some(co);
            assert!(g.is_tapped(y));
            activate(&mut g, x, 0, "", Some(y));
            pop(&mut g);
            assert!(g.is_tapped(x));
            change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
            untap(&mut g, B);
            assert!(g.is_tapped(y));
            g.untap(x);
            untap(&mut g, B);
            assert!(!g.is_tapped(y));
        }
        32097 => {
            assert!(!g.is_tapped(y));
            let x = play(&mut g, &c.def, &[y], Pick::default());
            assert_eq!(
                g.object(x).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert!(!g.is_tapped(y));
            g.tap(y);
            untap(&mut g, B);
            assert!(g.is_tapped(y));
        }
        32108 => {
            let artifact = add(&mut g, "Sol Ring", B);
            let x = play(&mut g, &c.def, &[], Pick::default());
            fresh(&mut g, x, Some(Target::Player(B)));
            pop(&mut g);
            for z in [y, artifact] {
                assert!(!g.is_tapped(z));
                g.tap(z);
            }
            untap(&mut g, B);
            assert!(g.is_tapped(y) && g.is_tapped(artifact));
        }
        32142 => {
            let a = bear(&mut g);
            g.add_counters(a, P, 3).unwrap();
            g.tap(a);
            let k = g.object(a).unwrap().stable_id;
            let x = entry(&mut g, c, Some(a));
            let _ = x;
            pop(&mut g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(a, z);
            assert!(!g.is_tapped(z));
            pt(&mut g, z, 2, 2);
        }
        32143 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            play(&mut g, &d("Twiddle"), &[y], Pick::default());
            assert!(g.is_tapped(y));
            let q = pending(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), 1);
            g.untap(y);
            let z = add(&mut g, "Tangle Wire", A);
            g.add_counters(z, CounterType::Fade, 1).unwrap();
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, z, 1, None);
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            assert!(g.is_tapped(y));
            assert!(pending(&mut g).entries.iter().all(|e| e.source != x));
        }
        32153 => {
            let other = PlayerId(2);
            let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            h.turn.active_player = A;
            h.turn.phase = Phase::FirstMain;
            h.turn.step = None;
            let x = permanent(&mut h, c);
            for (n, p) in [B, other, B, other].into_iter().enumerate() {
                let z = h.create_object_from_definition(&d("Lightning Bolt"), p, Zone::Hand);
                h.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 1);
                cast_p(&mut h, p, z, Some(Target::Player(A)));
                if h.stack.len() == 1 {
                    let q = pending(&mut h);
                    stack(&mut h, q, x, usize::from(n > 1), None);
                }
                assert_eq!(h.stack.len(), 1 + usize::from(n > 1));
                if n > 1 {
                    pop(&mut h);
                }
                pop(&mut h);
                assert_eq!(h.player(p).unwrap().life, if n > 1 { 16 } else { 20 });
            }
        }
        32165 | 32166 => {
            let x = permanent(&mut g, c);
            let mut h = g.clone();
            h.turn.phase = Phase::Ending;
            h.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut h, &mut q);
            stack(&mut h, q, x, 0, None);
            if c.id == 32165 {
                let z = g.move_object_by_effect(y, GY).unwrap();
                out(&mut g, z);
            } else {
                play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
                let t = kind(&g, Subtype::Soldier)[0];
                g.move_object_by_effect(t, GY).unwrap();
                sba(&mut g);
            }
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
        }
        _ => unreachable!(),
    }
}
fn idol(c: &Case) {
    let mut g = game();
    match c.id {
        32231 => {
            // CR 613.6 preserves the layer-four type change. The ability
            // grant uses the permanent's timestamp (613.7a). Adding the
            // eighth counter restamps only the counters (613.7c), so a
            // later removal wins in layer six in either order. Include the
            // unmodified permanent to check that annihilator can trigger.
            for (remove_before, remove_after) in [(false, false), (true, false), (false, true)] {
                let mut h = game();
                let x = permanent(&mut h, c);
                h.add_counters(x, P, 7).unwrap();
                assert!(!h.current_is_creature(x));
                if remove_before {
                    change(&mut h, x, Modification::RemoveAllAbilities);
                }
                h.add_counters(x, P, 1).unwrap();
                h.refresh_continuous_state().unwrap();
                if remove_after {
                    change(&mut h, x, Modification::RemoveAllAbilities);
                }
                assert!(
                    h.current_is_creature(x)
                        && h.current_has_subtype(x, Subtype::Eldrazi)
                        && h.object_has_card_type(x, CardType::Artifact)
                );
                pt(&mut h, x, 8, 8);
                h.remove_summoning_sickness(x);
                let q = attack(&mut h, &[x]);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == x).count(),
                    usize::from(!remove_before && !remove_after)
                );
            }
        }
        32233 => {
            let x = permanent(&mut g, c);
            let watcher = add(&mut g, "Resourceful Defense", A);
            let target = bear(&mut g);
            g.add_counters(x, P, 8).unwrap();
            pt(&mut g, x, 8, 8);
            g.add_counters(x, M, 8).unwrap();
            dies(&mut g, x);
            fresh(&mut g, watcher, Some(Target::Object(target)));
            pop(&mut g);
            assert_eq!(g.counter_count(target, P), 8);
            assert_eq!(g.counter_count(target, M), 8);
        }
        32236 => {
            library(&mut g);
            let mut h = g.clone();
            let t = permanent(&mut h, c);
            assert!(action(&h, t, 0).is_none());
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            let x = permanent(&mut g, c);
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        32270 => {
            for _ in 0..3 {
                give(&mut g, BEAR, Zone::Library);
            }
            play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(g.exile.len(), 3);
            let y = g.exile[0];
            assert!(actions(&g, y).is_empty());
            fund(&mut g, "1g");
            assert!(!actions(&g, y).is_empty());
        }
        32312 => {
            for p in [A, B] {
                for _ in 0..4 {
                    g.create_object_from_definition(&d(BEAR), p, GY);
                }
            }
            struct One;
            impl DecisionMaker for One {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    ctx: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(ctx.min <= 1);
                    ctx.candidates
                        .iter()
                        .filter(|v| v.legal)
                        .map(|v| v.id)
                        .take(1)
                        .collect()
                }
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            resolve_stack_entry_with(&mut g, &mut One)
                .unwrap()
                .expect_complete();
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().hand.len(), 1);
            }
        }
        32317 | 32318 => {
            for face in &c.faces {
                let mut h = game();
                for a in &c.faces {
                    h.register_linked_face_definition(a);
                }
                let x = h.create_object_from_definition(face, A, BF);
                change(
                    &mut h,
                    x,
                    Modification::AddAbility(StaticAbility::lifelink()),
                );
                let a = bear(&mut h);
                hit_object(&mut h, a, x, 7);
                dies(&mut h, x);
                fresh(&mut h, x, Some(Target::Player(B)));
                pop(&mut h);
                assert_eq!(h.player(B).unwrap().life, 13);
                assert_eq!(h.player(A).unwrap().life, 27);
            }
        }
        32321 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            let t = give(&mut g, "Hill Giant", GY);
            let k = g.object(t).unwrap().stable_id;
            g.add_counters(y, CounterType::Named("impostor".into()), 1)
                .unwrap();
            let z = g.move_object_by_effect(y, GY).unwrap();
            fresh(&mut g, x, Some(Target::Object(t)));
            pop(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                BF
            );
            assert!(!g.player(A).unwrap().graveyard.contains(&z));
        }
        32351 => {
            for n in [6, 7] {
                let mut h = game();
                for _ in 0..n {
                    give(&mut h, BEAR, GY);
                }
                play(&mut h, &c.def, &[], Pick::default());
                assert_eq!(kind(&h, Subtype::Spirit).len(), usize::from(n == 7));
            }
        }
        32374 => {
            let y = bear(&mut g);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            let z = give(&mut g, "Giant Growth", Zone::Hand);
            fund(&mut g, "g");
            cast_p(&mut g, A, z, Some(Target::Object(y)));
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            pop(&mut g);
            assert!(!g.battlefield.contains(&x));
            pt(&mut g, y, 2, 2);
            pop(&mut g);
            pt(&mut g, y, 5, 5);
        }
        32381 => {
            let x = permanent(&mut g, c);
            let y = give(&mut g, "Black Knight", Zone::Hand);
            let k = g.object(y).unwrap().stable_id;
            fund(&mut g, "bb");
            let a = action(&g, x, 0).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    number: Some(2),
                    ..Default::default()
                },
            )
            .unwrap();
            let budget = &g.stack.last().unwrap().activation_mana_budget;
            assert!(budget.can_pay(d("Black Knight").card.mana_cost.as_ref().unwrap()));
            assert!(!budget.can_pay(d("White Knight").card.mana_cost.as_ref().unwrap()));
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(z).unwrap().zone,
                Zone::Stack,
                "mask choice was not cast"
            );
            assert!(matches!(
                g.stack.last().unwrap().casting_method,
                ironsmith::alternative_cast::CastingMethod::FaceDown
            ));
            assert!(!g.physical_card_viewable_by(z, B));
            play(&mut g, &d("Counterspell"), &[z], Pick::default());
            let card = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(card).unwrap().zone, GY);
            assert!(g.physical_card_viewable_by(card, B));
        }
        _ => unreachable!(),
    }
}
fn illusory(c: &Case) {
    let mut g = game();
    match c.id {
        32389 | 32390 => {
            struct Land(bool);
            impl DecisionMaker for Land {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(v) = c
                        .options
                        .iter()
                        .find(|v| v.legal && v.description == "Forest")
                    {
                        assert!(!c.options.iter().any(|v| v.legal
                            && matches!(v.description.as_str(), "Snow" | "Island of Wak-Wak")));
                        self.0 = true;
                        vec![v.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            add(&mut g, "Forest", B);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            // Resolve the landwalk trigger independently of cumulative upkeep.
            q.entries.retain(|e| e.source == x);
            assert_eq!(q.entries.len(), 2);
            q.entries.remove(0);
            stack(&mut g, q, x, 1, None);
            let mut dm = Land(false);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.0);
            g.refresh_continuous_state().unwrap();
            assert!(!ironsmith::can_block(
                g.object(x).unwrap(),
                g.object(y).unwrap(),
                &g
            ));
        }
        32394 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Shivan Dragon", A);
            g.attach_object_to_target(x, AttachmentTarget::Object(y));
            activate(&mut g, y, 0, "r", None);
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pt(&mut g, y, 6, 5);
            pop(&mut g);
            pt(&mut g, y, 7, 5);
        }
        32401..=32403 => {
            use super::myriad::attacks;
            let other = PlayerId(2);
            let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = A;
            let x = bear(&mut g);
            let y = bear(&mut g);
            g.remove_summoning_sickness(y);
            begin(&mut g, x);
            block(&mut g, &[]);
            let z = g.create_object_from_definition(&c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(z, B));
            pop(&mut g);
            assert!(!g.is_tapped(x));
            g.combat = None;
            // Enter the actual scheduled combat. Its order identifies
            // which restrictions start at this combat.
            ironsmith::turn::advance_phase(&mut g).unwrap();
            assert_eq!(g.turn.phase, Phase::Combat);
            g.turn.step = Some(Step::DeclareAttackers);
            g.refresh_continuous_state().unwrap();
            assert!(attacks(&g, &[(x, other)]));
            assert!(!attacks(&g, &[]));
            assert!(!attacks(&g, &[(x, B)]));
            match c.id {
                32401 => assert!(attacks(&g, &[(x, other), (y, B)])),
                32402 => {
                    add(&mut g, "Ghostly Prison", other);
                    g.refresh_continuous_state().unwrap();
                    assert!(attacks(&g, &[]));
                }
                _ => {
                    g.tap(x);
                    assert!(attacks(&g, &[]));
                    assert!(!attacks(&g, &[(x, other)]));
                }
            }
        }
        32409 => {
            let x = entry(&mut g, c, None);
            pop(&mut g);
            change(&mut g, x, Modification::ChangeController(B));
            assert_eq!(g.current_controller(x), Some(B));
            assert_eq!(g.player(A).unwrap().life, 40);
            assert!(pending(&mut g).entries.is_empty());
            out(&mut g, x);
            fresh(&mut g, x, None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 40);
            assert_eq!(g.player(B).unwrap().life, 0);
        }
        32411 => {
            for n in 1..=6u32 {
                let mut g = game();
                for _ in 0..6 {
                    g.create_object_from_definition(&d(BEAR), B, Zone::Library);
                }
                let x = add(&mut g, "Colossal Dreadmaw", A);
                let b = g.create_object_from_definition(&c.def, B, BF);
                begin(&mut g, x);
                block(&mut g, &[(b, x)]);
                g.turn.step = Some(Step::CombatDamage);
                let co = g.combat.clone().unwrap();
                let p = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                    &g, &co, false, None,
                )
                .unwrap();
                let mut v = vec![(Target::Object(b), n)];
                if n < 6 {
                    v.push((Target::Player(B), 6 - n));
                }
                p.record(&mut g, &v);
                let q = hit(&mut g, false);
                stack(&mut g, q, b, 1, None);
                sba(&mut g);
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().hand.len(), n as usize);
                assert_eq!(g.player(B).unwrap().life, 14 + n as i32);
            }
        }
        32415 | 32417 | 32418 => {
            let b = add(&mut g, BEAR, B);
            let x = play(&mut g, &c.def, &[b], Pick::default());
            assert_eq!(g.current_controller(b), Some(A));
            let z = g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            let y = g.move_object_by_effect(z, BF).unwrap();
            if c.id != 32417 {
                change(
                    &mut g,
                    y,
                    Modification::AddAbility(if c.id == 32418 {
                        StaticAbility::shroud()
                    } else {
                        StaticAbility::protection(ironsmith::ability::ProtectionFrom::Color(
                            ironsmith::ColorSet::BLUE,
                        ))
                    }),
                );
            }
            fresh(&mut g, x, None);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            let (old, new) = if c.id == 32415 { (y, b) } else { (b, y) };
            assert_eq!(
                g.object(x).unwrap().attached_to,
                Some(AttachmentTarget::Object(new))
            );
            assert_eq!(g.current_controller(new), Some(A));
            assert_eq!(g.current_controller(old), Some(B));
        }
        _ => unreachable!(),
    }
}
fn immortal(c: &Case) {
    let mut g = game();
    match c.id {
        32436 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(y));
            pop(&mut g);
            assert_eq!(g.counter_count(y, P), 1);
        }
        32438 => {
            let x = permanent(&mut g, c);
            assert!(!g.is_tapped(x));
            assert!(action(&g, x, 0).is_none());
            assert!(pending(&mut g).entries.is_empty());
            g.remove_summoning_sickness(x);
            let q = attack(&mut g, &[x]);
            assert!(g.is_tapped(x));
            let mut q = q;
            for e in pending(&mut g).entries {
                q.add(e);
            }
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
        }
        32443 => {
            permanent(&mut g, c);
            let y = bear(&mut g);
            change(
                &mut g,
                y,
                Modification::AddSubtypes(vec![Subtype::Werewolf]),
            );
            g.update_cant_effects();
            assert!(!g.can_transform(y));
            change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Human]));
            g.update_cant_effects();
            assert!(g.can_transform(y));
        }
        32447 => {
            let x = play(&mut g, &c.def, &[], Pick::default());
            fund(&mut g, "rr");
            for n in [0, 2] {
                let s = give(&mut g, "Shock", Zone::Hand);
                cast_p(&mut g, A, s, Some(Target::Player(B)));
                if g.stack.len() == n + 1 {
                    fresh(&mut g, x, Some(Target::Player(B)));
                }
                assert_eq!(g.stack.len(), n + 2);
            }
            for life in [19, 17, 16, 14] {
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, life);
            }
            assert_eq!(g.counter_count(x, CounterType::Doom), 3);
        }
        32454 | 32455 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            let cycle = c.id == 32454;
            let y = if cycle {
                library(&mut g);
                give(&mut g, "Street Wraith", Zone::Hand)
            } else {
                add(&mut g, "Shivan Dragon", A)
            };
            activate(&mut g, y, 0, if cycle { "" } else { "r" }, None);
            if g.stack.len() == 1 {
                let q = pending(&mut g);
                stack(&mut g, q, x, usize::from(!cycle), None);
            }
            assert_eq!(g.stack.len(), if cycle { 1 } else { 2 });
            if cycle {
                pop(&mut g);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.player(A).unwrap().life, 18);
            } else {
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, 19);
                pt(&mut g, y, 5, 5);
                pop(&mut g);
                pt(&mut g, y, 6, 5);
            }
        }
        32457 | 32458 | 32462 => {
            let x = permanent(&mut g, c);
            if c.id == 32458 {
                add(&mut g, "Platinum Angel", A);
                g.update_cant_effects();
            }
            let (entries, active) = ironsmith::triggers::check_state_triggers(&g, &[]);
            *g.effect_store.active_state_trigger_conditions = active;
            let mut q = TriggerQueue::new();
            for e in entries {
                q.add(e);
            }
            stack(&mut g, q, x, 1, None);
            assert!(
                ironsmith::triggers::check_state_triggers(&g, &[])
                    .0
                    .is_empty()
            );
            if c.id == 32462 {
                give(&mut g, BEAR, GY);
                pop(&mut g);
                assert!(!g.player(A).unwrap().is_in_game());
            } else {
                if c.id == 32457 {
                    g.pop_from_stack().unwrap();
                } else {
                    pop(&mut g);
                }
                assert!(g.player(A).unwrap().is_in_game());
                // Resolution checkpoints may already have queued the new trigger.
                let q = pending(&mut g);
                let fresh = ironsmith::triggers::check_state_triggers(&g, &q.entries).0;
                assert_eq!(
                    q.entries
                        .iter()
                        .chain(fresh.iter())
                        .filter(|entry| entry.source == x)
                        .count(),
                    1
                );
            }
        }
        32461 => {
            for _ in 0..3 {
                give(&mut g, BEAR, GY);
            }
            let x = permanent(&mut g, c);
            g.refresh_continuous_state().unwrap();
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::deal_damage(5, ChooseSpec::SpecificPlayer(A))],
            ));
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.player(A).unwrap().graveyard.is_empty());
            assert_eq!(g.exile.len(), 3);
        }
        32464 => {
            let y = give(&mut g, "Rock Hydra", GY);
            let k = g.object(y).unwrap().stable_id;
            give(&mut g, "Hill Giant", GY);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(2);
            let mut e = StackEntry::new(s, A);
            e.x_value = Some(2);
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                BF
            );
            assert_eq!(g.battlefield.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn impulse(c: &Case) {
    let mut g = game();
    match c.id {
        32528 => {
            let x = permanent(&mut g, c);
            let mut control = g.clone();
            step(&mut control, x, Step::End, None);
            pop(&mut control);
            assert_eq!(control.player(A).unwrap().life, 18);
            let y = give(&mut g, BEAR, Zone::Hand);
            fund(&mut g, "1g");
            actual(&mut g, y, &mut Pick::default());
            let y = g.stack[0].object_id;
            let z = g.create_object_from_definition(&d("Counterspell"), B, Zone::Stack);
            let mut e = StackEntry::new(z, B);
            e.targets.push(Target::Object(y));
            g.push_to_stack(e);
            pop(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, x, 0, None);
        }
        32536 => {
            for leaves in [false, true] {
                let mut h = game();
                let x = permanent(&mut h, c);
                let p = h.current_power(x).unwrap();
                let y = add(&mut h, "Shivan Dragon", A);
                let a = action(&h, x, 0).unwrap();
                act(
                    &mut h,
                    A,
                    a,
                    &mut Pick {
                        choice: Some(y),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(h.is_tapped(y));
                boost(&mut h, y);
                if leaves {
                    out(&mut h, y);
                }
                pop(&mut h);
                assert_eq!(h.current_power(x), Some(p + 8));
                if !leaves {
                    boost(&mut h, y);
                    assert_eq!(h.current_power(x), Some(p + 8));
                }
            }
        }
        32537 => {
            let x = permanent(&mut g, c);
            for i in 0..7 {
                add(&mut g, "Forest", if i < 3 { A } else { B });
            }
            step(&mut g, x, Step::Upkeep, None);
            resolve(
                &mut g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(g.battlefield.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 4);
        }
        32565 => {
            for n in [2, 3] {
                let mut h = game();
                for _ in 0..n {
                    give(&mut h, BEAR, GY);
                }
                let m = give(&mut h, "Mortivore", Zone::Library);
                entry(&mut h, c, None);
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(m),
                        ..Default::default()
                    },
                );
                assert_eq!(hand(&h), usize::from(n == 2));
            }
        }
        32602 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Isamaru, Hound of Konda", A);
            assert!(g.current_has_supertype(y, Supertype::Legendary));
            begin(&mut g, y);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            let t = g
                .battlefield
                .iter()
                .copied()
                .find(|&z| z != x && z != y)
                .unwrap();
            assert!(!g.current_has_supertype(t, Supertype::Legendary));
            let z = add(&mut g, "Hill Giant", A);
            super::prepare::copy_as(&mut g, z, t);
            pt(&mut g, z, 2, 2);
            assert!(!g.current_has_supertype(z, Supertype::Legendary));
        }
        32619 => {
            let stop = give(&mut g, "Island", Zone::Library);
            let giant = give(&mut g, "Hill Giant", Zone::Library);
            let k = g.object(giant).unwrap().stable_id;
            let y = give(&mut g, "Endless One", Zone::Library);
            let key = g.object(y).unwrap().stable_id;
            fund(&mut g, "5");
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    number: Some(4),
                    choice: Some(y),
                    ..Default::default()
                },
            );
            assert_eq!(g.next_draw_card(A), Some(stop));
            let spell = g.find_object_by_stable_id(key).unwrap();
            let giant = g.find_object_by_stable_id(k).unwrap();
            assert!(matches!(
                g.object(giant).unwrap().zone,
                Zone::Stack | Zone::Exile
            ));
            assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
            assert_eq!(g.object(spell).unwrap().x_value.unwrap_or(0), 0);
        }
        32628 => {
            let z = give(&mut g, "Forest", Zone::Library);
            let y = give(&mut g, "Island", Zone::Library);
            for _ in 0..4 {
                give(&mut g, BEAR, Zone::Library);
            }
            play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(hand(&g), 1);
            assert_eq!(g.next_draw_card(A), Some(y));
            out(&mut g, y);
            assert_eq!(g.next_draw_card(A), Some(z));
        }
        32630 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            let z = bear(&mut g);
            g.remove_summoning_sickness(y);
            g.remove_summoning_sickness(z);
            let q = attack(&mut g, &[y, z]);
            stack(&mut g, q, x, 2, None);
            assert_eq!(g.stack.len(), 2);
        }
        32656 | 32657 => {
            for n in [
                "Llanowar Elves",
                "Sol Ring",
                "Shock",
                "Forest",
                "Wild Growth",
                "Runeclaw Bear",
            ] {
                let mut h = game();
                let x = permanent(&mut h, c);
                let land = add(&mut h, "Forest", A);
                let y = give(&mut h, n, Zone::Hand);
                let k = h.object(y).unwrap().stable_id;
                let z = bear(&mut h);
                step(&mut h, x, Step::Upkeep, None);
                out(&mut h, z);
                resolve(
                    &mut h,
                    Pick {
                        choice: Some(y),
                        target: if n == "Wild Growth" {
                            Some(Target::Object(land))
                        } else {
                            None
                        },
                        ..Default::default()
                    },
                );
                assert_eq!(
                    h.object(h.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if matches!(n, "Llanowar Elves" | "Sol Ring" | "Wild Growth") {
                        Zone::Stack
                    } else {
                        Zone::Hand
                    },
                    "{n}"
                );
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ice" => ice(c),
        "idol" => idol(c),
        "illusory" => illusory(c),
        "immortal" => immortal(c),
        "impulse" => impulse(c),
        _ => unreachable!(),
    }
}
