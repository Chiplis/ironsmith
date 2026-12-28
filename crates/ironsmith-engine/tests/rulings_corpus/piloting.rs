//! Crew and saddle costs, Vehicle events and animation timestamps.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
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
struct Pilot(ObjectId);
impl DecisionMaker for Pilot {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.id == self.0 && x.legal));
        vec![self.0]
    }
}
fn crew(g: &mut GameState, x: ObjectId, pilot: ObjectId) {
    let i=g.current_abilities(x).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.mana_cost.costs().iter().any(|cost|cost.effect_ref().is_some_and(|e|e.downcast_ref::<ironsmith::effects::CrewCostEffect>().is_some())))).unwrap();
    g.turn.priority_player = Some(A);
    act(
        g,
        A,
        LegalAction::ActivateAbility {
            source: x,
            ability_index: i,
        },
        &mut Pilot(pilot),
    )
    .unwrap();
    assert!(g.is_tapped(pilot));
}
// Vehicle-level crew events are completed only on the trigger-aware
// resolution path. Passing priority also preserves the ability's cost tags.
fn resolve_crew(g: &mut GameState) -> TriggerQueue {
    use ironsmith::{
        PriorityLoopState, PriorityResponse, game_loop::apply_priority_response_with_dm,
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    g.refresh_continuous_state().unwrap();
    q
}
fn keyword_index(g: &GameState, x: ObjectId, saddle: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .position(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            act.mana_cost.costs().iter().any(|cost| {
                cost.effect_ref().is_some_and(|e| {
                    if saddle {
                        e.downcast_ref::<ironsmith::effects::SaddleCostEffect>()
                            .is_some()
                    } else {
                        e.downcast_ref::<ironsmith::effects::CrewCostEffect>()
                            .is_some()
                    }
                })
            })
        })
        .expect("printed keyword")
}
const CAR: &str = "Renegade Freighter";
fn drive(g: &mut GameState, x: ObjectId) {
    let p = creature(g, "Driver", 8, 8);
    crew(g, x, p);
    pop(g);
    assert!(g.current_is_creature(x));
}
fn can(g: &GameState, x: ObjectId) -> bool {
    g.current_is_creature(x) && ironsmith::can_attack(g.object(x).unwrap(), g)
}
fn saddle(c: &Case) {
    // Add a genuine "attacks while saddled" trigger to mounts with other triggers.
    let mut def = c.def.clone();
    def.abilities.push(
        d("Bridled Bighorn")
            .abilities
            .into_iter()
            .find(|a| matches!(a.kind, AbilityKind::Triggered(_)))
            .unwrap(),
    );
    for before in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&def, A, BF);
        g.remove_summoning_sickness(x);
        let y = creature(&mut g, "Rider", 4, 4);
        if before {
            let i = keyword_index(&g, x, true);
            act(
                &mut g,
                A,
                LegalAction::ActivateAbility {
                    source: x,
                    ability_index: i,
                },
                &mut Pilot(y),
            )
            .unwrap();
            assert!(g.is_tapped(y));
            pop(&mut g);
            assert!(g.is_saddled(x));
            let _ = pending(&mut g);
        }
        let mut q = attack(&mut g, &[x]);
        if !before {
            g.set_saddled_until_end_of_turn(x);
        }
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        // Bronco always triggers on attack. Ignore prior saddling events from Burrowfiend.
        assert_eq!(
            q.entries.iter().filter(|e| e.source == x).count(),
            usize::from(before) + usize::from(c.id == 10275)
        );
    }
}
fn pilots(c: &Case) {
    let mut g = game();
    let v = add(&mut g, "Bomat Bazaar Barge", A);
    let mount = add(&mut g, "Caustic Bronco", A);
    if c.id == 54446 {
        let x = play(&mut g, &c.def, &[v], Pick::default());
        let q = pending(&mut g);
        stack(&mut g, q, x, 1, None);
    } else {
        let x = permanent(&mut g, c);
        g.untap(x);
        activate(
            &mut g,
            x,
            1,
            match c.id {
                24962 => "1b",
                52785 => "1u",
                54593 => "1r",
                75178 => "1g",
                _ => unreachable!(),
            },
            None,
        );
    }
    pop(&mut g);
    let p = g
        .objects_in_zone(BF)
        .into_iter()
        .find(|&x| g.current_has_subtype(x, Subtype::Pilot))
        .unwrap();
    pt(&mut g, p, 1, 1);
    let mut h = g.clone();
    let i = keyword_index(&h, mount, true);
    act(
        &mut h,
        A,
        LegalAction::ActivateAbility {
            source: mount,
            ability_index: i,
        },
        &mut Pilot(p),
    )
    .unwrap();
    assert!(h.is_tapped(p));
    pop(&mut h);
    assert!(h.is_saddled(mount));
    pt(&mut h, p, 1, 1);
    // Crew 3.
    crew(&mut g, v, p);
    pt(&mut g, p, 1, 1);
    pop(&mut g);
    assert!(g.current_is_creature(v));
    pt(&mut g, p, 1, 1);
}
fn rex(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    let y = add(&mut g, "Thalia, Guardian of Thraben", A);
    let prior = count(&g, y, false);
    assert!(g.current_has_subtype(y, Subtype::Human));
    step(&mut g, x, Step::BeginCombat, Some(y));
    pop(&mut g);
    assert!(!g.current_is_creature(y) && g.object_has_card_type(y, CardType::Artifact));
    assert_eq!(g.current_subtypes(y).unwrap(), vec![Subtype::Vehicle]);
    assert!(g.current_has_supertype(y, Supertype::Legendary));
    assert!(g.object_has_ability(y, &StaticAbility::first_strike()));
    assert_eq!(count(&g, y, false), prior + 1);

    let p = add(&mut g, BEAR, A);
    crew(&mut g, y, p);
    pop(&mut g);
    pt(&mut g, y, 2, 2);
    assert!(
        !g.current_subtypes(y)
            .unwrap()
            .iter()
            .any(|s| s.is_creature_type())
    );
    if c.id == 9753 {
        g.push_to_stack(StackEntry::ability(
            y,
            A,
            vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))],
        ));
        pop(&mut g);
        assert_eq!(g.player(B).unwrap().life, 19);
        let q = pending(&mut g);
        assert_eq!(q.entries.iter().filter(|e| e.source == y).count(), 1);
    } else {
        done(&mut g);
        assert!(g.current_has_subtype(y, Subtype::Human));
        assert_eq!(count(&g, y, false), prior);
        assert_eq!(count(&g, y, true), 0);
        assert!(!g.object_has_card_type(y, CardType::Artifact));
    }
}
fn vehicle(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    let p = creature(&mut g, "Pilot", 5, 5);
    match c.id {
        12866 => {
            drive(&mut g, x);
            assert!(g.current_has_subtype(x, Subtype::Vehicle));
            assert!(
                !g.current_subtypes(x)
                    .unwrap()
                    .iter()
                    .any(|s| s.is_creature_type())
            );
        }
        4014 | 4015 => {
            let y = add(&mut g, "Bomat Bazaar Barge", A);
            g.refresh_continuous_state().unwrap();
            let pilot = creature(&mut g, "Small", 1, 1);
            let options: Vec<_> = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==y))
                .collect();
            assert_eq!(options.len(), 2);
            let mut small = 0;
            for a in options {
                let mut h = g.clone();
                let mut test = g.clone();
                out(&mut test, p);
                out(&mut test, x);
                let native = keyword_index(&test, y, false);
                let i = if matches!(a,LegalAction::ActivateAbility{ability_index,..} if ability_index==native)
                {
                    p
                } else {
                    pilot
                };
                act(&mut h, A, a, &mut Pilot(i)).unwrap();
                assert!(h.is_tapped(i));
                if i == pilot {
                    small += 1;
                }
                out(&mut h, x);
                pop(&mut h);
                pt(&mut h, y, 5, 5);
            }
            assert_eq!(small, 1);
        }
        7914 | 23103 => {
            let y = if c.id == 7914 {
                assert!(!g.current_is_creature(x));
                p
            } else {
                let v = add(&mut g, CAR, A);
                drive(&mut g, v);
                change(&mut g, v, Modification::AddSubtypes(vec![Subtype::Pirate]));
                v
            };
            g.remove_summoning_sickness(y);
            let q = attack(&mut g, &[y]);
            stack(&mut g, q, x, 1, None);
        }
        27892 | 40047 => {
            let key = if c.id == 27892 {
                let z = add(&mut g, BEAR, A);
                crew(&mut g, x, z);
                pop(&mut g);
                g.object(z).unwrap().stable_id
            } else {
                g.object(p).unwrap().stable_id
            };
            crew(&mut g, x, p);
            pop(&mut g);
            g.remove_summoning_sickness(x);
            let q = attack(&mut g, &[x]);
            stack(&mut g, q, x, 1, None);
            let grave = g.move_object_by_effect(p, Zone::Graveyard).unwrap();
            pop(&mut g);
            assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
            if c.id == 40047 {
                assert_eq!(
                    g.objects_in_zone(BF)
                        .into_iter()
                        .filter(|&o| g.current_has_subtype(o, Subtype::Treasure))
                        .count(),
                    1
                )
            } else {
                let mut q = TriggerQueue::new();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                for _ in 0..3 {
                    if !g.stack.is_empty() {
                        pop(&mut g)
                    }
                }
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    BF
                );
                assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
            }
        }
        71456 => {
            let key = g.object(x).unwrap().stable_id;
            drive(&mut g, x);
            pt(&mut g, x, 0, 0);
            let mut h = g.clone();
            h.add_counters(x, P, 1).unwrap();
            sba(&mut h);
            pt(&mut h, x, 1, 1);
            sba(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
        }
        29908 => {
            let v = add(&mut g, CAR, A);
            drive(&mut g, v);
            pt(&mut g, v, 3, 3);
            play(&mut g, &d("Vengeant Earth"), &[v], Pick::default());
            pt(&mut g, v, 4, 4);
        }
        42304 | 42305 => {
            let y = if c.id == 42304 {
                change(
                    &mut g,
                    x,
                    Modification::AddSubtypes(vec![Subtype::Treasure]),
                );
                add(&mut g, BEAR, A)
            } else {
                let y = add(&mut g, "Sol Ring", A);
                animate(&mut g, y);
                y
            };
            let key = g.object(x).unwrap().stable_id;
            crew(&mut g, x, y);
            let q = resolve_crew(&mut g);
            stack(&mut g, q, x, 1, Some(Target::Object(y)));
            pop(&mut g);
            assert_eq!(g.current_name(x), g.current_name(y));
            if c.id == 42304 {
                pt(&mut g, x, 4, 3);
                assert!(g.current_has_subtype(x, Subtype::Treasure));
            } else {
                pt(&mut g, x, 0, 0);
                sba(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
        }
        _ => unreachable!(),
    }
}
fn spells(c: &Case) {
    let mut g = game();
    let v = add(&mut g, CAR, A);
    match c.id {
        3489 | 3490 | 62461 => {
            if c.id == 3490 {
                out(&mut g, v);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let y = (c.id != 3490).then(|| add(&mut g, CAR, A));
            pop(&mut g);
            if let Some(y) = y {
                for n in [v, y] {
                    pt(&mut g, n, if c.id == 62461 { 6 } else { 4 }, 3)
                }
            }
            assert_eq!(g.objects_in_zone(Zone::Graveyard).len(), 1);
            let later = add(&mut g, CAR, A);
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_is_creature(later));
        }
        12332 | 54435 => {
            drive(&mut g, v);
            if c.id == 54435 {
                change(&mut g, v, Modification::AddSubtypes(vec![Subtype::Mount]));
            }
            let t = add(&mut g, BEAR, B);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(x, A).with_targets(vec![Target::Object(t)]);
            if c.id == 12332 {
                e.chosen_modes = Some(vec![0]);
            }
            g.push_to_stack(e);
            pop(&mut g);
            // Freighter + its pilot; only Freighter counts for Road Rage.
            assert_eq!(g.damage_on(t), if c.id == 54435 { 3 } else { 2 });
        }
        52602 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
            let _ = add(&mut g, "Bonesplitter", A);
            let _ = add(&mut g, CAR, A);
            pop(&mut g);
            assert_eq!(
                g.objects_in_zone(BF)
                    .into_iter()
                    .filter(|&o| g.current_has_subtype(o, Subtype::Dwarf))
                    .count(),
                3
            );
        }
        9060 | 71076 => {
            let t = if c.id == 9060 {
                add(&mut g, BEAR, A)
            } else {
                v
            };
            let x = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, Some(Target::Object(t)));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
            if c.id == 9060 {
                assert!(!g.current_is_creature(x));
                drive(&mut g, x);
                pop(&mut g);
                pt(&mut g, t, 4, 2);
                assert!(g.object_has_ability(t, &StaticAbility::trample()));
            } else {
                let mut h = g.clone();
                pop(&mut h);
                pt(&mut h, t, 4, 4);
                out(&mut g, x);
                pop(&mut g);
                assert!(!g.current_is_creature(t));
            }
        }
        28547 => {
            let x = permanent(&mut g, c);
            let y = g.move_object_by_effect(v, Zone::Graveyard).unwrap();
            step(&mut g, x, Step::BeginCombat, Some(y));
            pop(&mut g);
            let v = g
                .objects_in_zone(BF)
                .into_iter()
                .find(|&o| g.current_has_subtype(o, Subtype::Vehicle))
                .unwrap();
            assert!(g.object_has_ability(v, &StaticAbility::haste()));
            assert!(!can(&g, v));
            drive(&mut g, v);
            assert!(can(&g, v));
        }
        2466 | 2468 | 2469 | 2476 => {
            let y = add(&mut g, BEAR, A);
            let x = if c.id == 2466 {
                let x = add(&mut g, "Bonesplitter", A);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
                x
            } else {
                v
            };
            g.set_summoning_sick(x);
            play(&mut g, &c.faces[1], &[x], Pick::default());
            sba(&mut g);
            pt(&mut g, x, 4, 4);
            match c.id {
                2466 => {
                    assert!(g.object(x).unwrap().attached_to.is_none());
                    activate(&mut g, x, 0, "1", Some(y));
                    pop(&mut g);
                    assert!(g.object(x).unwrap().attached_to.is_none());
                }
                2468 => {
                    assert!(!can(&g, x));
                    g.remove_summoning_sickness(x);
                    assert!(can(&g, x));
                }
                2469 => {
                    done(&mut g);
                    pt(&mut g, x, 4, 4);
                }
                _ => {
                    crew(&mut g, x, y);
                    pop(&mut g);
                    pt(&mut g, x, 4, 4);
                    animate(&mut g, x);
                    pt(&mut g, x, 7, 7);
                }
            }
        }
        _ => unreachable!(),
    }
}
fn repeat(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    g.set_summoning_sick(x);
    let (n, cost) = match c.id {
        11220 | 11221 | 11223 => {
            if c.id != 11223 {
                g.add_counters(x, CounterType::Charge, 3).unwrap();
            }
            (0, "1")
        }
        44254 | 44255 => {
            g.add_counters(x, CounterType::Lore, 3).unwrap();
            (1, "w")
        }
        64494 => {
            for _ in 0..3 {
                g.create_object_from_definition(&d(BEAR), A, Zone::Graveyard);
            }
            (1, "3bg")
        }
        _ => unreachable!(),
    };
    activate(&mut g, x, n, cost, None);
    pop(&mut g);
    if c.id == 11223 {
        let id = g.object(x).unwrap().stable_id;
        pt(&mut g, x, 0, 0);
        sba(&mut g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(id).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    } else if c.id == 44255 {
        assert!(!can(&g, x));
        g.remove_summoning_sickness(x);
        assert!(can(&g, x));
    } else {
        pt(&mut g, x, 3, 3);
        boost(&mut g, x);
        pt(&mut g, x, 6, 6);
        play(&mut g, &d("Diminish"), &[x], Pick::default());
        pt(&mut g, x, 4, 4);
        activate(&mut g, x, n, cost, None);
        pop(&mut g);
        pt(&mut g, x, 6, 6);
    }
}
fn chapter(g: &mut GameState, x: ObjectId, n: u32, t: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, x, n, &mut q).unwrap();
    q.entries.retain(|e| {
        e.ability
            .trigger
            .saga_chapters()
            .is_some_and(|ns| ns.contains(&n))
    });
    stack(g, q, x, 1, t.map(Target::Object));
    pop(g);
}
fn setting(c: &Case) {
    let mut g = game();
    let x = if matches!(c.id, 15187 | 15188 | 72535 | 72537) {
        add(&mut g, "Serra Angel", A)
    } else {
        permanent(&mut g, c)
    };
    let y = match c.id {
        4156 | 57695 | 71537 => add(&mut g, BEAR, A),
        66497 | 66498 | 66503 | 66504 | 73932 => add(&mut g, "Ornithopter", A),
        66551 => add(&mut g, "Universal Automaton", A),
        _ => x,
    };
    if c.id == 15621 {
        animate(&mut g, y);
    }
    if c.id == 4156 {
        play(&mut g, &d("Vengeant Earth"), &[y], Pick::default());
    } else {
        play(&mut g, &d("Diminish"), &[y], Pick::default());
    }
    g.add_counters(y, P, 1).unwrap();
    let prev = if c.id == 4156 { 5 } else { 2 };
    pt(&mut g, y, prev, prev);
    let (p, t) = match c.id {
        15187 | 15188 | 72535 | 72537 => {
            play(&mut g, &c.def, &[y], Pick::default());
            if c.id == 15187 {
                assert!(!g.object_has_ability(y, &StaticAbility::vigilance()));
                change(
                    &mut g,
                    y,
                    Modification::AddAbility(StaticAbility::vigilance()),
                );
                assert!(g.object_has_ability(y, &StaticAbility::vigilance()));
            }
            if c.id == 72537 {
                assert!(
                    g.object_has_ability(y, &StaticAbility::vigilance())
                        && g.object_has_ability(y, &StaticAbility::flying())
                );
            }
            (4, 4)
        }
        13934 => {
            creature(&mut g, "Support", 8, 8);
            activate(&mut g, x, 1, "2r", None);
            pop(&mut g);
            (8, 1)
        }
        74827 => {
            activate(&mut g, x, 0, "3g", None);
            pop(&mut g);
            (5, 3)
        }
        15621 | 42501 => {
            // Use an enchantment without a global bonus.
            if c.id == 15621 {
                play(&mut g, &d("Ghostly Prison"), &[], Pick::default());
            } else {
                let z = g.create_object_from_definition(&d("Forest"), A, Zone::Hand);
                g.move_object_by_effect(z, BF).unwrap();
            }
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            if c.id == 15621 { (5, 5) } else { (4, 2) }
        }
        4156 | 57695 | 71537 | 57970 => {
            let a = if c.id == 4156 {
                let a = add(&mut g, BEAR, A);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
                a
            } else {
                x
            };
            let n = g.current_power(a).unwrap();
            g.remove_summoning_sickness(a);
            let q = attack(&mut g, &[a]);
            stack(
                &mut g,
                q,
                x,
                1,
                (c.id != 57970).then_some(Target::Object(y)),
            );
            pop(&mut g);
            match c.id {
                4156 => (1, 1),
                57695 => (7, 5),
                71537 => (n, n),
                _ => (4, 4),
            }
        }
        73932 => {
            g.add_counters(x, CounterType::Loyalty, 10).unwrap();
            activate(&mut g, x, 2, "", Some(y));
            pop(&mut g);
            (9, 9)
        }
        66551 => {
            chapter(&mut g, x, 2, Some(y));
            (4, 4)
        }
        66497 | 66498 | 66503 | 66504 => {
            if c.id == 66498 {
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Artifact]),
                );
            }
            let v = add(&mut g, CAR, A);
            chapter(&mut g, x, 3, None);
            pt(&mut g, v, 5, 5);
            let late = add(&mut g, CAR, A);
            assert!(!g.current_is_creature(late));
            if c.id == 66498 {
                pt(&mut g, x, 5, 5);
                assert!(g.current_has_subtype(x, Subtype::Saga));
                let k = g.object(x).unwrap().stable_id;
                sba(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
            (5, 5)
        }
        _ => unreachable!(),
    };
    pt(&mut g, y, p + 1, t + 1);
    boost(&mut g, y);
    pt(&mut g, y, p + 4, t + 4);
    play(&mut g, &d("Diminish"), &[y], Pick::default());
    pt(&mut g, y, 5, 5);
}
fn special(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    match c.id {
        16115 | 69501 => {
            assert!(!g.current_is_creature(x));
            animate(&mut g, x);
            pt(&mut g, x, 3, 3);
        }
        34893 | 34897 => {
            fund(&mut g, "2");
            assert!(action(&g, x, 0).is_none());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            if c.id == 34897 {
                animate(&mut g, x);
                play(&mut g, &d("Vengeant Earth"), &[x], Pick::default());
                pt(&mut g, x, 4, 4);
                assert!(g.current_has_subtype(x, Subtype::Elemental));
            }
            activate(&mut g, x, 0, "", None);
            pop(&mut g);
            pt(&mut g, x, 3, 6);
            assert!(g.current_has_subtype(x, Subtype::Golem));
            if c.id == 34897 {
                assert!(g.current_has_subtype(x, Subtype::Elemental));
            }
        }
        48683 => {
            let y = add(&mut g, BEAR, A);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "", Some(y));
            pop(&mut g);
            pt(&mut g, y, 3, 3);
            boost(&mut g, y);
            pt(&mut g, y, 6, 6);
            assert!(g.object_has_ability(y, &StaticAbility::flying()));
        }
        73931 => {
            let y = add(&mut g, "Bonesplitter", A);
            let a = add(&mut g, BEAR, A);
            assert!(g.attach_object_to_target(y, AttachmentTarget::Object(a)));
            g.add_counters(x, CounterType::Loyalty, 10).unwrap();
            activate(&mut g, x, 2, "", Some(y));
            pop(&mut g);
            sba(&mut g);
            pt(&mut g, y, 9, 9);
            assert!(g.object(y).unwrap().attached_to.is_none());
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "saddle" => saddle(c),
        "pilots" => pilots(c),
        "rex" => rex(c),
        "vehicle" => vehicle(c),
        "spells" => spells(c),
        "repeat" => repeat(c),
        "setting" => setting(c),
        "special" => special(c),
        _ => unreachable!(),
    }
}
