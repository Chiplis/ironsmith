//! Power and toughness comparisons across entry, triggering and resolution.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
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
impl Pick {
    fn target(t: Target) -> Self {
        Self {
            target: Some(t),
            ..Default::default()
        }
    }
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
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn entry(g: &mut GameState, c: &Case, t: Option<ObjectId>) -> ObjectId {
    let x = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, x, 1, t.map(Target::Object));
    x
}

fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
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
fn announce(g: &mut GameState, c: &Case, t: Option<ObjectId>, mode: Option<usize>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.targets = t.map(Target::Object).into_iter().collect();
    e.chosen_modes = mode.map(|i| vec![i]);
    g.push_to_stack(e);
}
fn library(g: &mut GameState) {
    for _ in 0..6 {
        give(g, BEAR, Zone::Library);
    }
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn body(n: i32, t: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guest")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(n, t))
        .build()
}
fn drawn(c: &Case) {
    let small = matches!(c.id, 41665 | 74811);
    let n = match c.id {
        19843 | 25960 | 25961 => 3,
        41665 | 74811 => 2,
        _ => 4,
    };
    for succeeds in [false, true] {
        let mut g = game();
        library(&mut g);
        let x = permanent(&mut g, c);
        if c.id == 41665 {
            fund(&mut g, "1");
        }
        let before = if small {
            if succeeds { 2 } else { 3 }
        } else {
            if succeeds { n } else { n - 1 }
        };
        // Use a static bonus so the power check has to include continuous effects.
        add(&mut g, "Glorious Anthem", A);
        let y = play(&mut g, &body(before - 1, 3), &[], Pick::default());
        pt(&mut g, y, before, 4);
        let q = pending(&mut g);
        stack(&mut g, q, x, usize::from(succeeds), None);
        if small == succeeds {
            boost(&mut g, y);
        } else {
            play(&mut g, &d("Disorient"), &[y], Pick::default());
        }
        if succeeds {
            pop(&mut g);
        } else {
            let q = pending(&mut g);
            assert!(q.entries.iter().all(|e| e.source != x));
        }
        assert_eq!(hand(&g), usize::from(succeeds));
    }
}
fn self_entry(c: &Case) {
    let mut g = game();
    let x = if c.id == 37597 {
        for _ in 0..3 {
            add(&mut g, "Glorious Anthem", A);
        }
        play(&mut g, &c.def, &[], Pick::default())
    } else {
        permanent(&mut g, c)
    };

    let before = stats(&g, x);
    if c.id != 37597 {
        let a = play(&mut g, &body(3, 3), &[], Pick::default());
        let q = pending(&mut g);
        assert!(q.entries.iter().all(|e| e.source != x));
        boost(&mut g, a);
        let q = pending(&mut g);
        assert!(q.entries.iter().all(|e| e.source != x));
        add(&mut g, "Glorious Anthem", A);
        let b = play(&mut g, &body(3, 3), &[], Pick::default());
        assert_eq!(g.current_power(b), Some(4));
    }
    let q = pending(&mut g);
    stack(&mut g, q, x, 1, None);
    pop(&mut g);
    let bonus = if c.id == 37597 { 1 } else { 2 };
    pt(&mut g, x, before.0 + bonus, before.1 + bonus);
    assert_eq!(g.counter_count(x, P), 1);
}
fn compare(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = permanent(&mut g, c);
        let (p, t) = stats(&g, x);
        if c.id == 59060 {
            let y = play(&mut g, &body(1, 1), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            if !yes {
                boost(&mut g, y);
            }
            pop(&mut g);
            assert_eq!(g.counter_count(y, P), if yes { 2 } else { 0 });
        } else if c.id == 76472 {
            g.add_counters(x, P, 4).unwrap();
            let mut v = body(if yes { 6 } else { 5 }, 4);
            v.card.color_indicator = Some(ColorSet::GREEN);
            play(&mut g, &v, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), if yes { 6 } else { 5 });
        } else {
            let no_trigger = c.id == 20895;
            let d0 = if c.id == 58268 {
                body(p, t + 1)
            } else {
                body(if no_trigger { p } else { p + 1 }, 4)
            };
            let d0 = if c.id == 20897 {
                add(&mut g, "Master of Etherium", A);
                CardDefinitionBuilder::new(CardId::new(), "Robot")
                    .card_types(vec![CardType::Artifact, CardType::Creature])
                    .power_toughness(PowerToughness::fixed(p, 4))
                    .build()
            } else {
                d0
            };
            let y = play(&mut g, &d0, &[], Pick::default());
            let q = pending(&mut g);
            if no_trigger {
                assert!(q.entries.iter().all(|e| e.source != x));
                boost(&mut g, y);
                assert!(pending(&mut g).entries.iter().all(|e| e.source != x));
                play(&mut g, &body(p + 1, 3), &[], Pick::default());
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, None);
                pop(&mut g);
                assert_eq!(g.counter_count(x, P), 1);
                continue;
            }
            stack(&mut g, q, x, 1, None);
            if !yes {
                boost(&mut g, x);
            }
            if c.id == 20896 {
                out(&mut g, y);
            }
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), u32::from(yes));
        }
    }
}
fn qualified(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    library(&mut g);
    let attack_case = matches!(c.id, 47231 | 47232);
    let upkeep = matches!(c.id, 12381 | 12383);
    let (p, t) = if !upkeep { stats(&g, x) } else { (0, 0) };
    let fire = |g: &mut GameState, n| {
        let q = if attack_case {
            g.remove_summoning_sickness(x);
            attack(g, &[x])
        } else {
            let mut q = TriggerQueue::new();
            g.turn.phase = if upkeep {
                Phase::Beginning
            } else {
                Phase::Combat
            };
            g.turn.step = Some(if upkeep {
                Step::Upkeep
            } else {
                Step::BeginCombat
            });
            generate_and_queue_step_triggers(g, &mut q);
            q
        };
        stack(g, q, x, n, None)
    };
    let mut h = g.clone();
    fire(&mut h, 0);
    creature(&mut h, "Late", 7, 4);
    assert!(pending(&mut h).entries.iter().all(|e| e.source != x));
    let y = creature(&mut g, "First", 4, 3);
    let z = creature(&mut g, "Second", 5, 3);
    if c.id == 8117 {
        give(&mut g, "Forest", Zone::Hand);
    }
    fire(&mut g, 1);
    let mut h = g.clone();
    out(&mut h, y);
    out(&mut h, z);
    pop(&mut h);
    if !upkeep {
        pt(&mut h, x, p, t);
    } else {
        assert_eq!(hand(&h), 0);
    }
    out(&mut g, y);
    if c.id == 12383 {
        out(&mut g, z);
        creature(&mut g, "Different", 6, 3);
    } else {
        creature(&mut g, "Third", 4, 4);
    }
    pop(&mut g);
    if upkeep {
        assert_eq!(hand(&g), 1);
    } else if attack_case {
        out(&mut g, z);
        let extra = g.objects_in_zone(BF).into_iter().find(|&a| a != x).unwrap();
        out(&mut g, extra);
        pt(&mut g, x, p + 2, t + 2);
    } else if c.id == 8117 {
        assert_eq!(hand(&g), 1);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    } else {
        pt(&mut g, x, p + 1, t + 1);
        assert_eq!(
            g.counter_count(x, P),
            u32::from(matches!(c.id, 44910 | 44911))
        );
    }
}
fn greatest(c: &Case) {
    for other in [4, 5, 6] {
        let mut g = game();
        let x = permanent(&mut g, c);
        creature(&mut g, "First", 5, 3);
        if c.id != 42108 {
            creature(&mut g, "Second", 5, 5);
        }
        let y = g.create_object_from_definition(&body(other, 2), B, BF);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        stack(
            &mut g,
            q,
            x,
            usize::from(other < 5),
            Some(Target::Object(y)),
        );
        if other == 4 {
            let mut h = g.clone();
            h.add_counters(y, P, 1).unwrap();
            pop(&mut h);
            assert_eq!(h.current_controller(y), Some(B));
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
        }
    }
}
fn counters(c: &Case) {
    let mut g = game();
    let a = bear(&mut g);
    match c.id {
        11390 => {
            library(&mut g);
            let x = entry(&mut g, c, None);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(hand(&h), 0);
            g.add_counters(a, P, 4).unwrap();
            g.add_counters(x, P, 2).unwrap();
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        3552 => {
            let x = permanent(&mut g, c);
            let b = bear(&mut g);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            attackers(&mut g, x, &[a]);
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 1);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(b)));
            pt(&mut g, a, 3, 3);
            pt(&mut g, b, 2, 2);
        }
        6050 | 34365 | 34366 | 22486 => {
            let was = (c.id == 6050).then(|| permanent(&mut g, c));
            let y = play(&mut g, &d("Arcbound Worker"), &[], Pick::default());
            if let Some(_) = was {
                assert_eq!(g.counter_count(y, P), 2);
            } else {
                assert_eq!(g.counter_count(y, P), 1);
                out(&mut g, y);
                play(&mut g, &d("Battlegrowth"), &[a], Pick::default());
                play(&mut g, &d("Battlegrowth"), &[a], Pick::default());
                assert_eq!(g.counter_count(a, P), 2);
                let x = permanent(&mut g, c);
                out(&mut g, a);
                step(&mut g, x, Step::End, None);
                pop(&mut g);
                if c.id == 22486 {
                    assert_eq!(g.counter_count(x, P), 1);
                } else {
                    assert_eq!(
                        g.objects_in_zone(BF)
                            .into_iter()
                            .filter(|&z| g.current_has_subtype(z, Subtype::Insect))
                            .count(),
                        3
                    );
                }
            }
        }
        31057 | 31058 => {
            let x = permanent(&mut g, c);
            let (p, t) = stats(&g, x);
            g.add_counters(a, P, 4).unwrap();
            pt(&mut g, x, p + 1, t + 1);
            activate(&mut g, x, 0, "3w", Some(x));
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
            pt(&mut g, x, p + 2, t + 2);
            out(&mut g, a);
            pt(&mut g, x, p + 1, t + 1);
        }
        33334 => {
            library(&mut g);
            g.add_counters(a, P, 2).unwrap();
            play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(hand(&g), 1);
            g.remove_counters(a, P, 2, None, None).unwrap();
            pt(&mut g, a, 2, 2);
            assert!(g.object_has_ability(a, &StaticAbility::indestructible()));
        }
        9632 | 32435 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(a));
            if c.id == 9632 {
                g.add_counters(x, P, 3).unwrap();
                pop(&mut g);
                pt(&mut g, a, 5, 5);
            } else {
                add(&mut g, "Llanowar Elves", A);
                add(&mut g, "Elvish Mystic", A);
                pop(&mut g);
                assert_eq!(g.counter_count(a, P), 3);
            }
        }
        62614 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Ornithopter", A);
            let z = add(&mut g, "Ornithopter", B);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            for o in [x, y] {
                assert_eq!(g.counter_count(o, P), 1);
            }
            for o in [a, z] {
                assert_eq!(g.counter_count(o, P), 0);
            }
        }
        65963 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, B);
            for yes in [false, true] {
                if yes {
                    g.add_counters(y, M, 1).unwrap();
                }
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.object_has_ability(x, &StaticAbility::vigilance()), yes);
                assert_eq!(g.object_has_ability(x, &StaticAbility::deathtouch()), yes);
            }
        }
        67013 => {
            library(&mut g);
            let x = permanent(&mut g, c);
            let y = play(&mut g, &d(BEAR), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            out(&mut g, y);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        69314 => {
            let b = creature(&mut g, "Other", 1, 4);
            let x = play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(g.counter_count(x, P), 6);
            out(&mut g, b);
            boost(&mut g, a);
            assert_eq!(g.counter_count(x, P), 6);
        }
        70891 => {
            change(
                &mut g,
                a,
                Modification::SetColors(ColorSet::RED.union(ColorSet::GREEN)),
            );
            add(&mut g, BEAR, B);
            let x = play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(g.counter_count(x, P), 2);
        }
        75287 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 1).unwrap();
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![ironsmith::Effect::plus_one_counters(
                    4,
                    ironsmith::ChooseSpec::SpecificObject(a),
                )],
            ));
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 4);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 2);
        }
        75853 => {
            let x = permanent(&mut g, c);
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 2);
        }
        _ => unreachable!(),
    }
}
fn battle(c: &Case) {
    let mut g = game();
    let a = bear(&mut g);
    match c.id {
        4667..=4669 => {
            library(&mut g);
            let x = permanent(&mut g, c);
            g.add_counters(x, P, 3).unwrap();
            let mut h = g.clone();
            h.add_counters(x, P, 1).unwrap();
            begin(&mut h, x);
            let q = hit(&mut h, false);
            assert!(q.entries.iter().all(|e| e.source != x));
            begin(&mut g, x);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(hand(&h), 1);
            assert_eq!(h.counter_count(x, P), 4);
            if c.id == 4668 {
                out(&mut g, x);
            } else {
                g.add_counters(x, P, 1).unwrap();
            }
            pop(&mut g);
            assert_eq!(hand(&g), 0);
        }
        5264 => {
            let x = permanent(&mut g, c);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            pt(&mut g, a, 2, 3);
            begin(&mut g, a);
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 17);
            pt(&mut g, a, 2, 3);
        }
        10653 => {
            let x = permanent(&mut g, c);
            let b = add(&mut g, BEAR, B);
            let third = add(&mut g, BEAR, B);
            begin(&mut g, x);
            let legal = |h: &GameState| {
                ironsmith::combat_state::declare_blockers(
                    h,
                    &mut h.combat.clone().unwrap(),
                    vec![(b, x), (third, x)],
                )
                .is_ok()
            };
            assert!(!legal(&g));
            play(&mut g, &d("Diminish"), &[x], Pick::default());
            assert_eq!(g.current_power(x), Some(1));
            assert!(legal(&g));
        }
        32299 => {
            let x = permanent(&mut g, c);
            begin(&mut g, a);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            boost(&mut g, a);
            let mut h = g.clone();
            out(&mut h, a);
            pop(&mut h);
            assert_eq!(h.player(A).unwrap().life, 25);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 25);
        }
        60194 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            g.add_counters(x, P, 4).unwrap();
            g.remove_summoning_sickness(a);
            let q = attack(&mut g, &[a]);
            stack(&mut g, q, x, 1, None);
            let legal = |h: &GameState| {
                ironsmith::combat_state::declare_blockers(
                    h,
                    &mut h.combat.clone().unwrap(),
                    vec![(x, a)],
                )
                .is_ok()
            };
            assert!(!legal(&g));
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 5);
            assert!(legal(&g));
        }
        _ => unreachable!(),
    }
}
fn special(c: &Case) {
    let mut g = game();
    match c.id {
        1940 => {
            let a = add(&mut g, "Keldon Warlord", A);
            bear(&mut g);
            pt(&mut g, a, 2, 2);
            let x = play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(g.counter_count(x, P), 2);
            pt(&mut g, a, 3, 3);
        }
        3242 => {
            let x = permanent(&mut g, c);
            let y = play(&mut g, &d("Serra Angel"), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            boost(&mut g, y);
            let mut h = g.clone();
            out(&mut h, y);
            pop(&mut h);
            assert_eq!(h.player(A).unwrap().life, 27);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 27);
        }
        4681 | 71458 => {
            let x = permanent(&mut g, c);
            g.remove_summoning_sickness(x);
            let y = add(&mut g, BEAR, B);
            if c.id == 71458 {
                boost(&mut g, x);
                activate(&mut g, x, 1, "b", Some(y));
            } else {
                activate(&mut g, x, 0, "", Some(y));
            }
            let mut h = g.clone();
            pop(&mut h);
            if c.id == 71458 {
                assert!(!h.battlefield.contains(&y));
            } else {
                assert!(h.is_tapped(y));
            }
            boost(&mut g, y);
            pop(&mut g);
            assert!(g.battlefield.contains(&y));
            assert!(!g.is_tapped(y));
        }
        5916 => {
            let x = permanent(&mut g, c);
            let t = stats(&g, x).1;
            boost(&mut g, x);
            g.add_counters(x, P, 1).unwrap();
            let mut v = body(5, 3);
            v.card.subtypes = vec![Subtype::Dinosaur];
            play(&mut g, &v, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            pt(&mut g, x, 9, t + 4);
        }
        7076 => {
            let land = add(&mut g, "Swamp", A);
            for _ in 0..2 {
                add(&mut g, "Swamp", A);
            }
            let y = add(&mut g, "Nightmare", A);
            pt(&mut g, y, 3, 3);
            play(&mut g, &c.def, &[y], Pick::default());
            pt(&mut g, y, 7, 1);
            out(&mut g, land);
            pt(&mut g, y, 6, 0);
            dies(&mut g, y);
        }
        11721 | 11722 => {
            for n in [2, 4, 7] {
                let mut h = game();
                let y = creature(&mut h, "Subject", n, 5);
                let z = give(&mut h, BEAR, Zone::Graveyard);
                let k = h.object(z).unwrap().stable_id;
                play(&mut h, &c.def, &[y, z], Pick::default());
                pt(&mut h, y, n - 3, 2);
                assert_eq!(
                    h.object(h.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if n == 7 { Zone::Hand } else { Zone::Graveyard }
                );
            }
        }
        14910 => {
            let y = creature(&mut g, "Cutoff", 3, 2);
            announce(&mut g, c, Some(y), None);
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.battlefield.contains(&y));
            g.add_counters(y, CounterType::PlusOnePlusZero, 1).unwrap();
            pop(&mut g);
            pt(&mut g, y, 4, 2);
        }
        17785 => {
            let y = g.create_object_from_definition(&body(4, 4), B, BF);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            assert_eq!(g.current_controller(y), Some(A));
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(B));
            assert!(!g.battlefield.contains(&x));
        }
        27907 => {
            library(&mut g);
            for p in [2, 1, 1, -1] {
                creature(&mut g, "Guest", p, 2);
            }
            play(&mut g, &c.def, &[], Pick::default());
            assert_eq!(hand(&g), 3);
        }
        43057 => {
            let y = g.create_object_from_definition(&body(4, 4), B, BF);
            let z = add(&mut g, BEAR, B);
            announce(&mut g, c, None, Some(0));
            pop(&mut g);
            assert_eq!(g.current_controller(y), Some(A));
            play(&mut g, &d("Diminish"), &[y], Pick::default());
            boost(&mut g, z);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_controller(z), Some(B));
        }
        47612 => {
            let a = bear(&mut g);
            announce(&mut g, c, None, None);
            let b = creature(&mut g, "Large", 5, 6);
            pop(&mut g);
            pt(&mut g, a, 7, 7);
            pt(&mut g, b, 10, 11);
            assert!(g.object_has_ability(a, &StaticAbility::trample()));
        }
        65932 => {
            let y = bear(&mut g);
            announce(&mut g, c, Some(y), None);
            let mut h = g.clone();
            pop(&mut h);
            assert!(!h.object_has_ability(y, &StaticAbility::trample()));
            let x = creature(&mut g, "Large", 4, 1);
            pop(&mut g);
            out(&mut g, x);
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
        }
        66955 => {
            let y = creature(&mut g, "Fragile", 3, 1);
            let a = bear(&mut g);
            let x = play(&mut g, &c.def, &[], Pick::default());
            dies(&mut g, y);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(a, P), 1);
        }
        76804 => {
            permanent(&mut g, c);
            let y = creature(&mut g, "No toughness", 4, 0);
            dies(&mut g, y);
            let z = creature(&mut g, "Marks", 4, 1);
            g.mark_damage(z, 1);
            sba(&mut g);
            assert!(g.battlefield.contains(&z));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "drawn" => drawn(c),
        "self_entry" => self_entry(c),
        "compare" => compare(c),
        "qualified" => qualified(c),
        "greatest" => greatest(c),
        "counters" => counters(c),
        "battle" => battle(c),
        "special" => special(c),
        _ => unreachable!(),
    }
}
