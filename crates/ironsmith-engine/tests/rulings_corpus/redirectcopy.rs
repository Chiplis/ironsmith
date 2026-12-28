//! Actual retarget and copy programs. Bind the original spell's assignments
//! before announcing the response, then choose destinations during resolution.
use super::*;
use Target::Object as Obj;
use ironsmith::{
    AbilityKind, DecisionMaker, StackEntry, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    game_state::TargetDistribution,
    object::AttachmentTarget,
    resolution::ResolutionProgram as Program,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace([' ', '\''],"-"),"faces":[n]})).remove(0)
}
fn done(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn push(g: &mut GameState, mut e: StackEntry, p: &Program, targets: Vec<Target>, second: u32) {
    let r = reqs(
        g,
        p,
        e.controller,
        Some(e.object_id),
        e.chosen_modes.as_deref(),
    );
    e.target_assignments = build_target_assignments(&r, &targets, 0).unwrap();
    if second > 0 {
        e.target_distributions.push(TargetDistribution {
            spec: r[0].spec.clone(),
            range: 0..2,
            allocations: vec![(targets[0], 1), (targets[1], second)],
        });
    }
    e.targets = targets;
    g.push_to_stack(e);
}
use ironsmith::{Target::Player as P, TriggerEvent, events::SpellCastEvent};
fn original(
    g: &mut GameState,
    n: &str,
    who: PlayerId,
    targets: Vec<Target>,
    second: u32,
) -> ObjectId {
    let d = real(n);
    let id = g.create_object_from_definition(&d, who, Zone::Stack);
    push(
        g,
        StackEntry::new(id, who),
        d.spell_effect.as_ref().unwrap(),
        targets,
        second,
    );
    id
}
fn apply(c: &Case, g: &mut GameState, target: Option<ObjectId>) {
    let d = match c.id {
        34176 | 34182 | 52837 => &c.faces[1],
        21952 => &c.faces[0],
        _ => &c.def,
    };
    let spell = matches!(c.scenario.as_str(), "spell" | "chef")
        || matches!(c.id, 7847 | 12568 | 12575 | 31656 | 53205 | 62997);
    let src = g.create_object_from_definition(
        d,
        A,
        match c.id {
            26119 => Zone::Exile,
            34176 | 34182 => Zone::Graveyard,
            _ if spell => Zone::Stack,
            _ => Zone::Battlefield,
        },
    );
    match c.id {
        19390 | 19398 => {
            g.add_counters(src, CounterType::Level, 4);
        }
        37061 => {
            g.add_counters(src, CounterType::PlusOnePlusOne, 2);
        }
        50990 => {
            g.add_counters(src, CounterType::Quest, 2);
        }
        14705 => assert!(g.attach_object_to_target(src, AttachmentTarget::Player(A))),
        42464 => g
            .player_mut(A)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Colorless, 3),
        _ => {}
    }
    if matches!(c.id, 25565 | 25572 | 67224) {
        // The chapter program reads the lore-counter event. Select chapter III
        // from the engine's real trigger queue rather than a bare ability entry.
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::add_lore_counters_and_check_chapters(g, src, 3, &mut q).unwrap();
        ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
        q.entries.retain(|e| {
            e.source == src
                && e.ability
                    .trigger
                    .saga_chapters()
                    .is_some_and(|chapters| chapters.contains(&3))
        });
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        return;
    }
    if c.id == 64717 {
        use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
        let bearer = body(g, A);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(bearer)));
        let ev = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                bearer,
                DamageTarget::Player(B),
                4,
                true,
                EventCause::combat_damage(bearer),
            ),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(
            ironsmith::check_triggers(g, &ev)
                .into_iter()
                .filter(|e| e.source == src),
        );
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        return;
    }
    if c.scenario == "observer" {
        return;
    }
    let (mut e, p) = if spell {
        (StackEntry::new(src, A), d.spell_effect.clone().unwrap())
    } else {
        let abilities = if matches!(c.id, 19390 | 19398) {
            g.current_abilities(src).unwrap()
        } else {
            d.abilities.to_vec()
        };
        let mut programs = abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            _ => None,
        });
        let p = if c.id == 34703 {
            programs.next()
        } else {
            programs.last()
        }
        .unwrap();
        (StackEntry::ability(src, A, p.clone()), p)
    };
    if matches!(c.id, 57342 | 72642) {
        e = e.with_chosen_modes(Some(vec![0]));
    }
    if matches!(c.id, 62997 | 38251 | 53370) {
        let x = if c.id == 62997 { 2 } else { 3 };
        g.object_mut(src).unwrap().x_value = Some(x);
        e = e.with_x(x);
    }
    push(g, e, &p, target.into_iter().map(Obj).collect(), 0);
}
fn cast_trigger(g: &mut GameState, id: ObjectId, observer: bool) {
    let ev = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(id, A, Zone::Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    if observer {
        q.entries.extend(ironsmith::check_triggers(g, &ev));
    } else {
        q.entries
            .extend(ironsmith::triggers::check_delayed_triggers(g, &ev));
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&real("Grizzly Bears"), p, Zone::Battlefield)
}
fn chef(c: &Case) {
    let mut g = game();
    let (name, from, old, new) = match c.id {
        11137 => (
            "Seeds of Strength",
            A,
            vec![Obj(body(&mut g, A)); 3],
            vec![Obj(body(&mut g, B)); 3],
        ),
        11139 => {
            g.create_object_from_definition(&real("Leyline of Sanctity"), B, Zone::Battlefield);
            ("Lava Spike", B, vec![P(A)], vec![P(A)])
        }
        11141 => {
            let b = body(&mut g, B);
            body(&mut g, A);
            g.create_object_from_definition(&real("Forest"), A, Zone::Library);
            ("Shelter", B, vec![Obj(b)], vec![Obj(b)])
        }
        _ => (
            "Lava Spike",
            if c.id == 11136 { A } else { B },
            vec![P(A)],
            vec![P(B)],
        ),
    };
    let id = original(&mut g, name, from, old, 0);
    if c.id == 11136 {
        let mut neg = g.clone();
        let x = body(&mut neg, A);
        let y = body(&mut neg, B);
        let bad = original(&mut neg, "Agony Warp", B, vec![Obj(x), Obj(y)], 0);
        let src = neg.create_object_from_definition(&c.def, A, Zone::Stack);
        let r = reqs(
            &neg,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(src),
            None,
        );
        assert!(r[0].legal_targets.contains(&Obj(id)));
        assert!(!r[0].legal_targets.contains(&Obj(bad)));
    }
    apply(c, &mut g, Some(id));
    let count = g.turn_store.turn_history.total_spells_cast_this_turn();
    done(&mut g);
    assert_eq!(
        g.turn_store.turn_history.total_spells_cast_this_turn(),
        count
    );
    assert_eq!(g.stack.len(), 2);
    for e in &g.stack {
        assert_eq!(e.controller, A);
        assert_eq!(e.targets, new);
        if c.id == 11141 {
            assert!(
                ironsmith::game_loop::validate_stack_entry_targets(&g, e)
                    .unwrap()
                    .2
            );
        }
    }
    done(&mut g);
    done(&mut g);
    match c.id {
        11137 => {
            let Obj(x) = new[0] else { unreachable!() };
            assert_eq!(g.calculated_power(x), Some(8));
        }
        11141 => assert!(g.player(A).unwrap().hand.is_empty()),
        _ => {
            assert_eq!(
                g.player(A).unwrap().life,
                if c.id == 11139 { 14 } else { 20 }
            );
            assert_eq!(
                g.player(B).unwrap().life,
                if c.id == 11139 { 20 } else { 14 }
            );
        }
    }
}
struct Recipient(Target);
impl DecisionMaker for Recipient {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "Zevlor recipient not offered"
        );
        vec![self.0]
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        match self.0 {
            Obj(x) => {
                assert!(c.candidates.iter().any(|a| a.legal && a.id == x));
                vec![x]
            }
            _ => vec![],
        }
    }
}
fn zevlor(c: &Case) {
    let third = PlayerId(2);
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    apply(c, &mut g, None);
    done(&mut g);
    let b = body(&mut g, B);
    if c.id == 76762 {
        let a = body(&mut g, A);
        let id = original(&mut g, "Agony Warp", A, vec![Obj(b), Obj(a)], 0);
        cast_trigger(&mut g, id, false);
        assert_eq!(g.stack.len(), 1);
        done(&mut g);
    }
    let (name, target, copy) = match c.id {
        76754 => ("Giant Growth", Obj(b), None),
        76755 => ("Explosive Entry", Obj(b), Some(Obj(body(&mut g, third)))),
        76758 => ("Giant Growth", Obj(b), Some(Obj(body(&mut g, third)))),
        _ => ("Lava Spike", P(B), Some(P(third))),
    };
    let id = if c.id == 76759 {
        // A completed cast records last known information for the copy.
        let hand = g.create_object_from_definition(&real(name), A, Zone::Hand);
        super::myriad::fund(&mut g, "r");
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==hand))
            .unwrap();
        super::myriad::act(&mut g, A, a, &mut Recipient(target)).unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack[0].targets, vec![target]);
        g.stack[0].object_id
    } else {
        let id = original(&mut g, name, A, vec![target], 0);
        cast_trigger(&mut g, id, false);
        id
    };
    assert_eq!(g.stack.len(), 2);
    if c.id == 76759 {
        assert!(g.turn_store.cast_spell_lki.contains_key(&id));
        let source = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            source,
            B,
            vec![ironsmith::Effect::counter(
                ironsmith::ChooseSpec::SpecificObject(id),
            )],
        ));
        done(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].is_ability);
    }
    let n = g.turn_store.turn_history.total_spells_cast_this_turn();
    resolve_stack_entry_with(&mut g, &mut Recipient(copy.unwrap_or(P(third))))
        .unwrap()
        .expect_complete();
    assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), n);
    assert_eq!(
        g.stack.len(),
        usize::from(c.id != 76759) + usize::from(copy.is_some())
    );
    if let Some(t) = copy {
        let e = g.stack.last().unwrap();
        assert_ne!(e.object_id, id);
        assert_eq!(e.controller, A);
        assert_eq!(e.targets, vec![t]);
        if let Obj(x) = t {
            if c.id == 76758 {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
                assert!(
                    ironsmith::game_loop::validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2
                );
            }
            done(&mut g);
            if c.id == 76755 {
                assert_eq!(g.calculated_power(x), Some(3));
            }
        } else {
            done(&mut g);
            assert_eq!(g.player(third).unwrap().life, 17);
        }
    }
    if c.id != 76759 {
        done(&mut g);
    }
    match c.id {
        76754 | 76758 => assert_eq!(g.calculated_power(b), Some(5)),
        76755 => assert_eq!(g.calculated_power(b), Some(3)),
        _ => assert_eq!(
            g.player(B).unwrap().life,
            if c.id == 76759 { 20 } else { 17 }
        ),
    }
}
struct Choices {
    unchanged: Vec<Target>,
    pending: Vec<Vec<Target>>,
    bad: Target,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        b.can_accept
            && (!self.pending.is_empty() || !b.description.to_ascii_lowercase().contains("target"))
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        // A direct retarget dialog offers "keep all" by resubmitting the
        // original targets. Only some card programs ask a prior yes/no question.
        let t = if self.pending.is_empty() {
            self.unchanged.clone()
        } else {
            self.pending.remove(0)
        };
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
        for x in &t {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(x)));
        }
        assert!(
            c.requirements
                .iter()
                .all(|r| !r.legal_targets.contains(&self.bad))
        );
        t
    }
}
fn divided(c: &Case) {
    let mut g = game();
    let [a, b, x, y] =
        ["First", "Second", "New first", "New second"].map(|n| creature(&mut g, n, 2, 20));
    let bad = Obj(g.create_object_from_definition(&real("Forest"), A, Zone::Battlefield));
    let delayed = c.scenario == "delayed";
    let observer = c.scenario == "observer";
    if delayed || observer {
        apply(c, &mut g, None);
        if delayed {
            done(&mut g);
        }
    }
    let old = vec![Obj(a), Obj(b)];
    let (name, second) = if c.id == 34703 {
        ("Chandra's Pyrohelix", 1)
    } else {
        ("Arc Lightning", 2)
    };
    let who = if c.id == 72642 { B } else { A };
    let id = original(&mut g, name, who, old.clone(), second);
    if delayed || observer {
        cast_trigger(&mut g, id, observer);
    } else {
        apply(c, &mut g, Some(id));
    }
    assert_eq!(g.stack.len(), 2);
    let n = if matches!(c.id, 19390 | 19398 | 12568 | 12575 | 53205 | 62997 | 72642) {
        2
    } else {
        1
    };
    let keeps = usize::from(c.id != 44533);
    for i in 0..=if c.comment.contains("illegal") { 3 } else { 2 } {
        let mut t = g.clone();
        if i == 3 {
            for o in [a, b] {
                t.move_object_by_effect(o, Zone::Exile).unwrap();
            }
        }
        let mut expected = match i {
            1 => vec![vec![Obj(x), Obj(b)]; n],
            2 => vec![vec![Obj(x), Obj(y)]; n],
            _ => vec![old.clone(); n],
        };
        if i == 2 && n == 2 {
            expected[1].reverse();
        }
        let mut dm = Choices {
            unchanged: old.clone(),
            pending: if i == 1 || i == 2 {
                expected.clone()
            } else {
                vec![]
            },
            bad,
        };
        let count = t.turn_store.turn_history.total_spells_cast_this_turn();
        resolve_stack_entry_with(&mut t, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.pending.is_empty());
        assert_eq!(
            t.turn_store.turn_history.total_spells_cast_this_turn(),
            count
        );
        assert_eq!(t.stack.len(), n + keeps);
        if keeps == 1 {
            assert_eq!(t.stack[0].targets, old);
        } else {
            assert_eq!(t.player(A).unwrap().hand.len(), 1);
        }
        for e in t.stack.iter().skip(keeps) {
            assert_ne!(e.object_id, id);
            assert_eq!(
                e.controller,
                if matches!(c.id, 14705 | 31181) { B } else { A }
            );
            let pos = expected
                .iter()
                .position(|v| v == &e.targets)
                .expect("chosen targets");
            expected.remove(pos);
            assert_eq!(e.target_distributions.len(), 1);
            assert_eq!(
                e.target_distributions[0].allocations,
                vec![(e.targets[0], 1), (e.targets[1], second)]
            );
            if i == 3 {
                assert!(
                    ironsmith::game_loop::validate_stack_entry_targets(&t, e)
                        .unwrap()
                        .2
                );
            }
        }
        while let Some(e) = t.stack.last() {
            let dest = e.targets.clone();
            let before = [a, b, x, y].map(|o| t.damage_on(o));
            done(&mut t);
            for (o, prev) in [a, b, x, y].into_iter().zip(before) {
                let dmg = if i == 3 {
                    0
                } else if dest[0] == Obj(o) {
                    1
                } else if dest[1] == Obj(o) {
                    second
                } else {
                    0
                };
                assert_eq!(t.damage_on(o), prev + dmg);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "chef" => chef(c),
        "zevlor" => zevlor(c),
        _ => divided(c),
    }
}
