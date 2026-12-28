//! Equipment, control changes, granted abilities and attack timing.

use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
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
fn on(g: &GameState, id: ObjectId, x: Option<ObjectId>) {
    assert!(g.battlefield.contains(&id));
    assert_eq!(g.object(id).unwrap().attached_to, x.map(Object));
    if let Some(i) = x {
        assert!(g.object(i).unwrap().attachments.contains(&id));
    }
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
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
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
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect()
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
use super::myriad::{act, fund};
const SWORD: &str = "Leonin Scimitar";
fn shield(g: &mut GameState, x: ObjectId) {
    grant(
        g,
        x,
        StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(Artifact)),
    );
}
fn pt(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&i| g.object(i).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn now(g: &mut GameState, id: ObjectId, t: Target) {
    let a = options(g, id).remove(0);
    act(g, A, a, &mut Aim(t)).unwrap();
}
fn detach(g: &mut GameState, id: ObjectId) {
    assert!(g.detach_object_from_current_target(id));
    g.refresh_continuous_state().unwrap();
}
fn outfit(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    match c.id {
        42166 => {
            let p = g.current_power(src).unwrap();
            let gear = add(&mut g, A, &real(SWORD));
            assert_eq!(g.current_power(src), Some(p + 1));
            attach(&mut g, gear, src);
            assert_eq!(g.current_power(src), Some(p + 2));
        }
        51748 => {
            let p = g.current_power(src).unwrap();
            let t = g.current_toughness(src).unwrap();
            wear(&mut g, SWORD, B, src);
            pt(&g, src, p + 3, t + 3);
            assert!(g.object_has_ability(src, &StaticAbility::double_strike()));
        }
        _ => unreachable!(),
    }
}
struct Gear(Option<ObjectId>);
impl DecisionMaker for Gear {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        v.sort_by_key(|&x| {
            (
                Some(x) != self.0,
                g.object(x).is_some_and(|o| o.attached_to.is_some()),
            )
        });
        v.truncate(c.min.max(1));
        v
    }
}
struct PickGear(Option<ObjectId>);
impl DecisionMaker for PickGear {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(id) = self.0 {
            if c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(id)))
            {
                return vec![Target::Object(id)];
            }
        }
        if c.requirements.iter().all(|r| r.min_targets == 0) {
            vec![]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn gear_attack(g: &mut GameState, ids: &[ObjectId], eq: Option<ObjectId>) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut cs = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).unwrap();
    g.combat = Some(cs);
    put_triggers_on_stack_with_dm(g, &mut q, &mut PickGear(eq)).unwrap();
    assert!(g.stack.iter().any(|e| e.object_id == *ids.last().unwrap()
        && e.targets == eq.map(Target::Object).into_iter().collect::<Vec<_>>()));
}
fn lookup(c: &Case) {
    for ok in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let e = top(&mut g, A, &real(SWORD));
        let k = key(&g, e);
        let quest = c.id < 60000;
        if !quest {
            shield(&mut g, s);
        }
        let t = ok.then(|| {
            let x = unit(&mut g, A);
            grant(&mut g, x, StaticAbility::shroud());
            x
        });
        ability(&mut g, s, true, 0, vec![]);
        if quest {
            die(&mut g, s);
        }
        assert!(g.stack.last().unwrap().targets.is_empty());
        resolve_stack_entry_with(&mut g, &mut Gear(t))
            .unwrap()
            .expect_complete();
        on(&g, get(&g, k, F), t);
    }
}
fn grab(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let old = unit(&mut g, B);
    let a = wear(&mut g, "Armory of Iroas", B, old);
    if c.id == 46450 {
        shield(&mut g, s);
    }
    declare(&mut g, &[s], AttackTarget::Player(B));
    resolve(&mut g);
    control(&g, a, A);
    on(&g, a, Some(if c.id == 46450 { old } else { s }));
    assert!(pending(&mut g).entries.is_empty());
    assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
    if c.id == 46452 {
        let y = unit(&mut g, A);
        attach(&mut g, a, y);
        remove(&mut g, s);
        g.push_to_stack(StackEntry::ability(
            old,
            B,
            vec![Effect::gain_control_with_duration(
                ChooseSpec::SpecificObject(a),
                Until::Forever,
            )],
        ));
        resolve(&mut g);
        control(&g, a, B);
        on(&g, a, Some(y));
    } else {
        if c.id == 46451 {
            apply(
                &mut g,
                old,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(s)),
            );
            assert_eq!(g.damage_on(s), 1);
        }
        ironsmith::turn::execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
        control(&g, a, B);
        assert_eq!(g.damage_on(s), 0);
    }
    if matches!(c.id, 46451 | 46452) {
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        on(&g, a, None);
    }
}
fn attach_all(c: &Case) {
    for ok in [false, true] {
        let mut g = game();
        let old = unit(&mut g, B);
        let equipment = wear(
            &mut g,
            SWORD,
            if c.id == 5599 || c.id == 11960 { A } else { B },
            old,
        );
        let s = if c.id == 11960 {
            arrive(&mut g, A, &c.def)
        } else if c.id == 5599 {
            unit(&mut g, A)
        } else {
            add(&mut g, A, &c.def)
        };
        if !ok {
            shield(&mut g, s);
        }
        match c.id {
            5599 => {
                declare(&mut g, &[s], AttackTarget::Player(B));
                cast(&mut g, &c.def, A, vec![Target::Object(s)]);
                choose(&mut g, true);
                assert_eq!(g.current_power(s), Some(if ok { 4 } else { 3 }));
            }
            11960 => {
                target(&mut g, Target::Object(equipment));
                choose(&mut g, true);
            }
            _ => fire(&mut g, s, false, 0, Some(equipment)),
        }
        on(&g, equipment, Some(if ok { s } else { old }));
        control(
            &g,
            equipment,
            if c.id == 5599 || c.id == 11960 { A } else { B },
        );
    }
}
fn hex(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let y = unit(&mut g, A);
    let e = wear(&mut g, SWORD, A, x);
    let h = add(&mut g, A, &c.def);
    attach(&mut g, h, e);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert_eq!(hits(&q, h), 1);
    stack(&mut g, q);
    fund(&mut g, "1");
    assert!(options(&g, e).is_empty());
    if c.id == 3677 {
        attach(&mut g, e, y);
    }
    resolve(&mut g);
    assert_eq!(g.battlefield.contains(&x), c.id == 3677);
    assert_eq!(g.battlefield.contains(&y), c.id != 3677);
}
fn late(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        wear(&mut g, SWORD, B, s);
        ability(&mut g, s, false, 0, vec![]);
        wear(&mut g, SWORD, A, s);
        if gone {
            die(&mut g, s);
            sba(&mut g);
        }
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
    }
}
fn grip(c: &Case) {
    for boost in [false, true] {
        let mut g = game();
        let e = add(
            &mut g,
            B,
            &real(if boost {
                "Grafted Wargear"
            } else {
                "Bonesplitter"
            }),
        );
        let watcher = add(&mut g, A, &real("Mentor of the Meek"));
        cast(&mut g, &c.def, A, vec![Target::Object(e)]);
        resolve(&mut g);
        control(&g, e, A);
        let ts = tokens(&g);
        assert_eq!(ts.len(), 1);
        on(&g, e, Some(ts[0]));
        assert_eq!(hits(&pending(&mut g), watcher), 1);
        sba(&mut g);
        on(&g, e, if boost { Some(ts[0]) } else { None });
        assert_eq!(tokens(&g).len(), usize::from(boost));
    }
}
fn granted(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        let x = unit(&mut g, A);
        grant(&mut g, x, StaticAbility::lifelink());
        g.remove_summoning_sickness(x);
        let s = if c.id == 68894 {
            let t = add(&mut g, A, &c.def);
            fire(&mut g, t, false, 0, None);
            let rock = names(&g, "Rock")[0];
            attach(&mut g, rock, x);
            fund(&mut g, "1");
            rock
        } else {
            let s = add(&mut g, B, &c.def);
            attach(&mut g, s, x);
            s
        };
        let victim = unit(&mut g, B);
        shield(&mut g, victim);
        let creature = c.id == 68894;
        let t = if creature {
            Target::Object(victim)
        } else {
            Target::Player(B)
        };
        now(&mut g, x, t);
        assert_eq!(g.stack.last().unwrap().object_id, x);
        assert!(g.is_tapped(x));
        if c.id == 64255 {
            on(&g, s, None);
        }
        if c.id == 60804 {
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Wizard]));
            if late {
                die(&mut g, x);
            }
        }
        resolve(&mut g);
        let n = if c.id == 64255 { 1 } else { 2 };
        if creature {
            assert_eq!(g.damage_on(victim), n);
        } else {
            assert_eq!(
                g.player(B).unwrap().life,
                20 - n as i32,
                "left before resolution {late}"
            );
        }
        assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
    }
}
fn hurt(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let x = creature(&mut g, "Recipient", 2, if c.id == 6758 { 1 } else { 3 });
        let e = add(&mut g, A, &c.def);
        attach(&mut g, e, x);
        let src = unit(&mut g, B);
        let sun = c.id == 6758;
        if !sun {
            grant(&mut g, x, StaticAbility::lifelink());
        }
        apply(
            &mut g,
            src,
            Effect::deal_damage(if sun { 3 } else { 1 }, ChooseSpec::SpecificObject(x)),
        );
        target(&mut g, Target::Player(B));
        if !sun {
            mutate(&mut g, x, 1);
        }
        if gone && !sun {
            die(&mut g, x);
        }
        if sun {
            assert!(!g.battlefield.contains(&x));
        }
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, if sun { 17 } else { 15 });
        if !sun {
            assert_eq!(g.player(A).unwrap().life, 25);
        }
    }
}
fn dies(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let e = add(&mut g, A, &c.def);
    let k = key(&g, e);
    attach(&mut g, e, x);
    match c.id {
        15218 => {
            let y = unit(&mut g, A);
            die(&mut g, x);
            let q = pending(&mut g);
            stack(&mut g, q);
            choose(&mut g, false);
            assert!(g.current_has_subtype(e, Subtype::Equipment));
            assert!(!g.object_has_card_type(e, Creature));
            fund(&mut g, "1");
            now(&mut g, e, Target::Object(y));
            resolve(&mut g);
            on(&g, e, Some(y));
        }
        15955 => {
            let t = place(&mut g, &real("Tel-Jilad Chosen"), A, H);
            let kt = key(&g, t);
            die(&mut g, x);
            flush(&mut g);
            get(&g, kt, F);
            on(&g, e, None);
        }
        46467 => {
            for _ in 0..3 {
                top(&mut g, A, &real("Forest"));
            }
            damage(&mut g, x);
            choose(&mut g, true);
            assert!(!g.battlefield.contains(&x));
            on(&g, e, None);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        64824 => {
            cast(&mut g, &real("Planar Cleansing"), A, vec![]);
            resolve(&mut g);
            get(&g, k, G);
            assert!(!g.battlefield.contains(&x));
            flush(&mut g);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
        _ => unreachable!(),
    }
}
fn scythe(c: &Case) {
    for before in [true, false] {
        let mut g = game();
        let x = unit(&mut g, A);
        let y = unit(&mut g, B);
        let k = key(&g, y);
        let s = add(&mut g, A, &c.def);
        if before {
            attach(&mut g, s, x);
        }
        apply(
            &mut g,
            x,
            Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
        );
        assert_eq!(g.damage_on(y), 1);
        if before {
            detach(&mut g, s);
        } else {
            attach(&mut g, s, x);
        }
        apply(&mut g, x, Effect::destroy(ChooseSpec::SpecificObject(y)));
        flush(&mut g);
        if before {
            get(&g, k, G);
        } else {
            let back = get(&g, k, F);
            control(&g, back, A);
            on(&g, s, Some(back));
        }
    }
}
fn helm(c: &Case) {
    if c.id == 30546 {
        for good in [false, true] {
            let mut g = game();
            let s = add(&mut g, A, &c.def);
            let shield = add(&mut g, A, &real("Shield of Kaldra"));
            ability(&mut g, s, true, 0, vec![]);
            if good {
                add(&mut g, A, &real("Sword of Kaldra"));
            }
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), usize::from(good));
            if good {
                on(&g, shield, Some(tokens(&g)[0]));
            }
        }
        return;
    }
    for case in 0..4 {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let x = add(&mut g, A, &real("Grizzly Bears"));
        if case != 0 {
            attach(&mut g, s, x);
        }
        ability(&mut g, s, false, 0, vec![]);
        if case >= 2 {
            die(&mut g, s);
        }
        if case == 1 || case == 3 {
            die(&mut g, x);
        }
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), usize::from(case >= 2));
        if case >= 2 {
            assert_eq!(
                names(&g, "Grizzly Bears").len(),
                if case == 2 { 2 } else { 1 }
            );
        }
    }
}
fn deadgear(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let s = add(&mut g, A, &c.def);
    match c.id {
        6649 => {
            let eq = add(&mut g, A, &real(SWORD));
            now(&mut g, eq, Target::Object(x));
            resolve(&mut g);
            on(&g, eq, Some(x));
        }
        62918 => {
            let from = top(&mut g, A, &real(SWORD));
            let k = key(&g, from);
            fire(&mut g, s, false, 0, None);
            get(&g, k, H);
            let t = place(&mut g, &real("Bonesplitter"), A, H);
            let kt = key(&g, t);
            ability(&mut g, s, true, 0, vec![]);
            resolve_stack_entry_with(&mut g, &mut Select(t))
                .unwrap()
                .expect_complete();
            on(&g, get(&g, kt, F), None);
            get(&g, k, H);
        }
        _ => unreachable!(),
    }
}
struct Select(ObjectId);
impl DecisionMaker for Select {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}
fn business(c: &Case) {
    let mut g = game();
    let x = place(&mut g, &real("Tel-Jilad Chosen"), A, G);
    let k = key(&g, x);
    let t = place(&mut g, &real(SWORD), A, G);
    let kt = key(&g, t);
    cast(
        &mut g,
        &c.def,
        A,
        vec![Target::Object(x), Target::Object(t)],
    );
    resolve(&mut g);
    get(&g, k, F);
    on(&g, get(&g, kt, F), None);
}
fn unforge(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let y = unit(&mut g, B);
    let e = wear(&mut g, SWORD, A, x);
    cast(&mut g, &c.def, A, vec![Target::Object(e)]);
    attach(&mut g, e, y);
    resolve(&mut g);
    assert_eq!(g.damage_on(x), 0);
    assert_eq!(g.damage_on(y), 2);
    assert!(!g.battlefield.contains(&e));
}

