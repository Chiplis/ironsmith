//! Ruling probes from Elvish Hunter through Endling.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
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
fn main_phase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn elves(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    g.remove_summoning_sickness(s);
    match c.id {
        20186 => {
            let x = unit(&mut g, B);
            let other = unit(&mut g, B);
            fund(&mut g, "1g");
            let a = options(&g, s).remove(0);
            act(&mut g, A, a, &mut Aim(Target::Object(x))).unwrap();
            assert!(!g.is_tapped(x));
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            resolve(&mut g);
            g.tap(x);
            g.tap(other);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(ironsmith::Step::Untap);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(!g.is_tapped(other));
            assert!(g.is_tapped(x));
        }
        20196 => {
            let x = place(&mut g, &real("Ornithopter"), A, H);
            let k = key(&g, x);
            fund(&mut g, "g");
            use_one(&mut g, s);
            choose(&mut g, true);
            get(&g, k, F);
        }
        20203 => {
            let mut d = probe(Sorcery, 1);
            d.additional_cost = ironsmith::TotalCost::from_cost(
                ironsmith::costs::Cost::return_to_hand(ironsmith::ObjectFilter::creature()),
            );
            let x = place(&mut g, &d, A, H);
            let k = key(&g, s);
            assert!(!legal(&g, x));
            fund(&mut g, "1");
            play(&mut g, x);
            get(&g, k, H);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        20205 => {
            fire(&mut g, s, false, 0, None);
            let x = tokens(&g)[0];
            assert_eq!(g.counter_count(x, Plus), 2);
            let watcher = add(&mut g, A, &real("Hardened Scales"));
            assert!(g.battlefield.contains(&watcher));
            fire(&mut g, s, true, 0, Some(x));
            let back = tokens(&g)[0];
            assert!(g.object_has_card_type(back, Creature));
            assert_eq!(g.counter_count(back, Plus), 5);
        }
        20206 | 20207 => {
            for _ in 0..2 {
                place(&mut g, &real("Llanowar Elves"), A, G);
            }
            let from = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                from,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::All(ironsmith::ObjectFilter::permanent_card().in_zone(G)),
                    F,
                    false,
                )],
            ));
            resolve(&mut g);
            let q = pending(&mut g);
            assert_eq!(hits(&q, s), 1);
            stack(&mut g, q);
            arrive(&mut g, A, &real("Llanowar Elves"));
            assert_eq!(hits(&pending(&mut g), s), 0);
            if c.id == 20207 {
                let id = g.stack.last().unwrap().target_id();
                g.push_to_stack(StackEntry::ability(
                    from,
                    A,
                    vec![Effect::counter(ChooseSpec::SpecificObject(id))],
                ));
                resolve(&mut g);
                assert!(g.stack.is_empty());
            } else {
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 1);
            }
            arrive(&mut g, A, &real("Llanowar Elves"));
            assert_eq!(hits(&pending(&mut g), s), 0);
        }
        20219 => {
            let x = place(&mut g, &real("Llanowar Elves"), A, G);
            let y = place(&mut g, &real("Reassembling Skeleton"), A, G);
            fund(&mut g, "b");
            assert!(options(&g, x).is_empty());
            use_one(&mut g, y);
            resolve(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.current_name(x).as_deref() == Some("Reassembling Skeleton"))
            );
        }
        _ => unreachable!(),
    }
}
fn ember(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            20227 => {
                let y = add(&mut g, A, &real("Serra Angel"));
                let t = unit(&mut g, if alt { B } else { A });
                copy_as(&mut g, t, y);
                let s = place(&mut g, &c.def, A, S);
                let mut e = StackEntry::new(s, A).with_targets(vec![Target::Object(t)]);
                e.chosen_modes = Some(vec![usize::from(alt)]);
                let req = requirements(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    e.chosen_modes.as_deref(),
                );
                e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                resolve(&mut g);
                let copy = tokens(&g)[0];
                assert_eq!(g.current_name(copy).as_deref(), Some("Serra Angel"));
                let n = if alt { 2 } else { 4 };
                stat(&g, copy, n, n);
                assert!(
                    g.current_has_subtype(copy, if alt { Subtype::Coward } else { Subtype::Hero })
                );
                assert!(g.object_has_ability(copy, &StaticAbility::flying()));
            }
            20253 => {
                let s = add(&mut g, A, &c.def);
                let t = unit(&mut g, A);
                fund(&mut g, "4rr");
                declare(&mut g, &[s], AttackTarget::Player(B));
                choose(&mut g, alt);
                stat(&g, t, if alt { 2 } else { 1 }, 4);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 3 } else { 6 }
                );
            }
            20285 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Human")
                    .card_types(vec![Artifact, Creature])
                    .subtypes(vec![Subtype::Human])
                    .supertypes(vec![Supertype::Legendary])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let t = if alt {
                    g.create_token_object_from_definition(&d, A, F)
                } else {
                    add(&mut g, A, &d)
                };
                cast(&mut g, &c.def, A, vec![Target::Object(t)]);
                resolve(&mut g);
                stat(&g, t, 6, 6);
            }
            20369 => {
                let x = place(&mut g, &c.def, A, H);
                fund(&mut g, "1b");
                place(&mut g, &real("Island"), A, G);
                assert!(!legal(&g, x));
                let t = place(
                    &mut g,
                    &probe(if alt { Artifact } else { Creature }, 2),
                    A,
                    G,
                );
                let k = key(&g, t);
                play(&mut g, x);
                resolve(&mut g);
                get(&g, k, H);
                assert_eq!(tokens(&g).len(), 1);
            }
            20372 => {
                let s = add(&mut g, A, &c.def);
                step(&mut g, true);
                finish(&mut g);
                stat(&g, s, 3, 3);
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.next_turn();
                g.refresh_continuous_state().unwrap();
                stat(&g, s, 3, 3);
                assert!(g.object_has_card_type(s, Creature));
            }
            20373 | 20374 => {
                let w = add(&mut g, A, &real("Soul Warden"));
                if alt {
                    arrive(&mut g, A, &real("Island"));
                }
                let land = top(&mut g, A, &real("Forest"));
                let k = key(&g, land);
                cast(&mut g, &c.def, A, vec![]);
                choose(&mut g, true);
                let y = get(&g, k, F);
                assert!(g.object_has_card_type(y, Creature));
                assert_eq!(hits(&pending(&mut g), w), 0);
                assert_eq!(g.counter_count(y, Plus), if alt { 2 } else { 1 });
                assert!(g.is_tapped(y));
            }
            20386 => {
                let s = add(&mut g, A, &c.def);
                declare(&mut g, &[s], AttackTarget::Player(B));
                mutate(&mut g, s, 2);
                let n = g.current_power(s).unwrap() as u32;
                let t = top(&mut g, A, &probe(Artifact, n));
                let k = key(&g, t);
                if alt {
                    die(&mut g, s);
                }
                choose(&mut g, true);
                get(&g, k, F);
            }
            _ => unreachable!(),
        }
    }
}
fn emet(c: &Case) {
    let mut g = game();
    if c.id == 20493 {
        let s = add(&mut g, A, &c.def);
        let t = place(&mut g, &probe(Sorcery, 2), A, G);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        ability(&mut g, s, false, 0, vec![Target::Object(t)]);
        let mut h = g.clone();
        choose(&mut h, false);
        assert!(h.stack.is_empty());
        main_phase(&mut h);
        assert!(!legal(&h, t));
        choose(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        return;
    }
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    if c.id == 20498 {
        let s = add(&mut g, A, &c.def);
        for _ in 0..13 {
            place(&mut g, &real("Forest"), A, G);
        }
        let mut h = g.clone();
        step(&mut h, false);
        assert!(h.stack.is_empty());
        let extra = place(&mut g, &real("Island"), A, G);
        step(&mut g, false);
        assert_eq!(g.stack.len(), 1);
        let mut h = g.clone();
        h.move_object_by_effect(extra, X).unwrap();
        choose(&mut h, true);
        assert_eq!(h.current_name(s).as_deref(), Some("Emet-Selch, Unsundered"));
        choose(&mut g, true);
        assert_eq!(g.current_name(s).as_deref(), Some("Hades, Sorcerer of Eld"));
        return;
    }
    let t = unit(&mut g, A);
    let s = add(&mut g, A, c.faces.last().unwrap());
    let k = key(&g, s);
    match c.id {
        20499 => {
            for lethal in [false, true] {
                let mut h = g.clone();
                let x = cast(
                    &mut h,
                    &real(if lethal { "Shivan Meteor" } else { "Murder" }),
                    A,
                    vec![Target::Object(s)],
                );
                let ks = key(&h, x);
                resolve(&mut h);
                sba(&mut h);
                get(&h, k, X);
                get(&h, ks, if lethal { X } else { G });
            }
        }
        20505 => {
            let w = add(&mut g, A, &real("Blood Artist"));
            let kt = key(&g, t);
            cast(&mut g, &real("Murder"), A, vec![Target::Object(t)]);
            resolve(&mut g);
            get(&g, kt, X);
            assert_eq!(hits(&pending(&mut g), w), 0);
        }
        20506 => {
            let x = place(&mut g, &real("Grizzly Bears"), A, G);
            assert!(!legal(&g, x));
            fund(&mut g, "1g");
            assert!(legal(&g, x));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!legal(&g, x));
            main_phase(&mut g);
            play(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
fn apply(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn choose_pending(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    choose(g, true);
}
fn croc(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let s = add(&mut g, A, &c.def);
    let k = key(&g, s);
    let mut q = TriggerQueue::new();
    ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
    assert_eq!(hits(&q, s), 0);
    if c.id == 20541 {
        cast(&mut g, &real("Cloudshift"), A, vec![Target::Object(x)]);
        resolve(&mut g);
    } else {
        die(&mut g, x);
    }
    ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
    let mut later = pending(&mut g);
    q.entries.append(&mut later.entries);
    assert_eq!(hits(&q, s), 1);
    stack(&mut g, q);
    if c.id == 20542 {
        unit(&mut g, A);
    }
    assert_eq!(g.battlefield.len(), 2);
    resolve(&mut g);
    get(&g, k, G);
}
fn exalt(c: &Case) {
    for alone in [false, true] {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let x = unit(&mut g, A);
        for _ in 0..2 {
            fire(&mut g, s, true, 0, Some(x));
        }
        let ids = if alone { vec![x] } else { vec![x, s] };
        declare(&mut g, &ids, AttackTarget::Player(B));
        assert_eq!(g.stack.len(), if alone { 2 } else { 0 });
        if !alone {
            die(&mut g, s);
        }
        finish(&mut g);
        let n = if alone { 2 } else { 0 };
        stat(&g, x, 1 + n, 4 + n);
    }
}
fn eld(c: &Case) {
    let mut g = game();
    match c.id {
        20550 => {
            let s = add(&mut g, A, &c.def);
            let x = place(&mut g, &real("Grizzly Bears"), B, G);
            let k = key(&g, x);
            fire(&mut g, s, false, 0, Some(x));
            get(&g, k, X);
            fire(&mut g, s, true, 0, None);
            choose_pending(&mut g);
            let back = get(&g, k, F);
            assert_eq!(g.counter_count(back, CounterType::Finality), 1);
            apply(&mut g, s, Effect::destroy(ChooseSpec::SpecificObject(back)));
            get(&g, k, X);
        }
        20567 => {
            for _ in 0..2 {
                add(&mut g, A, &real("Walking Corpse"));
                top(&mut g, A, &real("Noxious Ghoul"));
            }
            let x = cast(&mut g, &c.def, A, vec![]);
            g.stack.last_mut().unwrap().x_value = Some(2);
            g.object_mut(x).unwrap().x_value = Some(2);
            resolve(&mut g);
            let q = pending(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            for &id in &g.battlefield {
                assert_eq!(g.current_name(id).as_deref(), Some("Noxious Ghoul"));
                assert_eq!(hits(&q, id), 2);
            }
        }
        20591 => {
            let s = add(&mut g, A, &c.def);
            let y = unit(&mut g, A);
            g.remove_summoning_sickness(s);
            let a = options(&g, s).remove(0);
            act(&mut g, A, a, &mut Choose(false)).unwrap();
            resolve(&mut g);
            assert!(g.battlefield.contains(&y));
            assert!(!g.battlefield.contains(&s));
            let ts = tokens(&g);
            assert_eq!(ts.len(), 1);
            stat(&g, ts[0], 3, 2);
        }
        20600 | 20602 => {
            let s = add(&mut g, B, &c.def);
            let t = place(&mut g, &real("Pacifism"), A, H);
            fund(&mut g, "1w");
            assert!(!legal(&g, t));
            if c.id == 20600 {
                arrive(&mut g, A, &real("Banishing Light"));
                target(&mut g, Target::Object(s));
                resolve(&mut g);
                assert!(!g.battlefield.contains(&s));
            } else {
                let a = place(&mut g, &real("Pacifism"), A, G);
                let k = key(&g, a);
                cast(&mut g, &real("Resurgent Belief"), A, vec![]);
                resolve(&mut g);
                let id = get(&g, k, F);
                assert_eq!(g.object(id).unwrap().attached_to, Some(Object(s)));
            }
        }
        20636 | 20640 => {
            let s = add(&mut g, A, &c.def);
            let land = c.id == 20636;
            let x = place(
                &mut g,
                &real(if land {
                    "Darksteel Citadel"
                } else {
                    "Ornithopter"
                }),
                A,
                G,
            );
            fire(&mut g, s, true, 0, Some(x));
            assert_eq!(legal(&g, x), !land);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!legal(&g, x));
        }
        _ => unreachable!(),
    }
}
fn ench(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    match c.id {
        20643 | 20689 => {
            let x = add(&mut g, A, &real("Grizzly Bears"));
            attach(&mut g, s, x);
            g.tap(x);
            apply(&mut g, s, Effect::untap(ChooseSpec::SpecificObject(x)));
            assert!(!g.is_tapped(x));
        }
        20688 => {
            let x = add(&mut g, A, &real("Serra Angel"));
            attach(&mut g, s, x);
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            let y = add(&mut g, A, &real("Soul Warden"));
            attach(&mut g, s, y);
            arrive(&mut g, B, &real("Grizzly Bears"));
            assert_eq!(hits(&pending(&mut g), y), 1);
        }
        20644 => {
            let x = add(&mut g, B, &real("Forest"));
            let y = unit(&mut g, A);
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_card_type(x, Land));
            assert!(g.object_has_card_type(y, Creature));
            for id in [x, y] {
                assert!(g.object_has_card_type(id, Enchantment));
            }
            stat(&g, y, 1, 4);
            cast(&mut g, &real("Disenchant"), A, vec![Target::Object(x)]);
            resolve(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        20645 => {
            step(&mut g, true);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(s)]);
        }
        20686 => {
            let x = add(&mut g, B, &real("Grizzly Bears"));
            let y = add(&mut g, A, &real("Forest"));
            g.refresh_continuous_state().unwrap();
            assert!(!g.object_has_card_type(x, Artifact));
            assert!(!g.object_has_card_type(y, Artifact));
            for z in [F, G, H, S, X] {
                let t = place(&mut g, &real("Grizzly Bears"), A, z);
                g.refresh_continuous_state().unwrap();
                assert!(g.object_has_card_type(t, Artifact));
                assert!(g.object_has_card_type(t, Creature));
            }
        }
        20687 => {
            let t = unit(&mut g, A);
            let a = add(&mut g, A, &real("Holy Strength"));
            let k = key(&g, a);
            attach(&mut g, a, t);
            assert!(g.object_has_card_type(a, Artifact));
            sba(&mut g);
            get(&g, k, F);
            add(&mut g, A, &real("March of the Machines"));
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_card_type(a, Creature));
            sba(&mut g);
            get(&g, k, G);
        }
        _ => unreachable!(),
    }
}
struct Seat {
    p: PlayerId,
    choice: usize,
    asked: bool,
}
impl DecisionMaker for Seat {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        assert_eq!(c.player, self.p);
        self.asked = true;
        vec![
            c.options
                .iter()
                .filter(|o| o.legal)
                .nth(self.choice)
                .unwrap()
                .index,
        ]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        assert_eq!(c.player, self.p);
        self.asked = true;
        self.choice == 0
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert_eq!(c.player, self.p);
        self.asked = true;
        vec![
            c.candidates
                .iter()
                .filter(|o| o.legal)
                .nth(self.choice)
                .unwrap()
                .id,
        ]
    }
}
fn end(c: &Case) {
    for i in 0..2 {
        let mut g = game();
        let mut dm = Seat {
            p: B,
            choice: i,
            asked: false,
        };
        match c.id {
            20692 => {
                let x = unit(&mut g, B);
                let y = unit(&mut g, B);
                let low = add(&mut g, B, &real("Ornithopter"));
                cast(&mut g, &c.def, A, vec![Target::Player(B)]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.asked);
                assert!(g.battlefield.contains(&low));
                assert_ne!(g.battlefield.contains(&x), g.battlefield.contains(&y));
                assert_eq!(g.exile.len(), 1);
            }
            20701 | 20703 => {
                let x = unit(&mut g, B);
                if c.id == 20701 {
                    g.object_mut(x).unwrap().kind = ironsmith::ObjectKind::Token;
                }
                let k = key(&g, x);
                top(&mut g, B, &real("Island"));
                cast(&mut g, &c.def, A, vec![Target::Object(x)]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                let y = get(&g, k, Zone::Library);
                assert!(dm.asked);
                assert_ne!(g.player(B).unwrap().library[i], y);
                if c.id == 20701 {
                    sba(&mut g);
                    assert!(g.find_object_by_stable_id(k).is_none());
                }
            }
            20725 => {
                for _ in 0..2 {
                    add(&mut g, A, &c.def);
                    add(&mut g, A, &real("Walking Corpse"));
                }
                step(&mut g, false);
                assert_eq!(g.stack.len(), 2);
                if i == 1 {
                    add(&mut g, A, &real("Walking Corpse"));
                }
                finish(&mut g);
                assert_eq!(tokens(&g).len(), 2 + i);
            }
            20729 => {
                add(&mut g, A, &c.def);
                let p = if i == 0 { A } else { B };
                let x = unit(&mut g, p);
                g.refresh_continuous_state().unwrap();
                die(&mut g, x);
                let q = pending(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.last().unwrap().controller, p);
                assert_eq!(
                    g.stack.last().unwrap().targets,
                    vec![Target::Player(if i == 0 { B } else { A })]
                );
            }
            20732 => {
                let s = add(&mut g, A, &c.def);
                let t = unit(&mut g, B);
                change(
                    &mut g,
                    s,
                    Modification::ModifyPowerToughness {
                        power: -3,
                        toughness: 0,
                    },
                );
                fire(&mut g, s, true, 1, None);
                assert_eq!(g.current_power(s), Some(0));
                let mut combat = CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: s,
                    target: AttackTarget::Player(B),
                });
                combat.blockers.insert(s, vec![t]);
                combat.blocked_attackers.insert(s);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                ironsmith::execute_combat_damage_step(&mut g, &combat, false);
                assert_eq!(g.damage_on(t), 0);
                sba(&mut g);
                assert!(g.battlefield.contains(&t));
            }
            20737 => {
                let s = add(&mut g, A, &c.def);
                ability(&mut g, s, true, 3, vec![]);
                assert!(g.stack.last().unwrap().chosen_modes.is_none());
                dm.p = A;
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.asked);
                if i == 0 {
                    stat(&g, s, 4, 2);
                } else {
                    stat(&g, s, 2, 4);
                }
            }
            _ => unreachable!(),
        }
    }
}

