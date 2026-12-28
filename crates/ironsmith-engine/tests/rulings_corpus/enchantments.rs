//! Attachment legality on entry, control and simultaneous returns.

use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::validate_stack_entry_targets,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::{AttachmentTarget::Object, ObjectKind},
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
fn control(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p), "controller of {x:?}");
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
fn protected(g: &mut GameState, x: ObjectId) {
    grant(
        g,
        x,
        StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(Enchantment)),
    );
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn damage(g: &mut GameState, src: ObjectId) {
    use ironsmith::{
        TriggerEvent,
        events::{DamageEvent, DamageTarget, EventCause},
    };
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            src,
            DamageTarget::Player(B),
            2,
            true,
            EventCause::combat_damage(src),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    stack(g, q);
}
fn arrive(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = place(g, d, p, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let e = g
        .move_object_with_etb_processing(x, Zone::Battlefield)
        .unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
fn flush(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        choose(g, true);
    }
    panic!("excess triggers");
}
fn academy(c: &Case) {
    for valid in [false, true] {
        let mut g = game();
        let researcher = c.id == 348;
        let d = real(if valid {
            "Holy Strength"
        } else if researcher {
            "Wild Growth"
        } else {
            "Island"
        });
        let x = place(&mut g, &d, A, if researcher { H } else { L });
        let k = key(&g, x);
        let y = if researcher {
            arrive(&mut g, A, &c.def)
        } else {
            let y = unit(&mut g, B);
            grant(&mut g, y, StaticAbility::shroud());
            let s = add(&mut g, A, &c.def);
            die(&mut g, s);
            y
        };
        let q = pending(&mut g);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, q);
        assert!(g.stack.last().unwrap().targets.is_empty());
        choose(&mut g, true);
        if valid {
            let a = get(&g, k, F);
            on(&g, a, Some(y));
            control(&g, a, A);
        } else {
            get(&g, k, if researcher { H } else { L });
        }
    }
}
fn attached(c: &Case) {
    for valid in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let t = if matches!(c.id, 31313 | 61127 | 61129) {
            unit(&mut g, A)
        } else {
            s
        };
        if !valid {
            protected(&mut g, t);
        } else {
            grant(&mut g, t, StaticAbility::shroud());
        }
        let a = place(
            &mut g,
            &real("Holy Strength"),
            A,
            if c.id == 31313 { H } else { L },
        );
        let k = key(&g, a);
        match c.id {
            31313 => {
                attach(&mut g, s, t);
                damage(&mut g, t);
                choose(&mut g, true);
            }
            38820 => {
                let y = unit(&mut g, A);
                // Light-Paws requires an actual cast, including its cast history.
                let spell = place(&mut g, &real("Pacifism"), A, H);
                super::myriad::fund(&mut g, "1w");
                let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..}if *spell_id==spell)).unwrap();
                super::myriad::act(&mut g, A, action, &mut First).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(y)]);
                resolve(&mut g);
                let q = pending(&mut g);
                assert_eq!(hits(&q, s), 1);
                stack(&mut g, q);
                choose(&mut g, true);
            }
            _ => {
                let watcher = add(
                    &mut g,
                    A,
                    &CardDefinitionBuilder::new(CardId::new(), "Watcher")
                        .card_types(vec![Enchantment])
                        .with_trigger(
                            ironsmith::triggers::Trigger::player_shuffles_library(
                                ironsmith::PlayerFilter::Specific(A),
                                false,
                                false,
                            ),
                            vec![Effect::gain_life(1)],
                        )
                        .build(),
                );
                declare(&mut g, &[t], AttackTarget::Player(B));
                for _ in 0..3 {
                    if g.stack.is_empty() {
                        break;
                    }
                    choose(&mut g, true);
                }
                assert_eq!(hits(&pending(&mut g), watcher), 1);
            }
        }
        if valid {
            on(&g, get(&g, k, F), Some(t));
        } else {
            get(&g, k, if c.id == 31313 { H } else { L });
        }
    }
}
fn reanimate(c: &Case) {
    let mut g = game();
    let y = place(&mut g, &real("Grizzly Bears"), B, G);
    let k = key(&g, y);
    let s = if c.id == 44734 {
        let z = arrive(&mut g, A, &c.def);
        assert!(!g.current_has_subtype(z, Subtype::Aura));
        z
    } else {
        let x = enchant_spell(&mut g, &c.def, Target::Object(y), false);
        let ks = key(&g, x);
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
        resolve(&mut g);
        let z = get(&g, ks, F);
        on(&g, z, Some(y));
        z
    };
    flush(&mut g);
    let back = get(&g, k, F);
    assert!(g.current_has_subtype(s, Subtype::Aura));
    on(&g, s, Some(back));
    control(&g, back, A);
    assert_eq!(g.is_tapped(back), c.id == 15181);
    remove(&mut g, s);
    flush(&mut g);
    get(&g, k, G);
}
fn simultaneous(c: &Case) {
    for legal in [false, true] {
        let mut g = game();
        let x = add(&mut g, A, &real("Ornithopter"));
        let k = key(&g, x);
        let a = wear(&mut g, "Holy Strength", A, x);
        let ka = key(&g, a);
        die(&mut g, x);
        sba(&mut g);
        get(&g, ka, G);
        let old = legal.then(|| unit(&mut g, B));
        if let Some(y) = old {
            grant(&mut g, y, StaticAbility::shroud());
        }
        cast(&mut g, &c.def, A, vec![]);
        choose(&mut g, true);
        let returned = get(&g, k, F);
        assert!(!g.is_tapped(returned));
        if let Some(y) = old {
            on(&g, get(&g, ka, F), Some(y));
        } else {
            get(&g, ka, G);
        }
    }
}
fn enchant_return(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, B);
    grant(&mut g, y, StaticAbility::hexproof());
    let d = real(if c.id == 59145 {
        "Hopeful Eidolon"
    } else {
        "Holy Strength"
    });
    let a = place(&mut g, &d, A, G);
    let k = key(&g, a);
    match c.id {
        15651 => {
            let b = place(&mut g, &c.def, A, G);
            let kb = key(&g, b);
            cast(&mut g, &real("Resurgent Belief"), A, vec![]);
            choose(&mut g, true);
            get(&g, kb, G);
        }
        53518 => {
            let z = place(&mut g, &real("Glorious Anthem"), A, G);
            let kz = key(&g, z);
            cast(&mut g, &c.def, A, vec![]);
            choose(&mut g, true);
            get(&g, kz, F);
        }
        21460 => {
            let z = place(&mut g, &real("Glorious Anthem"), A, G);
            let kz = key(&g, z);
            let s = add(&mut g, A, &c.def);
            fire(&mut g, s, true, 2, None);
            get(&g, kz, F);
        }
        59145 => {
            let s = add(&mut g, A, &c.def);
            fire(&mut g, s, false, 0, Some(a));
            let x = get(&g, k, F);
            assert!(g.object_has_card_type(x, Creature));
            assert!(!g.current_has_subtype(x, Subtype::Aura));
            on(&g, x, None);
            return;
        }
        _ => {
            let s = add(&mut g, A, &c.def);
            protected(&mut g, s);
            fire(&mut g, s, true, 0, Some(a));
        }
    }
    let x = get(&g, k, F);
    on(&g, x, Some(y));
    control(&g, x, A);
}
fn free_entry(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, B);
    grant(&mut g, y, StaticAbility::hexproof());
    let a = top(&mut g, A, &real("Holy Strength"));
    let k = key(&g, a);
    let s = add(&mut g, A, &c.def);
    let attacker = if c.id == 60748 {
        let t = unit(&mut g, A);
        attach(&mut g, s, t);
        t
    } else {
        s
    };
    if c.id != 60748 {
        protected(&mut g, attacker);
    }
    match c.id {
        3536 | 60748 => {
            declare(&mut g, &[attacker], AttackTarget::Player(B));
            choose(&mut g, true);
        }
        26222 => {
            ability(&mut g, s, false, 0, vec![]);
            g.stack.last_mut().unwrap().x_value = Some(1);
            g.object_mut(s).unwrap().x_value = Some(1);
            choose(&mut g, true);
        }
        _ => fire(&mut g, s, false, 0, None),
    }
    on(&g, get(&g, k, F), Some(y));
}
fn leadership(c: &Case) {
    let mut g = game();
    match c.id {
        1653 => {
            let t = unit(&mut g, B);
            add(&mut g, A, &piece(&[Artifact]));
            let a = aura(&mut g, &c.def, t);
            control(&g, a, A);
            assert_eq!(g.current_power(t), Some(3));
        }
        8778 => {
            let t = add(&mut g, B, &c.def);
            aura(&mut g, &real("Control Magic"), t);
            control(&g, t, A);
            let q = pending(&mut g);
            assert_eq!(hits(&q, t), 1);
            stack(&mut g, q);
            assert_eq!(g.stack.last().unwrap().controller, A);
            finish(&mut g);
            let dragon = *g
                .battlefield
                .iter()
                .find(|&&x| g.current_has_subtype(x, Subtype::Dragon))
                .unwrap();
            control(&g, dragon, A);
        }
        21203 => {
            let s = add(&mut g, A, &c.def);
            let t = unit(&mut g, B);
            let a = aura(&mut g, &real("Pacifism"), t);
            let q = pending(&mut g);
            assert_eq!(hits(&q, s), 1);
            stack(&mut g, q);
            let mut h = g.clone();
            finish(&mut h);
            control(&h, t, A);
            remove(&mut g, a);
            finish(&mut g);
            control(&g, t, B);
        }
        55569 => {
            let t = unit(&mut g, A);
            wear(&mut g, "Indestructibility", A, t);
            for _ in 0..2 {
                top(&mut g, A, &real("Island"));
            }
            aura(&mut g, &c.def, t);
            flush(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(g.current_power(t), Some(3));
        }
        _ => unreachable!(),
    }
}
fn move_it(c: &Case) {
    for good in [true, false] {
        let mut g = game();
        let old = unit(&mut g, B);
        let n = if c.id == 3314 {
            "Leonin Scimitar"
        } else {
            "Holy Strength"
        };
        let a = wear(&mut g, n, A, old);
        let s = if matches!(c.id, 30336 | 30337) {
            arrive(&mut g, A, &c.def)
        } else {
            add(&mut g, A, &c.def)
        };
        let t = match c.id {
            30336 | 30337 => s,
            3314 | 3317 | 59335 => unit(&mut g, B),
            _ => unit(&mut g, A),
        };
        match c.id {
            3314 | 3317 => ability(&mut g, s, false, 0, vec![Target::Object(t)]),
            30336 | 30337 => {
                let q = pending(&mut g);
                assert_eq!(hits(&q, s), 1);
                stack(&mut g, q);
            }
            59335 => {
                ability(&mut g, s, true, 1, vec![Target::Object(a)]);
                grant(&mut g, t, StaticAbility::shroud());
            }
            _ => {
                let idx = g
                    .current_abilities(s)
                    .unwrap()
                    .iter()
                    .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .count()
                    - 1;
                ability(
                    &mut g,
                    s,
                    true,
                    idx,
                    vec![Target::Object(a), Target::Object(t)],
                );
            }
        }
        on(&g, a, Some(old));
        if !good {
            if c.id == 30337 {
                remove(&mut g, t);
            } else if c.id == 3314 {
                grant(
                    &mut g,
                    t,
                    StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(
                        Artifact,
                    )),
                );
            } else {
                protected(&mut g, t);
            }
        }
        if c.id == 59335 {
            struct Move(ObjectId);
            impl DecisionMaker for Move {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    ctx: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(
                        ctx.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .all(|o| o.id == self.0),
                        "offered another destination"
                    );
                    ctx.candidates
                        .iter()
                        .filter(|o| o.legal && o.id == self.0)
                        .map(|o| o.id)
                        .collect()
                }
            }
            assert_eq!(g.stack[0].targets, [Target::Object(a)]);
            resolve_stack_entry_with(&mut g, &mut Move(t))
                .unwrap()
                .expect_complete();
            g.refresh_continuous_state().unwrap();
        } else {
            choose(&mut g, true);
        }
        on(&g, a, Some(if good { t } else { old }));
        control(&g, a, A);
    }
}
fn bruna(c: &Case) {
    for z in [H, G, F] {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        let y = unit(&mut g, B);
        let land = add(&mut g, A, &real("Forest"));
        let ok = place(&mut g, &real("Holy Strength"), A, z);
        let nope = place(&mut g, &real("Wild Growth"), A, z);
        if z == F {
            attach(&mut g, ok, y);
            attach(&mut g, nope, land);
        }
        let k = key(&g, ok);
        let k2 = key(&g, nope);
        declare(&mut g, &[x], AttackTarget::Player(B));
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        choose(&mut g, true);
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        on(&g, get(&g, k, F), Some(x));
        get(&g, k2, z);
        if z == F {
            on(&g, nope, Some(land));
        }
    }
}
fn last_job(c: &Case) {
    for good in [false, true] {
        let mut g = game();
        let equipment = c.id == 46839 && good;
        let a = place(
            &mut g,
            &real(if equipment {
                "Leonin Scimitar"
            } else {
                "Holy Strength"
            }),
            A,
            G,
        );
        let k = key(&g, a);
        let host = if c.id == 46840 && good {
            let t = unit(&mut g, A);
            grant(&mut g, t, StaticAbility::shroud());
            Some(t)
        } else {
            None
        };
        let mut targets = vec![Target::Object(a)];
        let mut modes = vec![2];
        if c.id == 46840 {
            let v = place(&mut g, &real("Smuggler's Copter"), A, G);
            targets.insert(0, Target::Object(v));
            modes.insert(0, 1);
        }
        let x = place(&mut g, &c.def, A, Zone::Stack);
        let mut e = StackEntry::new(x, A);
        e.chosen_modes = Some(modes);
        aim(&mut g, e, c.def.spell_effect.as_ref().unwrap(), targets);
        choose(&mut g, true);
        if host.is_some() || equipment {
            on(&g, get(&g, k, F), host);
        } else {
            get(&g, k, G);
        }
    }
}
fn charm(c: &Case) {
    let mut g = game();
    let t = unit(&mut g, A);
    let kt = key(&g, t);
    let a = wear(&mut g, "Holy Strength", A, t);
    let ka = key(&g, a);
    let b = wear(&mut g, "Pacifism", B, t);
    let kb = key(&g, b);
    grant(&mut g, a, StaticAbility::shroud());
    let x = place(&mut g, &c.def, A, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.chosen_modes = Some(vec![0]);
    aim(
        &mut g,
        e,
        c.def.spell_effect.as_ref().unwrap(),
        vec![Target::Object(t)],
    );
    resolve(&mut g);
    get(&g, kt, H);
    get(&g, ka, H);
    get(&g, kb, F);
    sba(&mut g);
    get(&g, kb, G);
}
fn outside(c: &Case) {
    let mut g = game();
    let land = add(&mut g, A, &real("Forest"));
    let aura1 = wear(&mut g, "Wild Growth", B, land);
    let k = key(&g, aura1);
    match c.id {
        12888 => {
            let a = aura(&mut g, &c.def, land);
            sba(&mut g);
            on(&g, a, Some(land));
            get(&g, k, G);
        }
        70968 => {
            let s = add(&mut g, A, &c.def);
            apply(&mut g, s, Effect::destroy(ChooseSpec::SpecificObject(land)));
            assert!(g.battlefield.contains(&land));
            get(&g, k, G);
        }
        63218 => {
            let x = add(&mut g, A, &c.def);
            let mut h = g.clone();
            die(&mut h, aura1);
            declare(&mut h, &[x], AttackTarget::Player(B));
            assert_eq!(h.stack.last().unwrap().targets, vec![Target::Object(land)]);
            resolve(&mut h);
            assert!(h.battlefield.contains(&land));
            declare(&mut g, &[x], AttackTarget::Player(B));
            resolve(&mut g);
            get(&g, k, G);
        }
        _ => unreachable!(),
    }
}
fn attrition(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let k = key(&g, x);
    match c.id {
        20691 => {
            let a = wear(&mut g, "Holy Strength", B, x);
            let ka = key(&g, a);
            let eq = wear(&mut g, "Leonin Scimitar", A, x);
            let ke = key(&g, eq);
            let free = add(&mut g, A, &real("Leonin Scimitar"));
            cast(&mut g, &c.def, A, vec![]);
            resolve(&mut g);
            for k in [k, ka, ke] {
                get(&g, k, G);
            }
            assert!(g.battlefield.contains(&free));
        }
        26539 => {
            let a = aura(&mut g, &c.def, x);
            let ka = key(&g, a);
            fire(&mut g, a, true, 0, None);
            get(&g, k, H);
            on(&g, a, None);
            sba(&mut g);
            get(&g, ka, G);
        }
        32838 => {
            let a = aura(&mut g, &c.def, x);
            apply(&mut g, a, Effect::destroy(ChooseSpec::SpecificObject(x)));
            apply(
                &mut g,
                a,
                Effect::deal_damage(5, ChooseSpec::SpecificObject(x)),
            );
            sba(&mut g);
            get(&g, k, F);
            change(
                &mut g,
                x,
                Modification::ModifyPowerToughness {
                    power: 0,
                    toughness: -4,
                },
            );
            sba(&mut g);
            get(&g, k, G);
        }
        74264 => {
            let t = add(&mut g, A, &c.def);
            wear(&mut g, "Holy Strength", A, t);
            let mut h = g.clone();
            cast(&mut h, &real("End Hostilities"), A, vec![]);
            resolve(&mut h);
            assert_eq!(hits(&pending(&mut h), t), 1);
            die(&mut g, t);
            sba(&mut g);
            assert_eq!(hits(&pending(&mut g), t), 0);
        }
        _ => unreachable!(),
    }
}
fn valduk(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    wear(&mut g, "Holy Strength", B, s);
    wear(&mut g, "Leonin Scimitar", A, s);
    assert_eq!(g.object(s).unwrap().attachments.len(), 2);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert_eq!(hits(&q, s), 1);
    stack(&mut g, q);
    if c.id == 71958 {
        die(&mut g, s);
        sba(&mut g);
    }
    resolve(&mut g);
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&x| g.current_has_subtype(x, Subtype::Elemental))
            .count(),
        2
    );
}
fn dog(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let a = wear(&mut g, "Holy Strength", A, s);
    g.tap(a);
    g.add_counters(a, CounterType::PlusOnePlusOne, 1).unwrap();
    let good = unit(&mut g, A);
    let bad = unit(&mut g, A);
    grant(&mut g, good, StaticAbility::shroud());
    protected(&mut g, bad);
    super::myriad::fund(&mut g, "2");
    declare(&mut g, &[s, good, bad], AttackTarget::Player(B));
    choose(&mut g, true);
    flush(&mut g);
    assert!(!g.battlefield.contains(&a), "aura must be sacrificed");
    let v = names(&g, "Holy Strength");
    let destinations: Vec<_> = v
        .iter()
        .map(|&id| g.object(id).unwrap().attached_to.clone())
        .collect();
    assert_eq!(
        destinations,
        vec![Some(Object(good))],
        "protected attacker {bad:?}"
    );
    let tok = v[0];
    assert_eq!(g.object(tok).unwrap().kind, ObjectKind::Token);
    on(&g, tok, Some(good));
    assert!(!g.is_tapped(tok));
    assert_eq!(g.counter_count(tok, CounterType::PlusOnePlusOne), 0);
}
fn ranch(c: &Case) {
    let mut g = game();
    let doubled = c.id == 38607;
    if doubled {
        add(&mut g, A, &real("Doubling Season"));
    }
    let s = add(&mut g, A, &c.def);
    let mut ks = vec![];
    for i in 0..if doubled { 6 } else { 2 } {
        let a = place(
            &mut g,
            &real(if doubled {
                "Holy Strength"
            } else {
                "Wild Growth"
            }),
            A,
            if i % 2 == 0 { G } else { H },
        );
        ks.push(key(&g, a));
    }
    die(&mut g, s);
    flush(&mut g);
    let tokens = g
        .battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), if doubled { 6 } else { 3 });
    if doubled {
        for t in tokens {
            assert_eq!(g.object(t).unwrap().attachments.len(), 1);
        }
    } else {
        get(&g, ks[0], G);
        get(&g, ks[1], H);
    }
}
fn reins(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &real("Grizzly Bears"));
    let a = aura(&mut g, &c.def, x);
    let k = key(&g, a);
    let mut last = x;
    for owner in [B, A] {
        let next = add(&mut g, owner, &real("Grizzly Bears"));
        die(&mut g, last);
        sba(&mut g);
        get(&g, k, G);
        let q = pending(&mut g);
        assert_eq!(q.entries.len(), 1, "enchanted creature died");
        stack(&mut g, q);
        choose(&mut g, true);
        let back = get(&g, k, F);
        on(&g, back, Some(next));
        control(&g, back, A);
        last = next;
    }
}
fn thief(c: &Case) {
    for eq in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let x = unit(&mut g, B);
        let (a, b) = if eq {
            (
                add(&mut g, A, &real("Ornithopter")),
                wear(&mut g, "Leonin Scimitar", B, x),
            )
        } else {
            (
                add(&mut g, A, &real("Glorious Anthem")),
                wear(&mut g, "Holy Strength", B, x),
            )
        };
        ability(
            &mut g,
            s,
            false,
            0,
            vec![Target::Object(a), Target::Object(b)],
        );
        choose(&mut g, true);
        control(&g, a, B);
        control(&g, b, A);
        on(&g, b, Some(x));
        if eq {
            fire(&mut g, b, true, 0, Some(s));
            on(&g, b, Some(s));
        }
    }
}
fn flicker(c: &Case) {
    let mut g = game();
    let t = unit(&mut g, A);
    let kt = key(&g, t);
    let x = enchant_spell(&mut g, &real("Hopeful Eidolon"), Target::Object(t), true);
    let k = key(&g, x);
    resolve(&mut g);
    on(&g, get(&g, k, F), Some(t));
    let s = aura(&mut g, &c.def, t);
    let ks = key(&g, s);
    fire(&mut g, s, true, 0, None);
    get(&g, k, X);
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let ev = ironsmith::generate_step_trigger_events(&mut g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(&mut g, &ev));
    assert_eq!(q.entries.len(), 1, "next end step return");
    stack(&mut g, q);
    finish(&mut g);
    let creature = get(&g, kt, F);
    on(&g, get(&g, ks, F), Some(creature));
    let back = get(&g, k, F);
    on(&g, back, None);
    assert!(g.object_has_card_type(back, Creature));
}
fn cass(c: &Case) {
    for legal in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let a = wear(&mut g, "Holy Strength", A, s);
        let k = key(&g, a);
        let x = unit(&mut g, B);
        if !legal {
            protected(&mut g, x);
        }
        die(&mut g, s);
        sba(&mut g);
        get(&g, k, G);
        let q = pending(&mut g);
        assert_eq!(q.entries.len(), 1, "Cass died enchanted");
        stack(&mut g, q);
        assert_eq!(g.stack[0].targets, [Target::Object(x)]);
        choose(&mut g, true);
        if legal {
            on(&g, get(&g, k, F), Some(x));
        } else {
            get(&g, k, G);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "academy" => academy(c),
        "attached" => attached(c),
        "reanimate" => reanimate(c),
        "simultaneous" => simultaneous(c),
        "enchant_return" => enchant_return(c),
        "free_entry" => free_entry(c),
        "leadership" => leadership(c),
        "move_it" => move_it(c),
        "bruna" => bruna(c),
        "last_job" => last_job(c),
        "charm" => charm(c),
        "outside" => outside(c),
        "attrition" => attrition(c),
        "valduk" => valduk(c),
        "dog" => dog(c),
        "ranch" => ranch(c),
        "reins" => reins(c),
        "thief" => thief(c),
        "flicker" => flicker(c),
        "cass" => cass(c),
        _ => unreachable!(),
    }
}
