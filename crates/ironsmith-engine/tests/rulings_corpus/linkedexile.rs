//! Exile durations, separate departure triggers, and new permanent identities.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::{AttachmentTarget::Object, ObjectKind},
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
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    match ty {
        CardType::Creature => b.power_toughness(PowerToughness::fixed(2, 3)),
        CardType::Instant | CardType::Sorcery => b.with_spell_effect(vec![Effect::gain_life(1)]),
        _ => b,
    }
    .build()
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
fn enters(g: &mut GameState, c: &Case, y: ObjectId) -> ObjectId {
    let src = arrive(g, A, &c.def);
    target(g, Target::Object(y));
    src
}
fn end(g: &mut GameState) {
    step(g, true);
    finish(g);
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
fn ring(c: &Case) {
    for early in [false, true] {
        let mut g = three();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        let d = if c.id == 59174 {
            real("Serra Angel")
        } else {
            real("Grizzly Bears")
        };
        let y = add(&mut g, B, &d);
        let k = g.object(y).unwrap().stable_id;
        if c.id == 59174 {
            assert!(g.set_face_down(y));
        }
        let src = enters(&mut g, c, y);
        if early {
            remove(&mut g, src);
        }
        resolve(&mut g);
        if early {
            assert!(g.battlefield.contains(&y));
            continue;
        }
        let ex = g.find_object_by_stable_id(k).unwrap();
        assert!(g.exile.contains(&ex));
        assert!(!g.battlefield.contains(&y));
        if c.id == 31572 {
            fund(&mut g, "1g");
            let a = action(&g, A, ex).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            remove(&mut g, src);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            control(&g, g.find_object_by_stable_id(k).unwrap(), A);
        } else {
            if matches!(c.id, 31570 | 34645) {
                assert!(g.leave_game(A).unwrap());
            } else {
                remove(&mut g, src);
            }
            pending(&mut g);
            let back = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(back, y);
            assert!(g.battlefield.contains(&back));
            control(&g, back, B);
            assert!(!g.is_face_down(back));
            assert_eq!(g.current_name(back).as_deref(), Some(d.card.name.as_str()));
            assert!(g.stack.is_empty());
        }
    }
}
fn binding(c: &Case) {
    let mut g = game();
    let d = real("Grizzly Bears");
    let x = add(&mut g, B, &d);
    let other = add(&mut g, B, &real("Llanowar Elves"));
    if c.id == 34642 {
        super::prepare::copy_as(&mut g, x, other);
    } else {
        let src = add(&mut g, A, &c.def);
        let land = add(&mut g, B, &real("Forest"));
        change(&mut g, land, Modification::SetCardTypes(vec![Artifact]));
        fire(&mut g, src, false, 0, Some(land));
        assert_eq!(g.exile.len(), 1);
        let h = place(&mut g, &real("Forest"), B, Zone::Hand);
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        assert!(action(&g, B, h).is_some());
        return;
    }
    let src = enters(&mut g, c, x);
    resolve(&mut g);
    let a = place(&mut g, &d, B, Zone::Hand);
    let b = place(&mut g, &real("Llanowar Elves"), B, Zone::Hand);
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    g.player_mut(B).unwrap().mana_pool.green = 3;
    assert!(action(&g, B, a).is_none());
    assert!(action(&g, B, b).is_some());
    remove(&mut g, src);
    assert!(action(&g, B, a).is_some());
}
fn baffling(c: &Case) {
    let mut g = three();
    let y = unit(&mut g, B);
    let src = enters(&mut g, c, y);
    if c.id == 4866 {
        remove(&mut g, y);
    }
    resolve(&mut g);
    remove(&mut g, src);
    target(&mut g, Target::Player(C));
    resolve(&mut g);
    let z = *g
        .battlefield
        .iter()
        .find(|&&i| g.current_has_subtype(i, Subtype::Dinosaur))
        .unwrap();
    control(&g, z, C);
    assert!(!g.battlefield.contains(&y));
    assert_eq!(g.current_power(z), Some(3));
}
fn bishop(c: &Case) {
    let mut g = game();
    let y = if c.id == 6444 {
        let y = add(&mut g, B, &real("Sky Skiff"));
        animate(&mut g, y);
        y
    } else {
        add(&mut g, B, &real("Grizzly Bears"))
    };
    let src = enters(&mut g, c, y);
    resolve(&mut g);
    assert_eq!(g.exile.len(), 1);
    let v = add(&mut g, A, &real("Vampire Nighthawk"));
    // An actual attack retains the acquired linkage to Bishop's ETB.
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(src);
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    ironsmith::apply_attacker_declarations(
        &mut g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: src,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(Target::Object(v))).unwrap();
    assert_eq!(g.stack.len(), 1);
    if c.id == 6446 {
        remove(&mut g, src);
        pending(&mut g);
        assert!(
            g.battlefield
                .iter()
                .any(|&x| g.current_name(x).as_deref() == Some("Grizzly Bears"))
        );
    }
    resolve(&mut g);
    let expected = if c.id == 6446 { 2 } else { 4 };
    assert_eq!(g.current_power(v), Some(expected));
    if c.id == 6447 {
        remove(&mut g, src);
        assert_eq!(g.current_power(v), Some(expected));
    }
}
fn amnesia(c: &Case) {
    let mut g = game();
    let old = place(&mut g, &real("Island"), B, Zone::Hand);
    let k = g.object(old).unwrap().stable_id;
    top(&mut g, B, &real("Forest"));
    let src = arrive(&mut g, A, &c.def);
    target(&mut g, Target::Player(B));
    if c.id == 32875 {
        die(&mut g, src);
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
    }
    resolve(&mut g);
    let ex = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&ex) && g.is_face_down(ex));
    assert_eq!(g.player(B).unwrap().hand.len(), 1);
    if c.id == 32876 {
        let out = g.move_object_by_effect(src, Zone::Exile).unwrap();
        let back = g.move_object_by_effect(out, Zone::Battlefield).unwrap();
        target(&mut g, Target::Player(A));
        resolve(&mut g);
        die(&mut g, back);
    }
    drain(&mut g);
    assert!(g.exile.contains(&ex));
    assert_eq!(g.player(B).unwrap().hand.len(), 1);
}
fn idol(c: &Case) {
    let mut g = game();
    let small = place(&mut g, &probe(Creature, 2), A, Zone::Graveyard);
    let key = g.object(small).unwrap().stable_id;
    let big = place(&mut g, &probe(Creature, 4), A, Zone::Graveyard);
    let src = arrive(&mut g, A, &c.def);
    drain(&mut g);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex));
    assert!(g.player(A).unwrap().graveyard.contains(&big));
    if c.id == 32227 {
        remove(&mut g, src);
        pending(&mut g);
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    } else {
        assert!(!legal(&g, ex));
        fire(&mut g, src, true, 0, None);
        assert!(legal(&g, ex));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert!(!legal(&g, ex));
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        if c.id == 32225 {
            let a = action(&g, A, ex).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            let s = g.find_object_by_stable_id(key).unwrap();
            let new = g.move_object_by_effect(s, Zone::Exile).unwrap();
            remove(&mut g, src);
            assert!(g.exile.contains(&new));
        }
    }
}
fn trenches(c: &Case) {
    let mut g = three();
    let src = add(&mut g, A, &c.def);
    let y = unit(&mut g, B);
    unit(&mut g, B);
    fund(&mut g, "5w5w");
    let a = options(&g, src).remove(0);
    act(&mut g, A, a, &mut Aim(Target::Object(y))).unwrap();
    if c.id == 32693 {
        remove(&mut g, y);
    }
    resolve(&mut g);
    assert!(options(&g, src).is_empty());
    if c.id == 32693 {
        return;
    }
    let ex = g.exile[0];
    let k = g.object(ex).unwrap().stable_id;
    if c.id == 32692 {
        assert!(g.leave_game(A).unwrap());
    } else {
        let id = g.move_object_by_effect(src, Zone::Exile).unwrap();
        let back = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
        assert!(!options(&g, back).is_empty());
    }
    pending(&mut g);
    let back = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&back));
    control(&g, back, B);
}
fn hixus(c: &Case) {
    let mut g = game();
    let src = arrive(&mut g, A, &c.def);
    let x = unit(&mut g, B);
    let key = g.object(x).unwrap().stable_id;
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(A),
    });
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    ironsmith::execute_combat_damage_step(&mut g, &combat, false);
    let q = pending(&mut g);
    assert_eq!(hits(&q, src), 1);
    stack(&mut g, q);
    if c.id == 31198 {
        remove(&mut g, src);
        resolve(&mut g);
        assert!(g.battlefield.contains(&x));
    } else {
        resolve(&mut g);
        assert_eq!(g.exile.len(), 1);
        remove(&mut g, src);
        pending(&mut g);
        let back = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&back));
        assert_ne!(back, x);
        assert!(g.stack.is_empty());
    }
}

