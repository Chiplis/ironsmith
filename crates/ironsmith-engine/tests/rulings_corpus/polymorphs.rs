//! Stop conditions, entry order, and library outcomes for reveal-until effects.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, ManaCost, PlayerFilter, StackEntry, StaticAbility, Step,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TextInputContext,
    },
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::{Trigger, TriggerEvent},
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}
// Start after costs are paid and choices are announced. Keep target
// assignments, including spells with two different kinds of targets.
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone()).with_ability_index(i);
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    place(g, &d, A, Zone::Battlefield)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn shuffled(g: &mut GameState, x: ObjectId, n: usize) {
    assert_eq!(hits(&pending(g), x), n, "shuffle count");
}
fn revealed(g: &GameState) -> Vec<ObjectId> {
    g.turn_store
        .turn_history
        .event_records
        .iter()
        .filter_map(|r| r.event.downcast::<ironsmith::events::CardRevealedEvent>())
        .map(|e| e.card)
        .collect()
}

fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn names(g: &GameState, n: &str) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().name == n)
        .collect()
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let ev = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(g, &ev));
    stack(g, q);
}
fn morph(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let art = n == "Shape Anew";
    let w = watch(&mut g, B);
    let d = if art {
        piece(&[Artifact])
    } else {
        piece(&[Creature])
    };
    let x = add(&mut g, B, &d);
    let sid = g.object(x).unwrap().stable_id;
    if c.id == 49606 {
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::indestructible()),
        );
    }
    if matches!(c.id, 58186 | 53761) {
        add(&mut g, B, &real("Tajuru Preserver"));
        g.refresh_continuous_state().unwrap();
    }
    let hit = matches!(c.id, 49603 | 49606 | 58184 | 58186 | 53761);
    let below = top(&mut g, B, &piece(&[Land]));
    let y = if hit {
        Some(top(&mut g, B, &real("Ornithopter")))
    } else {
        None
    };
    if c.id != 58184 {
        top(&mut g, B, &piece(&[Sorcery]));
    }
    cast(&mut g, &c.def, A, vec![Target::Object(x)]);
    resolve(&mut g);
    let retained = matches!(c.id, 49606 | 58186 | 53761);
    let dest = if retained {
        Zone::Battlefield
    } else if art || n == "Polymorph" {
        Zone::Graveyard
    } else {
        Zone::Exile
    };
    let now = g.find_object_by_stable_id(sid).unwrap();
    assert_eq!(g.object(now).unwrap().zone, dest);
    let skip = c.id == 53761;
    assert_eq!(names(&g, "Ornithopter").len(), usize::from(hit && !skip));
    assert_eq!(
        g.player(B).unwrap().library.len(),
        if skip {
            3
        } else if c.id == 58184 {
            1
        } else {
            2
        }
    );
    if !skip {
        assert_eq!(revealed(&g).len(), if hit && c.id == 58184 { 1 } else { 2 });
        assert_eq!(revealed(&g).contains(&below), !hit);
        if let Some(y) = y {
            assert!(revealed(&g).contains(&y));
        }
    } else {
        assert!(revealed(&g).is_empty());
    }
    shuffled(&mut g, w, usize::from(!skip));
}
fn scramble(c: &Case) {
    let mut g = game();
    let re = c.name == "Reweave";
    let w = watch(&mut g, A);
    let mut d = piece(&[Creature]);
    if c.id == 52398 {
        d = piece(&[Artifact, Creature]);
    }
    if c.id == 53762 {
        d = piece(&[Kindred, Enchantment]);
    }
    let x = if c.id == 52394 {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        add(&mut g, A, &d)
    };
    if matches!(c.id, 52396 | 53760) {
        change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
    }
    let hit = if c.id == 53762 {
        piece(&[Enchantment])
    } else {
        piece(&[Artifact])
    };
    top(&mut g, A, &hit);
    let miss = top(&mut g, A, &piece(&[Kindred, Instant]));
    let miss_stable = g.object(miss).unwrap().stable_id;
    cast(&mut g, &c.def, A, vec![Target::Object(x)]);
    resolve(&mut g);
    assert!(!g.battlefield.contains(&x));
    assert_eq!(names(&g, "Witness").len(), usize::from(c.id != 52394));
    assert!(
        g.player(A)
            .unwrap()
            .library
            .contains(&g.find_object_by_stable_id(miss_stable).unwrap())
    );
    assert_eq!(revealed(&g).len(), 2);
    shuffled(&mut g, w, usize::from(re));
}
fn divergent(c: &Case) {
    let mut g = game();
    let p = if c.id == 17537 { A } else { B };
    let x = unit(&mut g, A);
    let y = unit(&mut g, p);
    let wa = watch(&mut g, A);
    let wb = watch(&mut g, B);
    let duo = c.id == 17534;
    let first = if duo { "Aether Adept" } else { "Soul Warden" };
    // Announce the nonactive player's target first. APNAP still governs replacement order.
    let a = top(&mut g, A, &real(first));
    let b = if c.id == 17538 {
        top(&mut g, p, &piece(&[Land]))
    } else {
        top(&mut g, p, &real(first))
    };
    let b_stable = g.object(b).unwrap().stable_id;
    if p == A {
        top(&mut g, A, &real(first));
    }
    let ts = vec![Target::Object(y), Target::Object(x)];
    if c.id == 17541 {
        remove(&mut g, y);
        let src = place(&mut g, &c.def, A, Zone::Stack);
        let req = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(src), None);
        assert!(build_target_assignments(&req, &[Target::Object(x)], 0).is_err());
        g.move_object_by_effect(src, Zone::Hand).unwrap();
        // A fresh object is needed so both targets are legal at announcement.
        let y2 = unit(&mut g, B);
        cast(
            &mut g,
            &c.def,
            A,
            vec![Target::Object(y2), Target::Object(x)],
        );
        remove(&mut g, y2);
    } else {
        cast(&mut g, &c.def, A, ts);
    }
    resolve(&mut g);
    assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
    let both = !matches!(c.id, 17538 | 17541);
    let entered = names(&g, first);
    assert_eq!(entered.len(), if both { 2 } else { 1 });
    let mut q = pending(&mut g);
    assert_eq!(hits(&q, wa), if p == A { 2 } else { 1 });
    assert_eq!(hits(&q, wb), usize::from(p != A && c.id != 17541));
    if c.id == 17539 {
        assert_eq!(revealed(&g), vec![a, b]);
    }
    if c.id == 17538 {
        assert!(
            revealed(&g).contains(&b)
                && g.player(B)
                    .unwrap()
                    .library
                    .contains(&g.find_object_by_stable_id(b_stable).unwrap())
        );
    }
    if c.id == 17541 {
        assert!(g.player(B).unwrap().library.contains(&b));
    }
    if c.id == 17540 {
        for &x in &entered {
            assert_eq!(hits(&q, x), usize::from(g.current_controller(x) == Some(A)));
        }
    }
    if duo {
        assert!(g.stack.is_empty());
        q.entries.retain(|e| entered.contains(&e.source));
        assert_eq!(q.entries.len(), 2);
        struct Other;
        impl DecisionMaker for Other {
            fn decide_targets(
                &mut self,
                g: &GameState,
                c: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                let x = names(g, "Aether Adept")
                    .into_iter()
                    .find(|&x| g.current_controller(x) != Some(c.player))
                    .unwrap();
                let t = Target::Object(x);
                assert!(c.requirements[0].legal_targets.contains(&t));
                vec![t]
            }
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Other).unwrap();
        assert_eq!(g.stack.len(), 2);
        for e in g.stack.iter() {
            assert_eq!(e.targets.len(), 1);
            assert_ne!(e.targets[0], Target::Object(e.object_id));
        }
    }
}

