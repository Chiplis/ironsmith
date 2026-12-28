//! Continuing layers, status changes, and counter decisions.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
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
fn count(g: &GameState, x: ObjectId, active: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => active,
            AbilityKind::Triggered(_) => !active,
            _ => false,
        })
        .count()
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
fn done(g: &mut GameState) {
    execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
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
fn archangel(c: &Case) {
    struct War(bool, Vec<PlayerId>);
    impl DecisionMaker for War {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            self.1.push(c.player);
            let desired = if self.0 == (c.player == A) {
                "war"
            } else {
                "peace"
            };
            vec![
                c.options
                    .iter()
                    .find(|v| v.legal && v.description.to_lowercase().contains(desired))
                    .expect("war and peace")
                    .index,
            ]
        }
    }
    for active in [A, B] {
        let mut g = game();
        g.turn.active_player = active;
        g.turn.priority_player = Some(active);
        let a = add(&mut g, BEAR, A);
        let b = add(&mut g, BEAR, B);
        let enter = |g: &mut GameState, war| {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, A));
            let mut dm = War(war, vec![]);
            resolve_stack_entry_with(g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.1, if active == A { vec![A, B] } else { vec![B, A] });
            g.find_object_by_stable_id(k).unwrap()
        };
        let x = enter(&mut g, true);
        pt(&mut g, x, 9, 6);
        pt(&mut g, a, 5, 2);
        pt(&mut g, b, 2, 5);
        let y = enter(&mut g, false);
        pt(&mut g, y, 9, 9);
        pt(&mut g, a, 5, 5);
        pt(&mut g, b, 5, 5);
        let first = g.object(x).unwrap().stable_id;
        out(&mut g, x);
        pt(&mut g, a, 2, 5);
        pt(&mut g, b, 5, 2);
        out(&mut g, y);
        pt(&mut g, a, 2, 2);
        if c.id == 3088 {
            let old = g.find_object_by_stable_id(first).unwrap();
            let mut dm = War(false, vec![]);
            let r = g
                .move_object_with_etb_processing_with_dm(old, BF, &mut dm)
                .unwrap();
            assert!(!r.pending && r.programs.is_empty());
            pt(&mut g, a, 2, 5);
            pt(&mut g, b, 5, 2);
        }
    }
}
fn shaman(c: &Case) {
    struct Words(ObjectId, u8);
    impl DecisionMaker for Words {
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            let t = Target::Object(self.0);
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if c.options
                .iter()
                .any(|v| v.description.eq_ignore_ascii_case("blue"))
            {
                if self.1 == 1 {
                    assert!(
                        !c.options
                            .iter()
                            .any(|v| v.legal && v.description.eq_ignore_ascii_case("white"))
                    );
                }
                let word = if self.1 == 0 { "white" } else { "blue" };
                self.1 += 1;
                return vec![
                    c.options
                        .iter()
                        .find(|v| v.legal && v.description.eq_ignore_ascii_case(word))
                        .unwrap()
                        .index,
                ];
            }
            First.decide_options(g, c)
        }
    }
    let mut g = game();
    let x = permanent(&mut g, c);
    g.remove_summoning_sickness(x);
    let mut enchant = d(if c.id == 4964 {
        "Glorious Anthem"
    } else {
        "Honor of the Pure"
    });
    if c.id == 4963 {
        enchant.abilities.push(enchant.abilities[0].clone());
    }
    let y = g.create_object_from_definition(&enchant, A, BF);
    if c.id == 4966 {
        let AbilityKind::Static(a) = &enchant.abilities[0].kind else {
            panic!()
        };
        change(&mut g, y, Modification::AddAbility(a.clone()));
    }
    let white = add(&mut g, "Serra Angel", A);
    let blue = add(&mut g, "Air Elemental", A);
    let n = if matches!(c.id, 4963 | 4966) { 2 } else { 1 };
    pt(&mut g, white, 4 + n, 4 + n);
    let mut dm = Words(y, 0);
    let a = action(&g, x, 0).expect("white enchantment target");
    act(&mut g, A, a, &mut dm).unwrap();
    assert_eq!(dm.1, 0);
    assert_eq!(g.stack[0].targets, [Target::Object(y)]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.1, 2);
    let w = if matches!(c.id, 4964 | 4966) { 5 } else { 4 };
    pt(&mut g, white, w, w);
    let b = if c.id == 4963 { 6 } else { 5 };
    pt(&mut g, blue, b, b);
    step(&mut g, y, Step::Upkeep, None);
    assert_eq!(g.stack.len(), 1, "new cumulative upkeep");
}
fn clock(c: &Case) {
    let id = c.id;
    let mut g = game();
    if matches!(id, 11875 | 11876) {
        let t = add(&mut g, "Sol Ring", A);
        g.add_counters(t, CounterType::Charge, 3).unwrap();
        let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, "u");
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
            .expect("Clockspinning");
        act(
            &mut g,
            A,
            a,
            &mut Pick {
                target: Some(Target::Object(t)),
                decline: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(g.stack[0].targets, [Target::Object(t)]);
        g.remove_counters(t, CounterType::Charge, 3, None, None)
            .unwrap();
        if id == 11875 {
            g.add_counters(t, CounterType::Doom, 2).unwrap();
        }
        pop(&mut g);
        assert_eq!(g.counter_count(t, CounterType::Charge), 0);
        if id == 11875 {
            assert!(matches!(g.counter_count(t, CounterType::Doom), 1 | 3));
        } else {
            assert!(g.object(t).unwrap().counters.is_empty());
        }
        return;
    }
    let x = permanent(&mut g, c);
    match id {
        3470 => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            g.add_counters(x, CounterType::Doom, 3).unwrap();
            for n in [2, 1] {
                activate(&mut g, x, 0, "4", None);
                pop(&mut g);
                assert_eq!(g.counter_count(x, CounterType::Doom), n);
            }
            assert!(action(&g, x, 0).is_none());
        }
        7046..=7048 => {
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            step(&mut g, x, Step::Upkeep, None);
            let y = if id == 7046 {
                None
            } else {
                Some(add(&mut g, BEAR, B))
            };
            if id == 7047 {
                g.write_life_total(B, 1);
            }
            resolve(
                &mut g,
                Pick {
                    decline: id != 7047,
                    ..Default::default()
                },
            );
            assert_eq!(g.player(B).unwrap().life, if id == 7047 { 1 } else { 20 });
            if let Some(y) = y {
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
            }
        }
        28859 => {
            for _ in 0..5 {
                g.create_object_from_definition(&d(BEAR), B, Zone::Library);
            }
            g.add_counters(x, CounterType::Charge, 1).unwrap();
            let a = action(&g, x, 1).unwrap();
            act(&mut g, A, a, &mut Pick::target(Target::Player(B))).unwrap();
            g.add_counters(x, CounterType::Charge, 2).unwrap();
            out(&mut g, x);
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
        }
        42051 => {
            for _ in 0..9 {
                g.create_object_from_definition(&d(BEAR), A, Zone::Library);
            }
            g.add_counters(x, CounterType::Hour, 11).unwrap();
            let _ = pending(&mut g);
            let event = g.add_counters(x, CounterType::Hour, 1).unwrap();
            g.queue_trigger_event(event.provenance(), event);
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            g.move_object_by_effect(x, Zone::Hand).unwrap();
            pop(&mut g);
            assert!(g.exile.is_empty());
            assert_eq!(g.players[0].hand.len(), 7);
        }
        42054 => {
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, x, 0, &mut First)
                .unwrap();
            assert_eq!(g.players[0].mana_pool.blue, 1);
            activate(&mut g, x, 1, "2", None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, CounterType::Hour), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
fn clockwork(c: &Case) {
    let id = c.id;
    let mut g = game();
    let x = permanent(&mut g, c);
    g.remove_summoning_sickness(x);
    let k = CounterType::PlusOnePlusZero;
    match id {
        11890 | 11893 | 11908 | 11912 => {
            let y = add(&mut g, BEAR, B);
            assert_eq!(g.counter_count(x, k), 0);
            assert!(ironsmith::can_block(
                g.object(y).unwrap(),
                g.object(x).unwrap(),
                &g
            ));
            attack(&mut g, &[x]);
            assert!(ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                x
            ));
        }
        11892 | 11894 | 11909 | 11914 => {
            g.add_counters(x, k, 2).unwrap();
            attack(&mut g, &[x]);
            play(&mut g, &d("Fog"), &[], Pick::default());
            g.turn.step = Some(Step::CombatDamage);
            let t = g.combat.clone().unwrap();
            ironsmith::game_loop::execute_combat_damage_step(&mut g, &t, false);
            assert_eq!(g.player(B).unwrap().life, 20);
            g.turn.step = Some(Step::EndCombat);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, k), 1);
        }
        11902 => {
            g.add_counters(x, P, 4).unwrap();
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, Some(Target::Player(B)));
            let mut h = g.clone();
            out(&mut h, x);
            pop(&mut h);
            assert_eq!(h.players[1].life, 20);
            pop(&mut g);
            assert_eq!(g.players[1].life, 19);
        }
        _ => {
            let max = if (11895..=11897).contains(&id) { 7 } else { 4 };
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let a = c
                .def
                .abilities
                .iter()
                .find_map(|a| {
                    if let AbilityKind::Activated(v) = &a.kind {
                        Some(v.effects.clone())
                    } else {
                        None
                    }
                })
                .unwrap();
            for before in [max - 2, max, max + 1] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(x, A, a.clone()).with_x(3));
                h.add_counters(x, k, before).unwrap();
                let want = if matches!(id, 11895 | 11911) { 1 } else { 3 };
                resolve(
                    &mut h,
                    Pick {
                        number: Some(want),
                        ..Default::default()
                    },
                );
                assert_eq!(
                    h.counter_count(x, k),
                    before + (max.saturating_sub(before)).min(want),
                    "started with {before}"
                );
            }
        }
    }
}
fn use_ability(g: &mut GameState, x: ObjectId, n: usize, cost: &str) {
    activate(g, x, n, cost, None);
    pop(g);
}
fn upgrade(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    let id = c.id;
    match id {
        18261 | 18262 | 47940 => {
            let dragon = id != 47940;
            let p = g.current_power(x).unwrap();
            let t = g.current_toughness(x).unwrap();
            for i in 1..=if id == 18262 { 2 } else { 1 } {
                use_ability(&mut g, x, 0, "wubrg");
                assert_eq!(
                    g.current_subtypes(x).unwrap(),
                    vec![if dragon {
                        Subtype::Dragon
                    } else {
                        Subtype::Angel
                    }]
                );
                for a in [
                    StaticAbility::first_strike(),
                    StaticAbility::flying(),
                    if dragon {
                        StaticAbility::trample()
                    } else {
                        StaticAbility::lifelink()
                    },
                ] {
                    assert!(g.object_has_ability(x, &a));
                }
                pt(&mut g, x, p + i * if dragon { 5 } else { 3 }, t + 3 * i);
            }
        }
        21794 | 21795 => {
            if id == 21794 {
                use_ability(&mut g, x, 0, "b");
            } else {
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Cleric]));
            }
            use_ability(&mut g, x, 1, "1b");
            pt(&mut g, x, 3, 3);
            assert!(g.current_has_subtype(x, Subtype::Phyrexian));
            if id == 21794 {
                use_ability(&mut g, x, 0, "b");
                pt(&mut g, x, 2, 2);
                assert!(!g.current_has_subtype(x, Subtype::Phyrexian));
                assert!(g.current_has_subtype(x, Subtype::Cleric));
            } else {
                g.create_object_from_definition(&d(BEAR), A, Zone::Library);
                use_ability(&mut g, x, 2, "1bb");
                assert_eq!(g.counter_count(x, P), 1);
                assert_eq!(g.players[0].hand.len(), 1);
            }
        }
        23653 => {
            for (i, cost, n) in [(0, "r", 2), (1, "rrr", 4), (2, "rrrrrr", 8), (0, "r", 2)] {
                use_ability(&mut g, x, i, cost);
                pt(&mut g, x, n, n);
            }
            assert!(
                g.current_has_subtype(x, Subtype::Spirit)
                    && !g.current_has_subtype(x, Subtype::Avatar)
            );
            assert!(
                g.object_has_ability(x, &StaticAbility::first_strike())
                    && g.object_has_ability(x, &StaticAbility::flying())
            );
        }
        27581 => {
            fund(&mut g, "r");
            assert!(action(&g, x, 0).is_none());
            let y = add(&mut g, "Serra Angel", A);
            activate(&mut g, x, 0, "", None);
            out(&mut g, y);
            pop(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
        }
        36485 => {
            use_ability(&mut g, x, 0, "1r");
            assert!(!g.current_has_subtype(x, Subtype::Scout));
            assert!(g.current_has_subtype(x, Subtype::Detective));
            use_ability(&mut g, x, 1, "2r");
            assert!(!g.current_has_subtype(x, Subtype::Detective));
            assert!(g.current_has_subtype(x, Subtype::Rogue));
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
        }
        42153 => {
            g.create_object_from_definition(&d(BEAR), A, Zone::Library);
            use_ability(&mut g, x, 0, "3g");
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Werewolf]);
            assert_eq!(g.counter_count(x, P), 2);
        }
        59534 => {
            activate(&mut g, x, 0, "rg", None);
            let y = add(&mut g, BEAR, A);
            pop(&mut g);
            let z = add(&mut g, BEAR, A);
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
            assert!(!g.object_has_ability(z, &StaticAbility::trample()));
        }
        _ => unreachable!(),
    }
}
fn base(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    );
}
fn set(c: &Case) {
    let mut g = game();
    let id = c.id;
    let x = if id == 5915 {
        permanent(&mut g, c)
    } else {
        add(&mut g, "Air Elemental", A)
    };
    base(&mut g, x, 7);
    g.add_counters(x, P, 1).unwrap();
    pt(&mut g, x, 8, 8);
    let (p, t) = match id {
        5915 | 19576 | 26172 => {
            let s = if id == 5915 { x } else { permanent(&mut g, c) };
            let def = match id {
                5915 => CardDefinitionBuilder::new(CardId::new(), "Dinosaur")
                    .card_types(vec![CardType::Creature])
                    .subtypes(vec![Subtype::Dinosaur])
                    .power_toughness(PowerToughness::fixed(5, 5))
                    .build(),
                19576 => d("Glorious Anthem"),
                _ => d("Forest"),
            };
            let y = play(&mut g, &def, &[], Pick::default());
            let q = pending(&mut g);
            stack(
                &mut g,
                q,
                s,
                1,
                if id == 5915 {
                    None
                } else {
                    Some(Target::Object(x))
                },
            );
            pop(&mut g);
            if id == 19576 {
                out(&mut g, y);
            }
            match id {
                5915 => (5, 7),
                19576 => (4, 4),
                _ => (3, 3),
            }
        }
        62488 => {
            play(&mut g, &c.def, &[x], Pick::default());
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Serpent]);
            (4, 4)
        }
        63624 | 63625 => {
            let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(h, A).with_targets(vec![Target::Player(A)]));
            pop(&mut g);
            let next = add(&mut g, "Air Elemental", A);
            pt(&mut g, next, 4, 4);
            assert!(g.object_has_ability(next, &StaticAbility::flying()));
            (0, 2)
        }
        _ => {
            let mode = if id == 51125 { 2 } else { 0 };
            let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
            if id == 75179 {
                fund(&mut g, "g");
                let h2 = g.move_object_by_effect(h, Zone::Hand).unwrap();
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==h2))
                    .unwrap();
                act(&mut g, A, a, &mut Pick::target(Target::Object(x))).unwrap();
                assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]));
                assert_eq!(g.stack[0].targets, [Target::Object(x)]);
            } else {
                g.push_to_stack(
                    StackEntry::new(h, A)
                        .with_chosen_modes(Some(vec![mode]))
                        .with_targets(vec![Target::Object(x)]),
                );
            }
            pop(&mut g);
            match id {
                41922 | 41923 => {
                    assert_eq!(g.current_colors(x), Some(ColorSet::WHITE));
                    assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Rabbit]);
                    (0, 1)
                }
                51125 => (5, 5),
                _ => {
                    assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Turtle]);
                    assert!(g.object_has_ability(x, &StaticAbility::hexproof()));
                    (1, 3)
                }
            }
        }
    };
    pt(&mut g, x, p + 1, t + 1);
    if id != 5915 {
        assert_eq!(
            g.object_has_ability(x, &StaticAbility::flying()),
            !matches!(id, 63624 | 63625)
        );
    }
    base(&mut g, x, 8);
    pt(&mut g, x, 9, 9);
}
fn metalcraft(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    let x = permanent(&mut g, c);
    g.remove_summoning_sickness(x);
    let a = add(&mut g, "Sol Ring", A);
    for _ in 0..2 {
        add(&mut g, "Sol Ring", A);
    }
    let y = add(&mut g, "Serra Angel", B);
    let z = add(&mut g, "Serra Angel", PlayerId(2));
    base(&mut g, y, 5);
    g.add_counters(y, P, 1).unwrap();
    boost(&mut g, y);
    let q = attack(&mut g, &[x]);
    stack(&mut g, q, x, 1, None);
    if c.id == 72384 {
        let mut h = g.clone();
        out(&mut h, a);
        pop(&mut h);
        pt(&mut h, z, 4, 4);
        assert!(h.object_has_ability(z, &StaticAbility::flying()));
    }
    pop(&mut g);
    out(&mut g, a);
    out(&mut g, x);
    pt(&mut g, y, 5, 5);
    pt(&mut g, z, 1, 1);
    assert!(!g.object_has_ability(z, &StaticAbility::flying()));
    let later = add(&mut g, "Serra Angel", B);
    pt(&mut g, later, 4, 4);
    assert!(g.object_has_ability(later, &StaticAbility::flying()));
    base(&mut g, y, 6);
    pt(&mut g, y, 10, 10);
}
fn tide(c: &Case) {
    let mut g = game();
    let y = add(&mut g, "Forest", B);
    let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = g.object(h).unwrap().stable_id;
    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
    paid.pay_times(0, 1);
    g.object_mut(h).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(h, A).with_optional_costs_paid(paid));
    pop(&mut g);
    let x = g.find_object_by_stable_id(k).unwrap();
    let q = pending(&mut g);
    stack(&mut g, q, x, 1, Some(Target::Object(y)));
    if c.id == 68537 {
        out(&mut g, x);
    }
    pop(&mut g);
    assert_eq!(
        g.current_subtypes(y).unwrap(),
        vec![if c.id == 68537 {
            Subtype::Forest
        } else {
            Subtype::Island
        }]
    );
    assert!(g.current_has_supertype(y, Supertype::Basic));
    if c.id == 68536 {
        out(&mut g, x);
        assert!(g.current_has_subtype(y, Subtype::Forest));
    }
}
fn status(c: &Case) {
    let id = c.id;
    let mut g = game();
    match id {
        2417 => {
            // Turning on Anger with a Mountain must not refresh its timestamp.
            for first in [true, false] {
                let mut h = game();
                let w = add(&mut h, BEAR, A);
                let y = h.create_object_from_definition(&c.def, A, Zone::Hand);
                if first {
                    h.move_object_by_effect(y, Zone::Graveyard).unwrap();
                }
                add(&mut h, "Dress Down", A);
                if !first {
                    h.move_object_by_effect(y, Zone::Graveyard).unwrap();
                }
                add(&mut h, "Mountain", A);
                h.refresh_continuous_state().unwrap();
                assert_eq!(h.object_has_ability(w, &StaticAbility::haste()), !first);
            }
        }
        18568 | 18569 => {
            let y = add(&mut g, "Serra Angel", A);
            let x = permanent(&mut g, c);
            assert!(!g.object_has_ability(y, &StaticAbility::flying()));
            if id == 18568 {
                animate(&mut g, x);
                assert!(g.current_abilities(x).unwrap().is_empty());
                assert!(!g.object_has_ability(y, &StaticAbility::flying()));
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                assert!(q.entries.is_empty());
            } else {
                change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
                assert!(g.object_has_ability(y, &StaticAbility::flying()));
            }
        }
        38584 => {
            let snow = CardDefinitionBuilder::new(CardId::new(), "Snow creature")
                .card_types(vec![CardType::Creature])
                .supertypes(vec![Supertype::Snow])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = g.create_object_from_definition(&snow, A, BF);
            let y = add(&mut g, "Forest", B);
            permanent(&mut g, c);
            assert!(
                g.current_has_supertype(x, Supertype::Snow)
                    && g.current_has_supertype(x, Supertype::Legendary)
            );
            assert!(!g.current_has_supertype(y, Supertype::Legendary));
        }
        41555 | 41556 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Glistener Elf", B);
            assert!(!g.object_has_ability(y, &StaticAbility::infect()));
            if id == 41556 {
                let z = play(&mut g, &d("Glistening Oil"), &[y], Pick::default());
                assert!(g.object_has_ability(y, &StaticAbility::infect()));
                out(&mut g, z);
                assert!(!g.object_has_ability(y, &StaticAbility::infect()));
            }
            out(&mut g, x);
            assert!(g.object_has_ability(y, &StaticAbility::infect()));
        }
        41796 | 46970 => {
            let n = if id == 41796 {
                "Veteran of the Depths"
            } else {
                "Sol Ring"
            };
            let y = add(&mut g, n, B);
            let x = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, Some(Target::Object(y)));
            pop(&mut g);
            assert!(g.current_abilities(y).unwrap().is_empty());
            if id == 41796 {
                assert!(g.is_tapped(y));
                let q = pending(&mut g);
                stack(&mut g, q, y, 1, None);
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
            } else {
                assert_eq!(g.current_controller(y), Some(A));
                add(&mut g, "Dress Down", A);
                assert!(g.current_abilities(x).unwrap().is_empty());
                assert_eq!(g.current_controller(y), Some(A));
                out(&mut g, x);
                assert_eq!(g.current_controller(y), Some(B));
            }
        }
        62301 | 63316 | 64621 => {
            let x = permanent(&mut g, c);
            let (y, e) = if id == 62301 {
                (x, add(&mut g, "Colossal Dreadmaw", A))
            } else {
                let y = add(&mut g, BEAR, A);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
                (y, x)
            };
            g.set_summoning_sick(y);
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(y, &StaticAbility::haste()));
            let mut h = g.clone();
            out(&mut h, e);
            assert!(!ironsmith::can_attack(h.object(y).unwrap(), &h));
            attack(&mut g, &[y]);
            out(&mut g, e);
            sba(&mut g);
            assert!(!g.object_has_ability(y, &StaticAbility::haste()));
            assert!(ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                y
            ));
        }
        69323 => {
            let y = add(&mut g, BEAR, A);
            let x = add(&mut g, "Ashaya, Soul of the Wild", A);
            let t = g.create_object_from_definition(&c.def, B, BF);
            for i in [x, y] {
                assert!(g.object_has_card_type(i, CardType::Land));
                assert!(g.current_has_subtype(i, Subtype::Forest));
                assert_eq!(count(&g, i, true), 1);
            }
            assert_eq!(g.current_power(x), Some(0));
            out(&mut g, t);
            assert_eq!(g.current_power(x), Some(2));
        }
        74052 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Serra Angel", A);
            for k in [StaticAbility::first_strike(), StaticAbility::trample()] {
                change(&mut g, y, Modification::AddAbility(k));
            }
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(y));
            pop(&mut g);
            assert_eq!(
                [
                    StaticAbility::flying(),
                    StaticAbility::trample(),
                    StaticAbility::first_strike()
                ]
                .iter()
                .filter(|a| g.object_has_ability(y, a))
                .count(),
                2
            );
            assert!(g.object_has_ability(y, &StaticAbility::vigilance()));
        }
        76419 | 76420 => {
            let x = permanent(&mut g, c);
            if id == 76419 {
                add(&mut g, "Root Maze", B);
            }
            let y = play(&mut g, &d("Air Elemental"), &[], Pick::default());
            assert_eq!(g.is_tapped(y), id == 76419);
            assert!(g.current_is_creature(y) && g.object_has_card_type(y, CardType::Artifact));
            assert!(
                g.current_has_subtype(y, Subtype::Food)
                    && g.current_has_subtype(y, Subtype::Elemental)
            );
            assert!(g.object_has_ability(y, &StaticAbility::flying()));
            assert!(!g.current_has_subtype(x, Subtype::Food));
        }
        76776 => {
            let x = permanent(&mut g, c);
            g.add_counters(x, CounterType::Named("conqueror".into()), 1)
                .unwrap();
            let y = g.create_object_from_definition(&d("Bojuka Bog"), B, Zone::Hand);
            let t = g.move_object_by_effect(y, BF).unwrap();
            assert!(g.current_has_subtype(t, Subtype::Mountain));
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == t));
        }
        _ => unreachable!(),
    }
}
fn aura(c: &Case) {
    let id = c.id;
    let mut g = game();
    match id {
        6626 | 30563 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, A);
            let e = if id == 6626 {
                x
            } else {
                add(&mut g, "Bonesplitter", A)
            };
            base(&mut g, y, 7);
            g.add_counters(y, P, 1).unwrap();
            assert!(g.attach_object_to_target(e, AttachmentTarget::Object(y)));
            if id == 6626 {
                pt(&mut g, y, 6, 6);
                base(&mut g, y, 8);
                pt(&mut g, y, 9, 9);
            } else {
                assert_eq!(g.object(e).unwrap().attached_to,Some(AttachmentTarget::Object(y)));
                use_ability(&mut g, x, 0, "b");
                assert!(g.object_has_ability(y, &StaticAbility::deathtouch()));
                assert!(g.object_has_ability(e, &StaticAbility::deathtouch()));
                let z = add(&mut g, BEAR, A);
                assert!(g.attach_object_to_target(e, AttachmentTarget::Object(z)));
                assert!(!g.object_has_ability(z, &StaticAbility::deathtouch()));
                assert!(g.object_has_ability(y, &StaticAbility::deathtouch()));
            }
        }
        15458 => {
            let x = add(&mut g, "Isamaru, Hound of Konda", A);
            play(&mut g, &c.def, &[x], Pick::default());
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            pt(&mut g, x, 0, 1);
            add(&mut g, "Isamaru, Hound of Konda", A);
            assert_eq!(
                ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
                1
            );
        }
        25174 | 36532 => {
            let x = add(&mut g, "Sky Skiff", A);
            animate(&mut g, x);
            let y = play(&mut g, &c.def, &[x], Pick::default());
            done(&mut g);
            sba(&mut g);
            let n = if id == 25174 { 1 } else { 3 };
            pt(&mut g, x, n, n);
            assert!(g.current_is_creature(x));
            assert!(g.current_has_subtype(
                x,
                if id == 25174 {
                    Subtype::Frog
                } else {
                    Subtype::Elk
                }
            ));
            assert!(g.battlefield.contains(&y));
        }
        32471 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, BEAR, A);
            let e = play(&mut g, &d("Giant Strength"), &[y], Pick::default());
            pt(&mut g, y, 4, 4);
            activate(&mut g, x, 0, "3w", Some(e));
            pop(&mut g);
            sba(&mut g);
            assert!(!g.battlefield.contains(&e));
            pt(&mut g, y, 2, 2);
            assert_eq!(g.players[0].graveyard.len(), 1);
        }
        64613 | 65245 => {
            let y = add(&mut g, "Jace Beleren", A);
            g.add_counters(y, CounterType::Loyalty, 4).unwrap();
            if id == 64613 {
                change(
                    &mut g,
                    y,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                base(&mut g, y, 3);
            }
            play(&mut g, &c.def, &[y], Pick::default());
            if id == 64613 {
                assert!(!g.object_has_card_type(y, CardType::Planeswalker));
                assert!(g.current_has_subtype(y, Subtype::Vehicle));
                assert!(action(&g, y, 0).is_some());
            } else {
                assert!(g.object_has_card_type(y, CardType::Planeswalker));
                assert_eq!(count(&g, y, true), 0);
                let n = g.counter_count(y, CounterType::Loyalty);
                play(&mut g, &d("Lightning Bolt"), &[y], Pick::default());
                assert_eq!(g.counter_count(y, CounterType::Loyalty), n - 3);
            }
        }
        64614..=64616 => {
            let y = add(
                &mut g,
                match id {
                    64614 => "Blade of the Oni",
                    64616 => "Sky Skiff",
                    _ => BEAR,
                },
                A,
            );
            if id == 64615 {
                g.remove_summoning_sickness(y);
                attack(&mut g, &[y]);
            }
            let n = count(&g, y, true);
            play(&mut g, &c.def, &[y], Pick::default());
            sba(&mut g);
            assert!(!g.current_is_creature(y) && g.current_has_subtype(y, Subtype::Vehicle));
            assert!(!g.current_has_subtype(y, Subtype::Equipment));
            assert_eq!(count(&g, y, true), n + 1);
            if id == 64615 {
                assert!(!ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    y
                ));
            }
        }
        65246 | 65247 => {
            let y = add(&mut g, "Blade of the Oni", A);
            let h = add(&mut g, BEAR, A);
            if id == 65247 {
                assert!(g.attach_object_to_target(y, AttachmentTarget::Object(h)));
            }
            let x = play(&mut g, &c.def, &[y], Pick::default());
            assert!(g.current_abilities(y).unwrap().is_empty());
            if id == 65246 {
                // Raw attachment writes assume legality. Resolve an actual attach effect.
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(src,A,vec![ironsmith::Effect::attach_objects(
                    ironsmith::ChooseSpec::SpecificObject(y),
                    ironsmith::ChooseSpec::SpecificObject(h)
                )]));
                pop(&mut g);
                assert_eq!(g.object(y).unwrap().attached_to,None);
            } else {
                sba(&mut g);
                assert!(!g.current_is_creature(y));
                assert_eq!(
                    g.object(y).unwrap().attached_to,
                    Some(AttachmentTarget::Object(h))
                );
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, None);
                pop(&mut g);
                assert!(g.current_is_creature(y));
                assert!(g.object(y).unwrap().attached_to.is_none());
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "archangel" => archangel(c),
        "shaman" => shaman(c),
        "clock" => clock(c),
        "clockwork" => clockwork(c),
        "become" => upgrade(c),
        "status" => status(c),
        "set" => set(c),
        "aura" => aura(c),
        "metalcraft" => metalcraft(c),
        "tide" => tide(c),
        _ => unreachable!(),
    }
}
