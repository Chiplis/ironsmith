//! Returning cards, temporary token copies and linked departures.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::ObjectKind,
};
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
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
        if g.object(x).unwrap().name == "Arcane Artisan" {
            assert_eq!(
                req.len(),
                1,
                "one target player, used across multiple effects"
            );
        }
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
use super::myriad::attacks;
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
fn trigger(g: &mut GameState, q: &mut TriggerQueue) {
    ironsmith::game_loop::try_drain_pending_trigger_events(g, q).unwrap();
    ironsmith::put_triggers_on_stack(g, q).unwrap();
    finish(g);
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

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn token(g: &GameState) -> ObjectId {
    let t = tokens(g);
    assert_eq!(t.len(), 1);
    t[0]
}
fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn drain(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    finish(g);
}
fn mv(g: &GameState, x: ObjectId) -> u32 {
    ironsmith::UnifiedObjectSnapshot::from_object_id(g, x)
        .unwrap()
        .mana_value()
}
fn same(g: &GameState, x: ObjectId, n: &str) {
    assert_eq!(g.current_name(x).as_deref(), Some(n));
}
fn encore(c: &Case) {
    let mut g = three();
    let printed = c.name == "Phyrexian Triniform";
    let x = c.id == 2845;
    let d = if printed {
        c.def.clone()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Echo")
            .card_types(vec![Creature, Artifact])
            .subtypes(vec![Subtype::Rogue])
            .mana_cost(if x {
                ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Generic(1)])
            } else {
                ManaCost::from_generic(1)
            })
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    };
    let grave = place(&mut g, &d, A, Zone::Graveyard);
    if !printed {
        let src = add(&mut g, A, &c.def);
        if c.name == "Araumi of the Dead Tide" {
            fire(&mut g, src, true, 0, Some(grave));
        }
        g.refresh_continuous_state().unwrap();
    }
    fund(
        &mut g,
        if printed {
            "93"
        } else if x {
            "3"
        } else {
            "1"
        },
    );
    let a = options(&g, grave)
        .into_iter()
        .next()
        .expect("encore activation");
    struct X;
    impl DecisionMaker for X {
        fn decide_number(
            &mut self,
            _: &GameState,
            n: &ironsmith::decisions::context::NumberContext,
        ) -> u32 {
            2.min(n.max)
        }
    }
    if x {
        act(&mut g, A, a, &mut X).unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    } else {
        act(&mut g, A, a, &mut First).unwrap();
    }
    assert_eq!(g.stack.len(), 1);
    assert!(tokens(&g).is_empty());
    assert_eq!(g.exile.len(), 1);
    same(&g, g.exile[0], &d.card.name);
    let left = matches!(c.id, 2846 | 28533 | 48965 | 75574);
    if left {
        g.player_mut(C).unwrap().has_lost = true;
    }
    resolve(&mut g);
    let t = tokens(&g);
    assert_eq!(t.len(), if left { 1 } else { 2 });
    for &id in &t {
        same(&g, id, &d.card.name);
        assert!(g.object_has_ability(id, &StaticAbility::haste()));
        if x {
            assert_eq!(mv(&g, id), 1);
        }
    }
    if matches!(c.id, 2844 | 28531 | 48964 | 75573) {
        take(&mut g, B, t[0]);
        step(&mut g, true);
        finish(&mut g);
        // Triniform's other copy dies and can leave three Golem tokens.
        assert_eq!(
            tokens(&g)
                .into_iter()
                .filter(|&i| g.object(i).unwrap().name == d.card.name)
                .collect::<Vec<_>>(),
            vec![t[0]]
        );
        take(&mut g, A, t[0]);
        g.turn.turn_number += 1;
        step(&mut g, true);
        finish(&mut g);
        // Triniform's other copy dies and can leave three Golem tokens.
        assert_eq!(
            tokens(&g)
                .into_iter()
                .filter(|&i| g.object(i).unwrap().name == d.card.name)
                .collect::<Vec<_>>(),
            vec![t[0]]
        );
    } else if !left {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let (a, b) = (t[0], t[1]);
        assert!(!attacks(&g, &[]));
        assert!(!attacks(&g, &[(a, B), (b, B)]));
        let direct = attacks(&g, &[(a, B), (b, C)]);
        assert_ne!(direct, attacks(&g, &[(a, C), (b, B)]));
        if matches!(c.id, 2843 | 28530 | 48963 | 75572) {
            g.tap(a);
            assert!(attacks(&g, &[(b, if direct { C } else { B })]));
            assert!(!attacks(&g, &[]));
            g.tap(b);
            assert!(attacks(&g, &[]));
        }
    }
}
fn ghouls(c: &Case) {
    let mut g = game();
    let pair = c.id == 26575;
    let d = if pair {
        real("Soul Warden")
    } else {
        real("Grizzly Bears")
    };
    place(&mut g, &d, B, Zone::Graveyard);
    if pair {
        place(&mut g, &d, A, Zone::Graveyard);
    }
    cast(&mut g, &c.def, A, vec![]);
    choose(&mut g, true);
    let ids = names(&g, &d.card.name);
    assert_eq!(ids.len(), if pair { 2 } else { 1 });
    let x = ids[0];
    for &i in &ids {
        control(&g, i, A);
        assert!(g.current_has_subtype(i, Subtype::Zombie));
    }
    if pair {
        let q = pending(&mut g);
        for id in ids {
            assert_eq!(hits(&q, id), 1);
        }
    } else {
        let opp = unit(&mut g, B);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
        assert!(!ironsmith::can_block(
            g.object(opp).unwrap(),
            g.object(x).unwrap(),
            &g
        ));
        g.remove_summoning_sickness(x);
        assert!(attacks(&g, &[]));
        assert!(attacks(&g, &[(x, B)]));
        declare(&mut g, &[x], AttackTarget::Player(B));
        assert!(!g.stack.is_empty());
        finish(&mut g);
        if c.id == 26573 {
            change(&mut g, x, Modification::RemoveAllAbilities);
        }
        g.turn.step = Some(Step::EndCombat);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
        trigger(&mut g, &mut q);
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
    }
}
fn spirit(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let food = c.name.starts_with("Brenard");
    let donor = add(&mut g, B, &real("Grizzly Bears"));
    let x = unit(&mut g, A);
    if matches!(c.id, 31245 | 31247 | 8478) {
        super::prepare::copy_as(&mut g, x, donor);
    }
    if c.id == 31243 {
        add(&mut g, A, &real("Parallel Lives"));
    }
    let dead = die(&mut g, x);
    let k = g.object(dead).unwrap().stable_id;
    let q = pending(&mut g);
    assert_eq!(hits(&q, src), 1);
    stack(&mut g, q);
    if c.id == 31246 {
        g.move_object_by_effect(dead, Zone::Hand).unwrap();
    }
    choose(&mut g, true);
    if c.id == 31246 {
        assert!(tokens(&g).is_empty());
        assert!(g.exile.is_empty());
        return;
    }
    assert_eq!(g.exile.len(), 1);
    let t = tokens(&g);
    assert_eq!(t.len(), if c.id == 31243 { 2 } else { 1 });
    let y = t[0];
    if matches!(c.id, 31245 | 31247 | 8478) {
        same(&g, y, "Grizzly Bears");
        assert!(g.current_has_subtype(y, Subtype::Bear));
    }
    if food {
        let copy = enter(&mut g, &real("Clone"), y, true);
        remove(&mut g, src);
        for id in [y, copy] {
            assert!(g.current_has_subtype(id, Subtype::Food));
            assert!(g.current_has_subtype(id, Subtype::Golem));
            assert!(g.object_has_card_type(id, Artifact));
            assert_eq!(
                (g.current_power(id), g.current_toughness(id)),
                (Some(1), Some(1))
            );
        }
        fund(&mut g, "2");
        g.remove_summoning_sickness(copy);
        use_one(&mut g, copy);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 23);
    } else {
        assert!(g.current_has_subtype(y, Subtype::Spirit));
        if c.id == 31242 {
            let another = unit(&mut g, A);
            die(&mut g, another);
            drain(&mut g);
            assert_eq!(g.exile.len(), 2);
        }
        if c.id == 31244 {
            let copy = enter(&mut g, &real("Clone"), y, true);
            g.move_object_by_effect(copy, Zone::Hand).unwrap();
            let q = pending(&mut g);
            assert_eq!(hits(&q, copy), 1);
            stack(&mut g, q);
            finish(&mut g);
            assert_eq!(g.exile.len(), 1);
        }
        remove(&mut g, y);
        drain(&mut g);
        assert_eq!(
            g.exile
                .iter()
                .filter(|&&i| g.object(i).unwrap().kind == ObjectKind::Card)
                .count(),
            usize::from(c.id == 31242)
        );
        assert_eq!(
            g.object(g.find_object_by_stable_id(k).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    }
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
fn dance(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let d = if c.id == 15176 {
        real("Phantom Nomad")
    } else {
        real("Grizzly Bears")
    };
    let x = add(&mut g, B, &d);
    ability(&mut g, src, false, 0, vec![Target::Object(x)]);
    if c.id == 15174 {
        remove(&mut g, x);
    }
    if c.id == 15177 {
        remove(&mut g, src);
        let q = pending(&mut g);
        assert_eq!(hits(&q, src), 1);
        stack(&mut g, q);
        resolve(&mut g);
    }
    resolve(&mut g);
    if c.id == 15174 {
        assert!(tokens(&g).is_empty());
        assert!(g.battlefield.contains(&src));
        return;
    }
    let y = token(&g);
    same(&g, y, &d.card.name);
    assert_eq!(mv(&g, y), 2);
    match c.id {
        15172 => {
            die(&mut g, x);
            drain(&mut g);
            assert!(g.battlefield.contains(&y));
        }
        15173 | 15177 => {
            let s2 = add(&mut g, A, &c.def);
            fire(&mut g, s2, false, 0, Some(x));
            assert_eq!(tokens(&g).len(), 2);
            remove(&mut g, s2);
            drain(&mut g);
            assert_eq!(tokens(&g), vec![y]);
        }
        15176 => assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 2),
        _ => {}
    }
}
fn arcane(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    if c.id == 2929 {
        add(&mut g, A, &real("Parallel Lives"));
    }
    let d = if c.id == 2930 {
        CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .with_trigger(
                ironsmith::triggers::Trigger::beginning_of_end_step(ironsmith::PlayerFilter::Any),
                vec![Effect::gain_life(2)],
            )
            .build()
    } else {
        real("Grizzly Bears")
    };
    top(&mut g, A, &d);
    ability(&mut g, src, true, 0, vec![Target::Player(A)]);
    if c.id == 2927 {
        remove(&mut g, src);
        drain_above(&mut g, 1);
    }
    resolve(&mut g);
    assert_eq!(tokens(&g).len(), if c.id == 2929 { 2 } else { 1 });
    let previous = tokens(&g);
    if c.id == 2931 {
        let other = add(&mut g, A, &c.def);
        top(&mut g, A, &d);
        ability(&mut g, other, true, 0, vec![Target::Player(A)]);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
    }
    if c.id != 2927 {
        remove(&mut g, src);
        drain(&mut g);
    }
    step(&mut g, true);
    if c.id == 2930 {
        assert_eq!(g.stack.len(), 2);
        if g.stack[1].object_id == previous[0] {
            g.stack.swap(0, 1);
        }
        resolve(&mut g);
        assert!(tokens(&g).is_empty());
        assert_eq!(g.player(A).unwrap().life, 20);
    }
    finish(&mut g);
    assert!(previous.iter().all(|x| !g.battlefield.contains(x)));
    assert_eq!(tokens(&g).len(), usize::from(c.id == 2931));
    if c.id == 2930 {
        assert_eq!(g.player(A).unwrap().life, 22);
    }
}
fn drain_above(g: &mut GameState, n: usize) {
    let q = pending(g);
    stack(g, q);
    while g.stack.len() > n {
        resolve(g);
    }
}
fn faerie(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let two = c.id == 22417;
    if two {
        add(&mut g, A, &c.def);
    }
    let d = real(match c.id {
        22413 => "Yargle, Glutton of Urborg",
        22416 => "Elvish Visionary",
        _ => "Grizzly Bears",
    });
    if c.id == 22415 {
        let donor = add(&mut g, A, &d);
        let id = place(&mut g, &real("Clone"), B, Zone::Hand);
        let result = g
            .move_object_with_etb_processing_with_dm(id, Zone::Battlefield, &mut Pick(donor, true))
            .unwrap();
        assert!(!result.pending && result.programs.is_empty());
    } else if c.id == 22413 {
        let x = place(&mut g, &d, B, Zone::Hand);
        g.set_as_commander(x, B);
        let e = g
            .move_object_with_etb_processing(x, Zone::Battlefield)
            .unwrap();
        assert!(!e.pending && e.programs.is_empty());
    } else {
        arrive(&mut g, B, &d);
    }
    let mut q = pending(&mut g);
    assert_eq!(hits(&q, src), 1);
    q.entries.retain(|t| t.source == src || two);
    stack(&mut g, q);
    finish(&mut g);
    if two {
        let old = tokens(&g);
        assert_eq!(old.len(), 2);
        arrive(&mut g, B, &real("Llanowar Elves"));
        let q = pending(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
        assert_eq!(old.iter().filter(|x| g.battlefield.contains(x)).count(), 1);
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
        assert!(old.iter().all(|x| !g.battlefield.contains(x)));
    } else {
        let t = token(&g);
        same(&g, t, &d.card.name);
        control(&g, t, A);
        assert!(g.object_has_card_type(t, Artifact));
        assert!(!g.is_commander(t));
        if c.id == 22416 {
            assert_eq!(hits(&pending(&mut g), t), 1);
        }
        if c.id == 22419 {
            let z = enter(&mut g, &real("Clone"), t, true);
            assert!(g.object_has_card_type(z, Artifact) && g.object_has_card_type(z, Creature));
        }
    }
}
fn cadric(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let d = real("Yargle, Glutton of Urborg");
    let y = arrive(&mut g, A, &d);
    let q = pending(&mut g);
    assert_eq!(hits(&q, src), 1);
    stack(&mut g, q);
    fund(&mut g, "1");
    if c.id == 9259 {
        remove(&mut g, y);
    } else {
        g.add_counters(y, CounterType::PlusOnePlusOne, 2).unwrap();
    }
    choose(&mut g, true);
    let t = token(&g);
    same(&g, t, &d.card.name);
    assert_eq!(g.current_power(t), Some(9));
    assert_eq!(g.counter_count(t, CounterType::PlusOnePlusOne), 0);
    if c.id == 9261 {
        add(&mut g, A, &d);
        assert_eq!(
            ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
            1
        );
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, y).unwrap();
    }
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(g.battlefield.contains(&t));
    assert_eq!(
        names(&g, &d.card.name).len(),
        if c.id == 9259 { 1 } else { 2 }
    );
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        usize::from(c.id == 9261)
    );
}
fn tyrant(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    top(&mut g, A, &real("Forest"));
    if matches!(c.id, 72349 | 72353) {
        g.add_counters(src, CounterType::PlusOnePlusOne, 2).unwrap();
        die(&mut g, src);
        let q = pending(&mut g);
        stack(&mut g, q);
        resolve(&mut g);
        let t = token(&g);
        same(&g, t, &c.name);
        assert!(g.object_has_card_type(t, Artifact));
        assert_eq!(g.counter_count(t, CounterType::PlusOnePlusOne), 0);
        let q = pending(&mut g);
        assert_eq!(hits(&q, t), 1);
        stack(&mut g, q);
        resolve(&mut g);
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Guest")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(3, 2))
            .build();
        arrive(&mut g, A, &d);
        assert_eq!(hits(&pending(&mut g), src), 0);
        add(&mut g, A, &real("Glorious Anthem"));
        let x = arrive(&mut g, A, &d);
        assert_eq!(g.current_power(x), Some(4));
        let q = pending(&mut g);
        assert_eq!(hits(&q, src), 1);
        stack(&mut g, q);
        if c.id == 72352 {
            remove(&mut g, x);
        }
        resolve(&mut g);
    }
    assert_eq!(g.player(A).unwrap().life, 23);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}