fn mass(c: &Case) {
    let mut g = game();
    let w = watch(&mut g, A);
    let x = unit(&mut g, A);
    let y = if c.id == 64900 {
        g.create_token_object_from_definition(&piece(&[Creature]), A, Zone::Battlefield)
    } else {
        unit(&mut g, A)
    };
    let sparse = matches!(c.id, 41165 | 64901);
    let guest = add(&mut g, B, &real("Soul Warden"));
    top(&mut g, A, &piece(&[Land]));
    top(&mut g, A, &real("Soul Warden"));
    if !sparse {
        top(&mut g, A, &real("Soul Warden"));
    }
    cast(&mut g, &c.def, A, vec![]);
    resolve(&mut g);
    assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
    assert_eq!(g.exile.len(), 2);
    if c.name == "Synthetic Destiny" {
        assert_eq!(names(&g, "Soul Warden"), vec![guest]);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        step(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
    }
    // The token ceases to exist before the delayed trigger resolves.
    assert_eq!(g.exile.len(), if c.id == 64900 { 1 } else { 2 });
    assert_eq!(g.player(A).unwrap().library.len(), 1);
    let all = names(&g, "Soul Warden");
    assert_eq!(all.len(), if sparse { 2 } else { 3 });
    if sparse {
        assert_eq!(revealed(&g).len(), 2);
    }
    assert!(g.stack.is_empty());
    let q = pending(&mut g);
    assert_eq!(hits(&q, w), 1);
    if matches!(c.id, 41163 | 41164 | 64905) {
        for x in all {
            assert_eq!(hits(&q, x), if x == guest { 2 } else { 1 });
        }
        if c.id == 41164 {
            stack(&mut g, q);
            assert_eq!(g.stack.last().unwrap().controller, B);
        }
    }
}
fn collision(c: &Case) {
    let mut g = game();
    let wa = watch(&mut g, A);
    let wb = watch(&mut g, B);
    for p in [A, B] {
        for _ in 0..2 {
            add(&mut g, p, &real("Soul Warden"));
        }
    }
    cast(&mut g, &c.def, A, vec![]);
    resolve(&mut g);
    let all = names(&g, "Soul Warden");
    assert_eq!(all.len(), 2);
    for p in [A, B] {
        assert_eq!(
            all.iter()
                .filter(|&&x| g.current_controller(x) == Some(p))
                .count(),
            1
        );
        assert_eq!(g.player(p).unwrap().library.len(), 1);
    }
    if c.id == 12333 {
        assert!(g.stack.is_empty());
        let q = pending(&mut g);
        for x in [wa, wb, all[0], all[1]] {
            assert_eq!(hits(&q, x), 1);
        }
        stack(&mut g, q);
        assert_eq!(g.stack.last().unwrap().controller, B);
    }
}
fn madcap(c: &Case) {
    let mut g = game();
    let w = watch(&mut g, A);
    let miss = c.id == 40140;
    if !miss {
        top(&mut g, A, &real("Ichor Wellspring"));
    }
    for _ in 0..3 {
        top(&mut g, A, &piece(&[Creature]));
    }
    cast(&mut g, &c.def, A, vec![]);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, if miss { 17 } else { 16 });
    assert_eq!(g.player(A).unwrap().library.len(), 3);
    assert!(g.stack.is_empty() && g.player(A).unwrap().hand.is_empty());
    let q = pending(&mut g);
    assert_eq!(hits(&q, w), 0);
    if !miss {
        let x = names(&g, "Ichor Wellspring")[0];
        assert_eq!(hits(&q, x), 1);
        stack(&mut g, q);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.0 && c.description == "Choose what to copy as this permanent enters" {
            let donor = c.options.iter().find(|item| item.legal && item.object_id.is_some())
                .expect("a copy source must be available");
            return vec![donor.index];
        }
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn choose(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn shift(c: &Case) {
    let mut g = game();
    let w = watch(&mut g, B);
    let protected = c.id == 61418;
    let mut d = real("Opt");
    if protected {
        d.abilities.push(
            Ability::static_ability(StaticAbility::uncounterable()).in_zones(vec![Zone::Stack]),
        );
    }
    let id = cast(&mut g, &d, B, vec![]);
    if c.id != 61419 {
        top(&mut g, B, &real("Consider"));
    }
    top(&mut g, B, &piece(&[Land]));
    cast(&mut g, &c.def, A, vec![Target::Object(id)]);
    choose(&mut g, protected);
    assert_eq!(g.stack.iter().any(|e| e.object_id == id), protected);
    assert_eq!(g.stack.len(), if protected { 2 } else { 0 });
    assert_eq!(
        g.player(B).unwrap().library.len(),
        if c.id == 61417 { 2 } else { 1 }
    );
    assert_eq!(revealed(&g).len(), if c.id == 61419 { 1 } else { 2 });
    shuffled(&mut g, w, 1);
}
fn shadow(c: &Case) {
    for aura in [false, true] {
        let mut g = game();
        let x = unit(&mut g, A);
        let s = add(&mut g, A, &c.def);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        if c.id == 58531 {
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
        }
        let n = if c.id == 58529 {
            "Silver Knight"
        } else {
            "Ornithopter"
        };
        if c.id != 58532 {
            top(&mut g, A, &real(n));
        }
        top(&mut g, A, &piece(&[Land]));
        step(&mut g, false);
        assert_eq!(g.stack.len(), 1);
        if c.id == 58530 {
            remove(&mut g, if aura { s } else { x });
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&s));
        }
        resolve(&mut g);
        assert_eq!(g.battlefield.contains(&x), c.id == 58531);
        let new = names(&g, n);
        assert_eq!(new.len(), usize::from(c.id != 58532));
        if c.id == 58531 {
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(new[0]))
            );
        }
        if c.id == 58532 {
            assert_eq!(revealed(&g).len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        if c.id != 58531 && !(c.id == 58530 && aura) {
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .iter()
                    .any(|&i| g.object(i).unwrap().name == c.name)
            );
        }
        if c.id != 58530 {
            break;
        }
    }
}

