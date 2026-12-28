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
fn keyword(s: &'static str) -> Pick {
    Pick {
        word: Some(s),
        ..Default::default()
    }
}
fn move_to(g: &mut GameState, x: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(x, z).unwrap()
}
fn ash(c: &Case) {
    let g = &mut game();
    match c.id {
        3840..=3843 => {
            for ultimate in if c.id == 3841 {
                vec![false, true]
            } else {
                vec![false]
            } {
                let g = &mut game();
                let x = permanent(g, c);
                let z = if ultimate { GY } else { LIB };
                let a = g.create_object_from_definition(
                    &d(if c.id == 3843 {
                        "Hopeful Eidolon"
                    } else {
                        "Llanowar Elves"
                    }),
                    B,
                    z,
                );
                let k = g.object(a).unwrap().stable_id;
                let b = g.create_object_from_definition(&d(BEAR), B, z);
                let j = g.object(b).unwrap().stable_id;
                if ultimate {
                    start(g, x, false, 2, &[]);
                } else {
                    g.push_to_stack(ability(g, x, false, 0).with_targets(vec![Pl(B)]));
                }
                pop(g);
                assert_eq!(g.exile.len(), 2);
                let s = if c.id == 3842 {
                    let tmp = move_to(g, x, Hand);
                    move_to(g, tmp, BF)
                } else {
                    x
                };
                let e = ability(g, s, false, 1).with_x(1);
                g.push_to_stack(e);
                assert!(g.stack[0].targets.is_empty());
                let other = g.find_object_by_stable_id(j).unwrap();
                resolve(g, pick(other));
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), c.id != 3842);
                assert!(g.exile.contains(&other));
                if c.id != 3842 {
                    assert_eq!(g.current_controller(y), Some(A));
                    assert!(g.current_has_subtype(y, Subtype::Nightmare));
                    assert!(
                        g.current_has_card_type(y, CardType::Creature)
                            && !g.current_has_subtype(y, Subtype::Aura)
                    );
                }
            }
        }
        3846 => {
            let s = permanent(g, c);
            let y = add(g, BEAR, B);
            g.push_to_stack(ability(g, s, false, 2).with_targets(vec![Pl(B)]));
            pop(g);
            assert_eq!(g.current_controller(y), Some(A));
            out(g, s);
            roll(g);
            assert_eq!(g.current_controller(y), Some(A));
        }
        3863 | 3864 => {
            for even in [true, false] {
                let g = &mut game();
                play(g, &c.def, &[], keyword(if even { "even" } else { "odd" }));
                for (name, parity) in [
                    ("Llanowar Elves", false),
                    (BEAR, true),
                    ("Walking Ballista", true),
                ] {
                    let y = if name == "Walking Ballista" {
                        let x = give(g, name, Hand);
                        fund(g, "2");
                        cast(
                            g,
                            x,
                            &mut Pick {
                                number: Some(1),
                                ..Default::default()
                            },
                        );
                        assert_eq!(g.stack[0].x_value, Some(1));
                        let key = g.object(g.stack[0].object_id).unwrap().stable_id;
                        pop(g);
                        g.find_object_by_stable_id(key).unwrap()
                    } else {
                        simple(g, &d(name), &[])
                    };
                    assert_eq!(g.is_tapped(y), even != parity);
                    assert_eq!(
                        g.object_has_ability(y, &StaticAbility::haste()),
                        even == parity
                    );
                }
            }
        }
        3882 | 3885 | 3887 => {
            let s = permanent(g, c);
            let x = give(
                g,
                if c.id == 3887 {
                    "Air Elemental"
                } else {
                    "Cloudkin Seer"
                },
                Hand,
            );
            let k = g.object(x).unwrap().stable_id;
            fill(g, A, LIB, 2);
            fund(g, "4");
            if c.id == 3887 {
                add(g, "Sphere of Resistance", B);
                assert!(!can(g, x));
                add(g, "Helm of Awakening", A);
            }
            cast(g, x, &mut Pick::default());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            let t = g.stack[0].object_id;
            if c.id == 3887 {
                assert_eq!(
                    g.object(t).unwrap().mana_cost_owned().unwrap().mana_value(),
                    5
                );
            }
            if c.id == 3882 {
                out(g, s);
            }
            pop(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            let mut q = pending(g);
            q.entries.retain(|e| e.source == y);
            if c.id == 3885 {
                assert_eq!(q.entries.len(), 2);
                let mut saw = false;
                for order in [[0, 1], [1, 0]] {
                    let mut h = g.clone();
                    for i in order {
                        let mut one = TriggerQueue::new();
                        one.add(q.entries[i].clone());
                        queue(&mut h, one);
                    }
                    pop(&mut h);
                    if h.battlefield.contains(&y) {
                        saw = true;
                        assert_eq!(h.player(A).unwrap().hand.len(), 1);
                        let u = give(&mut h, "Giant Growth", Hand);
                        fund(&mut h, "g");
                        cast(&mut h, u, &mut pick(y));
                        pop(&mut h);
                        pt(&mut h, y, 5, 4);
                    }
                    pop(&mut h);
                    assert!(!h.battlefield.contains(&y));
                }
                assert!(saw);
            } else {
                queue(g, q);
                all(g);
                assert!(!g.battlefield.contains(&y));
            }
        }
        3884 => {
            let x = permanent(g, c);
            let a = bear(g);
            let b = add(g, "Air Elemental", A);
            play(g, &d("Cytoshape"), &[a], pick(b));
            assert_eq!(g.current_name(a).unwrap(), "Air Elemental");
            let altar = add(g, "Ashnod's Altar", A);
            let actn = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|v| matches!(v,LegalAction::ActivateManaAbility{source,..} if *source==altar))
                .unwrap();
            act(g, A, actn, &mut pick(a)).unwrap();
            assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&b));
            if g.stack.is_empty() {
                put(g, x, 1);
            }
            pop(g);
            let t = tokens(g)[0];
            assert_eq!(g.current_name(t).unwrap(), "Air Elemental");
            pt(g, t, 4, 4);
        }
        3889 => {
            let s = permanent(g, c);
            let x = add(g, "Skirk Prospector", A);
            let y = add(g, "Spear Spewer", A);
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                .unwrap();
            act(g, A, a, &mut pick(y)).unwrap();
            assert!(!g.battlefield.contains(&y));
            let z = add(g, "Pyrite Spellbomb", A);
            let t = add(g, "Bonesplitter", A);
            activate(g, t, 0, "", Some(x));
            assert_eq!(g.stack.len(), 1);
            pop(g);
            assert_eq!(
                g.object(t).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            put(g, s, 0);
            fund(g, "1");
            activate(g, z, 1, "", None);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, s);
        }
        3910 => {
            let y = bear(g);
            leave(g, y);
            let x = permanent(g, c);
            step(g, x, Step::End, None);
            pop(g);
            assert_eq!(g.counter_count(x, P), 1);
        }
        3938 => {
            let s = permanent(g, c);
            give(g, BEAR, LIB);
            begin(g, s);
            block(g, &[]);
            let q = hit(g, false);
            stack(g, q, s, 1, None);
            resolve(
                g,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&s));
            assert!(
                g.battlefield
                    .iter()
                    .any(|&y| g.current_name(y).as_deref() == Some(BEAR))
            );
        }
        3941 => {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "4bb");
            assert!(!can(g, x));
            let y = bear(g);
            cast(g, x, &mut pick(y));
            assert_eq!(g.stack[0].targets, vec![O(y)]);
        }
        3973 => {
            let s = entry(g, c, None);
            pop(g);
            let a = add(g, "Ornithopter", A);
            let b = add(g, "Memnite", A);
            let q = attackers_ready(g, &[a, b]);
            stack(g, q, s, 2, None);
            while !g.stack.is_empty() {
                resolve(g, keyword("+1/+1"));
            }
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 0);
            assert_eq!(g.counter_count(a, P), 1);
            assert_eq!(g.counter_count(b, P), 1);
        }
        3979 => {
            let s = permanent(g, c);
            effect(g, s, A, Effect::gain_life(3));
            effect(g, s, A, Effect::lose_life(3));
            assert_eq!(life(g, A), 20);
            activate(g, s, 0, "", None);
            pop(g);
            let ts = tokens(g);
            assert_eq!(ts.len(), 3);
            for t in ts {
                pt(g, t, 3, 3);
                assert!(g.is_tapped(t));
                assert_eq!(g.counter_count(t, CounterType::Reach), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn modes(g: &mut GameState, c: &Case, ms: &[usize]) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.chosen_modes = Some(ms.to_vec());
    g.push_to_stack(e);
    pop(g);
}
fn artifact(g: &mut GameState, mv: u32) -> ObjectId {
    let a = CardDefinitionBuilder::new(CardId::new(), format!("Relic {mv}"))
        .card_types(vec![CardType::Artifact])
        .mana_cost(ironsmith::ManaCost::from_generic(mv))
        .build();
    g.create_object_from_definition(&a, A, GY)
}
fn ata(c: &Case) {
    let g = &mut game();
    match c.id {
        3989 => {
            let x = permanent(g, c);
            let y = give(g, BEAR, Hand);
            give(g, BEAR, LIB);
            activate(g, x, 0, "4", None);
            struct Refuse(ObjectId);
            impl DecisionMaker for Refuse {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.candidates.iter().any(|o| o.legal && o.id == self.0) {
                        vec![self.0]
                    } else {
                        assert!(c.candidates.iter().any(|o| o.legal));
                        vec![]
                    }
                }
            }
            let mut h = g.clone();
            resolve(&mut h, pick(y));
            assert_eq!(h.player(A).unwrap().hand.len(), 2);
            resolve_stack_entry_with(g, &mut Refuse(y))
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        3990 => {
            let s = permanent(g, c);
            let y = add(g, "Mishra's Self-Replicator", A);
            g.remove_summoning_sickness(s);
            activate(g, s, 0, "", Some(y));
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            pop(g);
            pt(g, y, 3, 3);
        }
        4008 => {
            let x = permanent(g, c);
            g.set_as_commander(x, A);
            let y = bear(g);
            boost(g, y);
            play(g, &d("Astarion's Thirst"), &[y], pick(x));
            assert!(!g.battlefield.contains(&y));
            assert_eq!(g.counter_count(x, P), 5);
            assert!(c.scenario.starts_with("unsupported:"));
        }
        4009 | 4011 | 4013 => {
            for mv in if c.id == 4009 {
                vec![3, 5, 6]
            } else {
                vec![if c.id == 4011 { 0 } else { 5 }]
            } {
                let g = &mut game();
                let at = artifact(g, mv);
                let above = artifact(g, mv + 1);
                let a = g.create_object_from_definition(&c.def, A, Hand);
                if mv == 6 {
                    add(g, "Sphere of Resistance", B);
                }
                fund(
                    g,
                    match mv {
                        3 => "2w",
                        6 => "4ww",
                        _ => "3ww",
                    },
                );
                cast(g, a, &mut Pick::default());
                let y = g.stack[0].object_id;
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                if c.id == 4011 {
                    let w = bear(g);
                    effect(g, w, A, Effect::copy_spell(ChooseSpec::SpecificObject(y)));
                    assert_eq!(g.stack.len(), 2);
                }
                if c.id == 4013 {
                    fund(g, "2");
                    let d = g.create_object_from_definition(&d("Divert Disaster"), B, Zone::Stack);
                    g.push_to_stack(StackEntry::new(d, B).with_targets(vec![O(y)]));
                    pop(g);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    assert_eq!(g.stack.len(), 1);
                }
                pop(g);
                let mut q = pending(g);
                assert_eq!(q.entries.len(), 1);
                struct Check(ObjectId, ObjectId, bool);
                impl DecisionMaker for Check {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        let ts = &c.requirements[0].legal_targets;
                        assert!(ts.contains(&O(self.0)));
                        assert!(!ts.contains(&O(self.1)));
                        self.2 = true;
                        vec![O(self.0)]
                    }
                }
                let mut dm = Check(at, above, false);
                put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
                assert!(dm.2 || g.stack.last().unwrap().targets == vec![O(at)]);
                pop(g);
                assert!(
                    !g.player(A).unwrap().graveyard.contains(&at)
                        && g.player(A).unwrap().graveyard.contains(&above)
                );
            }
        }
        4023 | 4024 => {
            let y = if c.id == 4023 {
                let z = bear(g);
                let a = add(g, "Holy Strength", A);
                attach(g, a, z);
                a
            } else {
                add(g, "Sol Ring", A)
            };
            entry(g, c, Some(y));
            pop(g);
            let t = tokens(g);
            assert_eq!(t.len(), if c.id == 4023 { 0 } else { 2 });
            for id in t {
                assert!(g.is_summoning_sick(id));
                pt(g, id, 3, 3);
                assert!(g.current_has_subtype(id, Subtype::Dragon));
                let legal = |h: &GameState| {
                    ironsmith::compute_legal_actions(h, A).unwrap().iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id),
                    )
                };
                assert!(!legal(g));
                g.remove_summoning_sickness(id);
                assert!(legal(g));
            }
        }
        4076 | 4077 => {
            for gain in [true, false] {
                let g = &mut game();
                let x = permanent(g, c);
                g.remove_summoning_sickness(x);
                let y = bear(g);
                let tax = c.id == 4076;
                if tax {
                    add(g, "Suppression Field", B);
                }
                fund(g, "2ww");
                let mut dm = keyword(if gain { "gain" } else { "prevent" });
                dm.target = Some(O(y));
                if !tax {
                    // Mixed mana is insufficient for X=3. The action may reject
                    // payment, cancel, or constrain the choice to a payable X.
                    let mut h = g.clone();
                    let a = action(&h, x, 0).unwrap();
                    dm.number = Some(3);
                    let _ = act(&mut h, A, a, &mut dm);
                    assert!(
                        h.stack.iter().all(|e| e.x_value.unwrap_or(0) <= 2),
                        "nonwhite mana paid for X"
                    );
                }
                dm.number = Some(2);
                let a = action(g, x, 0).unwrap();
                act(g, A, a, &mut dm).unwrap();
                assert_eq!(
                    g.stack
                        .last()
                        .expect("two white mana suffice for X=2")
                        .x_value,
                    Some(2)
                );
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if tax { 0 } else { 2 }
                );
                pop(g);
                if gain {
                    assert_eq!(life(g, A), 22);
                } else {
                    effect(
                        g,
                        x,
                        A,
                        Effect::deal_damage(3, ChooseSpec::SpecificObject(y)),
                    );
                    assert_eq!(g.damage_on(y), 1);
                }
            }
        }
        4088 => {
            let x = permanent(g, c);
            let y = add(g, "Craw Wurm", A);
            let b = add(g, BEAR, B);
            let z = add(g, BEAR, B);
            for _ in 0..2 {
                activate(g, x, 0, "3rr", None);
                pop(g);
            }
            begin(g, y);
            let mut h = g.clone();
            h.turn.step = Some(Step::DeclareBlockers);
            let mut co = h.combat.take().unwrap();
            assert!(
                apply_blocker_declarations(
                    &mut h,
                    &mut co,
                    &mut TriggerQueue::new(),
                    &[BlockerDeclaration {
                        blocker: b,
                        blocking: y
                    }],
                    B
                )
                .is_err()
            );
            block(g, &[(b, y), (z, y)]);
            assert!(ironsmith::is_blocked(g.combat.as_ref().unwrap(), y));
        }
        4096 => {
            let x = add(g, BEAR, B);
            effect(g, x, B, Effect::gain_life(4));
            assert_eq!(life(g, B), 24);
            modes(g, c, &[0, 3]);
            assert_eq!(life(g, B), 24);
            effect(g, x, B, Effect::gain_life(4));
            assert_eq!(life(g, B), 24);
        }
        4099 | 4102 => {
            for six in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                for n in [
                    "Island",
                    "Sol Ring",
                    BEAR,
                    // Keep MV 4 free for Fire // Ice in the six-value case.
                    if c.id == 4102 { "Centaur Courser" } else { "Hill Giant" },
                    if c.id == 4102 && !six {
                        "Giant Spider"
                    } else {
                        "Craw Wurm"
                    },
                ] {
                    give(g, n, Hand);
                }
                if c.id == 4102 {
                    let f = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
                    for def in &f {
                        g.register_linked_face_definition(def);
                    }
                    g.create_object_from_definition(&f[0], A, Hand);
                } else {
                    give(g, if six { "Serra Angel" } else { "Forest" }, Hand);
                }
                effect(
                    g,
                    x,
                    A,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B)),
                );
                put(g, x, 1);
                pop(g);
                assert_eq!(g.player(B).unwrap().has_lost, six);
            }
        }
        _ => unreachable!(),
    }
}
fn battle(g: &mut GameState, z: Zone) -> ObjectId {
    let fs = subject(
        &json!({"route":"invasion-of-zendikar-awakened-skyclave","faces":["Invasion of Zendikar","Awakened Skyclave"]}),
    );
    for f in &fs {
        g.register_linked_face_definition(f);
    }
    g.create_object_from_definition(&fs[0], A, z)
}
fn aura(c: &Case) {
    let g = &mut game();
    match c.id {
        4107 => {
            for token in [false, true] {
                let g = &mut game();
                let s = permanent(g, c);
                let y = if token {
                    g.create_token_object_from_definition(&d(BEAR), A, BF)
                } else {
                    bear(g)
                };
                change(g, y, Modification::ChangeController(B));
                assert_eq!(g.current_controller(y), Some(B));
                leave(g, y);
                sba(g);
                let q = pending(g);
                stack(g, q, s, 1, Some(Pl(B)));
                resolve(
                    g,
                    Pick {
                        decline: true,
                        ..Default::default()
                    },
                );
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!token));
            }
        }
        4128 => {
            for lose in [A, B] {
                let g = &mut three();
                let s = permanent(g, c);
                let y = add(g, BEAR, B);
                let k = g.object(y).unwrap().stable_id;
                g.add_counters(y, CounterType::Named("coin".into()), 1)
                    .unwrap();
                if lose == A {
                    leave(g, y);
                } else {
                    out(g, y);
                }
                put(g, s, 1);
                pop(g);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(t), Some(A));
                assert!(g.battlefield.contains(&t));
                g.player_mut(lose).unwrap().life = 0;
                sba(g);
                assert!(!g.battlefield.contains(&t));
                if lose == A {
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                } else {
                    assert!(g.find_object_by_stable_id(k).is_none());
                }
            }
        }
        4132 => {
            for now in [true, false] {
                let g = &mut game();
                let s = permanent(g, c);
                let y = add(g, BEAR, B);
                let k = g.object(y).unwrap().stable_id;
                g.add_counters(y, CounterType::Named("coin".into()), 1)
                    .unwrap();
                simple(
                    g,
                    &d(if now {
                        "Flicker"
                    } else {
                        "Otherworldly Journey"
                    }),
                    &[y],
                );
                put(g, s, 1);
                pop(g);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&t));
                assert_eq!(g.current_controller(t), Some(if now { B } else { A }));
                if !now {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End);
                    let mut q = TriggerQueue::new();
                    generate_and_queue_step_triggers(g, &mut q);
                    q.entries.retain(|e| e.source != s);
                    queue(g, q);
                    all(g);
                    assert!(g.battlefield.contains(&t));
                    assert_eq!(g.counter_count(t, P), 0);
                }
            }
        }
        4171 => {
            fill(g, A, LIB, 9);
            let x = battle(g, LIB);
            let k = g.object(x).unwrap().stable_id;
            entry(g, c, None);
            resolve(g, pick(x));
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        4199 => {
            let t = creature(g, "Large", 10, 10);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_x(6).with_targets(vec![O(t)]));
            for i in 1..=6 {
                g.force_next_die_roll(i);
            }
            pop(g);
            assert_eq!(g.counter_count(t, CounterType::MinusOneMinusOne), 6);
            assert_eq!(tokens(g).len(), 3);
            assert!(c.scenario.starts_with("unsupported:"));
        }
        4226 => {
            let y = bear(g);
            let x = entry(g, c, Some(y));
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            pop(g);
            assert_eq!(g.damage_on(y), 1);
            assert_eq!(g.damage_on(x), 2);
        }
        4246 | 4249 | 4254 => {
            permanent(g, c);
            let a = creature(g, "Scout", 1, 1);
            let b = creature(g, "Second", 2, 1);
            if c.id == 4254 {
                boost(g, b);
                let x = give(g, "Ruinous Gremlin", LIB);
                assert!(!can(g, x));
                fund(g, "r");
                assert!(can(g, x));
                cast(g, x, &mut Pick::default());
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                pop(g);
                let y = give(g, "Bone Picker", LIB);
                fund(g, "b");
                assert!(!can(g, y));
                leave(g, a);
                creature(g, "New Scout", 1, 2);
                assert!(can(g, y));
                cast(g, y, &mut Pick::default());
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            } else {
                let y = give(g, BEAR, LIB);
                fund(g, "1g");
                assert!(!can(g, y));
                g.add_counters(b, P, 1).unwrap();
                g.refresh_continuous_state().unwrap();
                assert!(can(g, y));
                if c.id == 4249 {
                    out(g, a);
                    assert!(!can(g, y));
                }
            }
        }
        4270 => {
            let a = add(g, "Holy Strength", A);
            let y = bear(g);
            attach(g, a, y);
            let other = add(g, "Fervor", B);
            // Track the spell on the stack, not the new graveyard object.
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            pop(g);
            assert_eq!((life(g, A), life(g, B)), (18, 18));
            assert!(g.source_dealt_damage_this_turn(other));
            assert!(g.source_dealt_damage_this_turn(a));
            assert!(!g.source_dealt_damage_this_turn(x));
            assert_eq!(g.damage_on(y), 2);
            assert!(g.creature_was_damaged_by_source_this_turn(y, a));
            assert!(!g.creature_was_damaged_by_source_this_turn(y, x));
        }
        4279..=4281 => {
            let x = permanent(g, c);
            let a = add(g, "Fervor", A);
            let b = if c.id == 4279 {
                Some(permanent(g, c))
            } else {
                None
            };
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            g.mark_upkeep_began(A);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(g, &mut q);
            let count = |s| q.entries.iter().filter(|e| e.source == s).count();
            assert_eq!(count(a), 1 + usize::from(b.is_some()));
            assert_eq!(count(x), usize::from(b.is_some()));
            if let Some(z) = b {
                assert_eq!(count(z), 1);
            }
            if c.id == 4281 {
                stack(g, q, a, 1, None);
                let mut h = g.clone();
                fund(&mut h, "2");
                pop(&mut h);
                assert!(h.battlefield.contains(&a));
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                resolve(
                    g,
                    Pick {
                        decline: true,
                        ..Default::default()
                    },
                );
                assert!(!g.battlefield.contains(&a));
            }
        }
        4288 => {
            let x = permanent(g, c);
            let y = add(g, "Seal of Cleansing", B);
            let z = add(g, "Sol Ring", A);
            assert!(action(g, y, 0).is_none());
            leave(g, x);
            put(g, x, 1);
            pop(g);
            assert_eq!(g.current_controller(y), Some(A));
            activate(g, y, 0, "", Some(z));
            pop(g);
            assert!(!g.battlefield.contains(&z));
        }
        4291 => {
            for removed in [false, true] {
                let g = &mut game();
                let y = give(g, "Ensoul Artifact", LIB);
                let k = g.object(y).unwrap().stable_id;
                let x = entry(g, c, None);
                change(g, x, Modification::AddCardTypes(vec![CardType::Artifact]));
                if removed {
                    out(g, x);
                }
                resolve(g, pick(y));
                let t = g.find_object_by_stable_id(k).unwrap();
                if removed {
                    assert!(g.player(A).unwrap().hand.contains(&t));
                } else {
                    assert_eq!(
                        g.object(t).unwrap().attached_to,
                        Some(AttachmentTarget::Object(x))
                    );
                }
            }
        }
        _ => unreachable!(),
    }
}
fn av(c: &Case) {
    let g = &mut game();
    match c.id {
        4309 | 4314 => {
            for both in [false, true] {
                let g = &mut game();
                let x = permanent(g, c);
                let y = if both {
                    add(g, "Boros Recruit", A)
                } else {
                    bear(g)
                };
                let n = g.current_power(y).unwrap();
                combat(g, x, Some(y));
                pop(g);
                assert_eq!(g.turn.step, Some(Step::BeginCombat));
                assert_eq!(g.current_power(y), Some(n + 2));
                assert_eq!(g.object_has_ability(y, &StaticAbility::trample()), both);
                assert_eq!(g.object_has_ability(y, &StaticAbility::vigilance()), both);
                begin(g, y);
                assert_eq!(g.is_tapped(y), !both);
            }
        }
        4318 => {
            let x = permanent(g, c);
            simple(g, &d(BEAR), &[]);
            put(g, x, 1);
            let mut h = g.clone();
            resolve(
                &mut h,
                Pick {
                    decline: true,
                    ..Default::default()
                },
            );
            assert_eq!(life(&h, A), 20);
            pop(g);
            assert_eq!(life(g, A), 21);
        }
        4327 => {
            let x = permanent(g, c);
            let y = permanent(g, c);
            add(g, "Ensnaring Bridge", A);
            fill(g, A, Hand, 2);
            pt(g, x, 2, 3);
            let q = attackers_ready(g, &[x, y]);
            pt(g, x, 2, 3);
            queue(g, q);
            all(g);
            pt(g, x, 3, 3);
            pt(g, y, 3, 3);
        }
        4337 => {
            let x = permanent(g, c);
            let y = add(g, BEAR, B);
            let k = g.object(y).unwrap().stable_id;
            attackers(g, x, &[x]);
            pop(g);
            let q = pending(g);
            queue(g, q);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            pop(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&z));
            simple(g, &d("Disorient"), &[x]);
            assert!(g.current_power(x).unwrap() < 2);
            assert!(g.exile.contains(&z));
            out(g, x);
            // Flush deferred duration-end returns before inspecting the board.
            ironsmith::game_loop::advance_priority_with_dm(g, &mut TriggerQueue::new(), &mut First)
                .unwrap();
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        4339 => {
            for old in [false, true] {
                let g = &mut game();
                add(g, "Soul Warden", A);
                let s = old.then(|| add(g, "Sol Ring", A));
                let a = give(g, "Ensoul Artifact", LIB);
                let k = g.object(a).unwrap().stable_id;
                let b = give(g, "Memnite", LIB);
                let j = g.object(b).unwrap().stable_id;
                entry(g, c, None);
                resolve(
                    g,
                    Pick {
                        all: true,
                        ..Default::default()
                    },
                );
                let t = g.find_object_by_stable_id(k).unwrap();
                let y = g.find_object_by_stable_id(j).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.battlefield.contains(&t), old);
                if let Some(z) = s {
                    assert_eq!(
                        g.object(t).unwrap().attached_to,
                        Some(AttachmentTarget::Object(z))
                    );
                }
            }
        }
        4356 | 4357 | 4363 => {
            let x = permanent(g, c);
            let y = add(
                g,
                if c.id == 4357 {
                    "Elvish Visionary"
                } else {
                    BEAR
                },
                A,
            );
            g.tap(y);
            g.add_counters(y, P, 2).unwrap();
            let a = add(g, "Holy Strength", A);
            attach(g, a, y);
            let z = if c.id == 4363 {
                let t = play(g, &d("Clone"), &[], pick(y));
                assert_eq!(g.current_name(t).unwrap(), BEAR);
                t
            } else {
                y
            };
            g.add_player_counters_with_source(A, CounterType::Energy, 2, Some(x), Some(A))
                .unwrap();
            combat(g, x, None);
            resolve(g, pick(z));
            let mut q = pending(g);
            put_triggers_on_stack_with_dm(g, &mut q, &mut pick(z)).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
            pop(g);
            assert_eq!(g.current_name(x), g.current_name(y));
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!g.is_tapped(x));
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            if c.id == 4357 {
                put(g, x, 0);
                pt(g, x, 1, 1);
            } else {
                pt(g, x, 2, 2);
            }
        }
        4381 => {
            let y = add(g, BEAR, B);
            let key = g.object(y).unwrap().stable_id;
            let ban = add(g, "Banishing Light", A);
            start(g, ban, true, 0, &[y]);
            pop(g);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            modes(g, c, &[1, 2]);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(B).unwrap().graveyard.contains(&z));
        }
        4407 | 4412 => {
            let g = &mut GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            let y = add(g, if c.id == 4412 { "Soul Warden" } else { BEAR }, A);
            let x = play(g, &c.def, &[], pick(y));
            assert_eq!(g.current_name(x), g.current_name(y));
            let _ = pending(g);
            if c.id == 4407 {
                boost(g, x);
                g.add_counters(x, P, 2).unwrap();
                let a = add(g, "Bonesplitter", A);
                attach(g, a, x);
                pt(g, x, 9, 7);
            }
            attackers(g, x, &[x]);
            pop(g);
            let ts = tokens(g);
            assert_eq!(ts.len(), 2);
            let q = pending(g);
            for t in ts {
                assert_eq!(g.current_name(t), g.current_name(y));
                assert!(g.current_has_card_type(t, CardType::Artifact));
                assert!(g.is_tapped(t));
                assert_eq!(g.counter_count(t, P), 0);
                if c.id == 4412 {
                    assert_eq!(q.entries.iter().filter(|e| e.source == t).count(), 1);
                } else {
                    pt(g, t, 2, 2);
                }
            }
        }
        4448 => {
            let x = permanent(g, c);
            let y = battle(g, BF);
            assert!(g.set_battle_protector(y, B));
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(y, &StaticAbility::indestructible()));
            let n = g.counter_count(y, CounterType::Defense);
            assert!(n > 1);
            for amount in [1, n - 1] {
                effect(
                    g,
                    x,
                    A,
                    Effect::deal_damage(amount as i32, ChooseSpec::SpecificObject(y)),
                );
                if amount == 1 && n > 2 {
                    assert_eq!(g.counter_count(y, CounterType::Defense), n - 1);
                }
            }
            assert_eq!(g.counter_count(y, CounterType::Defense), 0);
            put(g, y, 1);
            pop(g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(
                g.current_name(g.stack[0].object_id).unwrap(),
                "Awakened Skyclave"
            );
            assert_eq!(g.stack[0].controller, A);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ash" => ash(c),
        "ata" => ata(c),
        "aura" => aura(c),
        "av" => av(c),
        s if s.starts_with("unsupported:") => match c.id {
            4008 => ata(c),
            4199 => aura(c),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    }
}