fn dragon(c: &Case) {
    let mut g = game();
    let spell = c.faces.last().unwrap();
    let x = place(&mut g, spell, A, H);
    fund(&mut g, "2gw");
    let land = arrive(&mut g, A, &real("Secluded Steppe"));
    assert!(g.is_tapped(land));
    assert!(g.stack.is_empty());
    assert!(!legal(&g, x));
    let y = place(&mut g, &real("Secluded Steppe"), A, H);
    use_one(&mut g, y);
    let id = g.stack.last().unwrap().target_id();
    let a = action(&g, A, x).expect("cycling ability is a legal target");
    act(&mut g, A, a, &mut Aim(Target::Object(id))).unwrap();
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert!(g.player(A).unwrap().hand.is_empty());
}
struct Search {
    back: ironsmith::ids::StableId,
    other: ironsmith::ids::StableId,
    spell: ObjectId,
    seen: bool,
}
impl DecisionMaker for Search {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = |x| c.candidates.iter().any(|o| o.id == x && o.legal);
        // Follow the physical cards across zone changes, but answer each
        // prompt with the current object ID for the expected zone.
        if c.player == B {
            let back = get(g, self.back, X);
            assert!(legal(back));
            assert!(legal(get(g, self.other, X)));
            return vec![back];
        }
        assert_eq!(c.player, A);
        if !self.seen {
            let cards = [self.back, self.other].map(|k| get(g, k, Zone::Library));
            for &x in &cards {
                assert!(legal(x));
            }
            for x in &g.player(A).unwrap().library {
                if !cards.contains(x) {
                    assert!(!legal(*x));
                }
            }
            self.seen = true;
            return cards.to_vec();
        }
        let other = get(g, self.other, X);
        assert!(legal(other));
        assert!(!legal(get(g, self.back, Zone::Library)));
        vec![other]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.spell);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
}
fn ultimatum(c: &Case) {
    let mut g = game();
    let back = top(&mut g, A, &real("Grizzly Bears"));
    let other = top(
        &mut g,
        A,
        &real(if c.id == 20376 {
            "Counterspell"
        } else {
            "Serra Angel"
        }),
    );
    let ko = key(&g, other);
    let blank = top(&mut g, A, &real("Ornithopter"));
    let multi = top(&mut g, A, &real("Watchwolf"));
    let s = cast(&mut g, &c.def, A, vec![]);
    let k = key(&g, s);
    if c.id == 20376 {
        let counter = real("Counterspell");
        let req = requirements(
            &g,
            counter.spell_effect.as_ref().unwrap(),
            A,
            Some(other),
            None,
        );
        assert!(
            req.iter()
                .any(|r| r.legal_targets.contains(&Target::Object(s))),
            "Ultimatum should be targetable before resolution"
        );
    }
    let mut dm = Search {
        back: key(&g, back),
        other: ko,
        spell: s,
        seen: false,
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.seen);
    get(&g, dm.back, Zone::Library);
    get(&g, k, X);
    assert!(
        g.player(A).unwrap().library.contains(&blank)
            && g.player(A).unwrap().library.contains(&multi)
    );
    get(&g, ko, S);
    if c.id == 20376 {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(s)]);
        resolve(&mut g);
        get(&g, k, X);
        get(&g, ko, G);
    }
}
fn redirect(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A);
    let y = unit(&mut g, B);
    let z = unit(&mut g, B);
    if c.id == 20523 {
        let s = arrive(&mut g, A, &c.def);
        assert_eq!(g.secret_chosen_player(s, A), Some(B));
        let a = cast(
            &mut g,
            &real("Common Bond"),
            B,
            vec![Target::Object(x), Target::Object(y)],
        );
        let action = options(&g, s).remove(0);
        act(&mut g, A, action, &mut Aim(Target::Object(a))).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(a)]);
        return;
    }
    let a = add(&mut g, A, &real("Holy Strength"));
    let b = add(&mut g, B, &real("Pacifism"));
    attach(&mut g, a, x);
    attach(&mut g, b, y);
    cast(&mut g, &c.def, A, vec![Target::Object(a)]);
    g.stack.last_mut().unwrap().targets[0] = Target::Object(b);
    assert_eq!(g.stack.last().unwrap().targets.len(), 1);
    let mut dm = Seat {
        p: A,
        choice: 0,
        asked: false,
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.asked);
    assert_eq!(g.object(a).unwrap().attached_to, Some(Object(x)));
    assert!([Some(Object(x)), Some(Object(z))].contains(&g.object(b).unwrap().attached_to));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "elves" => elves(c),
        "ember" => ember(c),
        "dragon" => dragon(c),
        "ultimatum" => ultimatum(c),
        "emet" => emet(c),
        "redirect" => redirect(c),
        "exalt" => exalt(c),
        "croc" => croc(c),
        "eld" => eld(c),
        "ench" => ench(c),
        "end" => end(c),
        _ => unreachable!(),
    }
}
