//! Base characteristics, negative power, combat statistics and death checks.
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
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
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
fn typ(g: &mut GameState, x: ObjectId, t: Subtype) {
    change(g, x, Modification::AddSubtypes(vec![t]));
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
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
fn harm(g: &mut GameState, x: ObjectId, y: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(y))],
    ));
    pop(g);
}
fn debuff(g: &mut GameState, y: ObjectId) {
    play(g, &d("Disorient"), &[y], Pick::default());
    assert!(g.current_power(y).unwrap() < 0);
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
fn defender(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    let y = add(&mut g, BEAR, B);
    begin(&mut g, x);
    block(&mut g, &[(y, x)]);
    play(&mut g, &d("Diminish"), &[x], Pick::default());
    boost(&mut g, x);
    g.add_counters(x, P, 1).unwrap();
    change(&mut g, x, Modification::SwitchPowerToughness);
    pt(&mut g, x, 5, 5);
    activate(&mut g, x, 0, if c.id == 57624 { "" } else { "1" }, Some(y));
    boost(&mut g, y);
    pop(&mut g);
    // Target 5/5 sets toughness to 6 and (only for Defender) power to 4.
    // The +3/+3, counter and switch still apply, in that order.
    pt(&mut g, x, 10, if c.id == 57624 { 5 } else { 8 });
}
fn signed(c: &Case) {
    let mut g = game();
    match c.id {
        10920 | 17357 => {
            let x = bear(&mut g);
            play(&mut g, &c.def, &[x], Pick::default());
            assert!(g.current_power(x).unwrap() < 0);
            begin(&mut g, x);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        10987 | 10989 | 10990 => {
            for n in 0..=2 {
                let mut h = game();
                let x = permanent(&mut h, c);
                assert_eq!(h.current_power(x), Some(-1));
                for _ in 0..n {
                    activate(&mut h, x, 0, "r", None);
                    pop(&mut h);
                }
                begin(&mut h, x);
                assert!(
                    ironsmith::rules::combat::deals_first_strike_damage_with_game(
                        h.object(x).unwrap(),
                        &h
                    )
                );
                assert_eq!(h.current_power(x), Some(n - 1));
                hit(&mut h, true);
                let amount = (n - 1).max(0);
                assert_eq!(h.player(B).unwrap().life, 20 - amount);
                hit(&mut h, false);
                assert_eq!(h.player(B).unwrap().life, 20 - 2 * amount);
            }
        }
        39553 | 39554 => {
            let x = permanent(&mut g, c);
            if c.id == 39553 {
                add(&mut g, "Assault Formation", A);
            }
            debuff(&mut g, x);
            let (p, t) = stats(&g, x);
            assert_ne!(-p, t);
            if c.id == 39554 {
                let y = add(&mut g, BEAR, B);
                play(&mut g, &d("Rabid Bite"), &[x, y], Pick::default());
                assert_eq!(g.damage_on(y), 0);
            }
            begin(&mut g, x);
            hit(&mut g, false);
            assert_eq!(g.current_power(x), Some(p));
            assert_eq!(
                g.player(B).unwrap().life,
                20 - if c.id == 39553 { t } else { -p }
            );
        }
        29596 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            g.add_counters(y, P, 1).unwrap();
            combat(&mut g, x, Some(y));
            debuff(&mut g, x);
            pop(&mut g);
            assert_eq!(g.counter_count(y, P), 1);
            assert_eq!(g.counter_count(y, M), 0);
            assert!(g.object_has_ability(y, &StaticAbility::haste()));
        }
        32579 => {
            for tapped in [true, false] {
                let mut h = game();
                let x = permanent(&mut h, c);
                let before = stats(&h, x);
                let y = add(&mut h, BEAR, B);
                debuff(&mut h, y);
                if tapped {
                    h.tap(y);
                }
                attackers(&mut h, x, &[x]);
                pop(&mut h);
                assert_eq!(stats(&h, x), before);
            }
        }
        48377 | 48381 => {
            let x = permanent(&mut g, c);
            if c.id == 48377 {
                debuff(&mut g, x);
            } else {
                let anthem = add(&mut g, "Glorious Anthem", A);
                let _ = anthem;
                g.add_counters(x, M, 1).unwrap();
            }
            let y = play(
                &mut g,
                &d(if c.id == 48377 {
                    "Char-Rumbler"
                } else {
                    "Llanowar Elves"
                }),
                &[],
                Pick::default(),
            );
            assert!(g.current_power(x) < g.current_power(y));
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.current_power(x), Some(if c.id == 48377 { -5 } else { 2 }));
        }
        15895 => {
            g.lose_life(A, 11);
            let x = permanent(&mut g, c);
            pt(&mut g, x, 4, 4);
            g.gain_life(A, 2);
            pt(&mut g, x, 2, 2);
            add(&mut g, "Platinum Angel", A);
            g.lose_life(A, 14);
            assert_eq!(g.player(A).unwrap().life, -3);
            pt(&mut g, x, 13, 13);
        }
        _ => unreachable!(),
    }
}
fn named_in(g: &GameState, z: Zone) -> Vec<ObjectId> {
    g.objects_in_zone(z)
        .into_iter()
        .filter(|&x| g.object(x).unwrap().owner == A)
        .collect()
}
fn numeric(c: &Case) {
    let mut g = game();
    let y = bear(&mut g);
    match c.id {
        31709 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, CounterType::Loyalty, 7).unwrap();
            out(&mut g, y);
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        16649 | 16650 | 16651 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 2).unwrap();
            give(&mut g, BEAR, Zone::Hand);
            for _ in 0..4 {
                g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, x, 1, Some(Target::Player(B)));
            pop(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(x, P), 0);
            sba(&mut g);
            pt(&mut g, x, 1, 1);
        }
        62878 | 62881 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            let t = if c.id == 62878 {
                change(&mut g, x, Modification::SwitchPowerToughness);
                x
            } else {
                y
            };
            assert!(g.current_toughness(t) < g.current_power(x));
            activate(&mut g, x, 0, "", Some(t));
            pop(&mut g);
            assert!(g.object_has_ability(t, &StaticAbility::flying()));
            if c.id == 62881 {
                boost(&mut g, t);
                assert!(g.current_toughness(t) > g.current_power(x));
                let k = g.object(t).unwrap().stable_id;
                step(&mut g, x, Step::End, None);
                pop(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
        }
        52234 => {
            let x = permanent(&mut g, c);
            let k = g.object(x).unwrap().stable_id;
            for _ in 0..3 {
                give(&mut g, BEAR, Zone::Hand);
            }
            for _ in 0..3 {
                activate(&mut g, x, 0, "", None);
            }
            assert_eq!(g.stack.len(), 3);
            assert!(named_in(&g, Zone::Hand).is_empty());
            pop(&mut g);
            sba(&mut g);
            pop(&mut g);
            sba(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
            pop(&mut g);
            assert!(g.stack.is_empty());
            pt(&mut g, y, 2, 2);
        }
        _ => unreachable!(),
    }
}
fn death(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    if matches!(c.id, 11089 | 69055) {
        for _ in 0..3 {
            give(&mut g, BEAR, Zone::Library);
        }
        play(&mut g, &d("Concentrate"), &[], Pick::default());
        assert_eq!(g.player(A).unwrap().hand.len(), 3);
        let q = pending(&mut g);
        stack(&mut g, q, x, 3, None);
        for n in 1..=3 {
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), n);
        }
        return;
    }
    let witness = add(&mut g, "Thalia, Guardian of Thraben", A);
    let y = if matches!(c.id, 53781 | 67308) {
        if c.id == 53781 {
            g.add_counters(x, P, 3).unwrap();
        }
        bear(&mut g)
    } else {
        x
    };
    for _ in 0..4 {
        give(&mut g, BEAR, Zone::Library);
    }
    g.add_counters(y, P, 2).unwrap();
    g.refresh_continuous_state().unwrap();
    let t = g.current_toughness(y).unwrap();
    assert!(t >= 2);
    g.add_counters(y, M, t as u32).unwrap();
    dies(&mut g, y);
    let q = pending(&mut g);
    stack(
        &mut g,
        q,
        x,
        1,
        (c.id == 53781).then_some(Target::Object(witness)),
    );
    pop(&mut g);
    match c.id {
        732 | 53781 => assert_eq!(g.counter_count(witness, P), 2),
        7360 | 69054 => assert_eq!(named_in(&g, Zone::Hand).len(), 2),
        _ => {
            let mut left = named_in(&g, BF);
            left.retain(|&o| o != x && o != witness);
            assert_eq!(left.len(), 2);
        }
    }
}
fn mortal(c: &Case) {
    let mut g = game();
    let a = bear(&mut g);
    match c.id {
        15440 | 32838 | 37152 | 60157 => {
            let mut source = None;
            let x = match c.id {
                15440 => permanent(&mut g, c),
                32838 => {
                    play(&mut g, &c.def, &[a], Pick::default());
                    a
                }
                _ => {
                    typ(
                        &mut g,
                        a,
                        if c.id == 37152 {
                            Subtype::Knight
                        } else {
                            Subtype::Sliver
                        },
                    );
                    source = Some(permanent(&mut g, c));
                    a
                }
            };
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            let n = g.current_toughness(x).unwrap() as u32;
            let mut lethal = g.clone();
            lethal.mark_damage(x, n);
            sba(&mut lethal);
            assert_eq!(lethal.damage_on(x), n);
            if c.id == 60157 {
                out(&mut lethal, source.unwrap());
                dies(&mut lethal, x);
            } else {
                let mut touch = g.clone();
                touch.mark_damage(x, 1);
                touch.mark_deathtouch_damage_since_sba(x);
                sba(&mut touch);
                assert_eq!(touch.object(x).unwrap().zone, BF);
                play(&mut g, &d("Murder"), &[x], Pick::default());
                assert_eq!(g.object(x).unwrap().zone, BF);
                let k = g.object(x).unwrap().stable_id;
                g.add_counters(x, M, n).unwrap();
                sba(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if c.id == 15440 {
                        Zone::Library
                    } else {
                        Zone::Graveyard
                    }
                );
            }
        }
        68026 => {
            g.lose_life(A, 15);
            let x = permanent(&mut g, c);
            pt(&mut g, a, 4, 4);
            g.mark_damage(a, 2);
            sba(&mut g);
            let mut h = g.clone();
            out(&mut h, x);
            dies(&mut h, a);
            g.gain_life(A, 1);
            dies(&mut g, a);
        }
        66956 => {
            let y = creature(&mut g, "Witness", 5, 5);
            g.mark_damage(y, 4);
            let x = play(&mut g, &c.def, &[], Pick::default());
            dies(&mut g, y);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 1);
        }
        42499 => {
            let x = permanent(&mut g, c);
            animate(&mut g, x);
            g.mark_damage(x, 2);
            sba(&mut g);
            let f = give(&mut g, "Forest", Zone::Hand);
            g.move_object_by_effect(f, BF).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            pt(&mut g, x, 4, 2);
            dies(&mut g, x);
        }
        23535 => {
            let x = permanent(&mut g, c);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            let z = add(&mut g, "Hill Giant", A);
            harm(&mut g, z, a, 1);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, Some(Target::Player(B)));
            boost(&mut g, a);
            pt(&mut g, a, 7, 5);
            let mut h = g.clone();
            out(&mut h, a);
            pop(&mut h);
            assert_eq!(h.player(B).unwrap().life, 13);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 13);
        }
        31529 => {
            let x = permanent(&mut g, c);
            harm(&mut g, a, x, 7);
            dies(&mut g, x);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            {
                assert_eq!(
                    named_in(&g, BF)
                        .into_iter()
                        .filter(|&x| g.current_has_subtype(x, Subtype::Insect))
                        .count(),
                    7
                );
            }
        }
        46185 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            begin(&mut g, x);
            block(&mut g, &[(y, x)]);
            let q = hit(&mut g, false);
            assert_eq!(g.damage_on(y), 1);
            stack(&mut g, q, x, 1, None);
            sba(&mut g);
            pop(&mut g);
            dies(&mut g, y);
        }
        4203 | 4204 => {
            let x = permanent(&mut g, c);
            let z = add(&mut g, "Vraska the Unseen", A);
            g.add_counters(z, CounterType::Loyalty, 4).unwrap();
            if c.id == 4203 {
                debuff(&mut g, x);
            }
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            if c.id == 4204 {
                out(&mut g, z);
            }
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        _ => unreachable!(),
    }
}
fn base(c: &Case) {
    for n in [1, 2] {
        let mut g = game();
        let cda = matches!(c.id, 2367 | 6191 | 35015 | 52055);
        let zero = matches!(c.id, 2370 | 6193 | 35017 | 52057);
        let name = if cda {
            "Mortivore"
        } else if zero {
            "Nighthowler"
        } else if n == 1 {
            "Llanowar Elves"
        } else {
            BEAR
        };
        for _ in 0..n {
            give(&mut g, BEAR, Zone::Graveyard);
        }
        if matches!(c.id, 52055..=52057) {
            let x = permanent(&mut g, c);
            add(&mut g, "Glorious Anthem", A);
            let y = play(&mut g, &d(name), &[], Pick::default());
            pt(&mut g, y, n + 1, n + 1);
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == x);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for _ in 0..2 {
                if !g.stack.is_empty() {
                    pop(&mut g);
                }
            }
            assert_eq!(
                g.object_has_ability(y, &StaticAbility::haste()),
                n == 1 && !zero
            );
            continue;
        }
        let y = add(&mut g, name, A);
        pt(&mut g, y, n, n);
        let set = !cda && !zero && n == 2;
        if set {
            play(&mut g, &d("Diminish"), &[y], Pick::default());
        }
        let raw = if set { 1 } else { n };
        if matches!(c.id, 35015..=35017) {
            let x = permanent(&mut g, c);
            typ(&mut g, y, Subtype::Zombie);
            give(&mut g, BEAR, Zone::Library);
            for changed in [true, false] {
                let mut h = g.clone();
                if changed {
                    boost(&mut h, y);
                }
                h.move_object_by_effect(y, Zone::Graveyard).unwrap();
                let q = pending(&mut h);
                let expected = usize::from(zero || changed);
                stack(&mut h, q, x, expected, None);
                if expected > 0 {
                    pop(&mut h);
                }
                assert_eq!(named_in(&h, Zone::Hand).len(), expected);
            }
        } else if matches!(c.id, 6191..=6193) {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 2).unwrap();
            boost(&mut g, y);
            pt(&mut g, y, raw + 3, raw + 3);
            attackers(&mut g, x, &[x]);
            pop(&mut g);
            let m = raw + 3 + if !zero && raw == 1 { 2 } else { 0 };
            pt(&mut g, y, m, m);
        } else {
            boost(&mut g, y);
            let aberration = entry(&mut g, c, None);
            let k = g.object(y).unwrap().stable_id;
            resolve(
                &mut g,
                Pick {
                    choice: Some(y),
                    ..Default::default()
                },
            );
            let eligible = zero || raw == 1;
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                if eligible { Zone::Graveyard } else { BF }
            );
            assert_eq!(
                named_in(&g, BF)
                    .into_iter()
                    .filter(|&id| id != aberration && g.current_has_subtype(id, Subtype::Angel))
                    .count(),
                usize::from(eligible)
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "defender" => defender(c),

        "signed" => signed(c),
        "numeric" => numeric(c),
        "death" => death(c),
        "mortal" => mortal(c),
        "base" => base(c),

        _ => unreachable!(),
    }
}
