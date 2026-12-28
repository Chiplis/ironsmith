//! Ruling probes from Esika’s Chariot through Experimental Overload.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget::Object,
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
    let mut e = StackEntry::ability(x, A, p.clone())
        .with_ability_index(i)
        .with_source_info(
            g.object(x).unwrap().stable_id,
            g.object(x).unwrap().name.to_string(),
        );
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
    // Duration-end returns need a decision maker for entry choices.
    drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose(true)).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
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
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
struct Aim(Target);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "target not offered"
        );
        vec![self.0]
    }
}
fn target(g: &mut GameState, t: Target) {
    let mut q = pending(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn mutate(g: &mut GameState, y: ObjectId, n: i32) {
    change(
        g,
        y,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: n,
        },
    );
}
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
use CounterType::PlusOnePlusOne as Plus;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Stack as S};
fn stat(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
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
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![Creature]),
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
    assert!(g.object_has_card_type(x, Creature));
}
struct Select(Vec<ObjectId>);
impl DecisionMaker for Select {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.object_id.is_some_and(|x| self.0.contains(&x))
                && c.options.iter().any(|v| v.description == "Don't copy")
        }) {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids = self
            .0
            .iter()
            .copied()
            .filter(|&x| c.candidates.iter().any(|d| d.legal && d.id == x))
            .take(c.max.unwrap_or(3))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.0
            .iter()
            .copied()
            .map(Target::Object)
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect()
    }
}
fn decide(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn attack_one(g: &mut GameState, x: ObjectId) {
    declare(g, &[x], AttackTarget::Player(B));
}
fn effect(g: &mut GameState, x: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(x, A, vec![e]));
    resolve(g);
}
fn chariot(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let d = match c.id {
        21313 => real("Elvish Visionary"),
        21314 => real("Pacifism"),
        _ => piece(&[Creature]),
    };
    let y = g.create_token_object_from_definition(&d, A, F);
    if c.id == 21314 {
        let b = unit(&mut g, B);
        attach(&mut g, y, b);
    } else {
        g.tap(y);
        g.add_counters(y, Plus, 2).unwrap();
    }
    ability(&mut g, x, false, 1, vec![Target::Object(y)]);
    resolve(&mut g);
    let z = *tokens(&g).iter().find(|&&v| v != y).unwrap();
    assert_eq!(g.current_name(y), g.current_name(z));
    match c.id {
        21313 => assert_eq!(hits(&pending(&mut g), z), 1),
        21314 => assert_eq!(
            g.object(z).unwrap().attached_to,
            g.object(y).unwrap().attached_to
        ),
        _ => {
            stat(&g, z, 1, 4);
            assert!(!g.is_tapped(z));
            assert_eq!(g.counter_count(z, Plus), 0);
        }
    }
}
fn front(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    match c.id {
        21318 => {
            let x = add(&mut g, A, &c.def);
            let y = add(&mut g, A, &real("Isamaru, Hound of Konda"));
            attack_one(&mut g, y);
            die(&mut g, x);
            g.refresh_continuous_state().unwrap();
            assert!(!g.is_tapped(y));
            assert_eq!(g.combat.as_ref().unwrap().attackers[0].creature, y);
        }
        21323 => {
            add(&mut g, A, &c.faces[1]);
            let y = top(&mut g, A, &c.def);
            let k = key(&g, y);
            step(&mut g, false);
            resolve(&mut g);
            let z = get(&g, k, F);
            assert!(g.object_has_card_type(z, Creature));
            assert!(!g.object_has_card_type(z, Enchantment));
        }
        21357 => {
            let y = add(&mut g, A, &c.faces[1]);
            assert!(g.object_has_card_type(y, Enchantment));
            assert!(!g.object_has_card_type(y, Sorcery));
            let x = place(&mut g, &c.def, A, H);
            assert!(g.object_has_card_type(x, Sorcery));
            assert!(!g.object_has_card_type(x, Enchantment));
        }
        21486 => {
            let y = add(&mut g, A, &c.faces[1]);
            die(&mut g, y);
            for n in 9..=10 {
                g.add_player_counters_with_source(
                    B,
                    CounterType::Poison,
                    if n == 9 { 9 } else { 1 },
                    None,
                    None,
                )
                .unwrap();
                sba(&mut g);
                assert_eq!(g.player(B).unwrap().has_lost, n == 10);
            }
        }
        21874 => {
            for n in 5..=7 {
                let mut g = g.clone();
                let x = add(&mut g, A, &c.def);
                let mut cards = vec![];
                for _ in 0..n {
                    cards.push(place(&mut g, &piece(&[Creature]), A, G));
                }
                step(&mut g, true);
                assert_eq!(g.stack.len(), usize::from(n >= 6));
                if n >= 6 {
                    g.move_object_by_effect(cards[0], X).unwrap();
                    resolve(&mut g);
                    assert_eq!(g.transform_count(x), u64::from(n == 7));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn copies(c: &Case) {
    let mut g = game();
    match c.id {
        21338 | 21341 => {
            let y = add(
                &mut g,
                A,
                &real(if c.id == 21338 {
                    "Isamaru, Hound of Konda"
                } else {
                    "Elvish Visionary"
                }),
            );
            add(&mut g, A, &c.def);
            cast(&mut g, &real("Raise the Alarm"), A, vec![]);
            decide(&mut g, &mut Select(vec![y]));
            let ts = tokens(&g);
            assert_eq!(ts.len(), 2);
            for &t in &ts {
                assert_eq!(g.current_name(y), g.current_name(t));
            }
            if c.id == 21338 {
                ironsmith::game_loop::check_and_apply_sbas_with(
                    &mut g,
                    &mut TriggerQueue::new(),
                    &mut First,
                )
                .unwrap();
                assert_eq!(
                    [y, ts[0], ts[1]]
                        .iter()
                        .filter(|id| g.battlefield.contains(id))
                        .count(),
                    1
                );
            } else {
                let q = pending(&mut g);
                for t in ts {
                    assert_eq!(hits(&q, t), 1);
                }
            }
        }
        21345 | 21346 => {
            let x = add(&mut g, A, &c.def);
            let y = g.create_token_object_from_definition(&piece(&[Artifact, Creature]), A, F);
            if c.id == 21346 {
                let z = add(&mut g, A, &real("Ornithopter"));
                copy_as(&mut g, y, z);
            }
            g.add_counters(y, Plus, 2).unwrap();
            let name = g.current_name(y).unwrap().to_string();
            effect(&mut g, y, Effect::sacrifice_source());
            let q = pending(&mut g);
            assert_eq!(hits(&q, x), 1);
            stack(&mut g, q);
            fund(&mut g, "2");
            choose(&mut g, true);
            step(&mut g, true);
            resolve(&mut g);
            let t = tokens(&g)[0];
            assert_eq!(g.current_name(t).unwrap().to_string(), name);
            if c.id == 21345 {
                stat(&g, t, 1, 4);
            } else {
                stat(&g, t, 0, 2);
            }
        }
        21379 | 21380 | 21382 => {
            let y = add(&mut g, B, &real("Elvish Visionary"));
            g.add_counters(y, Plus, 2).unwrap();
            let y = die(&mut g, y);
            let k = key(&g, y);
            cast(&mut g, &c.def, A, vec![]);
            resolve(&mut g);
            let z = get(&g, k, X);
            target(&mut g, Target::Object(z));
            resolve(&mut g);
            let t = tokens(&g)[0];
            assert!(g.object_has_card_type(t, Artifact));
            assert!(!g.object_has_card_type(t, Creature));
            assert_eq!(g.counter_count(t, Plus), 0);
            assert_eq!(g.current_name(t), g.current_name(z));
            if c.id == 21380 {
                assert_eq!(hits(&pending(&mut g), t), 1);
            }
            if c.id == 21382 {
                let a = unit(&mut g, A);
                copy_as(&mut g, a, t);
                assert!(
                    g.object_has_card_type(a, Artifact) && !g.object_has_card_type(a, Creature)
                );
            }
        }
        _ => unreachable!(),
    }
}
fn triggers(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        match c.id {
            21372 | 21374 => {
                top(&mut g, A, &real("Forest"));
                let id = place(&mut g, &real("Opt"), B, H);
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Blue, 1);
                g.turn.priority_player = Some(B);
                let a = action(&g, B, id).unwrap();
                act(&mut g, B, a, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, x);
                if c.id == 21372 {
                    change(
                        &mut g,
                        x,
                        Modification::ModifyPowerToughness {
                            power: -2,
                            toughness: 0,
                        },
                    );
                } else {
                    mutate(&mut g, x, 2);
                    if alt {
                        die(&mut g, x);
                    }
                    g.player_mut(B)
                        .unwrap()
                        .mana_pool
                        .add(ironsmith::ManaSymbol::Colorless, 2);
                }
                choose(&mut g, alt);
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    usize::from(c.id == 21374 || !alt)
                );
            }
            21412 => {
                let y = add(
                    &mut g,
                    A,
                    &real(if alt { "Grizzly Bears" } else { "Ornithopter" }),
                );
                attach(&mut g, x, y);
                step(&mut g, false);
                assert_eq!(g.stack.len(), usize::from(alt));
            }
            21497 => {
                if alt {
                    add(&mut g, A, &real("Doubling Season"));
                }
                let y = unit(&mut g, A);
                g.add_counters(y, Plus, 3).unwrap();
                let ev = ironsmith::TriggerEvent::new_with_provenance(
                    ironsmith::events::DamageEvent::with_cause(
                        x,
                        ironsmith::events::DamageTarget::Player(B),
                        1,
                        true,
                        ironsmith::events::EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in ironsmith::check_triggers(&g, &ev) {
                    q.add(t);
                }
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                let n = if alt { 2 } else { 1 };
                assert_eq!(g.counter_count(x, Plus), n);
                let q = pending(&mut g);
                assert_eq!(hits(&q, x), n as usize);
            }
            21499 => {
                g.set_chosen_creature_type(x, Subtype::Bear);
                let b = add(&mut g, A, &real("Grizzly Bears"));
                let y = unit(&mut g, A);
                fund(&mut g, "1");
                let a = options(&g, x).remove(0);
                act(&mut g, A, a, &mut Aim(Target::Object(y))).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&b));
                assert!(g.object_has_static_ability_id(
                    y,
                    ironsmith::static_abilities::StaticAbilityId::Indestructible
                ));
            }
            21515 => {
                for _ in 0..2 {
                    place(&mut g, &piece(&[Creature]), A, G);
                }
                fund(&mut g, "4bb");
                attack_one(&mut g, x);
                choose(&mut g, true);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            }
            21555 => {
                let y = place(&mut g, &real("Opt"), A, X);
                g.add_exiled_with_source_link(x, y);
                let k = key(&g, y);
                attack_one(&mut g, x);
                choose(&mut g, true);
                let z = get(&g, k, H);
                fund(&mut g, "u");
                assert!(legal(&g, z));
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            }
            21648 | 21649 => {
                let y = add(&mut g, A, &real("Forest"));
                let d = real("Forest");
                let z = if alt {
                    g.create_token_object_from_definition(&d, B, F)
                } else {
                    add(&mut g, B, &d)
                };
                for _ in 0..3 {
                    top(&mut g, A, &real("Forest"));
                }
                attack_one(&mut g, x);
                decide(&mut g, &mut Select(vec![y, z]));
                assert!(!g.battlefield.contains(&y) && !g.battlefield.contains(&z));
                assert_eq!(g.player(A).unwrap().hand.len(), if alt { 1 } else { 2 });
            }
            21659 | 21660 => {
                let y = if c.id == 21659 {
                    let b = add(&mut g, A, &real("Ornithopter"));
                    arrive(&mut g, A, &piece(&[Enchantment]));
                    b
                } else {
                    arrive(&mut g, A, &piece(&[Creature, Enchantment]))
                };
                target(&mut g, Target::Object(y));
                resolve(&mut g);
                assert_eq!(g.counter_count(y, Plus), 1);
            }
            21791 | 21792 => {
                let y = unit(&mut g, A);
                let z = alt.then(|| unit(&mut g, B));
                step(&mut g, false);
                assert_eq!(g.stack.len(), usize::from(alt));
                if let Some(z) = z {
                    assert_eq!(
                        g.stack[0].targets,
                        vec![Target::Object(y), Target::Object(z)]
                    );
                    resolve(&mut g);
                    assert_eq!(g.counter_count(z, Plus), 3);
                }
                assert_eq!(g.counter_count(y, Plus), if alt { 3 } else { 0 });
            }
            21836 | 21838 => {
                let d = match c.id {
                    21838 => real("Smuggler's Copter"),
                    _ => piece(&[Creature, if alt { Artifact } else { Enchantment }]),
                };
                let y = place(&mut g, &d, A, G);
                let k = key(&g, y);
                ability(&mut g, x, false, 0, vec![Target::Object(y)]);
                resolve(&mut g);
                let z = get(&g, k, F);
                stat(&g, z, 1, 1);
                if c.id == 21838 {
                    if alt {
                        animate(&mut g, z);
                        stat(&g, z, 3, 3);
                    } else {
                        change(&mut g, z, Modification::AddCardTypes(vec![Creature]));
                        stat(&g, z, 1, 1);
                    }
                }
            }
            21888 => {
                g.add_counters(x, CounterType::MinusOneMinusOne, 3).unwrap();
                attack_one(&mut g, x);
                if alt {
                    die(&mut g, x);
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 21 });
            }
            21967 => {
                if alt {
                    for _ in 0..2 {
                        add(&mut g, A, &real("Prodigal Sorcerer"));
                    }
                }
                top(&mut g, A, &real("Forest"));
                die(&mut g, x);
                let q = pending(&mut g);
                assert_eq!(hits(&q, x), usize::from(alt));
                stack(&mut g, q);
                finish(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
struct Number(u32);
impl DecisionMaker for Number {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        assert!((c.min..=c.max).contains(&self.0));
        self.0
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        vec![
            c.options
                .iter()
                .find(|v| v.legal && v.index == self.0 as usize)
                .unwrap()
                .index,
        ]
    }
}
fn spells(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            21406 => {
                let y = add(
                    &mut g,
                    A,
                    &real(if alt {
                        "Kami of Ancient Law"
                    } else {
                        "Grizzly Bears"
                    }),
                );
                let k = key(&g, y);
                if !alt {
                    change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Spirit]));
                }
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                resolve(&mut g);
                let z = get(&g, k, F);
                assert_eq!(g.counter_count(z, Plus), u32::from(alt));
            }
            21538 => {
                top(&mut g, B, &real("Forest"));
                let y = add(&mut g, B, &real("Raging Goblin"));
                let k = key(&g, y);
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                choose(&mut g, alt);
                let z = get(&g, k, Zone::Library);
                assert_eq!(g.player(B).unwrap().library[usize::from(!alt)], z);
            }
            21670 => {
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "2w");
                assert!(!legal(&g, s));
                unit(&mut g, B);
                play(&mut g, s);
                unit(&mut g, A);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 3);
            }
            21672 => {
                let y = unit(&mut g, if alt { A } else { B });
                g.add_counters(y, Plus, 1).unwrap();
                top(&mut g, A, &real("Forest"));
                cast(&mut g, &c.def, A, vec![]);
                struct Remove;
                impl DecisionMaker for Remove {
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        assert_eq!((c.min, c.max), (0, 1));
                        1
                    }
                    fn decide_counters(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::CountersContext,
                    ) -> Vec<(CounterType, u32)> {
                        assert!(c.available_counters.contains(&(Plus, 1)));
                        vec![(Plus, 1)]
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        Choose(true).decide_objects(g, c)
                    }
                }
                decide(&mut g, &mut Remove);
                assert_eq!(g.counter_count(y, Plus), 0);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().life, 19);
            }
            21712 | 21713 => {
                for z in [G, H, X, S, Zone::Library] {
                    let y = place(&mut g, &c.def, A, z);
                    assert_eq!(g.current_colors(y), Some(ironsmith::ColorSet::BLUE));
                    assert!(g.object_has_card_type(y, Instant));
                    assert!(g.current_subtypes(y).unwrap().contains(&Subtype::Arcane));
                }
            }
            21734 => {
                cast(&mut g, &c.def, A, vec![]);
                resolve(&mut g);
                let p = if alt { A } else { B };
                assert!(g.concede_game(p).unwrap());
                assert!(g.player(p).unwrap().has_lost);
            }
            21860 => {
                let y = unit(&mut g, A);
                attack_one(&mut g, y);
                let s = place(&mut g, &c.def, B, S);
                g.push_to_stack(
                    StackEntry::new(s, B)
                        .with_targets(vec![Target::Object(y)])
                        .with_x(2),
                );
                fund(&mut g, "2");
                choose(&mut g, alt);
                assert_eq!(g.battlefield.contains(&y), alt);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 0 } else { 2 }
                );
            }
            21889 => {
                let y = unit(&mut g, B);
                fund(&mut g, "uuugg");
                let s = place(&mut g, &c.def, A, H);
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Aim(Target::Object(y))).unwrap();
                if alt {
                    mutate(&mut g, y, 2);
                }
                resolve(&mut g);
                assert_eq!(g.current_controller(y), Some(if alt { B } else { A }));
            }
            21981 => {
                let y = unit(&mut g, A);
                let z = creature(&mut g, "Giant", 10, 10);
                cast(&mut g, &c.def, A, vec![]);
                decide(&mut g, &mut Number(if alt { 10 } else { 0 }));
                assert_eq!(g.battlefield.contains(&y), alt);
                assert!(!g.battlefield.contains(&z));
            }
            22060 => {
                let y = place(&mut g, &real("Opt"), A, G);
                let s = cast(&mut g, &c.def, A, vec![]);
                let k = key(&g, s);
                choose(&mut g, false);
                get(&g, k, X);
                assert_eq!(g.object(y).unwrap().zone, G);
                stat(&g, tokens(&g)[0], 1, 1);
            }
            _ => unreachable!(),
        }
    }
}
fn harm(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    match c.id {
        21708 => {
            add(&mut g, A, &real("Furnace of Rath"));
            effect(
                &mut g,
                x,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
            );
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        21711 => {
            let y = unit(&mut g, B);
            effect(
                &mut g,
                x,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
            );
            assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 1);
            cast(&mut g, &real("Shock"), A, vec![Target::Object(y)]);
            resolve(&mut g);
            assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 3);
            assert_eq!(g.damage_on(y), 0);
        }
        21868 => {
            let y = add(&mut g, B, &real("Silver Knight"));
            assert!(!ironsmith::can_block(
                g.object(y).unwrap(),
                g.object(x).unwrap(),
                &g
            ));
            effect(
                &mut g,
                x,
                Effect::deal_damage(2, ChooseSpec::SpecificObject(y)),
            );
            assert_eq!(g.damage_on(y), 2);
        }
        21694 => {
            let y = unit(&mut g, A);
            g.object_mut(x).unwrap().apply_bestow_cast_overlay();
            attach(&mut g, x, y);
            let n = g.current_power(y).unwrap();
            ability(&mut g, x, true, 0, vec![]);
            resolve(&mut g);
            assert_eq!(g.current_power(y), Some(n + 1));
            die(&mut g, y);
            sba(&mut g);
            stat(&g, x, 1, 1);
        }
        _ => unreachable!(),
    }
}
fn later(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            21600 | 21601 => {
                add(&mut g, A, &c.def);
                for i in [0, 2] {
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Upkeep);
                    g.mark_upkeep_began(A);
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Number(i)).unwrap();
                    assert_eq!(g.stack[0].chosen_modes, Some(vec![i as usize]));
                    resolve(&mut g);
                    g.turn.turn_number += 2;
                }
                assert_eq!(g.player(A).unwrap().life, 22);
                assert_eq!(g.player(B).unwrap().life, 19);
            }
            21772 => {
                cast(&mut g, &real("Raise the Alarm"), A, vec![]);
                resolve(&mut g);
                let ts = tokens(&g);
                assert_eq!(g.current_name(ts[0]).as_deref(), Some("Soldier Token"));
                let x = cast(&mut g, &c.def, A, vec![]);
                let k = key(&g, x);
                decide(&mut g, &mut Select(vec![ts[0]]));
                let y = get(&g, k, F);
                assert_eq!(g.current_name(y), g.current_name(ts[0]));
                g.remove_summoning_sickness(y);
                fund(&mut g, "ub");
                let a = options(&g, y).remove(0);
                act(&mut g, A, a, &mut Aim(Target::Object(ts[1]))).unwrap();
                resolve(&mut g);
                assert!(!g.battlefield.contains(&ts[1]));
            }
            21807 | 21810 => {
                let x = add(&mut g, A, &c.def);
                unit(&mut g, A);
                let y = top(&mut g, A, &real("Grizzly Bears"));
                let k = key(&g, y);
                let pay = alt || c.id == 21807;
                fund(&mut g, if pay { "2g" } else { "1" });
                use_one(&mut g, x);
                if c.id == 21807 && !alt {
                    decide(&mut g, &mut DeclineCast);
                } else {
                    choose(&mut g, true);
                }
                if alt {
                    get(&g, k, S);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                    resolve(&mut g);
                    get(&g, k, F);
                } else {
                    let z = get(&g, k, X);
                    fund(&mut g, "1g");
                    assert!(!legal(&g, z));
                }
            }
            21854 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                let b = unit(&mut g, B);
                let l = add(&mut g, A, &real("Forest"));
                change(&mut g, l, Modification::AddSubtypes(vec![Subtype::Island]));
                add(&mut g, B, &real(if alt { "Forest" } else { "Island" }));
                let a = options(&g, x).remove(0);
                act(&mut g, A, a, &mut Aim(Target::Object(y))).unwrap();
                resolve(&mut g);
                assert!(!g.battlefield.contains(&l));
                assert!(!ironsmith::can_block(
                    g.object(y).unwrap(),
                    g.object(b).unwrap(),
                    &g
                ));
            }
            21864 => {
                let d = real("Isamaru, Hound of Konda");
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, B, &d);
                let k = key(&g, y);
                if alt {
                    g.set_as_commander(y, B);
                }
                ability(&mut g, x, false, 0, vec![Target::Object(y)]);
                resolve(&mut g);
                get(&g, k, X);
                ironsmith::rules::state_based::apply_state_based_actions_with(
                    &mut g,
                    &mut Choose(true),
                )
                .unwrap();
                get(&g, k, if alt { Zone::Command } else { X });
                let z = place(&mut g, &d, A, H);
                fund(&mut g, "w");
                assert_eq!(legal(&g, z), alt);
            }
            21899 => {
                let y = unit(&mut g, A);
                let x = add(&mut g, A, &c.def);
                die(&mut g, x);
                target(&mut g, Target::Object(y));
                resolve(&mut g);
                let z = die(&mut g, y);
                let k = key(&g, z);
                target(&mut g, Target::Object(z));
                resolve(&mut g);
                get(&g, k, H);
            }
            _ => unreachable!(),
        }
    }
}
struct DeclineCast;
impl DecisionMaker for DeclineCast {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        Choose(true).decide_objects(g, c)
    }
}
struct Order {
    reverse: bool,
    first: Option<ObjectId>,
}
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let legal = c
            .options
            .iter()
            .filter(|v| v.legal && v.object_id.is_some())
            .collect::<Vec<_>>();
        if legal.len() == 2 {
            let v = legal[usize::from(self.reverse)];
            self.first = v.object_id;
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn essences(c: &Case) {
    for reverse in [false, true] {
        let mut g = game();
        let a = add(&mut g, A, &c.def);
        let mut d = c.def.clone();
        d.card.name = "Another Essence".into();
        let b = add(&mut g, A, &d);
        let x = cast(&mut g, &piece(&[Creature]), A, vec![]);
        let k = key(&g, x);
        let mut order = Order {
            reverse,
            first: None,
        };
        decide(&mut g, &mut order);
        let first = order.first.expect("choice of two applicable copy effects");
        assert!([a, b].contains(&first));
        let y = get(&g, k, F);
        assert_eq!(
            g.current_name(y),
            g.current_name(if first == a { b } else { a })
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "chariot" => chariot(c),
        "front" => front(c),
        "copies" => copies(c),
        "essences" => essences(c),
        "triggers" => triggers(c),
        "spells" => spells(c),
        "harm" => harm(c),
        "later" => later(c),
        _ => unreachable!(),
    }
}
