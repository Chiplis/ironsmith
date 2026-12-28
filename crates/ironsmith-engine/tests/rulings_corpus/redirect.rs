//! Actual retarget and copy programs. Bind the original spell's assignments
//! before announcing the response, then choose destinations during resolution.
use super::*;
use Target::Object as Obj;
use ironsmith::{
    AbilityKind, DecisionMaker, StackEntry, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_state::TargetDistribution,
    object::AttachmentTarget,
    resolution::ResolutionProgram as Program,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn done(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn push(g: &mut GameState, mut e: StackEntry, p: &Program, targets: Vec<Target>, divide: bool) {
    let r = reqs(g, p, A, Some(e.object_id), e.chosen_modes.as_deref());
    e.target_assignments = build_target_assignments(&r, &targets, 0).unwrap();
    if divide {
        e.target_distributions.push(TargetDistribution {
            spec: r[0].spec.clone(),
            range: 0..2,
            allocations: vec![(targets[0], 1), (targets[1], 2)],
        });
    }
    e.targets = targets;
    g.push_to_stack(e);
}
fn spell(g: &mut GameState, n: &str, targets: Vec<Target>) -> ObjectId {
    let d = real(n);
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let mut e = StackEntry::new(id, A);
    if n == "Boros Charm" {
        e = e.with_chosen_modes(Some(vec![2]));
    }
    if n == "Pacifism" {
        g.object_mut(id).unwrap().ensure_aura_cast_spell_effect();
    }
    let p = g
        .object(id)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    push(g, e, &p, targets, n == "Arc Lightning");
    id
}
fn source(g: &mut GameState, c: &Case) -> ObjectId {
    let zone = if c.def.spell_effect.is_some() {
        Zone::Stack
    } else {
        Zone::Battlefield
    };
    g.create_object_from_definition(&c.def, A, zone)
}
fn response(c: &Case, g: &mut GameState, id: ObjectId, to: ObjectId, copy: bool, ok: bool) {
    let (e, p) = if let Some(p) = c.def.spell_effect.clone() {
        let mode = match c.name.as_str() {
            "Return the Favor" => Some(vec![if copy { 0 } else { 1 }]),
            "Untimely Malfunction" => Some(vec![1]),
            "Insidious Will" => Some(vec![if copy { 2 } else { 1 }]),
            _ => None,
        };
        (StackEntry::new(id, A).with_chosen_modes(mode), p)
    } else {
        let index = match c.name.as_str() {
            "Torchling" => 2,
            "Stella Lee, Wild Card" => 1,
            _ => 0,
        };
        let p = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                AbilityKind::Activated(t) => Some(t.effects.clone()),
                _ => None,
            })
            .nth(index)
            .unwrap();
        (StackEntry::ability(id, A, p.clone()), p)
    };
    if c.name == "Boltbender" {
        push(g, e, &p, vec![], false);
        return;
    }
    let r = reqs(g, &p, A, Some(id), e.chosen_modes.as_deref());
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].legal_targets.contains(&Obj(to)), ok, "eligible spell");
    if ok {
        push(g, e, &p, vec![Obj(to)], false);
    }
}
struct Choose {
    spell: ObjectId,
    targets: Vec<Target>,
    forbidden: Vec<Target>,
    slot: usize,
    asked: bool,
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        !self.targets.is_empty()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.legal && x.id == self.spell));
        if self.targets.is_empty() && c.min == 0 {
            return vec![];
        }
        vec![self.spell]
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        assert!(c.options.len() > self.slot);
        vec![self.slot]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.asked = true;
        assert_eq!(
            c.requirements.iter().map(|r| r.min_targets).sum::<usize>(),
            self.targets.len()
        );
        assert_eq!(
            c.requirements
                .iter()
                .map(|r| r.max_targets.unwrap())
                .sum::<usize>(),
            self.targets.len()
        );
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing destination {t:?}"
            );
        }
        for t in &self.forbidden {
            assert!(
                c.requirements.iter().all(|r| !r.legal_targets.contains(t)),
                "illegal destination {t:?}"
            );
        }
        self.targets.clone()
    }
}
fn choose(g: &mut GameState, spell: ObjectId, targets: Vec<Target>, forbidden: Vec<Target>) {
    let mut dm = Choose {
        spell,
        targets,
        forbidden,
        slot: 0,
        asked: false,
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    if !dm.targets.is_empty() {
        assert!(dm.asked);
    }
}
fn bodies(g: &mut GameState) -> [ObjectId; 2] {
    ["Old", "New"].map(|n| creature(g, n, 3, 9))
}
fn late(c: &Case) {
    let mut base = game();
    let src = source(&mut base, c);
    let old = if c.name == "Torchling" {
        src
    } else {
        creature(&mut base, "Original", 2, 2)
    };
    let id = spell(&mut base, "Giant Growth", vec![Obj(old)]);
    for leave in [false, true] {
        if leave && c.name == "Torchling" {
            continue;
        }
        let mut g = base.clone();
        if leave {
            g.move_object_by_effect(old, Zone::Exile).unwrap();
        }
        response(c, &mut g, src, id, false, true);
        assert_eq!(g.stack[1].targets, vec![Obj(id)]);
        {
            let mut none = g.clone();
            if c.name == "Willbender" {
                shroud(&mut none, src);
            }
            done(&mut none);
            assert_eq!(none.stack[0].targets, vec![Obj(old)]);
        }
        let dest = g.create_object_from_definition(&real("Phantasmal Bear"), A, Zone::Battlefield);
        let land = g.create_object_from_definition(&real("Forest"), A, Zone::Battlefield);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.iter().all(|e| e.source != dest));
        choose(&mut g, id, vec![Obj(dest)], vec![Obj(land), Obj(old)]);
        assert_eq!(g.stack[0].targets, vec![Obj(dest)]);
        if c.scenario == "trigger" {
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(q.entries.iter().filter(|e| e.source == dest).count(), 1);
        }
        done(&mut g);
        assert_eq!(g.calculated_power(dest), Some(5));
    }
}
fn multiple(c: &Case) {
    let mut g = game();
    let src = source(&mut g, c);
    let x = if c.name == "Torchling" {
        src
    } else {
        creature(&mut g, "One", 2, 2)
    };
    let y = creature(&mut g, "Two", 2, 2);
    let control = spell(&mut g, "Giant Growth", vec![Obj(x)]);
    let mut test = g.clone();
    response(c, &mut test, src, control, false, true);
    if c.scenario == "multiple" {
        let id = spell(&mut g, "Send to Sleep", vec![Obj(x), Obj(y)]);
        response(c, &mut g, src, id, false, false);
        g.move_object_by_effect(y, Zone::Exile).unwrap();
        response(c, &mut g, src, id, false, false);
    } else {
        let id = spell(&mut g, "Seeds of Strength", vec![Obj(x); 3]);
        let only = c.scenario == "only";
        response(c, &mut g, src, id, false, only);
        if only {
            choose(&mut g, id, vec![Obj(y); 3], vec![Obj(x)]);
            assert_eq!(g.stack[1].targets, vec![Obj(y); 3]);
        }
    }
}
fn cancel(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Old", 2, 2);
    let first = spell(&mut g, "Giant Growth", vec![Obj(x)]);
    let counter = spell(&mut g, "Cancel", vec![Obj(first)]);
    let src = source(&mut g, c);
    // Self-target prohibitions need a legal alternative independent of
    // whether the resolving redirection spell itself remains selectable.
    let self_only = matches!(c.id, 16294 | 32520 | 42741 | 58828);
    let new = if c.scenario == "above" || self_only {
        spell(&mut g, "Giant Growth", vec![Obj(x)])
    } else {
        src
    };
    response(c, &mut g, src, counter, false, true);
    choose(&mut g, counter, vec![Obj(new)], vec![Obj(counter)]);
    assert_eq!(g.stack[1].targets, vec![Obj(new)]);
    if new != src {
        done(&mut g);
    }
    done(&mut g);
    assert_eq!(g.stack[0].object_id, first);
    done(&mut g);
    assert_eq!(g.calculated_power(x), Some(if new == src { 5 } else { 8 }));
}
fn shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectContext, EffectExecutor, Modification, StaticAbility, Until,
        continuous::EffectTarget, effects::ApplyContinuousEffect,
    };
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn aura(c: &Case) {
    let mut g = game();
    let [x, y] = bodies(&mut g);
    let id = spell(&mut g, "Pacifism", vec![Obj(x)]);
    let key = g.object(id).unwrap().stable_id;
    let src = source(&mut g, c);
    response(c, &mut g, src, id, false, true);
    choose(&mut g, id, vec![Obj(y)], vec![]);
    assert_eq!(g.stack[0].targets, vec![Obj(y)]);
    done(&mut g);
    let now = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(
        g.object(now).unwrap().attached_to,
        Some(AttachmentTarget::Object(y))
    );
    if c.name == "Redirect" {
        let creature = g.create_object_from_definition(&real("Grizzly Bears"), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(creature, A));
        let s = source(&mut g, c);
        response(c, &mut g, s, creature, false, true);
        done(&mut g);
        assert!(g.stack[0].targets.is_empty());
    }
}
fn modal(c: &Case) {
    let mut g = game();
    let [a, b] = bodies(&mut g);
    let id = spell(&mut g, "Boros Charm", vec![Obj(a)]);
    let src = source(&mut g, c);
    response(c, &mut g, src, id, false, true);
    choose(&mut g, id, vec![Obj(b)], vec![Target::Player(B)]);
    assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[2usize][..]));
    assert_eq!(g.stack[0].targets, vec![Obj(b)]);
}
fn division(c: &Case, copy: bool) {
    let mut g = game();
    let [a, b] = bodies(&mut g);
    let [x, y] = bodies(&mut g);
    let bad = creature(&mut g, "Untargetable", 2, 3);
    shroud(&mut g, bad);
    let id = spell(&mut g, "Arc Lightning", vec![Obj(a), Obj(b)]);
    let src = source(&mut g, c);
    response(c, &mut g, src, id, copy, true);
    for n in 0..3 {
        let mut tr = g.clone();
        let expected = match n {
            0 => [a, b],
            1 => [x, b],
            _ => [x, y],
        };
        let targets = expected.map(Obj).to_vec();
        let count = tr.turn_store.turn_history.total_spells_cast_this_turn();
        choose(
            &mut tr,
            id,
            if n == 0 { vec![] } else { targets.clone() },
            vec![Obj(bad)],
        );
        assert_eq!(
            tr.turn_store.turn_history.total_spells_cast_this_turn(),
            count
        );
        assert_eq!(tr.stack.len(), 1 + usize::from(copy));
        if copy {
            assert_eq!(tr.stack[0].targets, vec![Obj(a), Obj(b)]);
            assert_ne!(tr.stack[1].object_id, id);
        }
        let e = tr.stack.last().unwrap();
        assert_eq!(e.targets, targets);
        assert_eq!(e.target_distributions.len(), 1);
        assert_eq!(
            e.target_distributions[0].allocations,
            vec![(targets[0], 1), (targets[1], 2)]
        );
        tr.move_object_by_effect(expected[0], Zone::Exile).unwrap();
        done(&mut tr);
        assert_eq!(tr.damage_on(expected[1]), 2);
        for o in [a, b, x, y] {
            if !expected.contains(&o) {
                assert_eq!(tr.damage_on(o), 0);
            }
        }
    }
    if matches!(c.id, 52747 | 17398) {
        // Neither slot has an available replacement, and neither old target is legal.
        let mut g = game();
        let [x, y] = bodies(&mut g);
        let id = spell(&mut g, "Agony Warp", vec![Obj(x), Obj(y)]);
        let src = source(&mut g, c);
        response(c, &mut g, src, id, copy, true);
        for old in [x, y] {
            g.move_object_by_effect(old, Zone::Exile).unwrap();
        }
        done(&mut g);
        assert_eq!(g.stack.len(), 1 + usize::from(copy));
        assert_eq!(g.stack.last().unwrap().targets, vec![Obj(x), Obj(y)]);
    }
}
fn fixed(c: &Case) {
    let mut g = game();
    let [x, y] = bodies(&mut g);
    let src = source(&mut g, c);
    let key = c.scenario.as_str();
    if key == "unfit" {
        for (n, ts) in [
            ("Divination", vec![]),
            ("Lava Spike", vec![Target::Player(B)]),
        ] {
            let mut tr = g.clone();
            let id = spell(&mut tr, n, ts.clone());
            response(c, &mut tr, src, id, false, true);
            done(&mut tr);
            assert_eq!(tr.stack[0].targets, ts);
        }
    }
    if key == "gone" || key == "unfit" {
        let id = spell(&mut g, "Giant Growth", vec![Obj(x)]);
        response(c, &mut g, src, id, false, true);
        for branch in 0..3 {
            let mut tr = g.clone();
            if branch == 1 {
                tr.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
            if branch == 2 {
                shroud(&mut tr, src);
            }
            done(&mut tr);
            assert_eq!(
                tr.stack[0].targets,
                vec![Obj(if branch == 0 { src } else { x })]
            );
        }
    } else if key == "related" {
        // The second target must differ from the first.
        for a in [src, x] {
            let mut tr = g.clone();
            let id = spell(&mut tr, "Arc Trail", vec![Obj(a), Obj(y)]);
            response(c, &mut tr, src, id, false, true);
            let mut dm = Choose {
                spell: id,
                targets: vec![Obj(src)],
                forbidden: vec![],
                slot: 1,
                asked: false,
            };
            resolve_stack_entry_with(&mut tr, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(
                tr.stack[0].targets,
                vec![Obj(a), Obj(if a == src { y } else { src })]
            );
        }
    } else {
        let id = spell(
            &mut g,
            if key == "slot" {
                "Agony Warp"
            } else {
                "Send to Sleep"
            },
            vec![Obj(x), Obj(y)],
        );
        response(c, &mut g, src, id, false, true);
        for slot in 0..2 {
            let mut tr = g.clone();
            let mut dm = Choose {
                spell: id,
                targets: vec![Obj(src)],
                forbidden: vec![],
                slot,
                asked: false,
            };
            resolve_stack_entry_with(&mut tr, &mut dm)
                .unwrap()
                .expect_complete();
            let mut expected = vec![Obj(x), Obj(y)];
            expected[slot] = Obj(src);
            assert_eq!(tr.stack[0].targets, expected);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "late" | "trigger" => late(c),
        "multiple" | "repeated" | "only" => multiple(c),
        "cancel" | "above" => cancel(c),
        "aura" => aura(c),
        "modal" => modal(c),
        "copy" => division(c, true),
        "division" => division(c, false),
        "both" => {
            division(c, false);
            division(c, true);
        }
        "gone" | "one" | "unfit" | "related" | "slot" => fixed(c),
        _ => unreachable!(),
    }
}
