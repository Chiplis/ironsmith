//! A duration ends immediately. A separate leaves trigger uses the stack and
//! can resolve before its linked exile ever takes place.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CombatState, DecisionMaker, ManaCost, ObjectKind,
    StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decisions::context::{BooleanContext, DistributeContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const FIELD: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Choose {
    decline: bool,
    object: Option<ObjectId>,
    targets: Option<Vec<Target>>,
    total: u32,
    divided: bool,
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if let Some(id) = self.object {
            assert!(legal.contains(&id));
            return vec![id];
        }
        legal
            .into_iter()
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let req = &c.requirements[0];
        if let Some(ts) = &self.targets {
            assert!(
                ts.len() >= req.min_targets && ts.len() <= req.max_targets.unwrap_or(usize::MAX)
            );
            for t in ts {
                assert!(req.legal_targets.contains(t));
            }
            return ts.clone();
        }
        req.legal_targets
            .iter()
            .copied()
            .take(req.min_targets)
            .collect()
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(c.min_per_target, 1);
        assert_eq!(c.total, self.total);
        self.divided = true;
        let ts = self.targets.as_ref().unwrap();
        match ts.as_slice() {
            [] => vec![],
            [a] => vec![(*a, c.total)],
            [a, b] => vec![(*a, 1), (*b, c.total - 1)],
            _ => unreachable!(),
        }
    }
}
fn resolve(g: &mut GameState, dm: &mut Choose) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn yes(g: &mut GameState) {
    resolve(g, &mut Choose::default());
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose::default()).unwrap();
}
// Resolve CR 610.3 returns immediately, before stacking any triggered
// abilities from the zone transition, without running the SBA loop first.
fn end_duration(g: &mut GameState, src: ObjectId) -> TriggerQueue {
    g.move_object_by_effect(src, GY).unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose::default())
        .unwrap();
    assert!(g.stack.is_empty());
    q
}
// Use a real zone transition for abilities that read the triggering event
// or require the exact provenance of a linked pair of abilities.
fn native_entry(g: &mut GameState, src: ObjectId, targets: Vec<Target>) -> ObjectId {
    let src = g.move_object_by_effect(src, FIELD).unwrap();
    let mut q = queue(g);
    assert_eq!(q.entries.len(), 1);
    let mut dm = Choose {
        targets: Some(targets.clone()),
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, targets);
    src
}
fn leave(g: &mut GameState, src: ObjectId) {
    g.move_object_by_effect(src, GY).unwrap();
    let mut q = queue(g);
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1, "separate leaves ability");
    stack(g, q);
    yes(g);
}
fn printed(
    g: &GameState,
    s: ObjectId,
    trigger: bool,
    last: bool,
    targets: Vec<Target>,
) -> StackEntry {
    let o = g.object(s).unwrap();
    let mut abilities = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger && t.mana_output.is_none() => {
                Some((i, t.effects.clone()))
            }
            _ => None,
        });
    let (i, e) = if last {
        abilities.next_back()
    } else {
        abilities.next()
    }
    .unwrap();
    StackEntry::ability(s, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(2, 4))
}
fn actual(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn piece(g: &mut GameState, d: &CardDefinition, p: PlayerId, token: bool) -> ObjectId {
    if token {
        let mut t = d.clone();
        t.card.is_token = true;
        g.create_token_object_from_definition(&t, p, FIELD)
    } else {
        g.create_object_from_definition(d, p, FIELD)
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, x: ObjectId, p: PlayerId, aura: bool) -> ObjectId {
    let d = if aura {
        actual("pacifism", "Pacifism")
    } else {
        actual("short-sword", "Short Sword")
    };
    let a = g.create_object_from_definition(&d, p, FIELD);
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    a
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|x| g.object(*x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn upkeep(g: &mut GameState) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn haven(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, FIELD);
    let sand = c.id < 50000;
    let token = matches!(c.id, 55508 | 20727);
    let mut saved = vec![];
    for i in 0..if matches!(c.id, 55505 | 20727) { 2 } else { 1 } {
        let animated = c.id == 55503 || (c.id == 20727 && i == 1);
        let d = match c.id {
            55505 => actual("soul-warden", "Soul Warden"),
            55509 => actual("walking-ballista", "Walking Ballista"),
            _ if animated => body().card_types(vec![CardType::Land]).build(),
            _ => body().build(),
        };
        let x = piece(
            &mut g,
            &d,
            if c.id == 55506 { B } else { A },
            token && i == 0,
        );
        if c.id == 55506 {
            g.stage_initial_controller_for_assembly(x, A);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(x), Some(A));
        }
        if animated {
            change(
                &mut g,
                x,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
        }
        if c.id == 55510 {
            g.mark_damage(x, 2);
        }
        if matches!(c.id, 55504 | 55509) {
            g.add_counters(x, PLUS, 3);
        }
        let aura = if c.id == 55504 {
            Some(attach(&mut g, x, B, true))
        } else {
            None
        };
        let key = g.object(x).unwrap().stable_id;
        g.push_to_stack(printed(&g, src, false, false, vec![Target::Object(x)]));
        yes(&mut g);
        let _ = queue(&mut g);
        if let Some(a) = aura {
            assert!(!g.battlefield.contains(&a));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        assert!(!g.battlefield.contains(&x));
        if token && i == 0 {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            let out = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(out).unwrap().zone, EX);
            assert_eq!(g.counter_count(out, PLUS), 0);
            saved.push(key);
        }
    }
    if sand {
        let mut land = src;
        if c.id == 20728 {
            let old = g.move_object_by_effect(src, Zone::Hand).unwrap();
            land = g.move_object_by_effect(old, FIELD).unwrap();
        }
        let e = printed(&g, land, false, true, vec![]);
        g.push_to_stack(e);
        g.move_object_by_effect(land, GY).unwrap();
        yes(&mut g);
    } else {
        if c.id == 55507 {
            let moon =
                g.create_object_from_definition(&actual("blood-moon", "Blood Moon"), A, FIELD);
            g.refresh_continuous_state().unwrap();
            assert!(g.calculated_subtypes(src).contains(&Subtype::Mountain));
            upkeep(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.exile.len(), 1);
            g.move_object_by_effect(moon, GY).unwrap();
            g.refresh_continuous_state().unwrap();
        }
        upkeep(&mut g);
        assert_eq!(g.stack.len(), 1);
        yes(&mut g);
        assert!(!g.battlefield.contains(&src));
    }
    if token {
        assert!(g.battlefield.is_empty());
    }
    for key in saved {
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(id).unwrap().zone, if sand { EX } else { FIELD });
        if !sand {
            assert_eq!(
                g.current_controller(id),
                Some(if c.id == 55506 { B } else { A })
            );
            assert_eq!(g.damage_on(id), 0);
            assert_eq!(g.counter_count(id, PLUS), 0);
        }
        if c.id == 55509 {
            assert_eq!(g.calculated_toughness(id), Some(0));
            let _ = queue(&mut g);
            assert!(!g.battlefield.contains(&id));
        }
    }
    if c.id == 55505 {
        let q = queue(&mut g);
        assert_eq!(q.entries.len(), 2);
        assert_ne!(q.entries[0].source, q.entries[1].source);
    }
}
fn duration(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let native = matches!(c.id, 39894..=39896);
        let src = g.create_object_from_definition(
            if matches!(c.id, 4456 | 4457) {
                &c.faces[1]
            } else {
                &c.def
            },
            A,
            if native { Zone::Hand } else { FIELD },
        );
        let ours = matches!(
            c.id,
            85 | 87 | 91 | 95 | 27389 | 27392 | 27393 | 39894 | 39895 | 39896
        );
        let owner = if ours && c.id != 85 { A } else { B };
        let token = matches!(c.id, 91 | 12977 | 30112);
        let mut d = if c.id == 51152 {
            actual("soul-warden", "Soul Warden")
        } else {
            body().build()
        };
        if matches!(c.id, 12975 | 12977) {
            d.card.card_types.push(CardType::Artifact);
        }
        if c.id == 27392 {
            d = body().shroud().build();
        }
        let x = piece(&mut g, &d, owner, token);
        if c.id == 85 {
            g.stage_initial_controller_for_assembly(x, A);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_controller(x), Some(A));
        }
        let key = g.object(x).unwrap().stable_id;
        let accessories = if matches!(c.id, 5563 | 12975 | 27389 | 28324 | 30110 | 39894) {
            g.add_counters(x, PLUS, 2);
            let aura = attach(&mut g, x, A, true);
            let equip = attach(&mut g, x, A, false);
            Some((g.object(aura).unwrap().stable_id, equip))
        } else {
            None
        };
        if matches!(c.id, 12389 | 12391) {
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: src,
                target: AttackTarget::Player(B),
            });
            g.combat = Some(combat);
        }
        let mut targets = if ours || matches!(c.id, 12975 | 12977) {
            vec![]
        } else {
            vec![Target::Object(x)]
        };
        let extra = if matches!(c.id, 51152 | 51157) {
            let y = piece(&mut g, &d, B, false);
            targets.push(Target::Object(y));
            Some(g.object(y).unwrap().stable_id)
        } else {
            None
        };
        if matches!(c.id, 51152 | 51153 | 51156 | 51157) {
            g.add_counters(src, CounterType::Isolation, targets.len() as u32);
        }

        if matches!(c.id, 51152 | 51157) {
            assert_eq!(g.counter_count(src, CounterType::Isolation), 2);
            assert_eq!(targets.len(), 2);
        }
        if c.id == 51157 {
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(&t.effects),
                    _ => None,
                })
                .unwrap();
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                p,
                A,
                Some(src),
                None,
            );
            assert_eq!(req.iter().map(|r| r.max_targets.unwrap()).sum::<usize>(), 2);
            for target in &targets {
                assert!(req.iter().any(|r| r.legal_targets.contains(target)));
            }
        }
        let src = if native {
            native_entry(&mut g, src, targets)
        } else {
            let e = printed(&g, src, true, false, targets);
            g.push_to_stack(e);
            src
        };
        let base = g.calculated_power(src);
        if c.id == 51157 {
            g.remove_counters(src, CounterType::Isolation, 2, None, None);
        }
        if early {
            g.move_object_by_effect(src, GY).unwrap();
        }
        let mut dm = Choose {
            object: ours.then_some(x),
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        if early {
            assert!(g.battlefield.contains(&x));
            assert!(g.exile.is_empty());
            assert_eq!(tokens(&g).len(), usize::from(token));
            continue;
        }
        assert!(!g.battlefield.contains(&x));
        let _ = queue(&mut g);
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                EX
            );
        }
        if let Some((aura, equip)) = accessories {
            assert_eq!(
                g.object(g.find_object_by_stable_id(aura).unwrap())
                    .unwrap()
                    .zone,
                GY
            );
            assert_eq!(g.object(equip).unwrap().zone, FIELD);
            assert_eq!(g.object(equip).unwrap().attached_to, None);
        }
        if let Some(k) = extra {
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                EX
            );
        }
        if c.id == 4457 {
            assert!(g.transform_permanent(src).unwrap());
            assert_eq!(g.exile.len(), 1);
        }
        let removed = matches!(c.id, 8751 | 39896);
        if removed {
            if c.id == 39896 {
                assert_eq!(g.calculated_power(src), Some(base.unwrap() + 2));
            }
            let ex = g.find_object_by_stable_id(key).unwrap();
            g.move_object_by_effect(ex, Zone::Hand).unwrap();
            if c.id == 39896 {
                assert_eq!(g.calculated_power(src), base);
            }
        }
        let soldiers = tokens(&g);
        if matches!(c.id, 85 | 87 | 91 | 95) {
            assert_eq!(soldiers.len(), 1);
            assert!(
                g.calculated_subtypes(soldiers[0])
                    .contains(&Subtype::Soldier)
            );
        }
        let returned_events = end_duration(&mut g, src);
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            let next = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(next, x);
            assert_eq!(
                g.object(next).unwrap().zone,
                if removed { Zone::Hand } else { FIELD }
            );
            if !removed {
                assert_eq!(g.current_controller(next), Some(owner));
                assert_eq!(g.counter_count(next, PLUS), 0);
            }
        }
        assert_eq!(tokens(&g), soldiers);
        if let Some(k) = extra {
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&id));
            if c.id == 51152 {
                let q = returned_events;
                assert_eq!(q.entries.len(), 2);
                assert_ne!(q.entries[0].source, q.entries[1].source);
            }
        }
    }
}
fn linked(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let native = matches!(c.id, 59765 | 59768);
        let src =
            g.create_object_from_definition(&c.def, A, if native { Zone::Hand } else { FIELD });
        let hand = matches!(c.id, 41856 | 68557);
        let spell = matches!(c.id, 3822 | 61327);
        let day = matches!(c.id, 15632 | 15634 | 15635);
        let token = matches!(c.id, 22368 | 23521);
        let owner = if day || matches!(c.id, 75972 | 22366) {
            A
        } else {
            B
        };
        let d = match c.id {
            22370 => body().shadow().build(),
            52430 => body().card_types(vec![CardType::Land]).build(),
            _ => body().build(),
        };
        let x = if hand || spell {
            g.create_object_from_definition(&d, B, if hand { Zone::Hand } else { Zone::Stack })
        } else {
            piece(&mut g, &d, owner, token)
        };
        let key = g.object(x).unwrap().stable_id;
        if spell {
            g.push_to_stack(StackEntry::new(x, B));
        }
        if c.id == 559 {
            g.create_object_from_definition(&d, A, EX);
        }
        if c.id == 15635 {
            piece(&mut g, &d, A, true);
        }
        let dragon = if c.id == 15634 && early {
            Some(piece(
                &mut g,
                &body().subtypes(vec![Subtype::Dragon]).build(),
                A,
                false,
            ))
        } else {
            None
        };
        if matches!(c.id, 71412 | 71419) {
            for _ in 0..3 {
                g.create_object_from_definition(&d, B, Zone::Library);
            }
        }
        let targets = if day || matches!(c.id, 75972 | 52430) {
            vec![]
        } else if hand {
            vec![Target::Player(B)]
        } else {
            vec![Target::Object(x)]
        };
        let prior = if c.id == 560 {
            let first = piece(&mut g, &d, B, false);
            let first_key = g.object(first).unwrap().stable_id;
            g.push_to_stack(printed(&g, src, true, false, vec![Target::Object(first)]));
            yes(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(first_key).unwrap())
                    .unwrap()
                    .zone,
                EX
            );
            Some(first_key)
        } else {
            None
        };
        let src = if native {
            native_entry(&mut g, src, targets)
        } else {
            let mut e = printed(&g, src, true, false, targets);
            if matches!(c.id, 4301 | 4302) {
                e.x_value = Some(1);
            }
            g.push_to_stack(e);
            src
        };
        if matches!(c.id, 2317 | 4302) && early {
            let dead = g.move_object_by_effect(x, GY).unwrap();
            yes(&mut g);
            assert!(g.player(B).unwrap().graveyard.contains(&dead));
            assert!(g.exile.is_empty());
            continue;
        }
        if c.id == 2318 && early {
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            resolve(
                &mut g,
                &mut Choose {
                    decline: true,
                    ..Default::default()
                },
            );
            assert!(g.battlefield.contains(&x));
            continue;
        }
        if early {
            leave(&mut g, src);
            if let Some(k) = prior {
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
            if let Some(id) = dragon {
                assert!(!g.battlefield.contains(&id));
            }
            assert!(tokens(&g).is_empty() || c.id == 15635 || token);
            if c.id == 71419 {
                assert_eq!(g.player(B).unwrap().library.len(), 3);
            }
        }
        yes(&mut g);
        let _ = queue(&mut g);
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                EX
            );
        }
        if day {
            let ts = tokens(&g);
            assert_eq!(ts.len(), if c.id == 15635 { 2 } else { 1 });
            for id in ts {
                assert!(g.calculated_subtypes(id).contains(&Subtype::Dragon));
                if c.id == 15632 {
                    g.move_object_by_effect(id, GY).unwrap();
                }
            }
        }
        if early {
            assert!(g.stack.is_empty());
            continue;
        }
        leave(&mut g, src);
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
            assert!(g.battlefield.is_empty());
            continue;
        }
        let next = g.find_object_by_stable_id(key).unwrap();
        let z = g.object(next).unwrap().zone;
        match c.id {
            59765 | 59768 => {
                assert_eq!(z, EX);
                let ts = tokens(&g);
                assert_eq!(ts.len(), 1);
                assert_eq!(g.calculated_power(ts[0]), Some(2));
            }
            71412 | 71419 => {
                assert_eq!(z, EX);
                assert_eq!(g.player(B).unwrap().library.len(), 1);
            }
            61327 => assert!(matches!(z, EX | Zone::Stack)),
            2316..=2319 | 4301 | 4302 | 23054 | 23055 | 3822 | 41856 | 68557 => {
                assert_eq!(z, Zone::Hand)
            }
            _ => {
                assert_eq!(z, FIELD);
                if c.id == 52430 {
                    assert!(g.is_tapped(next));
                }
                if day {
                    assert!(tokens(&g).is_empty());
                }
                if c.id == 559 {
                    assert_eq!(g.exile.len(), 1);
                }
            }
        }
    }
}
fn choice_limits(c: &Case) {
    for n in if c.id == 2319 { vec![0, 1, 3] } else { vec![1] } {
        let mut g = game();
        let x = piece(&mut g, &body().build(), A, false);
        let mut candidates = vec![x];
        if c.id == 2319 {
            for p in [A, B] {
                candidates.push(g.create_object_from_definition(&body().build(), p, GY));
            }
        }
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(&t.effects),
                _ => None,
            })
            .unwrap();
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            p,
            A,
            Some(src),
            None,
        );
        assert_eq!(req.len(), 1);
        assert_eq!(
            (req[0].min_targets, req[0].max_targets),
            if c.id == 2319 {
                (0, Some(3))
            } else {
                (1, Some(1))
            }
        );
        assert!(!req[0].legal_targets.contains(&Target::Object(src)));
        for id in &candidates {
            assert!(req[0].legal_targets.contains(&Target::Object(*id)));
        }
        let ts = candidates.into_iter().take(n).map(Target::Object).collect();
        g.push_to_stack(printed(&g, src, true, false, ts));
        yes(&mut g);
        assert_eq!(g.exile.len(), n);
    }
}
fn yannik(c: &Case) {
    for extra in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let token = c.id == 76292;
        let mut witness = body().shroud();
        let use_printed_power = matches!(c.id, 76293 | 76295 | 76296 | 76297);
        if extra && use_printed_power {
            witness = witness.power_toughness(PowerToughness::fixed(5, 4));
        }
        let x = piece(&mut g, &witness.build(), A, token);
        let key = g.object(x).unwrap().stable_id;
        let y = piece(&mut g, &body().build(), B, false);
        // Isolate the last-known-power case from distribution and target legality.
        if extra && !use_printed_power {
            g.add_counters(x, PLUS, 3);
        }
        let total = if extra { 5 } else { 2 };
        assert_eq!(g.current_power(x), Some(total as i32));
        let p = c
            .def
            .abilities
            .iter()
            .rev()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(&t.effects),
                _ => None,
            })
            .unwrap();
        assert!(
            ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                p,
                A,
                Some(src),
                None
            )
            .is_empty()
        );
        g.push_to_stack(printed(&g, src, true, true, vec![]));
        let early = c.id == 76291 && extra;
        if early {
            g.move_object_by_effect(src, GY).unwrap();
        }
        let mut dm = Choose {
            object: Some(x),
            total,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let mut q = queue(&mut g);
        if early {
            assert!(g.battlefield.contains(&x));
            assert!(q.entries.is_empty());
            continue;
        }
        assert!(!g.battlefield.contains(&x));
        assert_eq!(q.entries.len(), 1);
        let ts = match c.id {
            76298 => vec![],
            76293 | 76297 => vec![Target::Object(src), Target::Object(y)],
            _ => vec![Target::Object(src)],
        };
        dm.object = None;
        dm.targets = Some(ts.clone());
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        if ts.is_empty() && g.stack.is_empty() {
            assert_eq!(g.counter_count(src, PLUS), 0);
            assert_eq!(g.counter_count(y, PLUS), 0);
        } else {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, ts);
            if ts.len() == 2 {
                assert!(dm.divided);
                assert_eq!(
                    g.stack[0].target_distributions[0].allocations,
                    vec![(ts[0], 1), (ts[1], total - 1)]
                );
            }
            if c.id == 76293 && extra {
                g.move_object_by_effect(y, Zone::Hand).unwrap();
            }
            yes(&mut g);
            assert_eq!(
                g.counter_count(src, PLUS),
                match ts.len() {
                    0 => 0,
                    1 => total,
                    _ => 1,
                }
            );
            if g.battlefield.contains(&y) {
                assert_eq!(
                    g.counter_count(y, PLUS),
                    if ts.len() == 2 { total - 1 } else { 0 }
                );
            }
        }
        let _ = end_duration(&mut g, src);
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            let next = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&next));
            assert_eq!(g.counter_count(next, PLUS), 0);
        }
    }
}
fn aura(c: &Case) {
    for legal in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, FIELD);
        let x = piece(&mut g, &body().build(), B, false);
        let a = attach(&mut g, x, if c.id == 75973 { A } else { B }, true);
        let key = g.object(a).unwrap().stable_id;
        let targets = if c.id == 75973 {
            vec![]
        } else {
            vec![Target::Object(a)]
        };
        g.push_to_stack(printed(&g, src, true, false, targets));
        yes(&mut g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            EX
        );
        g.move_object_by_effect(x, Zone::Hand).unwrap();
        let host = legal.then(|| piece(&mut g, &body().shroud().build(), B, false));
        leave(&mut g, src);
        let new = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(new).unwrap().zone, if legal { FIELD } else { EX });
        assert_eq!(
            g.object(new).unwrap().attached_to,
            host.map(AttachmentTarget::Object)
        );
    }
}
fn coffin(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, FIELD);
    g.tap(src);
    let land = matches!(c.id, 65493 | 65496);
    let d = if land {
        body().card_types(vec![CardType::Land]).build()
    } else {
        body().build()
    };
    let token = c.id == 65494;
    let x = piece(&mut g, &d, B, token);
    g.remove_summoning_sickness(x);
    if land {
        change(
            &mut g,
            x,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
    }
    let key = g.object(x).unwrap().stable_id;
    let a = attach(&mut g, x, A, true);
    let ak = g.object(a).unwrap().stable_id;
    g.add_counters(x, PLUS, 2);
    g.push_to_stack(printed(&g, src, false, false, vec![Target::Object(x)]));
    if c.id == 65492 {
        g.move_object_by_effect(src, GY).unwrap();
    }
    yes(&mut g);
    let pending = queue(&mut g);
    assert!(pending.entries.is_empty());
    assert!(!g.battlefield.contains(&x));
    assert_eq!(
        g.object(g.find_object_by_stable_id(ak).unwrap())
            .unwrap()
            .zone,
        EX
    );
    if c.id == 65492 {
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            EX
        );
        assert!(g.stack.is_empty());
    } else {
        g.move_object_by_effect(src, GY).unwrap();
        let q = queue(&mut g);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, q);
        yes(&mut g);
        let a = g.find_object_by_stable_id(ak).unwrap();
        if land || token {
            assert_eq!(g.object(a).unwrap().zone, EX);
        }
        if token {
            assert!(g.find_object_by_stable_id(key).is_none());
        } else {
            let next = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&next));
            assert_eq!(g.current_controller(next), Some(B));
            assert!(g.is_tapped(next));
            assert_eq!(g.counter_count(next, PLUS), 2);
            if c.id == 65491 {
                assert!(
                    g.turn_store
                        .turn_history
                        .event_records
                        .iter()
                        .filter_map(|r| r
                            .event
                            .downcast::<ironsmith::events::EnterBattlefieldEvent>())
                        .any(|e| e.object == next && e.enters_tapped)
                );
            }
            if !land {
                assert!(g.is_summoning_sick(next));
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(next))
                );
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "haven" => haven(c),
        "yannik" => yannik(c),
        "coffin" => coffin(c),
        "aura" => aura(c),
        "linked" if matches!(c.id, 2319 | 22366) => choice_limits(c),
        "linked" => linked(c),
        "duration" => duration(c),
        _ => unreachable!(),
    }
}