fn automaton(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    if c.id == 3537 {
        let x = unit(&mut g, A);
        let y = wear(&mut g, "Armory of Iroas", B, x);
        gear_attack(&mut g, &[x, s], Some(y));
        for _ in 0..3 {
            if g.stack.is_empty() {
                break;
            }
            choose(&mut g, true);
        }
        on(&g, y, Some(s));
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
        assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
    } else {
        let m = add(&mut g, B, &real("Mask of Memory"));
        gear_attack(&mut g, &[s], Some(m));
        choose(&mut g, true);
        on(&g, m, Some(s));
        control(&g, m, B);
        for _ in 0..2 {
            top(&mut g, B, &real("Island"));
        }
        damage(&mut g, s);
        assert_eq!(g.stack.last().unwrap().controller, B);
        choose(&mut g, true);
        assert_eq!(g.player(B).unwrap().hand.len(), 1);
        assert!(g.player(A).unwrap().hand.is_empty());
        let q = add(&mut g, B, &real("Viridian Longbow"));
        let h = g.move_object_by_effect(s, H).unwrap();
        let s = g.move_object_by_effect(h, F).unwrap();
        target(&mut g, Target::Object(q));
        choose(&mut g, true);
        g.remove_summoning_sickness(s);
        now(&mut g, s, Target::Player(B));
        assert_eq!(g.stack.last().unwrap().controller, A);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 19);
    }
}
fn attacks(c: &Case) {
    for good in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let t = unit(&mut g, A);
        let e = add(&mut g, B, &real(SWORD));
        if good {
            attach(&mut g, e, t);
        }
        if c.id == 53839 {
            let second = wear(&mut g, SWORD, A, t);
            if !good {
                attach(&mut g, e, t);
            }
            declare(&mut g, &[t], AttackTarget::Player(B));
            choose(&mut g, good);
            for x in [second, e] {
                on(&g, x, Some(if good { s } else { t }));
            }
            continue;
        }
        if c.id == 53778 {
            declare(&mut g, &[t], AttackTarget::Player(B));
            assert_eq!(g.stack.len(), usize::from(good));
            if good {
                detach(&mut g, e);
                resolve(&mut g);
            } else {
                attach(&mut g, e, t);
            }
            assert_eq!(
                g.object_has_ability(t, &StaticAbility::double_strike()),
                good
            );
            continue;
        }
        let l = top(&mut g, A, &real("Forest"));
        let k = key(&g, l);
        if good {
            wear(&mut g, SWORD, A, t);
        }
        let other = unit(&mut g, A);
        declare(&mut g, &[t, other], AttackTarget::Player(B));
        assert_eq!(g.stack.len(), usize::from(good));
        if !good {
            continue;
        }
        resolve(&mut g);
        let id = get(&g, k, X);
        remove(&mut g, t);
        remove(&mut g, s);
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.turn.priority_player = Some(A);
        g.combat = None;
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::PlayLand{land_id}if *land_id==id))
        );
    }
}
fn yuffie(c: &Case) {
    for ok in [false, true] {
        let mut g = game();
        let old = unit(&mut g, A);
        let gear = wear(&mut g, SWORD, A, old);
        let t = add(&mut g, B, &real("Sol Ring"));
        let s = arrive(&mut g, A, &c.def);
        target(&mut g, Target::Object(t));
        if !ok {
            if c.id == 76563 {
                remove(&mut g, t);
            } else {
                shield(&mut g, s);
            }
        }
        choose(&mut g, true);
        on(&g, gear, Some(if ok { s } else { old }));
        if ok || c.id == 76567 {
            control(&g, t, A);
        }
    }
}
fn sword(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let x = place(&mut g, &c.def, A, G);
        let k = key(&g, x);
        let t = arrive(&mut g, A, &real("Llanowar Elves"));
        let q = pending(&mut g);
        stack(&mut g, q);
        if gone {
            remove(&mut g, t);
        }
        choose(&mut g, true);
        on(&g, get(&g, k, F), (!gone).then_some(t));
    }
}
fn crew(c: &Case) {
    let mut g = game();
    let eqs = [
        add(&mut g, A, &real(SWORD)),
        add(&mut g, A, &real("Bonesplitter")),
    ];
    cast(&mut g, &c.def, A, vec![]);
    resolve_stack_entry_with(&mut g, &mut Gear(None))
        .unwrap()
        .expect_complete();
    let v = tokens(&g);
    assert_eq!(v.len(), 2);
    for x in v {
        let at = &g.object(x).unwrap().attachments;
        assert_eq!(at.len(), 1);
        assert!(eqs.contains(at.iter().next().unwrap()));
    }
}
fn shagrat(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    wear(&mut g, SWORD, A, s);
    let eq = add(&mut g, B, &real(SWORD));
    if c.id == 58106 {
        let mut h = g.clone();
        gear_attack(&mut h, &[s], None);
        choose(&mut h, true);
        assert_eq!(tokens(&h).len(), 1);
        gear_attack(&mut g, &[s], Some(eq));
        die(&mut g, eq);
        resolve(&mut g);
        assert!(tokens(&g).is_empty());
    } else {
        gear_attack(&mut g, &[s], Some(eq));
        choose(&mut g, true);
        on(&g, eq, Some(s));
        control(&g, eq, B);
        fund(&mut g, "1");
        assert!(options(&g, eq).is_empty());
    }
}
fn sky(c: &Case) {
    let mut g = game();
    let old = unit(&mut g, B);
    let eq = wear(&mut g, SWORD, if c.id == 67813 { B } else { A }, old);
    let s = add(&mut g, A, &c.def);
    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
    paid.pay_times(0, 1);
    g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
    g.object_mut(s).unwrap().x_value = Some(1);
    ability(&mut g, s, false, 0, vec![Target::Object(eq)]);
    g.stack.last_mut().unwrap().x_value = Some(1);
    g.stack.last_mut().unwrap().optional_costs_paid = paid;
    if c.id == 67813 {
        remove(&mut g, s);
    }
    resolve(&mut g);
    control(&g, eq, A);
    on(&g, eq, Some(if c.id == 67813 { old } else { s }));
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "automaton" => automaton(c),
        "outfit" => outfit(c),
        "lookup" => lookup(c),
        "grab" => grab(c),
        "attach_all" => attach_all(c),
        "hex" => hex(c),
        "late" => late(c),
        "grip" => grip(c),
        "granted" => granted(c),
        "hurt" => hurt(c),
        "dies" => dies(c),
        "scythe" => scythe(c),
        "helm" => helm(c),
        "deadgear" => deadgear(c),
        "business" => business(c),
        "unforge" => unforge(c),
        "attacks" => attacks(c),
        "yuffie" => yuffie(c),
        "sword" => sword(c),
        "crew" => crew(c),
        "shagrat" => shagrat(c),
        "sky" => sky(c),
        _ => unreachable!(),
    }
}
