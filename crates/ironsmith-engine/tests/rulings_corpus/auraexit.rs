//! Attachment destinations, disappearing Auras and abilities that outlive their sources.
use super::myriad::act;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CastingMethod, ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::validate_stack_entry_targets,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::{
        AttachmentTarget::{Object, Player},
        ObjectKind,
    },
    resolution::ResolutionProgram as Program,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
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
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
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
fn control(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p), "controller of {x:?}");
}
fn take(g: &mut GameState, p: PlayerId, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        p,
        vec![Effect::gain_control_with_duration(
            ChooseSpec::SpecificObject(x),
            Until::Forever,
        )],
    ));
    resolve(g);
    control(g, x, p);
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

fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect()
}
fn use_one(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
fn fire(g: &mut GameState, id: ObjectId, active: bool, i: usize, target: Option<ObjectId>) {
    ability(
        g,
        id,
        active,
        i,
        target.into_iter().map(Target::Object).collect(),
    );
    choose(g, true);
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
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

fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn drain(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    finish(g);
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn enchant_spell(g: &mut GameState, d: &CardDefinition, target: Target, bestow: bool) -> ObjectId {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(spell, A);
    if bestow {
        g.object_mut(spell).unwrap().apply_bestow_cast_overlay();
        e = e.with_casting_method(CastingMethod::Alternative(0));
    }
    g.object_mut(spell).unwrap().ensure_aura_cast_spell_effect();
    let p = g
        .object(spell)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    aim(g, e, &p, vec![target]);
    spell
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::apply_state_based_actions(g).unwrap() {
            return;
        }
    }
    panic!("state-based actions failed to settle")
}
fn attach(g: &mut GameState, id: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(id, Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn on(g: &GameState, id: ObjectId, x: Option<ObjectId>) {
    assert!(g.battlefield.contains(&id));
    assert_eq!(g.object(id).unwrap().attached_to, x.map(Object));
    if let Some(i) = x {
        assert!(g.object(i).unwrap().attachments.contains(&id));
    }
}
fn mana(g: &GameState, x: ObjectId) -> Vec<usize> {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            matches!(&a.kind,AbilityKind::Activated(t) if t.is_mana_ability()).then_some(i)
        })
        .collect()
}
fn float(g: &mut GameState, x: ObjectId, n: u32) {
    let i = mana(g, x)[0];
    ironsmith::special_actions::perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
    assert!(g.is_tapped(x));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
}

fn aura(g: &mut GameState, d: &CardDefinition, x: ObjectId) -> ObjectId {
    let id = enchant_spell(g, d, Target::Object(x), false);
    let k = g.object(id).unwrap().stable_id;
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    on(g, y, Some(x));
    y
}
fn wear(g: &mut GameState, n: &str, p: PlayerId, x: ObjectId) -> ObjectId {
    let y = add(g, p, &real(n));
    attach(g, y, x);
    y
}
fn grant(g: &mut GameState, x: ObjectId, a: StaticAbility) {
    change(g, x, Modification::AddAbility(a));
}
fn apply(g: &mut GameState, x: ObjectId, e: Effect) {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    resolve(g);
}
fn poison(g: &GameState, p: PlayerId) -> u32 {
    g.player(p).unwrap().poison_counters as u32
}
fn tap(c: &Case) {
    let mut g = game();
    let relic = c.name == "Relic Putrescence";
    let mana_cost = matches!(c.id, 8674 | 14298 | 53006);
    let activation = matches!(c.id, 8675 | 14299 | 53007);
    let old = matches!(c.id, 8673 | 14297 | 53008);
    let d = if mana_cost {
        real("Palladium Myr")
    } else if activation {
        real("Steel Overseer")
    } else {
        piece(&[Creature, Artifact])
    };
    let x = add(&mut g, A, &d);
    g.remove_summoning_sickness(x);
    if old {
        g.tap(x);
    }
    let src = aura(&mut g, &c.def, x);
    assert_eq!(hits(&pending(&mut g), src), 0);
    if old {
        g.untap(x);
    }
    if mana_cost {
        float(&mut g, x, 2);
    } else if activation {
        use_one(&mut g, x);
        assert!(g.stack.iter().any(|e| e.object_id == x));
    } else {
        apply(&mut g, x, Effect::tap(ChooseSpec::SpecificObject(x)));
    }
    assert!(g.is_tapped(x));
    let q = pending(&mut g);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), if activation { 2 } else { 1 });
    assert_eq!(g.stack.last().unwrap().object_id, src);
    if matches!(c.id, 8676 | 14300 | 53009) {
        let mut h = g.clone();
        let alt = add(&mut h, A, &piece(&[Creature, Artifact]));
        attach(&mut h, src, alt);
        if relic {
            take(&mut h, B, x);
            remove(&mut h, x);
        }
        resolve(&mut h);
        assert!(h.battlefield.contains(&alt));
        if relic {
            assert_eq!(poison(&h, B), 1);
        } else {
            assert!(!h.battlefield.contains(&x));
        }
        remove(&mut g, src);
        if relic {
            take(&mut g, B, x);
        }
    }
    resolve(&mut g);
    if relic {
        assert_eq!(poison(&g, if c.id == 53009 { B } else { A }), 1);
        assert!(g.battlefield.contains(&x));
    } else {
        assert!(!g.battlefield.contains(&x));
    }
    if activation {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, x);
        resolve(&mut g);
    }
}
fn move_aura(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let who = if matches!(c.id, 4284 | 4285 | 25385..=25387) {
        B
    } else {
        A
    };
    let holder = if matches!(c.id,25385..=25387|27070..=27072) {
        B
    } else {
        A
    };
    let x = unit(&mut g, holder);
    let y = if c.id == 4284 { x } else { unit(&mut g, B) };
    let a = if c.id == 27072 {
        None
    } else {
        Some(wear(
            &mut g,
            if matches!(c.id, 4275 | 4277) {
                "Cartouche of Solidarity"
            } else {
                "Pacifism"
            },
            who,
            x,
        ))
    };
    if n == "Glamer Spinners" {
        let source = add(&mut g, A, &c.def);
        let b = if a.is_some() {
            Some(wear(&mut g, "Curiosity", B, x))
        } else {
            None
        };
        ability(&mut g, source, false, 0, vec![Target::Object(x)]);
        assert_eq!(g.stack[0].targets.len(), 1);
        grant(&mut g, y, StaticAbility::shroud());
        if c.id == 27071 {
            let mut h = g.clone();
            remove(&mut h, y);
            resolve(&mut h);
            on(&h, a.unwrap(), Some(x));
            on(&h, b.unwrap(), Some(x));
        }
        choose(&mut g, true);
        if let Some(a) = a {
            on(&g, a, Some(y));
            on(&g, b.unwrap(), Some(y));
        } else {
            assert!(
                g.object(x).unwrap().attachments.is_empty()
                    && g.object(y).unwrap().attachments.is_empty()
            );
        }
    } else {
        let a = a.unwrap();
        match n {
            "Aura Finesse" => {
                top(&mut g, A, &real("Forest"));
                let target = if c.id == 4276 { x } else { y };
                cast(
                    &mut g,
                    &c.def,
                    A,
                    vec![Target::Object(a), Target::Object(target)],
                );
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                on(&g, a, Some(if c.id == 4278 { y } else { x }));
                control(&g, a, A);
            }
            "Fumble" => {
                let gear = wear(&mut g, "Leonin Scimitar", B, x);
                if c.id == 25385 {
                    grant(&mut g, y, StaticAbility::hexproof());
                }
                if c.id == 25387 {
                    grant(
                        &mut g,
                        y,
                        StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(
                            Artifact,
                        )),
                    );
                }
                cast(&mut g, &c.def, A, vec![Target::Object(x)]);
                choose(&mut g, true);
                assert!(!g.battlefield.contains(&x));
                for id in [a, gear] {
                    control(&g, id, A);
                    on(&g, id, if c.id == 25387 { None } else { Some(y) });
                }
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&a), c.id != 25387);
            }
            _ => {
                if c.id == 20647 {
                    for t in [x, y] {
                        grant(&mut g, t, StaticAbility::shroud());
                    }
                }
                cast(&mut g, &c.def, A, vec![Target::Object(a)]);
                assert_eq!(g.stack[0].targets.len(), 1);
                choose(&mut g, true);
                on(&g, a, Some(y));
                if n == "Aura Graft" {
                    control(&g, a, A);
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    control(&g, a, A);
                }
            }
        }
    }
}
fn control_aura(c: &Case) {
    let mut g = three();
    if c.name == "Rootwater Matriarch" {
        let src = add(&mut g, A, &c.def);
        let x = unit(&mut g, B);
        let aura = if c.id == 54858 {
            None
        } else {
            Some(wear(&mut g, "Pacifism", B, x))
        };
        g.tap(src);
        fire(&mut g, src, true, 0, Some(x));
        control(&g, x, if aura.is_some() { A } else { B });
        if c.id == 54860 {
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(!g.is_tapped(src));
            control(&g, x, A);
        }
        if let Some(a) = aura {
            let b = wear(&mut g, "Curiosity", A, x);
            remove(&mut g, src);
            remove(&mut g, a);
            control(&g, x, A);
            remove(&mut g, b);
            control(&g, x, B);
        }
    } else if c.name == "Fealty to the Realm" {
        let x = unit(&mut g, C);
        let src = add(&mut g, if c.id == 23048 { B } else { A }, &c.def);
        attach(&mut g, src, x);
        control(&g, x, C);
        g.set_monarch(Some(B)).unwrap();
        g.refresh_continuous_state().unwrap();
        control(&g, x, B);
        if c.id == 23052 {
            let steal = wear(&mut g, "Control Magic", A, x);
            control(&g, x, A);
            g.set_monarch(Some(C)).unwrap();
            g.refresh_continuous_state().unwrap();
            control(&g, x, A);
            remove(&mut g, steal);
            control(&g, x, C);
        }
        if matches!(c.id, 23047 | 23048) {
            assert!(g.leave_game(B).unwrap());
            sba(&mut g);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.monarch(), Some(A));
            control(&g, x, if c.id == 23048 { C } else { A });
        }
    } else {
        let x = unit(&mut g, B);
        let id = enchant_spell(&mut g, &c.def, Target::Player(B), false);
        let k = g.object(id).unwrap().stable_id;
        resolve(&mut g);
        let a = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(g.object(a).unwrap().attached_to, Some(Player(B)));
        if c.id == 50686 {
            apply(&mut g, a, Effect::attach_to(ChooseSpec::SpecificObject(x)));
        }
        if c.id == 50690 {
            assert!(g.player_skips_draw_step(A));
            assert!(!g.player_skips_draw_step(B));
        }
        if c.id == 50688 {
            take(&mut g, B, a);
        }
        if c.id == 50689 {
            assert!(g.leave_game(B).unwrap());
        }
        sba(&mut g);
        if matches!(c.id, 50688 | 50689) {
            assert!(!g.battlefield.contains(&a));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        } else {
            assert_eq!(g.object(a).unwrap().attached_to, Some(Player(B)));
        }
    }
}

