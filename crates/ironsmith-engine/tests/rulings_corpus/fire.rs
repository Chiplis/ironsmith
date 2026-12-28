//! Ruling probes from Eye of Ojer Taq and Fateful Handoff through Filigree Angel.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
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
struct Select(Vec<ObjectId>);
impl DecisionMaker for Select {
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
fn deal(g: &mut GameState, t: &CombatState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let events = ironsmith::execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, q);
}
fn block_many(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ids
        .iter()
        .map(|&blocker| ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut co, &mut q, &ds, B).unwrap();
    g.combat = Some(co);
    q
}
fn basic(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &real("Forest"))
}
fn pending_to_stack(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
}
fn activate(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn options(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).remove(0);
    act(g, A, a, &mut First).unwrap();
}
struct Word(&'static str);
impl DecisionMaker for Word {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|v| v.legal && v.description.to_lowercase().contains(self.0))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn fire_step(g: &mut GameState, phase: Phase, step: Step) -> TriggerQueue {
    g.turn.phase = phase;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn early(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            22250 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let x = add(&mut g, A, &c.def);
                let k = key(&g, x);
                let d = real(if alt {
                    "Snow-Covered Forest"
                } else {
                    "Ornithopter"
                });
                let y = place(&mut g, &d, A, G);
                let z = place(&mut g, &d, A, G);
                fund(&mut g, "6");
                let a = activate(&g, x).remove(0);
                act(&mut g, A, a, &mut Select(vec![y, z])).unwrap();
                decide(&mut g, &mut Word(if alt { "land" } else { "artifact" }));
                let b = get(&g, k, F);
                assert_eq!(g.current_name(b).as_deref(), Some("Apex Observatory"));
                assert_eq!(
                    g.chosen_card_type(b),
                    Some(if alt { Land } else { Artifact })
                );
            }
            22927 => {
                let s = place(&mut g, &real("Steel Seraph"), A, H);
                let k = key(&g, s);
                fund(&mut g, if alt { "1ww" } else { "6" });
                play(&mut g, s);
                resolve(&mut g);
                let y = get(&g, k, F);
                for _ in 0..7 {
                    top(&mut g, A, &real("Forest"));
                }
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), if alt { 3 } else { 6 });
                assert_eq!(g.current_controller(y), Some(B));
            }
            22967..=22969 => {
                add(&mut g, B, &c.def);
                if c.id == 22967 {
                    add(&mut g, B, &c.def);
                }
                step(&mut g, false);
                let n = if c.id == 22967 { 2 } else { 1 };
                assert_eq!(g.stack.len(), n);
                for _ in 0..n {
                    decide(&mut g, &mut Word(if alt { "combat" } else { "main" }));
                }
                assert_eq!(
                    g.turn_store.skip_current_turn_main_phases.contains(&A),
                    !alt
                );
                assert_eq!(
                    g.turn_store.skip_current_turn_combat_phases.contains(&A),
                    alt
                );
                assert!(!g.player_skips_draw_step(A));
            }
            22982 => {
                let d = real("Daring Buccaneer");
                let y = alt.then(|| add(&mut g, A, &d));
                let x = arrive(&mut g, A, &c.def);
                let q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                stack(&mut g, q);
                if let Some(y) = y {
                    die(&mut g, y);
                } else {
                    add(&mut g, A, &d);
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 18 } else { 20 });
            }
            22983 | 22984 => {
                let x = add(&mut g, A, &c.def);
                fund(&mut g, "4");
                let y = (alt || c.id == 22984).then(|| add(&mut g, A, &real("Daring Buccaneer")));
                attack_one(&mut g, x);
                assert_eq!(g.stack.len(), usize::from(y.is_some()));
                if let Some(y) = y {
                    if c.id == 22983 {
                        die(&mut g, y);
                    }
                    choose(&mut g, true);
                }
                assert_eq!(tokens(&g).len(), usize::from(c.id == 22984));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if c.id == 22984 { 2 } else { 4 }
                );
            }
            22987 => {
                let x = add(&mut g, A, &c.def);
                add(&mut g, A, &piece(&[Artifact]));
                attack_one(&mut g, x);
                if alt {
                    let src = add(&mut g, A, &real("Reconnaissance"));
                    ability(&mut g, src, true, 0, vec![Target::Object(x)]);
                    resolve(&mut g);
                    assert!(g.combat.as_ref().unwrap().attackers.is_empty());
                } else {
                    die(&mut g, x);
                }
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 19 });
            }
            23016 => {
                let s = place(&mut g, &real("Stonecoil Serpent"), A, S);
                g.push_to_stack(StackEntry::new(s, A).with_x(5));
                let k = key(&g, s);
                resolve(&mut g);
                let y = get(&g, k, F);
                let z = add(&mut g, A, &real("Grizzly Bears"));
                add(&mut g, A, &c.def);
                let spell = place(&mut g, &real("Giant Growth"), A, S);
                let d = real("Giant Growth");
                let r = requirements(&g, d.spell_effect.as_ref().unwrap(), A, Some(spell), None);
                assert!(r[0].legal_targets.contains(&Target::Object(y)));
                assert!(!r[0].legal_targets.contains(&Target::Object(z)));
            }
            23029 => {
                let x = add(&mut g, A, &c.def);
                for _ in 0..if alt { 2 } else { 1 } {
                    arrive(&mut g, A, &piece(&[Enchantment]));
                    pending_to_stack(&mut g);
                    resolve(&mut g);
                }
                attack_one(&mut g, x);
                let p = g.current_power(x).unwrap();
                let co = g.combat.clone().unwrap();
                ironsmith::execute_combat_damage_step(&mut g, &co, true);
                deal(&mut g, &co);
                assert_eq!(g.player(B).unwrap().life, 20 - 2 * p);
            }
            23033 | 23034 => {
                use ironsmith::SpecialAction::{Plot, PlotGranted};
                add(&mut g, A, &c.def);
                let z = top(&mut g, A, &real("Grizzly Bears"));
                let card_id = top(&mut g, A, &real("Spinewoods Paladin"));
                let k = key(&g, card_id);
                fund(&mut g, "4g");
                let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
                for a in [Plot { card_id }, PlotGranted { card_id }] {
                    assert!(actions.contains(&LegalAction::SpecialAction(a)));
                }
                assert!(!actions.contains(&LegalAction::SpecialAction(Plot { card_id: z })));
                ironsmith::special_actions::perform(
                    if alt {
                        PlotGranted { card_id }
                    } else {
                        Plot { card_id }
                    },
                    &mut g,
                    A,
                    &mut First,
                )
                .unwrap();
                let y = get(&g, k, X);
                assert!(g.is_plotted_by(y, A));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(!alt));
                assert_eq!(g.player(A).unwrap().library.last(), Some(&z));
            }
            23059 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, B, &real("Air Elemental"));
                attack_one(&mut g, x);
                resolve(&mut g);
                let flying = ironsmith::static_abilities::StaticAbilityId::Flying;
                assert!(!g.current_has_static_ability_id(y, flying));
                cast(&mut g, &real("Jump Scare"), B, vec![Target::Object(y)]);
                resolve(&mut g);
                assert!(g.current_has_static_ability_id(y, flying));
            }
            23084 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, if alt { B } else { A });
                let z = unit(&mut g, A);
                g.add_counters(y, CounterType::Stun, 1).unwrap();
                effect(
                    &mut g,
                    x,
                    Effect::move_counters(
                        CounterType::Stun,
                        1,
                        ChooseSpec::SpecificObject(y),
                        ChooseSpec::SpecificObject(z),
                    ),
                );
                assert_eq!(g.counter_count(y, CounterType::Stun), u32::from(alt));
                assert_eq!(g.counter_count(z, CounterType::Stun), u32::from(!alt));
            }
            23086 => {
                let y = add(&mut g, A, &real("Pili-Pala"));
                g.remove_summoning_sickness(y);
                g.tap(y);
                g.add_counters(y, CounterType::Stun, 1).unwrap();
                if alt {
                    add(&mut g, B, &c.def);
                }
                fund(&mut g, "2");
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                assert_eq!(g.can_have_counter_type_removed(y, CounterType::Stun), !alt);
                let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
                assert_eq!(
                    actions.iter().any(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==y)
                    ),
                    !alt
                );
            }
            _ => unreachable!(),
        }
    }
}
fn mid(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            23111 | 23112 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attach(&mut g, x, y);
                let z = unit(&mut g, A);
                let b = unit(&mut g, B);
                declare(&mut g, &[y, z], AttackTarget::Player(B));
                if c.id == 23111 {
                    block_many(&mut g, y, &[b]);
                }
                ability(&mut g, y, true, 0, vec![Target::Object(b)]);
                resolve(&mut g);
                if c.id == 23111 {
                    assert_eq!(
                        g.combat.as_ref().unwrap().blockers.get(&y).unwrap(),
                        &vec![b]
                    );
                } else {
                    assert!(!g.can_block_attacker(b, y));
                    assert!(g.can_block_attacker(b, z));
                    block_many(&mut g, z, &[b]);
                }
            }
            23114 => {
                let d = real("Vampire Nighthawk");
                let y = add(&mut g, A, &d);
                let z = unit(&mut g, B);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "1b");
                assert!(!legal(&g, s));
                add(&mut g, A, &d);
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Aim(Target::Object(z))).unwrap();
                die(&mut g, y);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&z));
                assert_eq!(g.player(A).unwrap().life, 24);
            }
            23129 => {
                let y = unit(&mut g, A);
                let s = place(&mut g, &c.def, A, H);
                let k = key(&g, s);
                fund(&mut g, "3bb");
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Select(vec![y])).unwrap();
                assert!(g.is_tapped(y));
                decide(&mut g, &mut Select(vec![y]));
                let x = get(&g, k, F);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.counter_count(x, Plus), 2);
            }
            23163..=23165 => {
                use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
                let x = add(&mut g, A, &c.def);
                let (d, p, z) = match c.id {
                    23163 => ("Avatar's Wrath", A, H),
                    23164 => ("Reckless Charge", A, G),
                    _ => ("Giant Growth", B, X),
                };
                let s = place(&mut g, &real(d), p, z);
                let k = key(&g, s);
                if p == B {
                    g.effect_store.grant_registry.grant_play_from_to_card(
                        s,
                        z,
                        A,
                        PlayFromConstraints::default(),
                        GrantSource::Effect {
                            source_id: x,
                            expires_end_of_turn: g.turn.turn_number,
                        },
                    );
                }
                fund(&mut g, "6wwrrg");
                let a = action(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Aim(Target::Object(x))).unwrap();
                if g.stack.len() == 1 {
                    pending_to_stack(&mut g);
                }
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                decide(&mut g, &mut Word("feather"));
                get(&g, k, if p == B { G } else { X });
                step(&mut g, true);
                finish(&mut g);
                get(
                    &g,
                    k,
                    match c.id {
                        23163 => X,
                        23164 => H,
                        _ => G,
                    },
                );
            }
            23174 => {
                let mut g = three();
                add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                top(&mut g, B, &real("Forest"));
                die(&mut g, y);
                pending_to_stack(&mut g);
                assert_eq!(g.stack.len(), 1);
                g.concede_game(A).unwrap();
                assert!(g.stack.is_empty());
                assert!(g.player(B).unwrap().hand.is_empty());
            }
            23194 => {
                add(&mut g, A, &c.def);
                step(&mut g, true);
                assert_eq!(g.stack.len(), 1);
                let y = unit(&mut g, A);
                choose(&mut g, alt);
                assert_eq!(g.battlefield.contains(&y), !alt);
                assert_eq!(tokens(&g).len(), if alt { 4 } else { 0 });
            }
            23235 | 23236 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, A, &real("White Knight"));
                let z = add(&mut g, A, &real("Grizzly Bears"));
                attach(&mut g, x, y);
                if c.id == 23236 {
                    cast(&mut g, &real("Wrath of God"), A, vec![]);
                    resolve(&mut g);
                    assert!(g.battlefield.contains(&y));
                    assert!(!g.battlefield.contains(&z));
                    assert!(!g.battlefield.contains(&x));
                } else {
                    declare(&mut g, &[y, z], AttackTarget::Player(B));
                    let co = g.combat.clone().unwrap();
                    g.turn.step = Some(Step::CombatDamage);
                    ironsmith::execute_combat_damage_step(&mut g, &co, true);
                    assert_eq!(g.player(A).unwrap().life, 22);
                    ability(&mut g, x, true, 0, vec![Target::Object(z)]);
                    resolve(&mut g);
                    deal(&mut g, &co);
                    assert_eq!(g.player(A).unwrap().life, 24);
                }
            }
            23252 | 23255 => {
                add(&mut g, A, &c.def);
                let x = add(
                    &mut g,
                    A,
                    &real(if c.id == 23252 {
                        "Vampire Nighthawk"
                    } else {
                        "Charging Tuskodon"
                    }),
                );
                add(&mut g, A, &real("Ajani's Pridemate"));
                attack_one(&mut g, x);
                let co = g.combat.clone().unwrap();
                deal(&mut g, &co);
                if c.id == 23252 {
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.player(A).unwrap().life, 22);
                } else {
                    assert_eq!(g.player(B).unwrap().life, 12);
                }
            }
            23284 => {
                let x = add(&mut g, A, &c.def);
                let y = die(&mut g, x);
                let k = key(&g, y);
                pending_to_stack(&mut g);
                if alt {
                    let z = g.move_object_by_effect(y, H).unwrap();
                    die(&mut g, z);
                }
                resolve(&mut g);
                get(&g, k, if alt { G } else { Zone::Library });
            }
            23320 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, A, &real("Pacifism"));
                attach(&mut g, y, x);
                if alt {
                    cast(&mut g, &real("Planar Cleansing"), A, vec![]);
                    resolve(&mut g);
                } else {
                    die(&mut g, x);
                    sba(&mut g);
                }
                assert_eq!(hits(&pending(&mut g), x), usize::from(alt));
            }
            23333 => {
                for n in 0..=2 {
                    let mut g = game();
                    let x = add(&mut g, A, &c.def);
                    g.remove_summoning_sickness(x);
                    let ids = [
                        add(&mut g, A, &real("Swamp")),
                        add(&mut g, A, &real("Swamp")),
                    ];
                    let a = activate(&g, x).remove(0);
                    act(&mut g, A, a, &mut Select(ids[..n].to_vec())).unwrap();
                    assert_eq!(g.stack[0].targets.len(), n);
                    resolve(&mut g);
                    for (i, &y) in ids.iter().enumerate() {
                        assert_eq!(g.object_has_card_type(y, Creature), i < n);
                    }
                }
            }
            23352 | 23353 => {
                for _ in 0..5 {
                    top(&mut g, A, &real("Forest"));
                }
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "gg");
                play(&mut g, s);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g);
                let x = unit(&mut g, A);
                let y = unit(&mut g, B);
                if c.id == 23353 {
                    step(&mut g, true);
                    assert!(g.stack.is_empty());
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    g.turn.turn_number += 1;
                }
                g.mark_combat_phase_started();
                let mut q = fire_step(&mut g, Phase::Combat, Step::BeginCombat);
                if c.id == 23352 {
                    assert_eq!(q.entries.len(), 1, "delayed combat trigger not queued");
                }
                // The delayed ability requests the optional damage recipient first.
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Select(vec![y, x])).unwrap();
                if c.id == 23353 {
                    assert!(g.stack.is_empty());
                } else {
                    assert_eq!(
                        g.stack[0].targets,
                        vec![Target::Object(y), Target::Object(x)]
                    );
                    resolve(&mut g);
                    assert_eq!(g.damage_on(y), 1);
                }
            }
            23396 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                ability(&mut g, x, false, 0, vec![Target::Player(B)]);
                g.add_counters(y, Plus, 2).unwrap();
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 2);
            }
            _ => unreachable!(),
        }
    }
}
fn wheel(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let p = c.def.spell_effect.as_ref().unwrap();
    let targets = |g: &GameState, x: ObjectId| {
        requirements(g, p, A, Some(x), None)[0]
            .legal_targets
            .clone()
    };
    assert!(targets(&g, x).is_empty());
    let y = unit(&mut g, B);
    assert_eq!(targets(&g, x), vec![Target::Object(y)]);
    let req = requirements(&g, p, A, Some(x), None);
    assert!(build_target_assignments(&req, &[], 0).is_err());
    let mut e = StackEntry::ability(x, A, p.clone());
    e.targets = vec![Target::Object(y)];
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    resolve(&mut g);
    assert!(g.is_phased_out(y));
    g.release_visit_roll_phase_out_holds(A, 3);
    g.phase_in(y);
    assert!(!g.is_phased_out(y));
    assert!(!targets(&g, x).contains(&Target::Object(y)));
    match c.id {
        23401 => {
            let z = add(&mut g, A, &c.def);
            assert!(targets(&g, z).contains(&Target::Object(y)));
        }
        23406 => {
            let z = die(&mut g, y);
            let t = g.move_object_by_effect(z, F).unwrap();
            assert!(targets(&g, x).contains(&Target::Object(t)));
        }
        _ => assert!(g.was_phased_out_with_source(x, y)),
    }
}
fn late(c: &Case) {
    let mut life = vec![];
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            23444 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                die(&mut g, x);
                target(&mut g, Target::Object(y));
                let witch = alt.then(|| add(&mut g, A, &real("Bogbrew Witch")));
                resolve(&mut g);
                if let Some(w) = witch {
                    die(&mut g, w);
                } else {
                    add(&mut g, A, &real("Bogbrew Witch"));
                }
                g.refresh_continuous_state().unwrap();
                let n = if alt { 4 } else { 1 };
                stat(&g, y, 1 - n, 4 - n);
            }
            23446 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attach(&mut g, x, y);
                let q = fire_step(&mut g, Phase::Beginning, Step::Upkeep);
                assert_eq!(hits(&q, x), 2);
                stack(&mut g, q);
                if alt {
                    g.stack.reverse();
                }
                while !g.stack.is_empty() {
                    choose(&mut g, true);
                }
                life.push(g.player(A).unwrap().life);
                if alt {
                    life.sort();
                    assert_eq!(life, vec![19, 20]);
                }
            }
            23448 | 23450 => {
                let x = add(&mut g, A, &c.def);
                let k = key(&g, x);
                if c.id == 23448 {
                    let s = cast(&mut g, &real("Disenchant"), A, vec![Target::Object(x)]);
                    let z = key(&g, s);
                    resolve(&mut g);
                    get(&g, z, G);
                } else {
                    fund(&mut g, "1r");
                    options(&mut g, x);
                    resolve(&mut g);
                }
                get(&g, k, X);
            }
            23453 => {
                let y = unit(&mut g, A);
                if alt {
                    place(&mut g, &real("Forest"), A, G);
                }
                cast(&mut g, &c.def, A, vec![Target::Object(y)]);
                resolve(&mut g);
                let n = i32::from(alt);
                stat(&g, y, 1 - n, 4 - n);
            }
            23457 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                step(&mut g, false);
                fund(&mut g, "1");
                if alt {
                    unit(&mut g, A);
                } else {
                    die(&mut g, y);
                }
                choose(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
            23522 => {
                let mut g = three();
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                let k = key(&g, y);
                ability(&mut g, x, false, 0, vec![Target::Object(y)]);
                choose(&mut g, true);
                get(&g, k, X);
                g.concede_game(A).unwrap();
                pending_to_stack(&mut g);
                finish(&mut g);
                get(&g, k, X);
            }
            23527 => {
                let x = add(&mut g, A, &c.def);
                let y = place(&mut g, &real("Tranquil Thicket"), B, H);
                let k = key(&g, y);
                attack_one(&mut g, x);
                let co = g.combat.clone().unwrap();
                deal(&mut g, &co);
                resolve(&mut g);
                let z = get(&g, k, X);
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                fund(&mut g, "g");
                assert!(activate(&g, z).is_empty());
                play(&mut g, z);
                get(&g, k, F);
            }
            23536 => {
                let x = add(&mut g, A, &c.def);
                let p = if alt { B } else { A };
                let s = place(&mut g, &real("Shock"), p, S);
                let d = real("Shock");
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                let req = requirements(&g, d.spell_effect.as_ref().unwrap(), p, Some(s), None);
                assert_eq!(req[0].legal_targets.contains(&Target::Object(x)), !alt);
                g.move_object_by_effect(s, G).unwrap();
                cast(&mut g, &real("Pyroclasm"), B, vec![]);
                resolve(&mut g);
                assert_eq!(g.damage_on(x), 2);
            }
            23564 | 23565 => {
                let x = add(&mut g, A, &c.def);
                let y = add(
                    &mut g,
                    A,
                    &real(if c.id == 23564 {
                        "Shivan Dragon"
                    } else {
                        "Crackleburr"
                    }),
                );
                fund(&mut g, "2");
                let a = activate(&g, x).remove(0);
                act(&mut g, A, a, &mut Aim(Target::Player(B))).unwrap();
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            23571 => {
                add(&mut g, B, &real("Guardian Seraph"));
                let s = place(&mut g, &c.def, A, S);
                g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![1, 1, 1])));
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 17);
            }
            23662 => {
                let x = add(&mut g, A, &c.def);
                add(&mut g, A, &piece(&[Artifact]));
                ability(&mut g, x, false, 0, vec![]);
                if alt {
                    die(&mut g, x);
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 23 } else { 26 });
            }
            _ => unreachable!(),
        }
    }
}
fn storm(c: &Case) {
    let mut g = game();
    for _ in 0..2 {
        let s = place(&mut g, &real("Ornithopter"), A, H);
        play(&mut g, s);
        resolve(&mut g);
    }
    let x = if c.id == 23579 {
        add(&mut g, A, &real("Witherbloom Apprentice"))
    } else {
        unit(&mut g, B)
    };
    for _ in 0..4 {
        top(&mut g, A, &real("Grizzly Bears"));
    }
    place(&mut g, &real("Grizzly Bears"), A, H);
    let s = place(&mut g, &c.def, A, H);
    fund(&mut g, "4r");
    play(&mut g, s);
    if g.stack.len() == 1 {
        pending_to_stack(&mut g);
    }
    if c.id == 23579 {
        finish(&mut g);
        pending_to_stack(&mut g);
        finish(&mut g);
        assert_eq!(g.player(B).unwrap().life, 17);
    } else {
        resolve(&mut g);
        assert_eq!(g.stack.len(), 3);
        for i in 0..2 {
            resolve(&mut g);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(Target::Object(x))).unwrap();
            assert_eq!(g.stack.len(), 3 - i);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            resolve(&mut g);
            assert_eq!(g.damage_on(x), 2 * (i + 1) as u32);
        }
    }
}
fn gambit(c: &Case) {
    use ironsmith_core::CoinFace::{Heads, Tails};
    struct Stop(u32);
    impl DecisionMaker for Stop {
        fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
            c.can_accept && g.turn_store.turn_history.completed_coin_flip_count(A) < self.0
        }
        fn decide_options(&mut self, _: &GameState, _: &SelectOptionsContext) -> Vec<usize> {
            vec![0]
        }
    }
    let steps: &[u32] = match c.id {
        23585 => &[1, 2],
        23586 => &[3],
        _ => &[4],
    };
    for &n in steps {
        let mut g = game();
        let y = unit(&mut g, A);
        let z = basic(&mut g, A);
        g.tap(z);
        for _ in 0..10 {
            top(&mut g, A, &real("Forest"));
        }
        for i in 1..=n {
            g.force_next_coin_flip(if i == 4 { Tails } else { Heads });
        }
        cast(&mut g, &c.def, A, vec![Target::Object(y)]);
        decide(&mut g, &mut Stop(if n == 4 { 5 } else { n }));
        assert_eq!(
            g.turn_store.turn_history.completed_coin_flip_count(A) as u32,
            n
        );
        assert_eq!(g.damage_on(y), if n == 4 { 0 } else { 3 });
        assert_eq!(
            g.player(B).unwrap().life,
            if n == 2 || n == 3 { 14 } else { 20 }
        );
        assert_eq!(g.player(A).unwrap().hand.len(), if n == 3 { 9 } else { 0 });
        assert_eq!(g.is_tapped(z), n != 3);
    }
}
struct Fire(Vec<Target>, bool);
impl DecisionMaker for Fire {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.0 {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.0.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        Choose(true).decide_options(g, c)
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        self.1 = true;
        assert_eq!((c.total, c.min_per_target), (10, 1));
        self.0.iter().cloned().zip([1, 8, 1]).collect()
    }
}
fn fight(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, B);
    let pw = add(&mut g, B, &real("Jace Beleren"));
    let before = g.counter_count(pw, CounterType::Loyalty);
    assert!(before > 1);
    let s = place(&mut g, &c.def, A, H);
    fund(&mut g, "7rr");
    let a = action(&g, A, s).unwrap();
    let mut dm = Fire(
        vec![Target::Object(x), Target::Player(B), Target::Object(pw)],
        false,
    );
    act(&mut g, A, a, &mut dm).unwrap();
    assert!(dm.1);
    assert_eq!(g.stack.last().unwrap().targets, dm.0);
    resolve(&mut g);
    assert_eq!(g.player(B).unwrap().life, 12);
    assert_eq!(g.damage_on(x), 1);
    assert_eq!(g.counter_count(pw, CounterType::Loyalty), before - 1);
}
fn class(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        g.set_class_level(x, 3);
        let y = unit(&mut g, A);
        let z = unit(&mut g, A);
        let b = unit(&mut g, B);
        let ids = if c.id == 23648 { vec![y, z] } else { vec![y] };
        for &v in &ids {
            g.remove_summoning_sickness(v);
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let mut q = TriggerQueue::new();
        let mut co = CombatState::default();
        let ds = ids
            .iter()
            .map(|&creature| AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            })
            .collect::<Vec<_>>();
        ironsmith::apply_attacker_declarations(&mut g, &mut co, &mut q, &ds).unwrap();
        g.combat = Some(co);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(Target::Object(b))).unwrap();
        assert_eq!(g.stack.len(), ids.len());
        finish(&mut g);
        for &v in &ids {
            assert!(g.must_block_attacker(b, v));
        }
        if c.id == 23645 {
            g.tap(b);
            block_many(&mut g, y, &[]);
            assert!(g.combat.as_ref().unwrap().blockers.is_empty());
        } else {
            let a = if alt { y } else { z };
            block_many(&mut g, a, &[b]);
            assert_eq!(g.combat.as_ref().unwrap().blockers.get(&a), Some(&vec![b]));
        }
    }
}
fn piles(c: &Case) {
    let mut g = game();
    add(&mut g, B, &c.def);
    let extra = c.id == 23627;
    if extra {
        add(&mut g, B, &c.def);
    }
    let a = unit(&mut g, A);
    let b = unit(&mut g, A);
    let z = unit(&mut g, A);
    let q = fire_step(&mut g, Phase::Combat, Step::BeginCombat);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1 + usize::from(extra));
    struct Pile(Vec<ObjectId>);
    impl DecisionMaker for Pile {
        fn decide_partition(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::PartitionContext,
        ) -> Vec<ObjectId> {
            self.0.clone()
        }
        fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            Select(self.0.clone()).decide_objects(g, c)
        }
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            vec![c.options.iter().find(|o| o.legal).unwrap().index]
        }
    }
    decide(&mut g, &mut Pile(vec![a, b]));
    assert!(g.can_attack(a) && g.can_attack(b) && !g.can_attack(z));
    if extra {
        decide(&mut g, &mut Pile(vec![b, z]));
        assert!(!g.can_attack(a) && g.can_attack(b) && !g.can_attack(z));
    }
    let new = unit(&mut g, A);
    g.remove_summoning_sickness(new);
    g.refresh_continuous_state().unwrap();
    assert!(!g.can_attack(new));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "mid" => mid(c),
        "wheel" => wheel(c),
        "late" => late(c),
        "storm" => storm(c),
        "gambit" => gambit(c),
        "fight" => fight(c),
        "piles" => piles(c),
        "class" => class(c),
        _ => unreachable!(),
    }
}