fn spawn(c: &Case) {
    let mut g = game();
    match c.id {
        50138 => {
            for paid in [1, 0] {
                let x = cast(&mut g, &c.def, A, vec![]);
                let o = g.object_mut(x).unwrap();
                o.caster_mana_spent_to_cast = Some(paid);
                o.mana_spent_to_cast.blue = paid as _;
                let ev = TriggerEvent::new_with_provenance(
                    SpellCastEvent::new(x, A, Zone::Hand),
                    Default::default(),
                );
                g.turn_store.turn_history.record_event(&ev, None, None);
                resolve(&mut g);
                assert_eq!(names(&g, &c.name).len(), 1);
                assert_eq!(g.exile.len(), usize::from(paid == 0));
            }
        }
        50141 => {
            let x = add(&mut g, A, &c.def);
            g.push_to_stack(StackEntry::ability(
                x,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
            ));
            resolve(&mut g);
            assert_eq!(names(&g, &c.name), vec![x]);
            assert_eq!(g.exile.len(), 1);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.exile.is_empty());
        }
        50147 => {
            let x = add(&mut g, A, &c.def);
            for n in ["Grizzly Bears", "Llanowar Elves"] {
                top(&mut g, A, &real(n));
            }
            remove(&mut g, x);
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, q);
            struct Both;
            impl DecisionMaker for Both {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    c.candidates
                        .iter()
                        .filter(|i| i.legal)
                        .map(|i| i.id)
                        .take(c.max.unwrap_or(2))
                        .collect()
                }
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    c.options
                        .iter()
                        .filter(|i| i.legal)
                        .map(|i| i.index)
                        .take(c.max.min(2))
                        .collect()
                }
            }
            resolve_stack_entry_with(&mut g, &mut Both)
                .unwrap()
                .expect_complete();
            assert_eq!(g.stack.len(), 2);
            let low = g.object(g.stack[0].object_id).unwrap().name.clone();
            let high = g.object(g.stack[1].object_id).unwrap().name.clone();
            assert_ne!(low, high);
            resolve(&mut g);
            assert_eq!(names(&g, &high).len(), 1);
            assert!(names(&g, &low).is_empty());
            resolve(&mut g);
            assert_eq!(names(&g, &low).len(), 1);
        }
        _ => {
            if c.id == 50143 {
                add(&mut g, A, &real("Humility"));
            }
            let d = if c.id == 50142 {
                add(&mut g, A, &c.def);
                real("Clone")
            } else {
                c.def.clone()
            };
            g.refresh_continuous_state().unwrap();
            let x = place(&mut g, &d, A, Zone::Hand);
            let s = g.object(x).unwrap().stable_id;
            let etb = g
                .move_object_with_etb_processing_with_dm(x, Zone::Battlefield, &mut Choose(true))
                .unwrap();
            assert!(!etb.pending && etb.programs.is_empty());
            let z = if c.id == 50143 {
                Zone::Battlefield
            } else {
                Zone::Exile
            };
            let new = g.find_object_by_stable_id(s).unwrap();
            assert_eq!(g.object(new).unwrap().zone, z);
            assert!(pending(&mut g).entries.is_empty(), "never entered and left");
        }
    }
}
fn empty(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let p = if matches!(c.id, 13031 | 16775 | 42228 | 65720) {
        B
    } else {
        A
    };
    let w = watch(&mut g, p);
    let mut x = None;
    let lands = matches!(
        c.id,
        4142 | 21793 | 21249 | 27672 | 35723 | 21328 | 65720 | 69647
    );
    for _ in 0..3 {
        top(&mut g, p, &piece(if lands { &[Land] } else { &[Instant] }));
    }
    if c.id == 42228 {
        top(&mut g, p, &piece(&[Land]));
    }
    if c.id == 34974 {
        top(&mut g, p, &real("Isamaru, Hound of Konda"));
    }
    if c.id == 4881 {
        top(&mut g, p, &real("Ornithopter"));
    }
    let size = g.player(p).unwrap().library.len();
    match n {
        "Mind Grind" => {
            let id = place(&mut g, &c.def, A, Zone::Stack);
            g.object_mut(id).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(id, A).with_x(2));
        }
        "Destroy the Evidence" => {
            let y = add(&mut g, B, &piece(&[Land]));
            cast(&mut g, &c.def, A, vec![Target::Object(y)]);
        }
        "Telemin Performance" | "Kaboom!" | "Erratic Explosion" => {
            cast(&mut g, &c.def, A, vec![Target::Player(B)]);
        }
        "Treasure Keeper" => {
            let src = add(&mut g, A, &c.def);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q);
        }
        _ => {
            let d = if c.id == 21328 {
                c.faces
                    .iter()
                    .find(|d| d.card.name == "The Prismatic Bridge")
                    .unwrap()
            } else {
                &c.def
            };
            let id = add(&mut g, A, d);
            x = Some(id);
            let act = matches!(c.id, 30719 | 34974 | 4880 | 4881 | 21793 | 27672);
            ability(&mut g, id, act, 0, vec![]);
        }
    }
    let before = x.and_then(|id| g.current_power(id));
    resolve(&mut g);
    let mill = matches!(c.id, 13031 | 16775 | 42228 | 65720 | 30719);
    assert_eq!(
        g.player(p).unwrap().library.len(),
        if mill { 0 } else { size }
    );
    if mill {
        assert_eq!(
            g.player(p).unwrap().graveyard.len(),
            size + usize::from(c.id == 16775)
        );
    }
    assert_eq!(g.player(B).unwrap().life, 20);
    assert!(g.player(p).unwrap().hand.is_empty());
    assert_eq!(revealed(&g).len(), size, "reveal through the last card");
    shuffled(&mut g, w, 0);
    if c.id == 27672 {
        assert_eq!(g.current_power(x.unwrap()), before);
    }
}
fn amplify(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    if c.id != 2046 {
        top(&mut g, A, &piece(&[Creature]));
    }
    top(&mut g, A, &piece(&[Land]));
    if c.id == 2045 {
        g.add_counters(x, CounterType::PlusOnePlusOne, 1);
    }
    step(&mut g, false);
    if c.id == 2044 {
        assert_eq!(g.current_power(x), Some(1));
    }
    resolve(&mut g);
    let (p, t) = match c.id {
        2046 => (0, 0),
        2045 => (3, 9),
        _ => (2, 8),
    };
    assert_eq!(g.current_power(x), Some(p));
    assert_eq!(g.current_toughness(x), Some(t));
    if c.id == 2046 {
        assert_eq!(revealed(&g).len(), 1);
        assert_eq!(g.player(A).unwrap().library.len(), 1);
    }
}