fn roles(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.current_has_subtype(x, Subtype::Role))
        .collect()
}
fn protected(g: &mut GameState, x: ObjectId) {
    grant(
        g,
        x,
        StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(Enchantment)),
    );
}
fn role(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let foe = unit(&mut g, B);
    if c.name == "Ellivere of the Wild Court" {
        let e = add(&mut g, A, &c.def);
        if c.id == 20002 {
            protected(&mut g, x);
        }
        fire(&mut g, e, false, 0, Some(x));
        if c.id == 20002 {
            assert!(roles(&g).is_empty());
            return;
        }
        let old = roles(&g)[0];
        assert_eq!(g.object(old).unwrap().kind, ObjectKind::Token);
        assert_eq!(g.current_colors(old), Some(ColorSet::COLORLESS));
        assert!(
            g.current_has_subtype(old, Subtype::Aura) && g.object_has_card_type(old, Enchantment)
        );
        on(&g, old, Some(x));
        if matches!(c.id, 19997 | 20000) {
            if c.id == 19997 {
                take(&mut g, B, old);
            }
            fire(&mut g, e, false, 0, Some(x));
            sba(&mut g);
            assert_eq!(roles(&g).len(), if c.id == 19997 { 2 } else { 1 });
            assert_eq!(g.battlefield.contains(&old), c.id == 19997);
        }
    } else if c.name == "Curse of the Werefox" {
        let mut previous = None;
        if c.id == 14806 {
            let e = add(&mut g, A, &real("Ellivere of the Wild Court"));
            fire(&mut g, e, false, 0, Some(x));
            previous = Some(roles(&g)[0]);
        }
        if c.id == 14808 {
            protected(&mut g, x);
        }
        cast(&mut g, &c.def, A, vec![Target::Object(x)]);
        resolve(&mut g);
        sba(&mut g);
        if let Some(old) = previous {
            assert_eq!(roles(&g).len(), 1);
            assert!(!g.battlefield.contains(&old));
            on(&g, roles(&g)[0], Some(x));
        } else {
            assert!(roles(&g).is_empty());
            assert!(pending(&mut g).entries.is_empty());
        }
    } else {
        let src = add(&mut g, A, &c.def);
        // Isolate Eriette from Twisted Fealty's optional second-target handling.
        // Only the opponent has a creature eligible for this Role.
        cast(&mut g, &real("Asinine Antics"), A, vec![]);
        resolve(&mut g);
        let r = roles(&g)[0];
        control(&g, r, A);
        on(&g, r, Some(foe));
        control(&g, foe, B);
        step(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, src);
        if c.id == 21192 {
            wear(&mut g, "Pacifism", A, foe);
        }
        resolve(&mut g);
        let n = if c.id == 21192 { 2 } else { 1 };
        assert_eq!(g.player(B).unwrap().life, 20 - n);
        assert_eq!(g.player(A).unwrap().life, 20 + n);
    }
}
fn optional(c: &Case) {
    for mode in 0..if matches!(c.id, 58279 | 70405) { 3 } else { 2 } {
        let mut g = game();
        let x = unit(&mut g, A);
        let y = unit(&mut g, B);
        top(&mut g, A, &real("Forest"));
        let mut ts = match c.id {
            14916 | 58279 | 70405 => vec![Target::Object(y)],
            21199 => vec![Target::Player(B)],
            _ => vec![],
        };
        if mode != 0 {
            ts.push(Target::Object(x));
        }
        match c.id {
            39253 | 50552 | 61881 | 25568 => {
                let e = add(&mut g, A, &c.def);
                ability(&mut g, e, c.id == 39253, 0, ts);
                if matches!(c.id, 39253 | 50552) {
                    die(&mut g, e);
                }
            }
            _ => {
                cast(&mut g, &c.def, A, ts);
            }
        }
        if mode == 2 {
            remove(&mut g, x);
        }
        resolve(&mut g);
        assert_eq!(
            roles(&g).len(),
            usize::from(mode == 1),
            "choice mode {mode}"
        );
        if mode == 1 {
            on(&g, roles(&g)[0], Some(x));
        }
        match c.id {
            14916 => assert_eq!(g.damage_on(y), 4),
            58279 => assert!(!g.battlefield.contains(&y)),
            70405 => control(&g, y, A),
            39253 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            _ => {}
        }
    }
}
fn curiosity(c: &Case) {
    for p in [A, B, C] {
        let mut g = three();
        let x = unit(&mut g, B);
        let a = add(&mut g, A, &c.def);
        attach(&mut g, a, x);
        top(&mut g, A, &real("Forest"));
        let walker = if c.id == 14638 && p == C {
            Some(add(&mut g, C, &real("Jace Beleren")))
        } else {
            None
        };
        let to = walker.map_or(ChooseSpec::SpecificPlayer(p), ChooseSpec::SpecificObject);
        apply(&mut g, x, Effect::deal_damage(3, to));
        let q = pending(&mut g);
        let expected = usize::from(p != A && walker.is_none());
        assert_eq!(hits(&q, a), expected);
        stack(&mut g, q);
        if expected == 1 {
            assert_eq!(g.stack[0].controller, A);
            choose(&mut g, true);
        }
        assert_eq!(g.player(A).unwrap().hand.len(), expected);
        assert!(g.player(B).unwrap().hand.is_empty());
    }
}
fn adaptation(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let y = unit(&mut g, A);
    let a = add(&mut g, A, &c.def);
    attach(&mut g, a, x);
    step(&mut g, false);
    assert_eq!(g.stack.len(), 1);
    if c.id == 24714 {
        remove(&mut g, a);
    } else {
        attach(&mut g, a, y);
    }
    resolve(&mut g);
    assert_eq!(
        g.counter_count(
            if c.id == 24714 { x } else { y },
            CounterType::PlusOnePlusOne
        ),
        1
    );
    assert_eq!(
        g.counter_count(
            if c.id == 24714 { y } else { x },
            CounterType::PlusOnePlusOne
        ),
        0
    );
}
fn moon(c: &Case) {
    let mut g = game();
    let d = real(if c.id == 32611 {
        "Jace Beleren"
    } else {
        "Isamaru, Hound of Konda"
    });
    let x = add(&mut g, A, &d);
    if c.id == 32611 {
        g.add_counters(x, CounterType::Loyalty, 3).unwrap();
    }
    grant(&mut g, x, StaticAbility::flying());
    let earlier = wear(&mut g, "Pacifism", A, x);
    let m = aura(&mut g, &c.def, x);
    assert_eq!(g.current_card_types(x).unwrap(), vec![Land]);
    assert!(g.current_has_supertype(x, Supertype::Legendary));
    assert!(!g.object_has_ability(x, &StaticAbility::flying()));
    assert_eq!(mana(&g, x).len(), 1);
    if c.id == 32611 {
        float(&mut g, x, 1);
        remove(&mut g, m);
        assert!(g.is_tapped(x));
        assert!(!options(&g, x).is_empty());
    } else {
        sba(&mut g);
        assert!(!g.battlefield.contains(&earlier));
        assert!(g.battlefield.contains(&m));
        if c.id == 32608 {
            grant(&mut g, x, StaticAbility::flying());
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
        }
    }
}
fn oil(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let s = enchant_spell(&mut g, &c.def, Target::Object(x), false);
    let k = g.object(s).unwrap().stable_id;
    if c.id == 27313 {
        remove(&mut g, x);
    }
    resolve(&mut g);
    let id = g.find_object_by_stable_id(k).unwrap();
    if c.id == 27313 {
        assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
        assert!(pending(&mut g).entries.is_empty());
    } else {
        on(&g, id, Some(x));
        let mut h = g.clone();
        remove(&mut h, x);
        sba(&mut h);
        drain(&mut h);
        assert_eq!(h.player(A).unwrap().hand.len(), 1);
        die(&mut g, id);
        drain(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}

fn dawn(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = if c.id == 15549 {
        src
    } else {
        unit(&mut g, if c.id == 15547 { B } else { A })
    };
    wear(&mut g, "Pacifism", A, x);
    if c.id != 15546 {
        place(&mut g, &real("Grizzly Bears"), A, Zone::Graveyard);
    }
    if c.id == 15548 {
        cast(&mut g, &real("Wrath of God"), A, vec![]);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&src));
    } else {
        die(&mut g, x);
    }
    sba(&mut g);
    let q = pending(&mut g);
    assert_eq!(hits(&q, src), 1);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    let hand = &g.player(A).unwrap().hand;
    assert_eq!(hand.len(), 1);
    if c.id == 15546 {
        assert_eq!(g.object(hand[0]).unwrap().name, "Witness");
    }
}
fn attached(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    if c.name.starts_with("Ajani") {
        let land = c.id == 1308;
        let x = if land {
            add(&mut g, B, &real("Forest"))
        } else {
            unit(&mut g, B)
        };
        let d = if land {
            real("Wild Growth")
        } else {
            real("Pacifism")
        };
        let spell = enchant_spell(&mut g, &d, Target::Object(x), false);
        let key = g.object(spell).unwrap().stable_id;
        assert_eq!(hits(&pending(&mut g), src), 0);
        resolve(&mut g);
        let a = g.find_object_by_stable_id(key).unwrap();
        control(&g, a, A);
        on(&g, a, Some(x));
        let q = pending(&mut g);
        assert_eq!(hits(&q, src), 1);
        stack(&mut g, q);
        if c.id == 1307 {
            remove(&mut g, a);
        }
        choose(&mut g, true);
        let cat = *g
            .battlefield
            .iter()
            .find(|&&id| id != src && g.current_has_subtype(id, Subtype::Cat))
            .unwrap();
        control(&g, cat, A);
        if c.id == 1307 {
            assert!(g.object(cat).unwrap().attachments.is_empty());
        } else {
            on(&g, a, Some(if land { x } else { cat }));
        }
    } else {
        let x = if c.id == 59420 {
            add(&mut g, A, &piece(&[Artifact]))
        } else {
            src
        };
        let d = real(match c.id {
            59418 => "Control Magic",
            59419 => "Imprisoned in the Moon",
            _ => "Ensoul Artifact",
        });
        if c.id == 59418 {
            let a = add(&mut g, B, &d);
            attach(&mut g, a, x);
            control(&g, x, B);
        } else {
            aura(&mut g, &d, x);
        }
        let q = pending(&mut g);
        assert_eq!(hits(&q, src), usize::from(c.id != 59419));
        if c.id != 59419 {
            stack(&mut g, q);
            let p = if c.id == 59418 { B } else { A };
            assert_eq!(g.stack.last().unwrap().controller, p);
            resolve(&mut g);
            let t = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            control(&g, t, p);
        }
    }
}
fn caught(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, B);
    let aura = add(&mut g, A, &c.def);
    attach(&mut g, aura, x);
    let d = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
        .card_types(vec![Creature, Artifact])
        .subtypes(vec![Subtype::Vehicle])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let y = add(&mut g, A, &d);
    declare(&mut g, &[y], AttackTarget::Player(B));
    assert_eq!(g.stack.len(), 1);
    if c.id == 10227 {
        remove(&mut g, aura);
    }
    resolve(&mut g);
    assert!(!g.battlefield.contains(&x));
    assert!(
        g.exile
            .iter()
            .any(|&i| g.object(i).unwrap().name == "Witness")
    );
    sba(&mut g);
    assert!(!g.battlefield.contains(&aura));
    if c.id == 10226 {
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
}
fn return_aura(c: &Case) {
    let mut g = game();
    let d = real(if c.id == 62993 {
        "Wild Growth"
    } else {
        "Pacifism"
    });
    let old = place(&mut g, &d, A, Zone::Graveyard);
    let key = g.object(old).unwrap().stable_id;
    if c.name == "Storm Herald" {
        let src = add(&mut g, A, &c.def);
        let extra = wear(&mut g, "Curiosity", A, src);
        fire(&mut g, src, false, 0, None);
        let now = g.find_object_by_stable_id(key).unwrap();
        if c.id == 62993 {
            assert_eq!(now, old);
            assert!(g.player(A).unwrap().graveyard.contains(&old));
        } else {
            on(&g, now, Some(src));
            if c.id == 62994 {
                remove(&mut g, now);
                let exile = g.find_object_by_stable_id(key).unwrap();
                let back = g.move_object_by_effect(exile, Zone::Battlefield).unwrap();
                attach(&mut g, back, src);
                step(&mut g, true);
                finish(&mut g);
                on(&g, back, Some(src));
            } else {
                step(&mut g, true);
                finish(&mut g);
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                on(&g, extra, Some(src));
            }
        }
    } else {
        let y = if c.id == 46957 {
            Some(unit(&mut g, B))
        } else {
            None
        };
        place(&mut g, &real("Ornithopter"), B, Zone::Graveyard);
        cast(&mut g, &c.def, A, vec![]);
        resolve(&mut g);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(names(&g, "Ornithopter").len(), 1);
        if let Some(y) = y {
            on(&g, id, Some(y));
        } else {
            assert!(g.player(A).unwrap().graveyard.contains(&id));
        }
    }
}
fn hurt(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let y = unit(&mut g, B);
    if c.id == 7417 || c.id == 7420 {
        g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
        aura(&mut g, &c.def, x);
        drain(&mut g);
        assert!(g.is_tapped(x));
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2);
        if c.id == 7417 {
            grant(&mut g, y, StaticAbility::infect());
            grant(&mut g, y, StaticAbility::lifelink());
            apply(
                &mut g,
                y,
                Effect::deal_damage(2, ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(g.player(B).unwrap().life, 22);
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0);
            assert_eq!(g.damage_on(x), 0);
        }
    } else if c.name == "Pain for All" {
        let a = add(&mut g, A, &c.def);
        attach(&mut g, a, x);
        apply(
            &mut g,
            y,
            Effect::deal_damage(4, ChooseSpec::SpecificObject(x)),
        );
        sba(&mut g);
        let q = pending(&mut g);
        assert_eq!(hits(&q, a), 1);
        stack(&mut g, q);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 16);
    } else {
        if c.id == 56387 {
            apply(
                &mut g,
                y,
                Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
            );
        }
        if c.id == 56388 {
            grant(&mut g, y, StaticAbility::lifelink());
        }
        let a = aura(&mut g, &c.def, x);
        drain(&mut g);
        if c.id == 56384 {
            remove(&mut g, a);
        }
        let n = if c.id == 56386 { 10 } else { 2 };
        apply(
            &mut g,
            y,
            Effect::deal_damage(n, ChooseSpec::SpecificPlayer(A)),
        );
        assert_eq!(g.damage_on(x), n as u32);
        assert_eq!(
            g.player(A).unwrap().life,
            if c.id == 56387 { 19 } else { 20 }
        );
        if c.id == 56388 {
            assert_eq!(g.player(B).unwrap().life, 22);
        }
        if c.id == 56384 {
            remove(&mut g, x);
            apply(
                &mut g,
                y,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)),
            );
            assert_eq!(g.player(A).unwrap().life, 18);
        }
    }
}

