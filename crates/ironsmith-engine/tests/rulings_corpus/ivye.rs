//! Invasion of Muraganda through Jace Reawakened.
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
fn spell_player(g: &mut GameState, n: &str, p: PlayerId) {
    let s = g.create_object_from_definition(&d(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Pl(p)]));
    pop(g);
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
fn sieges(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        33956 => {
            let x = back(&mut g, c);
            for _ in 0..3 {
                give(&mut g, BEAR, GY);
            }
            let y = ours(&mut g, "Mortivore");
            pt(&mut g, y, 3, 3);
            step(&mut g, x, Step::BeginCombat, Some(y));
            pop(&mut g);
            pt(&mut g, y, 2, 2);
            sba(&mut g);
            assert!(g.battlefield.contains(&y));
        }
        33961 => {
            let t = bear(&mut g);
            opp(&mut g, BEAR);
            enter(&mut g, c, Some(O(t)));
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            pop(&mut g);
            assert_eq!(g.counter_count(t, P), 1);
            assert_eq!(g.damage_on(t), 0);
        }
        33966 => {
            let s = back(&mut g, c);
            let x = ours(&mut g, "Llanowar Elves");
            let y = ours(&mut g, "Elvish Mystic");
            let z = ours(&mut g, "Elvish Visionary");
            let w = bear(&mut g);
            assert!(g.attach_object_to_target(s, ironsmith::object::AttachmentTarget::Object(x)));
            g.remove_summoning_sickness(x);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, s, 1, None);
            pop(&mut g);
            for t in [x, y, z, w] {
                assert_eq!(g.counter_count(t, P), u32::from(t != w));
            }
        }
        33996 | 33997 => {
            for tap in [false, true] {
                let mut h = g.clone();
                let s = back(&mut h, c);
                h.add_counters(s, CounterType::Loyalty, 4).unwrap();
                let y = bear(&mut h);
                let z = opp(&mut h, if tap { "Sol Ring" } else { "Ornithopter" });
                let k = h.object(z).unwrap().stable_id;
                activate(&mut h, s, 2, "", None);
                assert!(h.stack[0].targets.is_empty() && !h.is_tapped(y));
                struct Tap(bool, ObjectId);
                impl DecisionMaker for Tap {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.min, 0);
                        if self.0 { vec![self.1] } else { vec![] }
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 && c.can_accept
                    }
                }
                resolve_stack_entry_with(&mut h, &mut Tap(tap, y))
                    .unwrap()
                    .expect_complete();
                assert_eq!(h.is_tapped(y), tap);
                fresh(&mut h, s, Some(O(z)));
                assert_eq!(h.stack[0].targets, vec![O(z)]);
                pop(&mut h);
                assert!(
                    h.player(B)
                        .unwrap()
                        .library
                        .contains(&h.find_object_by_stable_id(k).unwrap())
                );
            }
        }
        34002 => {
            back(&mut g, c);
            let faces = subject(
                &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let y = g.create_object_from_definition(&faces[0], A, BF);
            assert!(!g.object_has_ability(y, &StaticAbility::trample()));
            g.push_to_stack(StackEntry::ability(
                y,
                A,
                vec![Effect::new(ironsmith::effects::TransformEffect::source())],
            ));
            pop(&mut g);
            assert!(g.is_transformed_permanent(y));
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
            let modal = subject(
                &json!({"route":"bala-ged-recovery-bala-ged-sanctuary","faces":["Bala Ged Recovery","Bala Ged Sanctuary"]}),
            );
            for f in &modal {
                g.register_linked_face_definition(f);
            }
            let t = g.create_object_from_definition(&modal[1], A, BF);
            assert!(!g.is_transformed_permanent(t));
            assert!(!g.object_has_ability(t, &StaticAbility::trample()));
        }
        34012 => {
            let y = give(&mut g, "Forest", Zone::Library);
            let k = g.object(y).unwrap().stable_id;
            enter(&mut g, c, None);
            resolve(&mut g, decline());
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        34040 | 34047 | 34052 => {
            back(&mut g, c);
            if c.id == 34040 {
                for p in [A, B] {
                    let t = add(&mut g, BEAR, p);
                    play(&mut g, &d("Shock"), &[t], Pick::default());
                    assert_eq!(g.damage_on(t), 4);
                }
                spell_player(&mut g, "Shock", A);
                assert_eq!(g.player(A).unwrap().life, 18);
                spell_player(&mut g, "Shock", B);
                assert_eq!(g.player(B).unwrap().life, 16);
            } else if c.id == 34052 {
                ours(&mut g, "Soulfire Grand Master");
                spell_player(&mut g, "Shock", B);
                assert_eq!(g.player(B).unwrap().life, 16);
                assert_eq!(g.player(A).unwrap().life, 24);
            } else {
                struct Order(bool);
                impl DecisionMaker for Order {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.description.to_lowercase().contains("replacement") {
                            assert_eq!(c.player, B);
                            if self.0 {
                                return vec![
                                    c.options.iter().rev().find(|o| o.legal).unwrap().index,
                                ];
                            }
                        }
                        First.decide_options(g, c)
                    }
                }
                let mut life = vec![];
                for rev in [false, true] {
                    let mut h = g.clone();
                    spell_player(&mut h, "Mending Hands", B);
                    let z = h.create_object_from_definition(&d("Lightning Bolt"), A, Zone::Stack);
                    h.push_to_stack(StackEntry::new(z, A).with_targets(vec![Pl(B)]));
                    resolve_stack_entry_with(&mut h, &mut Order(rev))
                        .unwrap()
                        .expect_complete();
                    life.push(h.player(B).unwrap().life);
                }
                life.sort();
                assert_eq!(life, vec![19, 20]);
            }
        }
        34116 => {
            let x = back(&mut g, c);
            let a = ours(&mut g, "Glorious Anthem");
            ours(&mut g, "Glorious Anthem");
            ours(&mut g, "Glorious Anthem");
            g.refresh_continuous_state().unwrap();
            let y = bear(&mut g);
            hit_object(&mut g, y, x, 9);
            sba(&mut g);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.damage_on(x), 9);
            out(&mut g, a);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        34118 => {
            library(&mut g);
            let t = g.create_object_from_definition(&c.faces[1], B, BF);
            let y = give(&mut g, "Copy Enchantment", GY);
            let k = g.object(y).unwrap().stable_id;
            for _ in 0..2 {
                give(&mut g, "Glorious Anthem", GY);
            }
            play(&mut g, &d("Replenish"), &[], choose(t));
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_name(x), g.current_name(t));
            let q = pending(&mut g);
            stack(&mut g, q, x, 2, None);
            drain(&mut g);
            assert_eq!(hand(&g), 2);
        }
        34144 => {
            back(&mut g, c);
            let y = bear(&mut g);
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            for t in kind(&g, Subtype::Soldier) {
                pt(&mut g, t, 2, 1);
                assert!(g.object_has_ability(t, &StaticAbility::lifelink()));
            }
            pt(&mut g, y, 2, 2);
            assert!(!g.object_has_ability(y, &StaticAbility::lifelink()));
        }
        34207 | 34210 => {
            let y = ours(&mut g, "Steppe Lynx");
            let z = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
            let k = g.object(z).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(z, A));
            assert!(g.object_has_card_type(z, CardType::Creature));
            assert!(!g.object_has_card_type(z, CardType::Land));
            if c.id == 34207 {
                let mut h = g.clone();
                play(&mut h, &d("Counterspell"), &[z], Pick::default());
                assert!(h.stack.is_empty());
                assert_eq!(
                    h.object(h.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    GY
                );
            }
            pop(&mut g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert!(g.object_has_card_type(x, CardType::Land));
            fresh(&mut g, y, None);
            pop(&mut g);
            pt(&mut g, y, 2, 3);
        }
        _ => unreachable!(),
    }
}
fn polarity(c: &Case) {
    use ironsmith_core::CoinFace::{Heads, Tails};
    struct Redirect(ObjectId, ObjectId, ObjectId, bool);
    impl DecisionMaker for Redirect {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
            self.3 = true;
            assert_eq!(
                c.requirements.iter().map(|r| r.min_targets).sum::<usize>(),
                2
            );
            assert_eq!(
                c.requirements
                    .iter()
                    .map(|r| r.max_targets.unwrap())
                    .sum::<usize>(),
                2
            );
            assert!(
                c.requirements
                    .iter()
                    .all(|r| !r.legal_targets.contains(&O(self.2)))
            );
            vec![O(self.0), O(self.1)]
        }
    }
    let mut wins = 0;
    for coin in [Heads, Tails] {
        let mut g = game();
        let a = bear(&mut g);
        let b = bear(&mut g);
        let x = opp(&mut g, BEAR);
        let y = opp(&mut g, BEAR);
        let s = bear(&mut g);
        change(&mut g, s, Modification::AddAbility(StaticAbility::shroud()));
        let spell = d("Arc Lightning");
        let z = g.create_object_from_definition(&spell, B, Zone::Stack);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            spell.spell_effect.as_ref().unwrap(),
            B,
            Some(z),
            None,
        );
        let mut e = StackEntry::new(z, B).with_targets(vec![O(a), O(b)]);
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
        e.target_distributions
            .push(ironsmith::game_state::TargetDistribution {
                spec: req[0].spec.clone(),
                range: 0..2,
                allocations: vec![(O(a), 1), (O(b), 2)],
            });
        g.push_to_stack(e);
        let t = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(t, A).with_targets(vec![O(z)]));
        let mut dm = Redirect(x, y, s, false);
        g.force_next_coin_flip(coin);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if g.stack.is_empty() {
            assert!(!dm.3);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        } else {
            wins += 1;
            assert!(dm.3);
            assert_eq!(g.stack[0].controller, A);
            assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
            pop(&mut g);
            assert_eq!(g.damage_on(x), 1);
            assert_eq!(g.damage_on(y), 2);
        }
    }
    assert_eq!(wins, 1);
}
fn inventions(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        34227 | 34228 => {
            let x = permanent(&mut g, c);
            let n = if c.id == 34227 { 1 } else { 2 };
            g.add_counters(x, CounterType::Lore, n).unwrap();
            g.take_pending_trigger_events();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, x, 1, &mut q)
                .unwrap();
            all(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].targets.is_empty());
            if n == 1 {
                give(&mut g, "Hill Giant", Zone::Library);
                pop(&mut g);
                assert_eq!(hand(&g), 1);
                fresh(&mut g, x, Some(Pl(B)));
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 18);
            } else {
                pop(&mut g);
                ours(&mut g, "Sphere of Resistance");
                let t = give(&mut g, "Hill Giant", Zone::Hand);
                fund(&mut g, "1r");
                assert!(actions(&g, t).is_empty());
                fund(&mut g, "1");
                actual(&mut g, t, &mut Pick::default());
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, g.stack[0].object_id)
                        .unwrap()
                        .mana_value(),
                    4
                );
            }
        }
        34229 => {
            for before in [false, true] {
                let mut h = game();
                let y = bear(&mut h);
                let ship = before.then(|| ours(&mut h, "Transwarp Hub"));
                let z = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.push_to_stack(StackEntry::new(z, A).with_targets(vec![O(y)]));
                if let Some(t) = ship {
                    out(&mut h, t);
                } else {
                    ours(&mut h, "Transwarp Hub");
                }
                pop(&mut h);
                assert_eq!(h.damage_on(y), if before { 3 } else { 5 });
            }
        }
        34240 | 34241 => {
            let x = back(&mut g, c);
            let z = give(&mut g, "Shock", Zone::Hand);
            fund(&mut g, "r");
            actual(
                &mut g,
                z,
                &mut Pick {
                    target: Some(Pl(B)),
                    ..Default::default()
                },
            );
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            assert_eq!(g.stack.len(), 2);
            let u = g.create_object_from_definition(&d("Lightning Bolt"), B, Zone::Hand);
            let v = g.create_object_from_definition(&d("Shock"), B, Zone::Hand);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Red, 2);
            g.turn.priority_player = Some(B);
            let cast = |h: &GameState, id| {
                ironsmith::compute_legal_actions(h, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            };
            let a = cast(&g, u).unwrap();
            act(
                &mut g,
                B,
                a,
                &mut Pick {
                    target: Some(Pl(A)),
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 17);
            g.turn.priority_player = Some(B);
            assert!(cast(&g, v).is_some());
            pop(&mut g);
            g.turn.priority_player = Some(B);
            assert!(cast(&g, v).is_none());
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        34248 | 34249 => {
            let s = permanent(&mut g, c);
            let x = ours(&mut g, "Sol Ring");
            ours(&mut g, "Ornithopter");
            if c.id == 34249 {
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                ours(&mut g, "Mind Stone");
                stack(&mut g, q, s, 0, None);
            } else {
                ours(&mut g, "Mind Stone");
                step(&mut g, s, Step::Upkeep, None);
                out(&mut g, x);
                let mut h = g.clone();
                pop(&mut h);
                assert_eq!(h.player(A).unwrap().life, 20);
                ours(&mut g, "Sol Ring");
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
        }
        34258 => {
            let y = bear(&mut g);
            let x = play(&mut g, &d("Holy Strength"), &[y], Pick::default());
            let z = ours(&mut g, "Black Knight");
            let w = bear(&mut g);
            let mut h = g.clone();
            play(&mut h, &c.def, &[], choose(w));
            assert_eq!(
                h.object(x).unwrap().attached_to,
                Some(ironsmith::object::AttachmentTarget::Object(w))
            );
            play(&mut g, &c.def, &[], choose(z));
            assert_ne!(
                g.object(x).unwrap().attached_to,
                Some(ironsmith::object::AttachmentTarget::Object(z))
            );
        }
        34262 => {
            for mask in 0..4 {
                let mut h = game();
                let mut cards = vec![];
                for (i, n) in ["Shock", "Divination"].into_iter().enumerate() {
                    let x = give(&mut h, n, Zone::Library);
                    if mask & (1 << i) != 0 {
                        cards.push(x);
                    }
                }
                struct Find(Vec<ObjectId>);
                impl DecisionMaker for Find {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        self.0
                            .iter()
                            .copied()
                            .filter(|id| c.candidates.iter().any(|o| o.id == *id && o.legal))
                            .take(c.max.unwrap_or(2))
                            .collect()
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept && !self.0.is_empty()
                    }
                }
                let keys = cards
                    .iter()
                    .map(|&x| h.object(x).unwrap().stable_id)
                    .collect::<Vec<_>>();
                let z = h.create_object_from_definition(&c.faces[1], A, Zone::Stack);
                h.push_to_stack(StackEntry::new(z, A));
                resolve_stack_entry_with(&mut h, &mut Find(cards))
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
            }
        }
        34273..=34276 => polarity(c),
        34277 | 34279 => {
            let x = bear(&mut g);
            let y = opp(&mut g, "Flying Men");
            let s = spell(&mut g, c);
            fund(&mut g, "2gu");
            actual(&mut g, s, &mut Pick::default());
            pop(&mut g);
            change(&mut g, x, Modification::ChangeController(B));
            change(&mut g, y, Modification::ChangeController(A));
            let z = bear(&mut g);
            let t = opp(&mut g, "Flying Men");
            for id in [x, y, z, t] {
                assert_eq!(
                    g.object_has_ability(id, &StaticAbility::flying()),
                    id == x || id == t
                );
            }
        }
        34286 => {
            for n in ["Shock", "Forest", BEAR] {
                give(&mut g, n, Zone::Library);
            }
            enter(&mut g, c, None);
            pop(&mut g);
            assert_eq!(g.exile.len(), 3);
            assert!(g.exile.iter().all(|&x| !g.physical_card_viewable_by(x, B)));
            let y = opp(&mut g, "Oracle of Dust");
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Colorless, 2);
            g.turn.priority_player = Some(B);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==y))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.exile.len(), 2);
            let t = g.player(A).unwrap().graveyard[0];
            assert!(g.physical_card_viewable_by(t, B));
        }
        34289 => {
            ours(&mut g, "Forest");
            let x = bear(&mut g);
            let s = spell(&mut g, c);
            let mut h = g.clone();
            ours(&mut h, "Rampaging Ferocidon");
            h.update_cant_effects();
            assert!(actions(&h, s).is_empty());
            ours(&mut g, "Sulfuric Vortex");
            g.refresh_continuous_state().unwrap();
            actual(&mut g, s, &mut choose(x));
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
            pt(&mut g, x, 6, 6);
        }
        _ => unreachable!(),
    }
}
fn trials(c: &Case) {
    let mut g = game();
    match c.id {
        34305 => {
            let faces = subject(&json!({"route":"commit-memory","faces":["Commit","Memory"]}));
            for d in &faces {
                g.register_linked_face_definition(d);
            }
            let x = bear(&mut g);
            let s = g.create_object_from_definition(&faces[0], A, Zone::Hand);
            let k = g.object(s).unwrap().stable_id;
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, s)
                    .unwrap()
                    .mana_value(),
                10
            );
            play(
                &mut g,
                &c.def,
                &[],
                Pick {
                    choice: Some(s),
                    target: Some(O(x)),
                    number: Some(1),
                    ..Default::default()
                },
            );
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(z).unwrap().zone, Zone::Stack);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&g, z)
                    .unwrap()
                    .mana_value(),
                4
            );
            pop(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        34308 | 34309 => {
            let other = PlayerId(2);
            let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            h.turn.active_player = A;
            library(&mut h);
            let mut untouched = vec![];
            for n in [BEAR, "Glorious Anthem", "Jace Beleren"] {
                untouched.push(add(&mut h, n, other));
                if n != BEAR || c.id == 34308 {
                    opp(&mut h, n);
                }
            }
            let z = h.create_object_from_definition(&c.def, A, Zone::Stack);
            h.push_to_stack(StackEntry::new(z, A).with_targets(vec![Pl(B)]));
            pop(&mut h);
            assert!(untouched.iter().all(|x| h.battlefield.contains(x)));
            assert_eq!(h.battlefield.len(), 3);
            assert_eq!(hand(&h), usize::from(c.id == 34309));
            assert_eq!(
                h.player(B).unwrap().life,
                if c.id == 34309 { 18 } else { 20 }
            );
        }
        34310 => {
            let x = give(&mut g, BEAR, GY);
            let k = g.object(x).unwrap().stable_id;
            let z = spell(&mut g, c);
            fund(&mut g, "1wwww");
            let a = actions(&g, z).remove(0);
            struct Raise(ObjectId);
            impl DecisionMaker for Raise {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    c.requirements
                        .iter()
                        .map(|r| {
                            if r.legal_targets.contains(&O(self.0)) {
                                O(self.0)
                            } else {
                                assert!(r.legal_targets.contains(&Pl(A)));
                                Pl(A)
                            }
                        })
                        .collect()
                }
                fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                    let returned = g.battlefield[0];
                    assert!(c.candidates.iter().any(|o| o.id == returned && o.legal));
                    vec![returned]
                }
                fn decide_distribute(
                    &mut self,
                    g: &GameState,
                    c: &ironsmith::decisions::context::DistributeContext,
                ) -> Vec<(Target, u32)> {
                    assert_eq!(c.total, 4);
                    vec![(O(g.battlefield[0]), 4)]
                }
            }
            let mut dm = Raise(x);
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack[0].targets, vec![O(x), Pl(A)]);
            assert!(g.stack[0].target_distributions.is_empty());
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.counter_count(y, P), 4);
        }
        34322 | 34323 => {
            let y = bear(&mut g);
            play(&mut g, &c.def, &[y], Pick::default());
            assert!(g.is_tapped(y));
            assert_eq!(g.counter_count(y, CounterType::Stun), 2);
            if c.id == 34323 {
                change(&mut g, y, Modification::RemoveAllAbilities);
                assert_eq!(g.counter_count(y, CounterType::Stun), 2);
                g.push_to_stack(StackEntry::ability(
                    y,
                    A,
                    vec![Effect::untap(ironsmith::ChooseSpec::SpecificObject(y))],
                ));
                pop(&mut g);
                assert!(g.is_tapped(y));
                assert_eq!(g.counter_count(y, CounterType::Stun), 1);
            } else {
                let s = ours(&mut g, "Halo Fountain");
                fund(&mut g, "ww");
                assert!(action(&g, s, 1).is_none());
                let z = bear(&mut g);
                g.tap(z);
                activate(&mut g, s, 1, "", None);
                assert!(!g.is_tapped(z));
                assert!(g.is_tapped(y));
                assert_eq!(g.counter_count(y, CounterType::Stun), 1);
            }
        }
        34345 => {
            let x = permanent(&mut g, c);
            library(&mut g);
            assert!(g.set_face_down(x));
            let t = opp(&mut g, BEAR);
            begin(&mut g, x);
            block(&mut g, &[(t, x)]);
            fund(&mut g, "r");
            g.turn.priority_player = Some(A);
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
            perform(
                SpecialAction::TurnFaceUp {
                    permanent_id: x,
                    method: TurnFaceUpMethod::MegamorphAbility,
                },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert!(!g.is_face_down(x));
            assert!(g.object_has_ability(x, &StaticAbility::menace()));
            assert!(ironsmith::combat_state::is_blocked(
                g.combat.as_ref().unwrap(),
                x
            ));
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert!(g.damage_on(t) > 0);
        }
        34360 => {
            for n in [BEAR, "Isamaru, Hound of Konda"] {
                let mut h = game();
                let x = ours(&mut h, n);
                play(&mut h, &c.def, &[x], Pick::default());
                let t = token(&h);
                assert!(h.object_has_ability(t, &StaticAbility::flying()));
                assert!(!h.current_has_supertype(t, ironsmith::Supertype::Legendary));
                assert_eq!(h.current_name(t), h.current_name(x));
            }
        }
        34430 => {
            for roll in [1, 10, 20] {
                let mut h = game();
                let s = permanent(&mut h, c);
                h.remove_summoning_sickness(s);
                let q = attack(&mut h, &[s]);
                stack(&mut h, q, s, 1, None);
                play(&mut h, &d("Giant Growth"), &[s], Pick::default());
                h.force_next_die_roll(roll);
                pop(&mut h);
                assert!(h.stack.is_empty());
                assert_eq!(h.player(A).unwrap().life, if roll == 1 { 13 } else { 20 });
                assert_eq!(h.player(B).unwrap().life, if roll == 1 { 20 } else { 13 });
            }
        }
        34473 => {
            let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            h.turn.active_player = A;
            let s = permanent(&mut h, c);
            let y = bear(&mut h);
            h.set_as_commander(y, A);
            let x = ours(&mut h, "Soul Warden");
            step(&mut h, s, Step::BeginCombat, Some(x));
            pop(&mut h);
            h.remove_summoning_sickness(x);
            let q = attack(&mut h, &[x]);
            stack(&mut h, q, x, 1, None);
            pop(&mut h);
            let ts = h
                .battlefield
                .iter()
                .copied()
                .filter(|&v| h.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
                .collect::<Vec<_>>();
            assert_eq!(ts.len(), 2);
            let q = pending(&mut h);
            for t in ts {
                assert_eq!(q.entries.iter().filter(|e| e.source == t).count(), 1);
            }
        }
        34478 => {
            library(&mut g);
            let x = opp(&mut g, BEAR);
            g.tap(x);
            let z = spell(&mut g, c);
            fund(&mut g, "g");
            actual(&mut g, z, &mut choose(x));
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        34491 => {
            let s = bear(&mut g);
            let y = opp(&mut g, BEAR);
            g.add_counters(y, P, 40).unwrap();
            for _ in 0..2 {
                play(&mut g, &c.def, &[], Pick::default());
            }
            hit_object(&mut g, s, y, 1);
            assert_eq!(g.damage_on(y), 9);
            play(&mut g, &c.def, &[], Pick::default());
            hit_object(&mut g, s, y, 1);
            assert_eq!(g.damage_on(y), 36);
        }
        34518 => {
            for gone in [true, false] {
                let mut h = game();
                let s = permanent(&mut h, c);
                fund(&mut h, "6b");
                let a = action(&h, s, 0).unwrap();
                act(
                    &mut h,
                    A,
                    a,
                    &mut Pick {
                        target: Some(Pl(B)),
                        ..Default::default()
                    },
                )
                .unwrap();
                ours(&mut h, "Giant Spider");
                if gone {
                    out(&mut h, s);
                }
                pop(&mut h);
                assert_eq!(h.player(B).unwrap().life, if gone { 19 } else { 18 });
            }
        }
        _ => unreachable!(),
    }
}
fn last(c: &Case) {
    let mut g = game();
    match c.id {
        34523..=34525 => {
            let s = permanent(&mut g, c);
            let x = opp(&mut g, BEAR);
            let y = opp(&mut g, "Flying Men");
            let t = ours(&mut g, "Psychosis Crawler");
            give(&mut g, BEAR, Zone::Hand);
            library(&mut g);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Draw);
            g.refresh_continuous_state().unwrap();
            g.update_replacement_effects().unwrap();
            struct Skip(Vec<bool>);
            impl DecisionMaker for Skip {
                fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                    let accept = self.0.remove(0);
                    assert_eq!(c.options.len(), 2);
                    vec![c.options.iter().find(|option| {
                        option.description.starts_with("Do not apply ") != accept
                    }).unwrap().index]
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept && self.0.remove(0)
                }
            }
            let mut dm = Skip(if c.id == 34524 {
                vec![false, true]
            } else {
                vec![true]
            });
            ironsmith::turn::execute_draw_step_with(&mut g, &mut dm).unwrap();
            if c.id == 34524 {
                assert_eq!(hand(&g), 2);
                g.push_to_stack(StackEntry::ability(t, A, vec![Effect::draw(1)]));
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(hand(&g), 2);
            } else {
                assert_eq!(hand(&g), 1);
                assert!(!pending(&mut g).entries.iter().any(|e| e.source == t));
            }
            assert!(dm.0.is_empty());
            if c.id == 34523 {
                out(&mut g, s);
            }
            g.next_turn();
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.remove_summoning_sickness(x);
            g.remove_summoning_sickness(y);
            g.refresh_continuous_state().unwrap();
            g.update_cant_effects();
            assert!(!super::myriad::attacks(&g, &[(x, A)]));
            assert!(super::myriad::attacks(&g, &[(y, A)]));
        }
        34526 | 34527 => {
            let s = permanent(&mut g, c);
            assert!(g.object_has_card_type(s, CardType::Land));
            assert!(!g.current_has_subtype(s, Subtype::Island));
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|v| matches!(v,LegalAction::ActivateManaAbility{source,..} if *source==s))
            );
            let y = opp(&mut g, "Flying Men");
            g.add_counters(y, P, 2).unwrap();
            activate(&mut g, s, 0, "", Some(y));
            pop(&mut g);
            pt(&mut g, y, 2, 3);
        }
        34543 => {
            let s = permanent(&mut g, c);
            let y = g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            let z = give(&mut g, "Flying Men", Zone::Library);
            begin(&mut g, s);
            let q = hit(&mut g, false);
            stack(&mut g, q, s, 1, None);
            struct Name(bool, ObjectId, ObjectId);
            impl DecisionMaker for Name {
                fn decide_text(
                    &mut self,
                    g: &GameState,
                    _: &ironsmith::decisions::context::TextInputContext,
                ) -> String {
                    assert!(g.player(B).unwrap().hand.contains(&self.1));
                    self.0 = true;
                    BEAR.into()
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(self.0 && g.player(B).unwrap().hand.contains(&self.1));
                    assert!(c.candidates.iter().any(|v| v.legal && v.id == self.2));
                    vec![self.2]
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
            }
            let mut dm = Name(false, y, z);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.0);
            assert_eq!(hand(&g), 1);
        }
        34566 => {
            let s = permanent(&mut g, c);
            let y = opp(&mut g, BEAR);
            let k = g.object(y).unwrap().stable_id;
            spell_player(&mut g, "Diabolic Edict", B);
            fresh(&mut g, s, None);
            resolve(&mut g, decline());
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&z));
            assert_eq!(g.current_controller(z), Some(A));
        }
        34620..=34622 => {
            let s = permanent(&mut g, c);
            pt(&mut g, s, 3, 3);
            opp(&mut g, "Shivan Dragon");
            opp(&mut g, "Goblin Piker");
            pt(&mut g, s, 4, 4);
            let y = g.create_object_from_definition(&c.def, if c.id == 34622 { B } else { A }, BF);
            let n = if c.id == 34622 { 4 } else { 5 };
            pt(&mut g, y, n, n);
            pt(&mut g, s, n, n);
        }
        34628 => {
            let s = permanent(&mut g, c);
            let y = play(&mut g, &d(BEAR), &[], Pick::default());
            fresh(&mut g, s, Some(O(y)));
            pop(&mut g);
            assert_eq!(g.counter_count(y, P), 1);
        }
        34693 => {
            for n in [1, 2, 3] {
                let mut h = game();
                for _ in 0..n {
                    permanent(&mut h, c);
                }
                let y = give(&mut h, "Aether Hub", Zone::Hand);
                let z = h.move_object_by_effect(y, BF).unwrap();
                fresh(&mut h, z, None);
                pop(&mut h);
                assert_eq!(
                    h.player(A).unwrap().counter_count(CounterType::Energy),
                    1 + n
                );
            }
        }
        34710 => {
            let x = permanent(&mut g, c);
            play(&mut g, &d("Ensoul Artifact"), &[x], Pick::default());
            pt(&mut g, x, 5, 5);
            let y = give(&mut g, "Island", Zone::Hand);
            give(&mut g, BEAR, Zone::Library);
            begin(&mut g, x);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            resolve(&mut g, choose(y));
            assert_eq!(hand(&g), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(g.player(A).unwrap().library.is_empty());
        }
        34718 => {
            let x = bear(&mut g);
            let y = bear(&mut g);
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::suspect(ChooseSpec::SpecificObject(x))],
            ));
            pop(&mut g);
            assert!(g.is_suspected(x));
            enter(&mut g, c, Some(O(y)));
            pop(&mut g);
            assert!(g.is_suspected(y) && g.is_suspected(x));
        }
        34725 => {
            for p in [A, B] {
                for _ in 0..12 {
                    g.create_object_from_definition(&d(BEAR), p, Zone::Library);
                }
            }
            g.turn_store.turns_taken.insert(A, 8);
            g.restart_game(A, &[]);
            assert!(g.turns_taken_by(A) < 4);
            g.turn.active_player = A;
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            let z = spell(&mut g, c);
            fund(&mut g, "uu");
            for n in 1..=4 {
                g.turn_store.turns_taken.insert(A, n);
                assert_eq!(!actions(&g, z).is_empty(), n == 4);
            }
        }
        34732 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, CounterType::Loyalty, 8).unwrap();
            activate(&mut g, x, 2, "", None);
            pop(&mut g);
            let y = ours(&mut g, "Guttersnipe");
            let z = give(&mut g, "Divination", Zone::Hand);
            library(&mut g);
            fund(&mut g, "2u");
            actual(&mut g, z, &mut Pick::default());
            all(&mut g, TriggerQueue::new());
            assert_eq!(g.stack.iter().filter(|e| e.object_id == y).count(), 1);
            drain(&mut g);
            all(&mut g, TriggerQueue::new());
            assert!(g.stack.is_empty());
            assert_eq!(hand(&g), 4);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sieges" => sieges(c),
        "inventions" => inventions(c),
        "trials" => trials(c),
        "last" => last(c),
        _ => unreachable!(),
    }
}
