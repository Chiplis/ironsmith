//! Jace’s Erasure through Jyoti, Moag Ancient.
use super::myriad::{act, fund};
use super::*;

use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, execute_combat_damage_step,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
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
        if c.is_x_value {
            return self.number.unwrap_or(1).clamp(c.min, c.max);
        }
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
fn spell(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Hand)
}
use Target::{Object as O, Player as Pl};
fn enter(g: &mut GameState, c: &Case, t: Option<Target>) -> ObjectId {
    let s = play(g, &c.def, &[], Pick::default());
    fresh(g, s, t);
    s
}
fn link(g: &mut GameState, c: &Case) {
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
}
fn back(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.faces[1], A, BF)
}
fn ours(g: &mut GameState, n: &str) -> ObjectId {
    add(g, n, A)
}
fn opp(g: &mut GameState, n: &str) -> ObjectId {
    add(g, n, B)
}
fn token(g: &GameState) -> ObjectId {
    g.battlefield
        .iter()
        .copied()
        .find(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .unwrap()
}
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const ST: Zone = Zone::Stack;
fn main_phase(g: &mut GameState, p: PlayerId) {
    g.turn.phase = Phase::NextMain;
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.step = None;
    g.combat = None;
    g.refresh_continuous_state().unwrap();
}
fn field(g: &mut GameState, s: ObjectId) -> ObjectId {
    g.move_object_by_effect(s, BF).unwrap()
}
fn dead(g: &mut GameState, s: ObjectId) -> ObjectId {
    g.move_object_by_effect(s, GY).unwrap()
}
fn draw(g: &mut GameState, x: ObjectId) {
    g.push_to_stack(StackEntry::ability(x, A, vec![Effect::draw(1)]));
    pop(g);
}
fn phase(g: &mut GameState, st: Step) {
    g.turn.phase = match st {
        Step::Upkeep => Phase::Beginning,
        Step::End => Phase::Ending,
        _ => Phase::Combat,
    };
    g.turn.step = Some(st);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    all(g, q);
}
fn loyalty(g: &mut GameState, x: ObjectId, k: usize, t: Option<ObjectId>) {
    g.add_counters(x, CounterType::Loyalty, 11).unwrap();
    activate(g, x, k, "", t);
    pop(g);
}
fn combat(g: &mut GameState, x: ObjectId) {
    begin(g, x);
    let q = hit(g, false);
    stack(g, q, x, 1, None);
}
fn ready(g: &mut GameState, x: ObjectId) {
    g.untap(x);
    g.remove_summoning_sickness(x);
}
fn player(t: PlayerId) -> Pick {
    Pick {
        target: Some(Pl(t)),
        ..Default::default()
    }
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    main_phase(&mut g, A);
    g
}
fn jace(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        34738 | 34755 => {
            let x = permanent(&mut g, c);
            library(&mut g);
            for _ in 0..3 {
                g.create_object_from_definition(&d(BEAR), B, L);
            }
            play(&mut g, &d("Divination"), &[], Pick::default());
            assert_eq!(hand(&g), 2);
            assert!(g.stack.is_empty());
            let q = pending(&mut g);
            stack(&mut g, q, x, 2, (c.id == 34738).then_some(Pl(B)));
            drain(&mut g);
            if c.id == 34738 {
                assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
            } else {
                assert_eq!(g.counter_count(x, P), 2);
            }
        }
        34746 | 34749 | 34750 => {
            if c.id == 34746 {
                ours(&mut g, "Rest in Peace");
            }
            let s = g.create_object_from_definition(&d("Divination"), B, GY);
            let y = g.create_object_from_definition(&d("Divination"), B, L);
            let k = g.object(y).unwrap().stable_id;
            for _ in 0..4 {
                g.create_object_from_definition(&d(BEAR), B, L);
            }
            library(&mut g);
            enter(&mut g, c, Some(Pl(B)));
            pop(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, g.find_object_by_stable_id(k).unwrap());
            assert!(g.player(B).unwrap().graveyard.contains(&s));
            pop(&mut g);
            assert_eq!(hand(&g), 2);
        }
        34766 | 34767 => {
            for n in 0..3 {
                let mut h = game();
                library(&mut h);
                let y = ours(&mut h, "Jace Beleren");
                let z = h.create_object_from_definition(&c.def, A, ST);
                h.push_to_stack(StackEntry::new(z, A));
                if n == 0 {
                    out(&mut h, y);
                }
                if n == 2 {
                    ours(&mut h, "Jace, Cunning Castaway");
                }
                pop(&mut h);
                assert_eq!(hand(&h), if n == 0 { 2 } else { 3 });
            }
        }
        34771 => {
            let s = permanent(&mut g, c);
            let x = bear(&mut g);
            let y = opp(&mut g, BEAR);
            loyalty(&mut g, s, 1, None);
            out(&mut g, s);
            begin(&mut g, x);
            assert!(!ironsmith::can_block(
                g.object(x).unwrap(),
                g.object(y).unwrap(),
                &g
            ));
        }
        34772 => {
            let s = permanent(&mut g, c);
            let a = give(&mut g, BEAR, L);
            let b = g.create_object_from_definition(&d("Hill Giant"), B, L);
            g.add_counters(s, CounterType::Loyalty, 10).unwrap();
            activate(&mut g, s, 2, "", None);
            struct Search(Vec<ObjectId>, Vec<ObjectId>);
            impl DecisionMaker for Search {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    false
                }
                fn decide_objects(
                    &mut self,
                    h: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert_eq!(c.player, A);
                    let ids = c
                        .candidates
                        .iter()
                        .filter(|v| v.legal && self.0.contains(&v.id))
                        .take(c.max.unwrap_or(2))
                        .map(|v| v.id)
                        .collect::<Vec<_>>();
                    // Only inspect the search prompts. A subsequent cast prompt
                    // legitimately references the post-exile objects.
                    if !ids.is_empty() {
                        for &v in &self.0 {
                            assert_eq!(
                                h.object(v).map(|o| o.zone),
                                Some(L),
                                "all searches must finish before exile"
                            );
                        }
                    }
                    self.1.extend(&ids);
                    ids
                }
            }
            let mut dm = Search(vec![a, b], vec![]);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.1.contains(&a) && dm.1.contains(&b));
            assert!(
                g.player(A).unwrap().library.is_empty() && g.player(B).unwrap().library.is_empty()
            );
        }
        34783 => {
            let s = permanent(&mut g, c);
            library(&mut g);
            loyalty(&mut g, s, 0, None);
            let x = ours(&mut g, "White Knight");
            let y = bear(&mut g);
            ready(&mut g, x);
            ready(&mut g, y);
            attack(&mut g, &[x, y]);
            for (i, f) in [true, false].into_iter().enumerate() {
                let q = hit(&mut g, f);
                all(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                assert_eq!(hand(&g), 0);
                assert_eq!(g.player(A).unwrap().graveyard.len(), i + 1);
            }
        }
        34784 | 34785 => {
            let s = permanent(&mut g, c);
            loyalty(&mut g, s, 2, None);
            let ts = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| x != s)
                .collect::<Vec<_>>();
            assert_eq!(ts.len(), 2);
            for &t in &ts {
                assert_eq!(g.counter_count(t, CounterType::Loyalty), 3);
                assert!(!g.current_has_supertype(t, ironsmith::Supertype::Legendary));
            }
            let y = bear(&mut g);
            super::prepare::copy_as(&mut g, y, ts[0]);
            assert_eq!(g.current_name(y), g.current_name(s));
            assert!(!g.current_has_supertype(y, ironsmith::Supertype::Legendary));
        }
        34809..=34811 => {
            let mut h = multi();
            let s = permanent(&mut h, c);
            loyalty(&mut h, s, 2, None);
            for (i, p) in [B, PlayerId(2), B].into_iter().enumerate() {
                let uncounterable = c.id == 34809 && i == 0;
                let z = h.create_object_from_definition(
                    &d(if uncounterable {
                        "Volcanic Fallout"
                    } else {
                        "Shock"
                    }),
                    p,
                    H,
                );
                h.turn.priority_player = Some(p);
                h.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 3);
                let a = ironsmith::compute_legal_actions(&h, p)
                    .unwrap()
                    .into_iter()
                    .find(|v| matches!(v,LegalAction::CastSpell{spell_id,..}if *spell_id==z))
                    .unwrap();
                act(&mut h, p, a, &mut player(A)).unwrap();
                all(&mut h, TriggerQueue::new());
                assert_eq!(h.stack.len(), if i == 2 { 1 } else { 2 });
                let before = h.player(A).unwrap().life;
                drain(&mut h);
                assert_eq!(
                    h.player(A).unwrap().life,
                    before - if i == 2 || uncounterable { 2 } else { 0 }
                );
            }
        }
        34816 | 34817 => {
            let x = back(&mut g, c);
            let y = give(&mut g, "Divination", GY);
            loyalty(&mut g, x, 1, Some(y));
            fund(&mut g, "2u");
            assert!(!actions(&g, y).is_empty());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(actions(&g, y).is_empty());
            if c.id == 34817 {
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.next_turn();
                g.next_turn();
                main_phase(&mut g, A);
                fund(&mut g, "2u");
                assert!(actions(&g, y).is_empty());
                assert_eq!(g.object(y).unwrap().zone, GY);
            } else {
                main_phase(&mut g, A);
                library(&mut g);
                actual(&mut g, y, &mut Pick::default());
                pop(&mut g);
                assert_eq!(hand(&g), 2);
                assert_eq!(g.exile.len(), 1);
            }
        }
        34819 => {
            for n in [3, 4, 5] {
                let mut h = game();
                link(&mut h, c);
                for _ in 0..n {
                    give(&mut h, BEAR, GY);
                }
                let x = permanent(&mut h, c);
                let k = h.object(x).unwrap().stable_id;
                assert!(!h.is_transformed_permanent(x));
                library(&mut h);
                ready(&mut h, x);
                activate(&mut h, x, 0, "", None);
                pop(&mut h);
                assert_eq!(
                    h.is_transformed_permanent(h.find_object_by_stable_id(k).unwrap()),
                    n >= 4
                );
            }
        }
        _ => unreachable!(),
    }
}
fn chapter(g: &mut GameState, x: ObjectId, n: u32) {
    if n > 1 {
        g.add_counters(x, CounterType::Lore, n - 1).unwrap();
    }
    g.take_pending_trigger_events();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, x, 1, &mut q).unwrap();
    all(g, q);
    assert_eq!(g.stack.len(), 1);
}
fn alt(g: &mut GameState, z: ObjectId, dm: &mut Pick) {
    let a = actions(g, z)
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::CastSpell {
                    casting_method: ironsmith::CastingMethod::Alternative(_),
                    ..
                }
            )
        })
        .unwrap();
    act(g, A, a, dm).unwrap();
}
fn many(g: &mut GameState, z: ObjectId, ts: Vec<Target>) {
    g.push_to_stack(StackEntry::new(z, A).with_targets(ts));
}
fn early(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        34839 => {
            let x = ours(&mut g, "Ilharg, the Raze-Boar");
            let y = spell(&mut g, c);
            let k = g.object(y).unwrap().stable_id;
            ready(&mut g, x);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, None);
            out(&mut g, x);
            resolve(&mut g, choose(y));
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                z
            ));
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        34856 => {
            let s = permanent(&mut g, c);
            let mut def = d("Endless One");
            def.card.subtypes.push(Subtype::Assassin);
            let y = g.create_object_from_definition(&def, A, GY);
            begin(&mut g, s);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, Some(O(y)));
            fund(&mut g, "3");
            resolve(
                &mut g,
                Pick {
                    number: Some(3),
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.object(g.stack[0].object_id).unwrap().x_value, Some(3));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        34867 | 34869 => {
            let s = back(&mut g, c);
            give(&mut g, BEAR, L);
            step(&mut g, s, Step::Upkeep, None);
            pop(&mut g);
            let y = g.exile[0];
            assert!(actions(&g, y).is_empty());
            main_phase(&mut g, A);
            assert!(!actions(&g, y).is_empty());
            let z = dead(&mut g, s);
            assert!(actions(&g, y).is_empty());
            field(&mut g, z);
            assert!(actions(&g, y).is_empty());
        }
        34871 => {
            let s = permanent(&mut g, c);
            pt(&mut g, s, 3, 4);
            let y = bear(&mut g);
            pt(&mut g, y, 2, 4);
        }
        34876 => {
            let s = enter(&mut g, c, None);
            assert!(!g.is_tapped(s));
            resolve(&mut g, choose(s));
            assert!(g.is_tapped(s));
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        34894 => {
            let s = permanent(&mut g, c);
            ready(&mut g, s);
            let y = opp(&mut g, "Kashi-Tribe Warriors");
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            activate(&mut g, s, 0, "2", None);
            pop(&mut g);
            begin(&mut g, s);
            block(&mut g, &[(y, s)]);
            let q = hit(&mut g, false);
            stack(&mut g, q, y, 1, None);
            pop(&mut g);
            assert!(g.is_tapped(s));
            g.cleanup_effects_end_of_combat();
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_is_creature(s));
            g.next_turn();
            g.next_turn();
            g.turn.active_player = A;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(g.is_tapped(s));
        }
        34914 | 34920 => {
            let s = permanent(&mut g, c);
            let y = if c.id == 34914 {
                ours(&mut g, "Goblin Piker");
                give(&mut g, "Goblin Grenade", L)
            } else {
                let faces = subject(
                    &json!({"route":"valki-god-of-lies-tibalt-cosmic-impostor","faces":["Valki, God of Lies","Tibalt, Cosmic Impostor"]}),
                );
                for f in &faces {
                    g.register_linked_face_definition(f);
                }
                g.create_object_from_definition(&faces[0], A, L)
            };
            let k = g.object(y).unwrap().stable_id;
            let z = give(&mut g, "Shock", H);
            fund(&mut g, "1r");
            actual(&mut g, z, &mut player(B));
            if g.stack.len() == 1 {
                fresh(&mut g, s, None);
            }
            pop(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                ST
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            if c.id == 34914 {
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
        }
        34941 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 3).unwrap();
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, x, 1, None);
            out(&mut g, x);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.green, 3);
        }
        34956 => {
            let x = g.create_object_from_definition(&d("Hill Giant"), B, GY);
            let y = give(&mut g, BEAR, GY);
            let k = g.object(y).unwrap().stable_id;
            let s = g.create_object_from_definition(&c.def, A, ST);
            many(&mut g, s, vec![O(x)]);
            let mut h = g.clone();
            out(&mut h, x);
            pop(&mut h);
            assert!(pending(&mut h).entries.is_empty());
            pop(&mut g);
            assert!(g.player(A).unwrap().graveyard.contains(&y));
            assert!(
                g.battlefield
                    .iter()
                    .any(|&id| g.current_name(id).as_deref() == Some("Hill Giant")
                        && g.current_controller(id) == Some(B))
            );
            all_target(&mut g, y);
            pop(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        34967 => {
            for bottom in [true, false] {
                let mut h = game();
                let y = opp(&mut h, BEAR);
                let k = h.object(y).unwrap().stable_id;
                h.create_object_from_definition(&d("Forest"), B, L);
                let z = h.create_object_from_definition(&c.def, A, ST);
                let mut e = StackEntry::new(z, A).with_targets(vec![O(y)]);
                e.chosen_modes = Some(vec![1]);
                h.push_to_stack(e);
                struct End(bool, bool);
                impl DecisionMaker for End {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c.options.iter().find(|o| {
                            o.description.to_lowercase().contains(if self.0 {
                                "bottom"
                            } else {
                                "top"
                            })
                        }) {
                            assert_eq!(c.player, B);
                            self.1 = true;
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let mut dm = End(bottom, false);
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.1);
                assert_eq!(
                    h.next_draw_card(B) == h.find_object_by_stable_id(k),
                    !bottom
                );
            }
        }
        34984 | 34985 => {
            let s = permanent(&mut g, c);
            library(&mut g);
            give(&mut g, "Forest", L);
            play(&mut g, &d("Divination"), &[], Pick::default());
            let y = g.player(A).unwrap().hand[1];
            let k = g.object(y).unwrap().stable_id;
            fund(&mut g, "2");
            assert!(action(&g, s, 0).is_some());
            if c.id == 34984 {
                out(&mut g, y);
                assert!(action(&g, s, 0).is_none());
            } else {
                activate(&mut g, s, 0, "", None);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
        }
        34986 => {
            let x = permanent(&mut g, c);
            let y = opp(&mut g, BEAR);
            g.set_as_commander(y, B);
            change(&mut g, y, Modification::ChangeController(A));
            give(&mut g, "Forest", L);
            ready(&mut g, y);
            let q = attack(&mut g, &[y]);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(y, P), 1);
            assert_eq!(kind(&g, Subtype::Forest).len(), 1);
        }
        34996 => {
            let y = give(&mut g, BEAR, L);
            give(&mut g, "Hill Giant", L);
            let k = g.object(y).unwrap().stable_id;
            play(&mut g, &c.def, &[], choose(y));
            assert_eq!(hand(&g), 1);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        34997 => {
            for _ in 0..2 {
                give(&mut g, BEAR, GY);
            }
            let s = spell(&mut g, c);
            pt(&mut g, s, 2, 2);
            let t = field(&mut g, s);
            pt(&mut g, t, 4, 4);
            let z = dead(&mut g, t);
            pt(&mut g, z, 2, 2);
        }
        35006 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            assert!(g.set_monarch(Some(B)).unwrap());
            let y = bear(&mut g);
            let z = bear(&mut g);
            ready(&mut g, y);
            ready(&mut g, z);
            attack(&mut g, &[y, z]);
            block(&mut g, &[(x, y)]);
            hit(&mut g, false);
            assert_eq!(g.damage_on(x), 0);
            assert_eq!(g.counter_count(x, P), 2);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        35013 => {
            let x = permanent(&mut g, c);
            ready(&mut g, x);
            mana(&mut g, x);
            let z = give(&mut g, "Sliver Construct", H);
            fund(&mut g, "1");
            assert!(!actions(&g, z).is_empty());
            ours(&mut g, "The First Sliver");
            g.refresh_continuous_state().unwrap();
            assert!(actions(&g, z).is_empty());
        }
        35029 => {
            let x = permanent(&mut g, c);
            for (a, b) in [(2, 5), (5, 2)] {
                let def = CardDefinitionBuilder::new(CardId::new(), "Visitor")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(a, b))
                    .build();
                let y = g.create_object_from_definition(&def, A, H);
                field(&mut g, y);
                fresh(&mut g, x, Some(Pl(B)));
                pop(&mut g);
            }
            assert_eq!(g.player(B).unwrap().life, 14);
        }
        35037 => {
            let s = spell(&mut g, c);
            fund(&mut g, "1r");
            alt(&mut g, s, &mut Pick::default());
            let z = g.stack[0].object_id;
            let k = g.object(z).unwrap().stable_id;
            pop(&mut g);
            let x = g.find_object_by_stable_id(k).unwrap();
            // Keep the two same-named legendary permanents under different controllers.
            let t = opp(&mut g, BEAR);
            super::prepare::copy_as(&mut g, t, x);
            assert_eq!(g.current_controller(t), Some(B));
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            assert!(!g.object_has_ability(t, &StaticAbility::haste()));
            library(&mut g);
            phase(&mut g, Step::End);
            drain(&mut g);
            assert!(!g.battlefield.contains(&x));
            assert!(g.battlefield.contains(&t));
        }
        35061 => {
            let s = permanent(&mut g, c);
            loyalty(&mut g, s, 3, None);
            let y = bear(&mut g);
            let z = give(&mut g, "Shock", H);
            fund(&mut g, "r");
            actual(&mut g, z, &mut choose(y));
            if g.stack.len() == 1 {
                fresh(&mut g, s, None);
            }
            resolve(&mut g, player(B));
            assert!(g.stack.len() >= 2);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            assert!(g.stack.iter().skip(1).any(|e| e.targets == vec![Pl(B)]));
        }
        _ => unreachable!(),
    }
}
fn all_target(g: &mut GameState, y: ObjectId) {
    let mut q = pending(g);
    assert_eq!(
        q.entries.len(),
        1,
        "the returned permanent must produce a reflexive trigger"
    );
    put_triggers_on_stack_with_dm(g, &mut q, &mut choose(y)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
}
fn mana(g: &mut GameState, id: ObjectId) {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(v) if v.is_runtime_mana_ability(g,id,A)),
        )
        .unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
}
use ironsmith::ability::ActivatedAbilityRuntimeExt;
fn mid(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        35072 => {
            struct Fae;
            impl DecisionMaker for Fae {
                fn decide_text(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::TextInputContext,
                ) -> String {
                    "Faerie".into()
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| o.description == "Faerie") {
                        vec![o.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            bear(&mut g);
            let z = g.create_object_from_definition(&d("Arcane Adaptation"), A, ST);
            many(&mut g, z, vec![]);
            resolve_stack_entry_with(&mut g, &mut Fae)
                .unwrap()
                .expect_complete();
            let x = play(&mut g, &c.def, &[], Pick::default());
            assert!(g.current_has_subtype(x, Subtype::Faerie));
            assert_eq!(g.counter_count(x, P), 0);
        }
        35073 => {
            permanent(&mut g, c);
            let y = give(&mut g, "Cloud of Faeries", L);
            let k = g.object(y).unwrap().stable_id;
            give(&mut g, BEAR, L);
            play(&mut g, &d("Collected Company"), &[], Pick::default());
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.battlefield.len(), 3);
            assert_eq!(g.counter_count(t, P), 2);
        }
        35076 => {
            let mut h = multi();
            let other = PlayerId(2);
            for p in [B, other] {
                for _ in 0..2 {
                    h.create_object_from_definition(&d(BEAR), p, H);
                }
            }
            library(&mut h);
            let s = back(&mut h, c);
            chapter(&mut h, s, 1);
            struct AP(Vec<PlayerId>);
            impl DecisionMaker for AP {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    for p in [B, PlayerId(2)] {
                        assert_eq!(g.player(p).unwrap().hand.len(), 2);
                    }
                    self.0.push(c.player);
                    vec![c.candidates.iter().find(|o| o.legal).unwrap().id]
                }
            }
            let mut dm = AP(vec![]);
            resolve_stack_entry_with(&mut h, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, vec![B, other]);
            for p in [B, other] {
                assert_eq!(h.player(p).unwrap().hand.len(), 1);
            }
            assert_eq!(hand(&h), 1);
        }
        35083 => {
            let x = permanent(&mut g, c);
            ready(&mut g, x);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            let y = token(&g);
            assert!(!ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                y
            ));
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
        }
        35093 => {
            let y = opp(&mut g, BEAR);
            let e = opp(&mut g, "Bonesplitter");
            assert!(g.attach_object_to_target(e, ironsmith::object::AttachmentTarget::Object(y)));
            let x = permanent(&mut g, c);
            g.set_face_down(x);
            fund(&mut g, "2r");
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
            perform(
                SpecialAction::TurnFaceUp {
                    permanent_id: x,
                    method: TurnFaceUpMethod::TurnFaceUpAbility,
                },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            fresh(&mut g, x, Some(O(y)));
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_controller(e), Some(B));
            pt(&mut g, y, 4, 2);
        }
        35101 => {
            let s = permanent(&mut g, c);
            ready(&mut g, s);
            mana(&mut g, s);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 5);
            let a = give(&mut g, "Mind Stone", H);
            let b = give(&mut g, "Llanowar Elves", H);
            assert!(actions(&g, a).is_empty());
            assert!(!actions(&g, b).is_empty());
        }
        35143 => {
            let s = permanent(&mut g, c);
            activate(&mut g, s, 0, "3", None);
            pop(&mut g);
            let z = give(&mut g, "Environmental Sciences", H);
            give(&mut g, "Forest", L);
            fund(&mut g, "2");
            actual(&mut g, z, &mut Pick::default());
            all(&mut g, TriggerQueue::new());
            assert_eq!(g.stack.len(), 2);
            let orig = g.stack[0].object_id;
            play(&mut g, &d("Counterspell"), &[orig], Pick::default());
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        35145 => {
            let s = permanent(&mut g, c);
            g.player_mut(A).unwrap().life = 13;
            ours(&mut g, "Llanowar Wastes");
            fund(&mut g, "4b");
            step(&mut g, s, Step::End, None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 12);
            assert!(g.is_transformed_permanent(s));
        }
        35171 | 35177 | 35181 | 35183 => {
            let mut h = multi();
            let x = h.create_object_from_definition(&c.def, B, BF);
            let k = h.object(x).unwrap().stable_id;
            change(&mut h, x, Modification::ChangeController(A));
            give(&mut h, BEAR, L);
            combat(&mut h, x);
            if c.id == 35177 {
                dead(&mut h, x);
            }
            pop(&mut h);
            if c.id == 35177 {
                assert_eq!(
                    h.object(h.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    GY,
                    "the dead Infiltrator is a new object"
                );
            }
            assert_eq!(h.battlefield.len(), if c.id == 35177 { 1 } else { 2 });
            for &t in &h.battlefield {
                assert!(h.is_face_down(t));
                assert!(h.physical_card_viewable_by(t, A));
                assert!(!h.physical_card_viewable_by(t, B));
            }
            if c.id != 35177 {
                let t = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.object(t).unwrap().owner, B);
                assert_eq!(h.current_controller(t), Some(A));
                if c.id == 35181 {
                    h.leave_game(A).unwrap();
                    assert!(h.exile.contains(&h.find_object_by_stable_id(k).unwrap()));
                }
            }
        }
        35215..=35218 => {
            let def = if c.id == 35216 {
                let v = subject(&json!({"route":"hit-run","faces":["Hit","Run"]}));
                for d in &v {
                    g.register_linked_face_definition(d);
                }
                v[0].clone()
            } else {
                d("Divination")
            };
            let y = g.create_object_from_definition(&def, B, L);
            let k = g.object(y).unwrap().stable_id;
            for _ in 0..4 {
                g.create_object_from_definition(&d("Forest"), B, L);
            }
            let s = enter(&mut g, c, Some(Pl(B)));
            pop(&mut g);
            assert_eq!(g.exile.len(), 5);
            for &t in &g.exile {
                assert!(g.physical_card_viewable_by(t, A));
                assert!(!g.physical_card_viewable_by(t, B));
            }
            let t = g.find_object_by_stable_id(k).unwrap();
            let z = g.create_object_from_definition(&def, B, ST);
            let mut e = StackEntry::new(z, B);
            if c.id == 35216 {
                e.targets.push(Pl(A));
            }
            g.push_to_stack(e);
            fund(&mut g, "2");
            let a = action(&g, s, 0).unwrap();
            let different = c.id == 35217;
            let id = if different {
                *g.exile.iter().find(|&&v| v != t).unwrap()
            } else {
                t
            };
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    choice: Some(id),
                    target: Some(O(z)),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.exile.contains(&t), different);
            pop(&mut g);
            assert_eq!(g.stack.len(), usize::from(different));
        }
        35230 => {
            let y = opp(&mut g, "Hill Giant");
            let x = enter(&mut g, c, Some(O(y)));
            bear(&mut g);
            bear(&mut g);
            out(&mut g, x);
            pop(&mut g);
            assert_eq!(g.damage_on(y), 2);
        }
        35235 | 35239 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 2).unwrap();
            let a = action(&g, x, 0).expect("nonmana ability");
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    choice: Some(x),
                    target: Some(Pl(A)),
                    number: Some(2),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            let z = give(&mut g, "Mind Stone", H);
            let y = give(&mut g, "Divination", H);
            fund(&mut g, "u");
            assert!(!actions(&g, z).is_empty());
            assert!(actions(&g, y).is_empty());
        }
        35257 => {
            let s = permanent(&mut g, c);
            ours(&mut g, "Forest");
            ours(&mut g, "Island");
            activate(&mut g, s, 0, "", None);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            struct Color(bool);
            impl DecisionMaker for Color {
                fn decide_colors(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::ColorsContext,
                ) -> Vec<ironsmith::Color> {
                    self.0 = true;
                    vec![ironsmith::Color::Blue]
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.description.to_lowercase().contains("blue"))
                    {
                        self.0 = true;
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            let mut dm = Color(false);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.0);
            assert!(g.object_has_ability(
                s,
                &StaticAbility::protection(ironsmith::ability::ProtectionFrom::Color(
                    ironsmith::ColorSet::BLUE
                ))
            ));
        }
        35281 => {
            let s = permanent(&mut g, c);
            ready(&mut g, s);
            g.add_counters(s, CounterType::Named("ingenuity".into()), 2)
                .unwrap();
            let y = give(&mut g, "Mind Stone", H);
            let k = g.object(y).unwrap().stable_id;
            activate(&mut g, s, 0, "", None);
            let mut control = g.clone();
            resolve(&mut control, choose(y));
            assert!(
                control
                    .battlefield
                    .contains(&control.find_object_by_stable_id(k).unwrap()),
                "same artifact is selectable while Jhoira remains"
            );
            out(&mut g, s);
            resolve(&mut g, choose(y));
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        35312 | 35313 => {
            let s = back(&mut g, c);
            let x = give(&mut g, BEAR, H);
            let y = give(&mut g, "Counterspell", H);
            let k = g.object(x).unwrap().stable_id;
            let j = g.object(y).unwrap().stable_id;
            chapter(&mut g, s, 3);
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.stack[0].object_id, t);
            assert_eq!(g.stack[1].object_id, g.find_object_by_stable_id(j).unwrap());
            assert_eq!(g.stack[1].targets, vec![O(t)]);
            pop(&mut g);
            assert!(g.stack.is_empty());
        }
        35327 => {
            permanent(&mut g, c);
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            let ts = g
                .battlefield
                .iter()
                .copied()
                .filter(|&v| g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
                .collect::<Vec<_>>();
            assert_eq!(ts.len(), 2);
            for t in ts {
                assert!(!g.current_has_subtype(t, Subtype::Soldier));
                if g.current_has_subtype(t, Subtype::Cat) {
                    pt(&mut g, t, 2, 2);
                    assert!(g.object_has_ability(t, &StaticAbility::haste()));
                } else {
                    assert!(g.current_has_subtype(t, Subtype::Dog));
                    pt(&mut g, t, 3, 1);
                    assert!(g.object_has_ability(t, &StaticAbility::vigilance()));
                }
            }
        }
        35328 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, CounterType::Charge, 1).unwrap();
            activate(&mut g, s, 0, "3", None);
            assert!(
                g.stack[0]
                    .chosen_modes
                    .as_ref()
                    .is_none_or(|v| v.is_empty()),
                "the choice belongs to resolution, not activation"
            );
            struct Remove;
            impl DecisionMaker for Remove {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    false
                }
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    vec![c.options.iter().rev().find(|o| o.legal).unwrap().index]
                }
            }
            let mut h = g.clone();
            resolve_stack_entry_with(&mut h, &mut Remove)
                .unwrap()
                .expect_complete();
            pop(&mut g);
            let mut vals = [
                h.counter_count(s, CounterType::Charge),
                g.counter_count(s, CounterType::Charge),
            ];
            vals.sort();
            assert_eq!(vals, [0, 2]);
        }
        35329 => {
            let s = permanent(&mut g, c);
            g.add_counters(s, CounterType::Charge, 3).unwrap();
            change(&mut g, s, Modification::ChangeController(B));
            g.turn.active_player = B;
            step(&mut g, s, Step::Upkeep, None);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 17);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        _ => unreachable!(),
    }
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    game_loop::{CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm},
};
fn paid(
    g: &mut GameState,
    id: ObjectId,
    cost: Option<usize>,
    queue: &mut TriggerQueue,
    dm: &mut impl DecisionMaker,
) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let action = actions(g, id).into_iter().next().expect("cast from hand");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast interrupted")
        };
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let selected = cost.map(|i| vec![(i, 1)]).unwrap_or_default();
            apply_priority_response_with_dm(
                g,
                queue,
                &mut state,
                &PriorityResponse::OptionalCosts(selected),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, queue, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert!(g.stack.iter().any(|s| s.object_id == spell));
    if let Some(i) = cost {
        assert_eq!(
            g.object(spell).unwrap().optional_costs_paid.times_paid(i),
            1
        );
    }
    spell
}
fn pay(g: &mut GameState, y: ObjectId) {
    let mut q = TriggerQueue::new();
    paid(g, y, Some(0), &mut q, &mut First);
    all(g, q);
}
fn more(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        35330 => {
            let s = permanent(&mut g, c);
            bear(&mut g);
            opp(&mut g, BEAR);
            for (p, q) in [(A, B), (B, A)] {
                g.turn.priority_player = Some(p);
                let a = ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .into_iter()
                    .find(|v| matches!(v,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, p, a, &mut player(q)).unwrap();
                pop(&mut g);
                assert_eq!(g.current_controller(s), Some(q));
                assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
            }
        }
        35334 => {
            let y = ours(&mut g, "Soul Warden");
            g.set_as_commander(y, A);
            g.record_commander_cast_from_command_zone_by(y, A);
            let s = enter(&mut g, c, None);
            pop(&mut g);
            let t = token(&g);
            pt(&mut g, t, 3, 1);
            pt(&mut g, y, 3, 1);
            pt(&mut g, s, 3, 3);
        }
        35350 | 35356 => {
            let x = permanent(&mut g, c);
            let faces = subject(
                &json!({"route":"valki-god-of-lies-tibalt-cosmic-impostor","faces":["Valki, God of Lies","Tibalt, Cosmic Impostor"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let z = g.create_object_from_definition(&faces[0], A, L);
            let k = g.object(z).unwrap().stable_id;
            let y = give(&mut g, "Jace Beleren", H);
            fund(&mut g, "1uu");
            actual(&mut g, y, &mut Pick::default());
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            struct Face(bool);
            impl DecisionMaker for Face {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| {
                        o.legal
                            && o.description
                                .contains(if self.0 { "Tibalt" } else { "Valki" })
                    }) {
                        vec![o.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            let mut dm = Face(c.id == 35350);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(t).unwrap().zone, ST);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, t)
                    .unwrap()
                    .mana_value(),
                if c.id == 35350 { 7 } else { 2 }
            );
        }
        35363 => {
            ours(&mut g, "Mind Stone");
            let t = opp(&mut g, BEAR);
            let y = spell(&mut g, c);
            library(&mut g);
            fund(&mut g, "1u");
            let mut q = TriggerQueue::new();
            paid(&mut g, y, Some(0), &mut q, &mut choose(t));
            all(&mut g, q);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            let s = g.stack[0].object_id;
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, s)
                    .unwrap()
                    .mana_value(),
                4
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            pop(&mut g);
            assert!(!g.battlefield.contains(&t));
        }
        35365 => {
            let s = permanent(&mut g, c);
            let b = give(&mut g, "Shock", L);
            let a = give(&mut g, "Shock", L);
            fund(&mut g, "rr");
            actual(&mut g, a, &mut player(B));
            pop(&mut g);
            assert!(actions(&g, b).is_empty());
            let z = dead(&mut g, s);
            field(&mut g, z);
            actual(&mut g, b, &mut player(B));
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        35371 | 35372 => {
            ours(&mut g, "Rest in Peace");
            bear(&mut g);
            opp(&mut g, BEAR);
            let w = ours(&mut g, "Darksteel Myr");
            let x = ours(&mut g, "Stuffy Doll");
            let y = bear(&mut g);
            change(
                &mut g,
                y,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
            play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(kind(&g, Subtype::Borg).len(), 2);
            for t in [w, x, y] {
                assert!(g.battlefield.contains(&t));
            }
            assert_eq!(g.exile.len(), 3);
        }
        35403 | 35404 => {
            let x = bear(&mut g);
            let y = ours(&mut g, "Silverblade Paladin");
            g.set_soulbond_pair(x, y);
            assert!(g.is_soulbond_paired(x));
            let z = g.create_object_from_definition(&c.def, A, ST);
            many(&mut g, z, vec![O(x)]);
            if c.id == 35404 {
                change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
                pop(&mut g);
                pt(&mut g, x, 2, 2);
                pt(&mut g, y, 2, 2);
            } else {
                let mut h = g.clone();
                h.clear_soulbond_pair(x);
                pop(&mut h);
                pt(&mut h, y, 2, 2);
                pop(&mut g);
                g.clear_soulbond_pair(x);
                pt(&mut g, x, 4, 4);
                pt(&mut g, y, 4, 4);
            }
        }
        35411 => {
            let s = permanent(&mut g, c);
            library(&mut g);
            let z = give(&mut g, "Octomancer", H);
            fund(&mut g, "3gu");
            pay(&mut g, z);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            all(&mut g, TriggerQueue::new());
            assert_eq!(hand(&g), 0);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            fresh(&mut g, s, None);
            assert_eq!(hand(&g), 0);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        35433 => {
            let s = permanent(&mut g, c);
            let x = bear(&mut g);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            q.entries.retain(|e| e.source == s);
            struct Donate(ObjectId);
            impl DecisionMaker for Donate {
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    vec![Pl(B), O(self.0)]
                }
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Donate(x)).unwrap();
            pop(&mut g);
            g.update_cant_effects();
            assert_eq!(g.current_controller(x), Some(B));
            assert!(!g.can_be_sacrificed(x));
            assert_eq!(g.counter_count(x, P), 2);
        }
        35434 | 35435 => {
            let s = permanent(&mut g, c);
            library(&mut g);
            ready(&mut g, s);
            activate(&mut g, s, 0, "b", None);
            assert_eq!(g.battlefield.len(), 1);
            struct Sac(ObjectId, bool);
            impl DecisionMaker for Sac {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.candidates.iter().any(|v| v.id == self.0 && v.legal) {
                        assert_eq!(g.battlefield.len(), 2);
                        assert!(c.candidates.iter().any(|v| v.legal && v.id != self.0));
                        self.1 = true;
                        vec![self.0]
                    } else {
                        First.decide_objects(g, c)
                    }
                }
            }
            let mut dm = Sac(s, false);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.1);
            assert_eq!(g.battlefield.len(), 1);
            assert!(!g.battlefield.contains(&s));
        }
        35496 => {
            ours(&mut g, "Vedalken Orrery");
            main_phase(&mut g, B);
            g.turn.priority_player = Some(A);
            give(&mut g, "Forest", L);
            give(&mut g, "Island", L);
            let z = spell(&mut g, c);
            fund(&mut g, "4gg");
            pay(&mut g, z);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize, 1][..]));
            pop(&mut g);
            assert_eq!(hand(&g), 2);
            g.turn.priority_player = Some(A);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|v| matches!(v, LegalAction::PlayLand { .. }))
            );
        }
        35524 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            let z = give(&mut g, "Giant Growth", H);
            fund(&mut g, "g");
            assert!(actions(&g, z).is_empty());
            fund(&mut g, "2");
            actual(&mut g, z, &mut choose(x));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        35538 | 35540 => {
            let s = permanent(&mut g, c);
            let x = bear(&mut g);
            let y = opp(&mut g, "Hill Giant");
            let z = give(&mut g, "Hard-Hitting Question", H);
            fund(&mut g, "g");
            struct Ask(ObjectId, ObjectId);
            impl DecisionMaker for Ask {
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    vec![O(self.0), O(self.1)]
                }
            }
            let a = actions(&g, z).remove(0);
            act(&mut g, A, a, &mut Ask(x, y)).unwrap();
            if g.stack.len() == 1 {
                fresh(&mut g, s, None);
            }
            pop(&mut g);
            pop(&mut g);
            sba(&mut g);
            assert_eq!(g.damage_on(y), 2);
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.battlefield.len(), 3);
        }
        35569 => {
            let s = permanent(&mut g, c);
            give(&mut g, BEAR, L);
            play(&mut g, &d("Light Up the Stage"), &[], Pick::default());
            let x = g.exile[0];
            fund(&mut g, "1g");
            actual(&mut g, x, &mut Pick::default());
            if g.stack.len() == 1 {
                fresh(&mut g, s, None);
            }
            pop(&mut g);
            assert!(!g.battlefield.contains(&s));
        }
        35576 => {
            let x = bear(&mut g);
            play(&mut g, &c.def, &[x], Pick::default());
            pt(&mut g, x, 4, 4);
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            assert!(
                g.current_has_subtype(x, Subtype::Bear)
                    && g.current_has_subtype(x, Subtype::Horror)
            );
            assert!(g.object_has_card_type(x, CardType::Enchantment));
        }
        _ => unreachable!(),
    }
}
fn finish(c: &Case) {
    let mut g = game();
    match c.id {
        35614 | 35615 => {
            library(&mut g);
            let s = permanent(&mut g, c);
            let a = ours(&mut g, "Myr Enforcer");
            let y = ours(&mut g, "Prophetic Prism");
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(y))],
            ));
            pop(&mut g);
            let t = token(&g);
            fresh(&mut g, t, None);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
            g.tap(t);
            g.add_counters(t, P, 2).unwrap();
            begin(&mut g, a);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, Some(O(t)));
            pop(&mut g);
            let z = g
                .battlefield
                .iter()
                .copied()
                .find(|&v| v != t && g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
                .unwrap();
            assert_eq!(g.current_name(z), g.current_name(t));
            assert!(!g.is_tapped(z));
            assert_eq!(g.counter_count(z, P), 0);
            fresh(&mut g, z, None);
            pop(&mut g);
            assert_eq!(hand(&g), 2);
        }
        35617 => {
            let s = permanent(&mut g, c);
            let x = bear(&mut g);
            assert!(action(&g, s, 0).is_none());
            let y = ours(&mut g, "Ashnod's Altar");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|v| matches!(v,LegalAction::ActivateManaAbility{source,..}if *source==y))
                .unwrap();
            act(&mut g, A, a, &mut choose(x)).unwrap();
            assert!(!g.battlefield.contains(&x));
            if g.stack.is_empty() {
                fresh(&mut g, s, None);
            }
            pop(&mut g);
            assert_eq!(g.counter_count(s, P), 1);
        }
        35627 | 35628 => {
            let s = permanent(&mut g, c);
            let x = bear(&mut g);
            let y = opp(&mut g, BEAR);
            play(&mut g, &d("Pyroclasm"), &[], Pick::default());
            assert_eq!(g.damage_on(x), 2);
            assert_eq!(g.damage_on(y), 2);
            assert_eq!(g.player(A).unwrap().life, 20);
            fresh(&mut g, s, None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 16);
        }
        35631 | 35632 => {
            let x = bear(&mut g);
            g.tap(x);
            let k = g.object(x).unwrap().stable_id;
            let bolt = g.create_object_from_definition(&d("Lightning Bolt"), B, ST);
            g.push_to_stack(StackEntry::new(bolt, B).with_targets(vec![O(x)]));
            play(&mut g, &c.def, &[x], Pick::default());
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(t, x);
            assert!(!g.is_tapped(t));
            assert!(g.object_has_ability(t, &StaticAbility::first_strike()));
            pop(&mut g);
            assert_eq!(g.damage_on(t), 0);
            assert!(g.battlefield.contains(&t));
        }
        35656 => {
            let x = permanent(&mut g, c);
            let t = ours(&mut g, "Dryad Arbor");
            step(&mut g, x, Step::BeginCombat, None);
            play(&mut g, &d("Giant Growth"), &[x], Pick::default());
            pop(&mut g);
            pt(&mut g, t, 6, 6);
            out(&mut g, x);
            pt(&mut g, t, 6, 6);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "jace" => jace(c),
        "early" => early(c),
        "mid" => mid(c),
        "more" => more(c),
        "finish" => finish(c),
        _ => unreachable!(),
    }
}