fn named(c: &Case) {
    struct Name(usize);
    impl DecisionMaker for Name {
        fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
            assert_eq!(c.player, A);
            assert!(c.allows_card_name(g, "Forest"));
            self.0 += 1;
            "Forest".into()
        }
    }
    for found in [false, true] {
        let mut g = game();
        let tunnel = c.id == 70082;
        let p = if tunnel { B } else { A };
        let w = watch(&mut g, p);
        place(&mut g, &real("Forest"), B, Zone::Hand);
        let consult = c.name == "Demonic Consultation" || c.id == 17643;
        let below = top(&mut g, p, &real("Mountain"));
        if found {
            top(&mut g, p, &real("Forest"));
        }
        top(&mut g, p, &real("Island"));
        if consult {
            for i in 0..6 {
                top(&mut g, p, &real(if i == 0 { "Forest" } else { "Swamp" }));
            }
        }
        let mut names = Name(0);
        if c.id == 17643 {
            let x = add(&mut g, A, &c.def);
            ability(&mut g, x, true, 0, vec![]);
        } else {
            let id = cast(
                &mut g,
                &c.def,
                A,
                if tunnel {
                    vec![Target::Player(B)]
                } else {
                    vec![]
                },
            );
            if c.id == 16475 {
                assert!(
                    requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None)
                        .is_empty()
                );
            }
        }
        resolve_stack_entry_with(&mut g, &mut names)
            .unwrap()
            .expect_complete();
        assert_eq!(names.0, 1);
        if tunnel {
            assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(found));
            assert_eq!(g.player(B).unwrap().library.len(), 2);
            if found {
                let y = *g.player(B).unwrap().library.last().unwrap();
                assert_eq!(g.object(y).unwrap().name, "Forest");
            }
            shuffled(&mut g, w, usize::from(!found));
        } else {
            assert_eq!(g.player(A).unwrap().library.contains(&below), found);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(found));
            assert_eq!(
                g.exile.len(),
                if consult { 6 } else { 0 } + if found { 1 } else { 2 }
            );
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            if c.id == 61967 {
                assert_eq!(g.player(A).unwrap().life, if found { 19 } else { 18 });
            }
            if c.id == 16477 && !found {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.player(A).unwrap().has_lost);
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(1)]));
                resolve(&mut g);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.player(A).unwrap().has_lost);
            }
        }
    }
}
fn keeper(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        top(&mut g, A, &real("Ornithopter"));
        top(&mut g, A, &real("Forest"));
        let sid = g.object(x).unwrap().stable_id;
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if gone {
            let now = g.find_object_by_stable_id(sid).unwrap();
            g.move_object_by_effect(now, Zone::Hand).unwrap();
        }
        choose(&mut g, true);
        assert_eq!(revealed(&g).len(), if gone { 0 } else { 2 });
        assert_eq!(names(&g, "Ornithopter").len(), usize::from(!gone));
        assert_eq!(g.exile.len(), usize::from(!gone));
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "morph" => morph(c),
        "scramble" => scramble(c),
        "divergent" => divergent(c),
        "mass" => mass(c),
        "collision" => collision(c),
        "madcap" => madcap(c),
        "shift" => shift(c),
        "shadow" => shadow(c),
        "spawn" => spawn(c),
        "empty" => empty(c),
        "amplify" => amplify(c),
        "named" => named(c),
        "keeper" => keeper(c),
        _ => unreachable!(),
    }
}