fn snatcher(c: &Case) {
    let mut g = game();
    if c.id == 7515 {
        let src = add(&mut g, A, &c.def);
        let dead = die(&mut g, src);
        target(&mut g, Target::Object(dead));
        resolve(&mut g);
        assert!(g.battlefield.is_empty());
        assert_eq!(g.exile.len(), 1);
    } else {
        let hand = place(&mut g, &real("Grizzly Bears"), A, Zone::Hand);
        let src = arrive(&mut g, A, &c.def);
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        assert!(g.player(A).unwrap().hand.contains(&hand));
        let mut no = g.clone();
        choose(&mut no, false);
        assert!(no.player(A).unwrap().hand.contains(&hand));
        assert!(!no.battlefield.contains(&src));
        choose(&mut g, true);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        assert!(g.battlefield.contains(&src));
    }
}
fn port(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let one = unit(&mut g, A);
    unit(&mut g, B);
    let x = arrive(&mut g, A, &real("Elvish Visionary"));
    let k = g.object(x).unwrap().stable_id;
    let mut q = pending(&mut g);
    assert_eq!(hits(&q, x), 1);
    assert_eq!(hits(&q, src), 1);
    top(&mut g, A, &real("Forest"));
    q.entries.sort_by_key(|e| e.source == src);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 2);
    if c.id == 49717 {
        die(&mut g, x);
    }
    if c.id == 49718 {
        die(&mut g, one);
    }
    finish(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    if matches!(c.id, 49717 | 49718) {
        assert!(g.exile.is_empty());
        assert_eq!(g.battlefield.contains(&x), c.id == 49718);
    } else {
        assert_eq!(g.exile.len(), 1);
        if c.id == 49719 {
            change(&mut g, src, Modification::RemoveAllAbilities);
        }
        remove(&mut g, src);
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(k).unwrap())
        );
    }
}
fn network(c: &Case) {
    let mut g = game();
    let mut keys = vec![];
    for _ in 0..2 {
        let x = add(&mut g, A, &real("Soul Warden"));
        mutate(&mut g, x, 4);
        keys.push(g.object(x).unwrap().stable_id);
    }
    let spare = unit(&mut g, A);
    let src = arrive(&mut g, A, &c.def);
    let q = pending(&mut g);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    if c.id == 1601 {
        mutate(&mut g, spare, 4);
    }
    if c.id == 1606 {
        animate(&mut g, src);
        mutate(&mut g, src, 2);
    }
    resolve(&mut g);
    pending(&mut g);
    if c.id == 1606 {
        assert!(!g.battlefield.contains(&src));
        assert_eq!(names(&g, &c.name).len(), 1);
        assert!(g.exile.is_empty());
    } else {
        assert_eq!(g.exile.len(), if c.id == 1601 { 3 } else { 2 });
        remove(&mut g, src);
    }
    let q = pending(&mut g);
    for k in keys {
        let x = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&x));
        if c.id == 1602 {
            assert_eq!(hits(&q, x), 1);
        }
    }
}
fn lockdown(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let k = g.object(x).unwrap().stable_id;
    let other = add(&mut g, B, &real("Serra Angel"));
    let gear = add(&mut g, A, &probe_with_equipment());
    attach(&mut g, gear, x);
    let a = add(
        &mut g,
        A,
        &real(if c.id == 65886 {
            "Flight of Fancy"
        } else {
            "Pacifism"
        }),
    );
    attach(&mut g, a, x);
    let ka = g.object(a).unwrap().stable_id;
    let src = arrive(&mut g, A, &c.def);
    drain(&mut g);
    assert!(!g.battlefield.contains(&x));
    sba(&mut g);
    on(&g, gear, None);
    if c.id == 65886 {
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(ka).unwrap())
        );
    } else {
        assert!(g.exile.contains(&g.find_object_by_stable_id(ka).unwrap()));
    }
    remove(&mut g, src);
    pending(&mut g);
    let back = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&back));
    assert_ne!(x, back);
    if c.id == 65885 {
        on(&g, g.find_object_by_stable_id(ka).unwrap(), Some(other));
    }
}
fn probe_with_equipment() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Blade")
        .mana_cost(ManaCost::from_generic(4))
        .card_types(vec![Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build()
}
struct Select {
    ids: Vec<ObjectId>,
    calls: usize,
    rotate: bool,
}
impl DecisionMaker for Select {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let candidates = c
            .candidates
            .iter()
            .filter(|a| a.legal)
            .map(|a| a.id)
            .collect::<Vec<_>>();
        let picked: Vec<_> = if self.rotate {
            vec![self.ids[self.calls]]
        } else {
            self.ids.clone()
        };
        self.calls += 1;
        for id in &picked {
            assert!(candidates.contains(id), "object not selectable");
        }
        picked
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn yorion(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = unit(&mut g, A);
    let k = g.object(x).unwrap().stable_id;
    let b = unit(&mut g, B);
    let a = unit(&mut g, A);
    take(&mut g, A, b);
    take(&mut g, B, a);
    let old = add(&mut g, A, &real("Curiosity"));
    let gear = add(&mut g, A, &real("Leonin Scimitar"));
    attach(&mut g, old, x);
    attach(&mut g, gear, x);
    g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
    ability(&mut g, src, false, 0, vec![]);
    assert!(g.stack[0].targets.is_empty());
    let mut dm = Select {
        ids: vec![x],
        calls: 0,
        rotate: false,
    };
    if c.id == 76464 {
        // In this branch the only eligible nonland permanent other than Yorion is x.
        die(&mut g, old);
        die(&mut g, gear);
        struct All(ObjectId);
        impl DecisionMaker for All {
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                let legal = c
                    .candidates
                    .iter()
                    .filter(|a| a.legal)
                    .map(|a| a.id)
                    .collect::<Vec<_>>();
                assert_eq!(legal, vec![self.0]);
                legal
            }
        }
        resolve_stack_entry_with(&mut g, &mut All(x))
            .unwrap()
            .expect_complete();
    } else {
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.calls, 1);
    }
    assert_eq!(g.exile.len(), 1);
    assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
    sba(&mut g);
    if c.id == 76455 {
        assert!(!g.battlefield.contains(&old));
        on(&g, gear, None);
    }
    end(&mut g);
    let new = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&new));
    assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 0);
}
fn round(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &real("Elvish Visionary"));
    let k = g.object(x).unwrap().stable_id;
    g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
    let n = if c.id == 2574 { 0 } else { 1 };
    let id = place(&mut g, &c.def, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(n);
    g.push_to_stack(StackEntry::new(id, A).with_x(n));
    if c.id == 2577 {
        let y = unit(&mut g, A);
        let ky = g.object(y).unwrap().stable_id;
        let mut dm = Select {
            ids: vec![x, y],
            calls: 0,
            rotate: true,
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.calls, 2);
        assert_ne!(g.find_object_by_stable_id(ky), Some(y));
    } else {
        choose(&mut g, true);
    }
    assert!(g.stack.is_empty());
    let back = g.find_object_by_stable_id(k).unwrap();
    assert_ne!(back, x);
    assert_eq!(g.counter_count(back, CounterType::PlusOnePlusOne), 0);
    assert!(g.player(A).unwrap().hand.is_empty());
    let q = pending(&mut g);
    let expected = if matches!(c.id, 2574 | 2577) { 1 } else { 2 };
    assert_eq!(q.entries.len(), expected);
    for _ in 0..expected {
        top(&mut g, A, &real("Island"));
    }
    stack(&mut g, q);
    finish(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), expected);
}
fn guide(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = add(&mut g, B, &real("Elvish Visionary"));
    let k = g.object(x).unwrap().stable_id;
    if c.id == 49348 {
        assert!(g.set_face_down(x));
    }
    let a = add(&mut g, A, &real("Pacifism"));
    let eq = add(&mut g, B, &real("Leonin Scimitar"));
    attach(&mut g, a, x);
    attach(&mut g, eq, x);
    g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
    ability(&mut g, src, true, 0, vec![]);
    remove(&mut g, src);
    resolve(&mut g);
    sba(&mut g);
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    on(&g, eq, None);
    end(&mut g);
    let back = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&back));
    assert!(!g.is_face_down(back));
    assert_eq!(g.counter_count(back, CounterType::PlusOnePlusOne), 0);
    assert_eq!(hits(&pending(&mut g), back), 1);
}
fn vanish(c: &Case) {
    let mut g = game();
    let y = add(
        &mut g,
        A,
        &real(if c.id == 72156 {
            "Island"
        } else {
            "Grizzly Bears"
        }),
    );
    let k = g.object(y).unwrap().stable_id;
    match c.id {
        72156 => animate(&mut g, y),
        72157 => g.object_mut(y).unwrap().kind = ObjectKind::Token,
        _ => {
            g.add_counters(y, CounterType::PlusOnePlusOne, 2).unwrap();
        }
    }
    let n = g.current_power(y).unwrap() as usize;
    for _ in 0..n {
        top(&mut g, A, &real("Island"));
    }
    cast(&mut g, &c.def, A, vec![Target::Object(y)]);
    resolve(&mut g);
    sba(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), n);
    assert!(!g.battlefield.contains(&y));
    // Advance to the caster's next upkeep before checking the delayed return.
    g.next_turn();
    g.next_turn();
    assert_eq!(g.turn.active_player, A);
    g.mark_upkeep_began(A);
    step(&mut g, false);
    assert_eq!(g.stack.len(), 1);
    finish(&mut g);
    assert_eq!(
        g.player(A).unwrap().hand.len(),
        if c.id == 72158 { 2 } else { n }
    );
    if c.id == 72157 {
        assert!(g.battlefield.is_empty());
    } else {
        let back = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&back));
        assert_eq!(g.counter_count(back, CounterType::PlusOnePlusOne), 0);
    }
}
fn emiel(c: &Case) {
    for (unicorn, pay) in [(true, false), (true, true), (false, true)] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        let x = add(
            &mut g,
            A,
            &real(if unicorn {
                "Pearled Unicorn"
            } else {
                "Grizzly Bears"
            }),
        );
        let k = g.object(x).unwrap().stable_id;
        fire(&mut g, src, true, 0, Some(x));
        let y = g.find_object_by_stable_id(k).unwrap();
        assert_ne!(y, x);
        assert!(g.battlefield.contains(&y));
        let q = pending(&mut g);
        assert_eq!(hits(&q, src), 1);
        stack(&mut g, q);
        assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 0);
        fund(&mut g, "gg");
        choose(&mut g, pay);
        assert!(g.stack.is_empty());
        assert_eq!(
            g.counter_count(y, CounterType::PlusOnePlusOne),
            if !pay {
                0
            } else if unicorn {
                2
            } else {
                1
            }
        );
    }
}
fn attack_blink(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        let y = (c.id != 25690).then(|| unit(&mut g, p));
        declare(&mut g, &[src], AttackTarget::Player(B));
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        if c.id == 25690 || p == A && c.id < 20000 {
            assert!(g.stack.is_empty());
            continue;
        }
        let x = y.unwrap();
        let k = g.object(x).unwrap().stable_id;
        choose(&mut g, c.id < 20000);
        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        if c.id < 20000 {
            remove(&mut g, src);
        } else {
            end(&mut g);
        }
        pending(&mut g);
        let back = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&back));
        assert_ne!(back, x);
        control(&g, back, p);
    }
}
fn form(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &real("Forest"));
    animate(&mut g, x);
    if c.id == 24416 {
        g.object_mut(x).unwrap().kind = ObjectKind::Token;
    }
    let k = g.object(x).unwrap().stable_id;
    for d in [real("Pacifism"), real("Abundant Growth"), c.def.clone()] {
        let y = add(&mut g, A, &d);
        attach(&mut g, y, x);
        if d.card.name == c.def.card.name {
            fire(&mut g, y, true, 0, None);
        }
    }
    sba(&mut g);
    assert!(g.battlefield.is_empty());
    end(&mut g);
    if c.id == 24416 {
        assert!(g.battlefield.is_empty());
        assert_eq!(g.exile.len(), 3);
    } else {
        let back = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&back));
        assert_eq!(g.exile.len(), 2);
        on(&g, names(&g, "Abundant Growth")[0], Some(back));
    }
}
fn blink(c: &Case) {
    if c.id == 24422 {
        let mut g = game();
        let x = add(&mut g, A, &c.def);
        g.object_mut(x).unwrap().kind = ObjectKind::Token;
        fund(&mut g, "3w");
        use_one(&mut g, x);
        resolve(&mut g);
        sba(&mut g);
        assert!(g.battlefield.is_empty());
        return;
    }
    for tapped in [false, true] {
        let mut g = game();
        let d = real(match c.id {
            24410 => "Thragtusk",
            24411 => "Grizzly Bears",
            55102 | 65652 if tapped => "Tranquil Cove",
            55102 => "Radiant Fountain",
            65653 if tapped => "Grizzly Bears",
            _ => "Forest",
        });
        let x = add(&mut g, if c.id == 55101 { B } else { A }, &d);
        let k = g.object(x).unwrap().stable_id;
        g.tap(x);
        let t = Target::Object(x);
        match c.id {
            55101 | 55102 | 72656 => {
                let src = add(&mut g, A, &c.def);
                if c.id == 55101 {
                    take(&mut g, A, x);
                }
                if c.id == 72656 {
                    take(&mut g, B, x);
                }
                fire(&mut g, src, true, 0, Some(x));
            }
            _ => {
                if c.id == 65653 && !tapped {
                    animate(&mut g, x);
                }
                if c.id == 24410 {
                    add(&mut g, A, &real("Blood Artist"));
                }
                if c.id == 24411 {
                    cast(&mut g, &real("Murder"), B, vec![t.clone()]);
                }
                cast(&mut g, &c.def, A, vec![t]);
                resolve(&mut g);
            }
        }
        if matches!(c.id, 65652 | 65653 | 72656) {
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            end(&mut g);
        }
        let back = g.find_object_by_stable_id(k).unwrap();
        assert_ne!(back, x);
        assert!(g.battlefield.contains(&back));
        control(&g, back, A);
        assert_eq!(g.is_tapped(back), matches!(c.id, 55102 | 65652) && tapped);
        match c.id {
            24410 => {
                let q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                assert_eq!(hits(&q, back), 1);
                assert_eq!(q.entries.len(), 2);
            }
            24411 => {
                resolve(&mut g);
                assert!(g.battlefield.contains(&back));
            }
            55102 => {
                assert_eq!(hits(&pending(&mut g), back), 1);
            }
            65653 => {
                assert_eq!(
                    g.counter_count(back, CounterType::PlusOnePlusOne),
                    if tapped { 1 } else { 0 }
                );
            }
            _ => {}
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ring" => ring(c),
        "binding" => binding(c),
        "baffling" => baffling(c),
        "bishop" => bishop(c),
        "amnesia" => amnesia(c),
        "idol" => idol(c),
        "trenches" => trenches(c),
        "hixus" => hixus(c),
        "snatcher" => snatcher(c),
        "port" => port(c),
        "network" => network(c),
        "lockdown" => lockdown(c),
        "yorion" => yorion(c),
        "round" => round(c),
        "guide" => guide(c),
        "vanish" => vanish(c),
        "blink" => blink(c),
        "emiel" => emiel(c),
        "attack_blink" => attack_blink(c),
        "form" => form(c),
        _ => unreachable!(),
    }
}