fn harvester(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let enchant = c.name.starts_with("Anikthea");
    let wrap = c.name == "Cursecloth Wrappings";
    let d = real(if enchant {
        "Omen of the Sea"
    } else if matches!(c.id, 276 | 14815) {
        "Elvish Visionary"
    } else {
        "Grizzly Bears"
    });
    let y = add(&mut g, A, &d);
    g.add_counters(y, CounterType::PlusOnePlusOne, 2).unwrap();
    change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
    let z = die(&mut g, y);
    let mut other = None;
    if c.id == 274 {
        let night = CardDefinitionBuilder::new(CardId::new(), "Dream")
            .card_types(vec![Creature])
            .subtypes(vec![Subtype::Nightmare])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let old = g.create_token_object_from_definition(&night, A, Zone::Battlefield);
        let theirs = g.create_token_object_from_definition(&night, B, Zone::Battlefield);
        let card = add(&mut g, A, &night);
        other = Some((old, theirs, card));
    }
    fire(&mut g, src, !enchant, 0, Some(z));
    if wrap {
        fund(&mut g, "1g");
        use_one(&mut g, z);
        assert_eq!(g.exile.len(), 1);
        assert!(tokens(&g).is_empty());
        resolve(&mut g);
    }
    if c.id == 17107 {
        let ex = g.exile[0];
        fire(&mut g, src, true, 1, Some(ex));
    }
    if let Some((old, theirs, card)) = other {
        assert!(!g.battlefield.contains(&old));
        assert!(g.battlefield.contains(&theirs) && g.battlefield.contains(&card));
    }
    let t = *tokens(&g)
        .iter()
        .find(|&&x| g.current_controller(x) == Some(A))
        .unwrap();
    same(&g, t, &d.card.name);
    assert_eq!(g.counter_count(t, CounterType::PlusOnePlusOne), 0);
    assert!(!g.object_has_ability(t, &StaticAbility::flying()));
    if matches!(c.id, 276 | 2446 | 14815) {
        assert_eq!(hits(&pending(&mut g), t), 1);
    }
    let mut checks = vec![t];
    if matches!(c.id, 277 | 2448) {
        checks.push(enter(&mut g, &real("Clone"), t, true));
    }
    for x in checks {
        if enchant {
            assert!(g.object_has_card_type(x, Enchantment));
            assert!(g.current_has_subtype(x, Subtype::Zombie));
            assert_eq!(g.current_colors(x), Some(ColorSet::BLACK));
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_toughness(x), Some(3));
        } else if wrap {
            assert!(g.current_has_subtype(x, Subtype::Zombie));
            assert_eq!(g.current_colors(x), Some(ColorSet::WHITE));
            assert_eq!(mv(&g, x), 0);
        } else if c.id == 17107 {
            assert_eq!(g.current_power(x), Some(6));
            assert!(g.current_has_subtype(x, Subtype::Dinosaur));
            assert!(g.object_has_ability(x, &StaticAbility::trample()));
        } else {
            assert!(g.current_has_subtype(x, Subtype::Nightmare));
            if d.card.name == "Grizzly Bears" {
                assert!(g.current_has_subtype(x, Subtype::Bear));
            }
        }
    }
}
fn grave(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let d = real("Grizzly Bears");
    match c.id {
        17762 | 17763 => {
            unit(&mut g, A);
            unit(&mut g, A);
            let card = if c.id == 17762 {
                real("Crusader of Odric")
            } else {
                d
            };
            place(&mut g, &card, A, Zone::Graveyard);
            fund(&mut g, "1");
            use_one(&mut g, src);
            resolve(&mut g);
            let t = token(&g);
            assert!(g.current_has_subtype(t, Subtype::Construct));
            assert_eq!(g.current_power(t), Some(1));
            let other = CardDefinitionBuilder::new(CardId::new(), "Spare")
                .card_types(vec![Artifact, Creature])
                .subtypes(vec![Subtype::Construct])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            add(&mut g, A, &other);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(t), Some(2));
        }
        17083 => {
            for n in ["Grizzly Bears", "Ornithopter"] {
                let x = place(&mut g, &real(n), A, Zone::Graveyard);
                fire(&mut g, src, true, 0, Some(x));
                same(&g, src, n);
                assert!(
                    g.current_abilities(src)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
                );
            }
            assert!(!g.current_has_subtype(src, Subtype::Bear));
        }
        10476 | 10478 => {
            let y = if c.id == 10478 {
                g.create_token_object_from_definition(&d, B, Zone::Battlefield)
            } else {
                add(&mut g, B, &d)
            };
            g.add_counters(y, CounterType::PlusOnePlusOne, 4).unwrap();
            change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
            fund(&mut g, "1");
            die(&mut g, y);
            let q = pending(&mut g);
            stack(&mut g, q);
            choose(&mut g, true);
            same(&g, src, "Grizzly Bears");
            assert_eq!(g.current_power(src), Some(2));
            assert!(!g.object_has_ability(src, &StaticAbility::flying()));
            assert_eq!(g.object(src).unwrap().kind, ObjectKind::Card);
        }
        11733 | 11734 => {
            g.remove_summoning_sickness(src);
            let z = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Zombie])
                .power_toughness(PowerToughness::fixed(4, 3))
                .build();
            let y = if c.id == 11734 {
                g.create_token_object_from_definition(&z, A, Zone::Battlefield)
            } else {
                let donor = add(&mut g, B, &z);
                let a = unit(&mut g, A);
                super::prepare::copy_as(&mut g, a, donor);
                a
            };
            g.add_counters(y, CounterType::PlusOnePlusOne, 2).unwrap();
            fund(&mut g, "3");
            use_one(&mut g, src);
            assert!(!g.battlefield.contains(&y));
            resolve(&mut g);
            let t = tokens(&g);
            assert_eq!(t.len(), 2);
            for id in t {
                same(&g, id, "Walker");
                assert_eq!(g.current_power(id), Some(4));
            }
        }
        _ => unreachable!(),
    }
}
fn copies(c: &Case) {
    let mut g = game();
    let d = real(if c.id == 9226 {
        "Elvish Visionary"
    } else if c.id == 70313 {
        "Soul Warden"
    } else if matches!(c.id, 11941 | 25016) {
        "Yargle, Glutton of Urborg"
    } else {
        "Grizzly Bears"
    });
    let x = add(&mut g, A, &d);
    let mut targets = vec![Target::Object(x)];
    if matches!(c.id, 22909 | 25015 | 64215) {
        let donor = add(&mut g, B, &real("Llanowar Elves"));
        super::prepare::copy_as(&mut g, x, donor);
    }
    if c.id == 25016 {
        g.set_as_commander(x, A);
    }
    if c.id == 25017 {
        g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
        change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
    }
    if c.id == 70313 {
        let y = add(&mut g, A, &d);
        targets.push(Target::Object(y));
    }
    if c.id == 11941 {
        targets = vec![Target::Player(A)];
    }
    cast(&mut g, &c.def, A, targets);
    resolve(&mut g);
    match c.id {
        70313 => {
            let t = tokens(&g);
            assert_eq!(t.len(), 2);
            let q = pending(&mut g);
            for x in t {
                assert_eq!(hits(&q, x), 1);
            }
        }
        11941 => {
            assert_eq!(names(&g, &d.card.name).len(), 2);
            assert_eq!(
                ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
                1
            );
            ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, x).unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(names(&g, &d.card.name).len(), 1);
        }
        9226 => {
            let t = token(&g);
            assert_eq!(hits(&pending(&mut g), t), 1);
        }
        _ => {
            let t = token(&g);
            if matches!(c.id, 22909 | 25015 | 64215) {
                same(&g, t, "Llanowar Elves");
                assert!(g.current_has_subtype(t, Subtype::Elf));
            } else {
                same(&g, t, &d.card.name);
                assert!(!g.is_commander(t));
                assert!(!g.object_has_ability(t, &StaticAbility::flying()));
                assert_eq!(g.counter_count(t, CounterType::PlusOnePlusOne), 0);
            }
            if matches!(c.id, 25015..=25017) {
                control(&g, t, B);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "encore" => encore(c),
        "ghouls" => ghouls(c),
        "spirit" => spirit(c),
        "dance" => dance(c),
        "arcane" => arcane(c),
        "faerie" => faerie(c),
        "cadric" => cadric(c),
        "tyrant" => tyrant(c),
        "harvester" => harvester(c),
        "grave" => grave(c),
        "copies" => copies(c),
        _ => unreachable!(),
    }
}