fn gather(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let y = unit(&mut g, A);
    let a = wear(&mut g, "Curiosity", A, if c.id == 26049 { x } else { y });
    if c.id == 26049 {
        let n = g.current_toughness(x).unwrap() - 1;
        apply(
            &mut g,
            y,
            Effect::deal_damage(n, ChooseSpec::SpecificObject(x)),
        );
        sba(&mut g);
        assert!(g.battlefield.contains(&x));
    }
    use_one(&mut g, x);
    assert!(!g.battlefield.contains(&a));
    assert_eq!(g.stack.len(), 1);
    sba(&mut g);
    assert_eq!(g.battlefield.contains(&x), c.id == 26050);
    if c.id == 26050 {
        resolve(&mut g);
        apply(&mut g, y, Effect::destroy(ChooseSpec::SpecificObject(x)));
        assert!(g.battlefield.contains(&x));
        assert!(g.is_tapped(x));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "tap" => tap(c),
        "move_aura" => move_aura(c),
        "control_aura" => control_aura(c),
        "role" => role(c),
        "optional" => optional(c),
        "curiosity" => curiosity(c),
        "adaptation" => adaptation(c),
        "moon" => moon(c),
        "oil" => oil(c),
        "dawn" => dawn(c),
        "attached" => attached(c),
        "caught" => caught(c),
        "return_aura" => return_aura(c),
        "hurt" => hurt(c),
        "gather" => gather(c),
        _ => unreachable!(),
    }
}
