//! Gained abilities, copied permanents and links to specific source incarnations.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue, Until,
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
    object::{AttachmentTarget, ObjectKind},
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
fn counts(g: &GameState, id: ObjectId) -> (usize, usize) {
    let a = g.current_abilities(id).unwrap();
    let n = a
        .iter()
        .filter(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .count();
    (n, a.len() - n)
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
fn copy(c: &Case) {
    let mut g = game();
    let wall = c.name == "Wall of Stolen Identity";
    let d = match c.id {
        40110 => real("The Eldest Reborn"),
        40111 => real("Forest"),
        40112 => real("Jace Beleren"),
        74075 => real("Mutavault"),
        40117 => CardDefinitionBuilder::new(CardId::new(), "Legendary driver")
            .card_types(vec![Creature, Artifact])
            .subtypes(vec![Subtype::Vehicle, Subtype::Elf])
            .supertypes(vec![Supertype::Legendary])
            .power_toughness(PowerToughness::fixed(2, 4))
            .build(),
        _ => real("Grizzly Bears"),
    };
    let token = matches!(c.id, 40114 | 74079);
    let mut donor = if token {
        g.create_token_object_from_definition(&d, B, Zone::Battlefield)
    } else {
        add(&mut g, if c.id == 40117 { A } else { B }, &d)
    };
    if matches!(c.id, 40110..=40112 | 74075) {
        animate(&mut g, donor);
    }
    if c.id == 40118 {
        change(
            &mut g,
            donor,
            Modification::AddAbility(StaticAbility::shroud()),
        );
    }
    if matches!(c.id, 74080 | 40115) {
        donor = enter(&mut g, &real("Clone"), donor, true);
    }
    if c.id == 74083 {
        g.tap(donor);
    }
    if token {
        g.add_counters(donor, CounterType::PlusOnePlusOne, 3)
            .unwrap();
    }
    let x = enter(&mut g, &c.def, donor, true);
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_name(x).as_deref(), Some(d.card.name.as_str()));
    assert_eq!(g.object(x).unwrap().kind, ObjectKind::Card);
    assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 0);
    if !wall {
        assert_eq!(g.current_card_types(x).unwrap(), vec![Artifact]);
        assert!(!g.current_has_subtype(x, Subtype::Bear));
        assert!(!g.object_has_ability(x, &StaticAbility::shroud()));
        match c.id {
            40110 => {
                assert!(!g.current_has_subtype(x, Subtype::Saga));
                assert_eq!(g.counter_count(x, CounterType::Lore), 0);
                let _ = pending(&mut g);
                // add_counters returns the placement event to its caller.
                // Dispatch it so the copied chapter abilities see each threshold.
                for amount in [1, 2] {
                    let event = g.add_counters(x, CounterType::Lore, amount).unwrap();
                    g.queue_trigger_event(event.provenance(), event);
                    assert_eq!(hits(&pending(&mut g), x), amount as usize);
                }
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.battlefield.contains(&x));
            }
            40111 => {
                assert!(g.current_has_supertype(x, Supertype::Basic));
                assert!(!g.current_has_subtype(x, Subtype::Forest));
            }
            40112 => {
                assert_eq!(g.counter_count(x, CounterType::Loyalty), 0);
                assert_eq!(g.current_abilities(x).unwrap().iter().filter(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.is_loyalty_ability())).count(),3);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.battlefield.contains(&x));
            }
            40117 => {
                assert!(g.current_has_supertype(x, Supertype::Legendary));
                assert!(g.current_has_subtype(x, Subtype::Vehicle));
                assert!(!g.current_has_subtype(x, Subtype::Elf));
                ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, donor).unwrap();
                assert_ne!(g.battlefield.contains(&donor), g.battlefield.contains(&x));
            }
            _ => {}
        }
        if c.id != 40117 {
            assert_eq!(mana(&g, x).len(), 1);
            float(&mut g, x, 1);
            assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
        }
    } else {
        if c.id != 74075 {
            assert!(g.current_has_subtype(x, Subtype::Wall));
            assert!(g.object_has_ability(x, &StaticAbility::defender()));
            assert_eq!(g.current_power(x), Some(2));
        }
        if !matches!(c.id, 74079 | 74080) {
            assert_eq!(g.is_tapped(donor), c.id == 74083);
            if g.stack.is_empty() {
                let q = pending(&mut g);
                stack(&mut g, q);
            }
            assert_eq!(g.stack.len(), 1);
            if c.id == 74076 {
                remove(&mut g, x);
            }
            if c.id == 74082 {
                g.add_counters(donor, CounterType::PlusOnePlusOne, 1)
                    .unwrap();
            }
            resolve(&mut g);
            assert!(g.is_tapped(donor));
            if c.id == 74078 {
                take(&mut g, B, x);
                take(&mut g, A, x);
            }
            if c.id == 74075 {
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert!(!g.object_has_card_type(donor, Creature));
            }
            g.turn.active_player = B;
            ironsmith::turn::execute_untap_step(&mut g);
            assert_eq!(g.is_tapped(donor), !matches!(c.id, 74076 | 74078));
        }
    }
}
fn attach(g: &mut GameState, e: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(e, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn aegis(c: &Case) {
    let mut g = game();
    let e = add(&mut g, A, &c.def);
    let x = unit(&mut g, A);
    let d = match c.id {
        3996 => real("Mutavault"),
        3999 => real("Elvish Visionary"),
        _ => real("Grizzly Bears"),
    };
    let y = add(&mut g, B, &d);
    if c.id == 3996 {
        animate(&mut g, y);
    }
    if c.id == 3998 {
        change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
        g.add_counters(y, CounterType::PlusOnePlusOne, 2).unwrap();
    }
    if c.id == 3993 {
        change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
        g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
    }
    if c.id != 3995 {
        ability(&mut g, e, false, 0, vec![Target::Object(y)]);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 1);
    }
    if c.id == 3997 {
        let z = add(&mut g, B, &real("Llanowar Elves"));
        ability(&mut g, e, false, 0, vec![Target::Object(z)]);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 2);
    }
    let _ = pending(&mut g);
    let mut ids = vec![x];
    if c.id == 3997 {
        ids.push(unit(&mut g, A));
    }
    for (idx, host) in ids.into_iter().enumerate() {
        attach(&mut g, e, host);
        let q = pending(&mut g);
        assert_eq!(hits(&q, e), 1);
        stack(&mut g, q);
        let name = if matches!(c.id, 3995 | 3996) {
            "Witness"
        } else if idx == 1 {
            "Llanowar Elves"
        } else {
            d.card.name.as_str()
        };
        if c.id == 3997 {
            let pick = *g
                .exile
                .iter()
                .find(|&&i| g.object(i).unwrap().name == name)
                .unwrap();
            resolve_stack_entry_with(&mut g, &mut Pick(pick, true))
                .unwrap()
                .expect_complete();
            g.refresh_continuous_state().unwrap();
        } else {
            resolve(&mut g);
        }
        assert_eq!(g.current_name(host).as_deref(), Some(name));
        if idx == 1 {
            assert_eq!(g.current_name(x).as_deref(), Some("Witness"));
        }
        if matches!(c.id, 3993 | 3998) {
            assert_eq!(
                g.object_has_ability(host, &StaticAbility::flying()),
                c.id == 3993
            );
            assert_eq!(
                g.current_power(host),
                Some(if c.id == 3993 { 3 } else { 2 })
            );
        }
        if c.id == 3999 {
            assert_eq!(hits(&pending(&mut g), host), 0);
            assert!(g.battlefield.contains(&host));
        }
    }
}

struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements[0].legal_targets.contains(&t));
        vec![t]
    }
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
// Preserve the source acquisition captured by real activation. Constructing
// a bare StackEntry for a linked writer or reader loses that information.
fn announce(g: &mut GameState, p: PlayerId, x: ObjectId, n: usize, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(p);
    g.refresh_continuous_state().unwrap();
    let i = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    let a=ironsmith::compute_legal_actions(g,p).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==x && *ability_index==i)).expect("activation available");
    act(g, p, a, dm).unwrap();
}
fn cage(c: &Case) {
    let mut g = game();
    let d = real(match c.id {
        40422 => "Prototype Portal",
        40423 => "Izzet Chemister",
        40424 => "Sky Skiff",
        40425 => "Leonin Scimitar",
        40429 => "Prodigal Sorcerer",
        _ => "Dragon Hatchling",
    });
    let y = place(&mut g, &d, A, Zone::Hand);
    let k = g.object(y).unwrap().stable_id;
    let native = matches!(c.id, 40422..=40424);
    let x = if native {
        enter(&mut g, &c.def, y, true)
    } else {
        add(&mut g, A, &c.def)
    };
    g.remove_summoning_sickness(x);
    if native {
        let q = pending(&mut g);
        assert_eq!(hits(&q, x), 1);
        stack(&mut g, q);
        choose(&mut g, true);
    } else if c.id == 40430 {
        let copy = enter(&mut g, &real("Clone"), x, true);
        let q = pending(&mut g);
        assert_eq!(hits(&q, copy), 1);
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, x).unwrap();
        assert_ne!(g.battlefield.contains(&x), g.battlefield.contains(&copy));
        stack(&mut g, q);
        choose(&mut g, true);
    } else {
        fire(&mut g, x, false, 0, None);
    }
    let now = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&now));
    assert_eq!(g.counter_count(now, CounterType::Named("cage".into())), 1);
    match c.id {
        40422 => {
            assert_eq!(counts(&g, x).0, 1);
            // Portal's X is undefined without an imprint (50581). Fund
            // the caged donor's mana value to expose a false source link.
            fund(&mut g, "4");
            let offered = !options(&g, x).is_empty();
            if offered {
                announce(&mut g, A, x, 0, &mut First);
                choose(&mut g, true);
            }
            assert_eq!(
                g.battlefield.len(),
                1,
                "unlinked Portal ability created a token"
            );
            assert!(!offered, "undefined imprint cost treated as payable");
        }
        40423 => {
            let z = place(&mut g, &real("Opt"), A, Zone::Graveyard);
            let opt = g.object(z).unwrap().stable_id;
            fund(&mut g, "r");
            announce(&mut g, A, x, 0, &mut Aim(z));
            choose(&mut g, true);
            assert_eq!(g.exile.len(), 2);
            assert!(g.exile.contains(&g.find_object_by_stable_id(opt).unwrap()));
            assert!(g.exile.contains(&now));
            g.untap(x);
            fund(&mut g, "1r");
            announce(&mut g, A, x, 1, &mut First);
            assert!(!g.battlefield.contains(&x));
            choose(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.object(g.stack[0].object_id).unwrap().name, "Opt");
            assert_eq!(g.object(g.stack[0].object_id).unwrap().stable_id, opt);
            assert!(g.exile.contains(&now));
        }
        40424 => {
            let helper = unit(&mut g, A);
            g.tap(x);
            let a = options(&g, x).into_iter().next().expect("crew");
            act(&mut g, A, a, &mut Pick(helper, true)).unwrap();
            assert!(g.is_tapped(helper));
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.current_toughness(x), Some(4));
            assert!(g.object_has_card_type(x, Creature));
            assert!(g.object_has_card_type(x, Artifact));
        }
        40425 => {
            let y = unit(&mut g, A);
            fire(&mut g, x, true, 0, Some(y));
            assert_eq!(g.object(x).unwrap().attached_to, None);
        }
        40428 => {
            let z = place(&mut g, &d, A, Zone::Exile);
            g.add_counters(z, CounterType::Named("cage".into()), 1)
                .unwrap();
            g.refresh_continuous_state().unwrap();
            fund(&mut g, "rrr");
            for left in [2, 1] {
                assert_eq!(options(&g, x).len(), left);
                use_one(&mut g, x);
                resolve(&mut g);
            }
            assert!(options(&g, x).is_empty());
            assert_eq!(g.current_power(x), Some(6));
        }
        40429 => {
            let a = unit(&mut g, B);
            let _b = unit(&mut g, B);
            let action = options(&g, x).remove(0);
            act(&mut g, A, action, &mut Aim(a)).unwrap();
            remove(&mut g, a);
            resolve(&mut g);
            g.untap(x);
            assert!(options(&g, x).is_empty());
        }
        40430 => {
            assert_eq!(g.exile.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn gain(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    g.remove_summoning_sickness(src);
    let base = counts(&g, src);
    match c.id {
        1091 | 1092 => {
            let x = unit(&mut g, A);
            let other = unit(&mut g, A);
            g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
            g.refresh_continuous_state().unwrap();
            let before = counts(&g, x);
            let control = counts(&g, other);
            let mut d = real("Argothian Sprite");
            d.abilities
                .push(Ability::static_ability(StaticAbility::flying()));
            let y = place(&mut g, &d, B, Zone::Graveyard);
            fire(&mut g, src, true, 0, Some(y));
            assert_eq!(counts(&g, x).0, before.0 + 1);
            assert_eq!(counts(&g, other), control);
            if c.id == 1091 {
                assert_eq!(counts(&g, x).1, before.1);
            }
            assert!(!g.object_has_ability(x, &StaticAbility::flying()));
            fire(&mut g, x, true, 0, None);
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 3);
        }
        15354 => {
            let x = add(&mut g, B, &real("Mutavault"));
            animate(&mut g, x);
            assert!(!mana(&g, x).is_empty());
            fire(&mut g, src, true, 0, Some(x));
            assert_eq!(g.exile.len(), 1);
            assert_eq!(counts(&g, src), base);
        }
        18333 | 18335 => {
            let x = add(&mut g, B, &real("Dragon Hatchling"));
            g.refresh_continuous_state().unwrap();
            let p = g.current_power(src).unwrap();
            fund(&mut g, "r");
            use_one(&mut g, src);
            if c.id == 18335 {
                remove(&mut g, x);
            }
            resolve(&mut g);
            assert_eq!(g.current_power(src), Some(p + 1));
            if c.id == 18333 {
                assert_eq!(g.current_power(x), Some(0));
            }
        }
        18334 => {
            add(&mut g, B, &c.def);
            for p in [A, B] {
                add(&mut g, p, &real("Dragon Hatchling"));
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 1);
            }
            g.refresh_continuous_state().unwrap();
            for p in [A, B] {
                g.turn.priority_player = Some(p);
                assert!(
                    !ironsmith::compute_legal_actions(&g, p)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a, LegalAction::ActivateAbility { .. }))
                );
            }
        }
        21989 => {
            let x = add(&mut g, B, &real("Dragon Hatchling"));
            g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
            g.tap(src);
            g.refresh_continuous_state().unwrap();
            fund(&mut g, "u");
            assert!(options(&g, src).is_empty());
            fund(&mut g, "r");
            use_one(&mut g, src);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
        }
        28719 => {
            let x = add(&mut g, B, &real("Universal Solvent"));
            fire(&mut g, src, false, 0, Some(x));
            fund(&mut g, "7");
            let a = options(&g, src).remove(0);
            act(&mut g, A, a, &mut Aim(x)).unwrap();
            assert!(!g.battlefield.contains(&src));
            assert!(g.battlefield.contains(&x));
            resolve(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        42511 | 62715 => {
            let x = place(&mut g, &real("Plains"), A, Zone::Graveyard);
            if c.id == 62715 {
                fire(&mut g, src, false, 0, Some(x));
            }
            g.refresh_continuous_state().unwrap();
            float(&mut g, src, 1);
            assert_eq!(g.player(A).unwrap().mana_pool.white, 1);
        }
        51296 => {
            let x = add(&mut g, B, &real("Basking Rootwalla"));
            for _ in 0..2 {
                fire(&mut g, src, true, 0, Some(x));
            }
            fund(&mut g, "1g1g1g");
            for n in [2, 1] {
                assert_eq!(options(&g, src).len(), n);
                use_one(&mut g, src);
                resolve(&mut g);
            }
            assert!(options(&g, src).is_empty());
            assert_eq!(g.current_power(src), Some(7));
        }
        _ => unreachable!(),
    }
}

fn blink(g: &mut GameState, x: ObjectId) -> ObjectId {
    let k = g.object(x).unwrap().stable_id;
    for z in [Zone::Exile, Zone::Battlefield] {
        let now = g.find_object_by_stable_id(k).unwrap();
        g.move_object_by_effect(now, z).unwrap();
    }
    g.refresh_continuous_state().unwrap();
    let now = g.find_object_by_stable_id(k).unwrap();
    assert_ne!(now, x);
    now
}
fn last(g: &mut GameState, x: ObjectId) {
    let n = counts(g, x).0;
    ability(g, x, true, n - 1, vec![]);
}
fn sacrifice(g: &mut GameState, x: ObjectId) {
    last(g, x);
    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    choose(g, true);
}
fn broker_action(g: &mut GameState, x: ObjectId, p: PlayerId, read: bool) {
    g.untap(x);
    g.remove_summoning_sickness(x);
    if read {
        fund(g, "ub");
    }
    announce(g, p, x, usize::from(read), &mut First);
}
fn cache(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let broker = c.name == "Bane Alley Broker";
    let vault = c.name == "Knowledge Vault";
    top(&mut g, A, &real("Forest"));
    if broker {
        broker_action(&mut g, x, A, false);
        choose(&mut g, true);
    } else {
        fire(&mut g, x, vault, 0, None);
    }
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.exile.len(), 1);
    let one = g.exile[0];
    if matches!(c.id, 5077 | 37274 | 12837 | 5078) {
        assert_eq!(g.can_player_look_at_face_down_exiled_card(one, A), broker);
        assert!(!g.can_player_look_at_face_down_exiled_card(one, B));
    }
    if matches!(c.id, 5074 | 7696 | 12836) {
        let y = add(&mut g, A, &c.def);
        top(&mut g, A, &real("Island"));
        if broker {
            broker_action(&mut g, y, A, false);
            choose(&mut g, true);
        } else {
            fire(&mut g, y, false, 0, None);
        }
        assert_eq!(g.exile.len(), 2);
        if broker {
            broker_action(&mut g, y, A, true);
            choose(&mut g, true);
        } else {
            sacrifice(&mut g, y);
        }
        assert_eq!(g.exile.len(), 1);
        assert!(g.exile.contains(&one));
        let hand = &g.player(A).unwrap().hand;
        assert_eq!(hand.len(), 1);
        assert_eq!(g.object(hand[0]).unwrap().name, "Island");
    }
    if matches!(c.id, 5076 | 12837) {
        let new = blink(&mut g, x);
        if broker {
            broker_action(&mut g, new, A, true);
            choose(&mut g, true);
        } else {
            sacrifice(&mut g, new);
        }
        assert!(g.player(A).unwrap().hand.is_empty());
        assert!(g.exile.contains(&one));
    }
    if c.id == 5075 {
        take(&mut g, B, x);
        top(&mut g, B, &real("Island"));
        broker_action(&mut g, x, B, false);
        choose(&mut g, true);
        assert_eq!(g.exile.len(), 2);
        assert_eq!(g.object(one).unwrap().owner, A);
        assert_eq!(g.object(g.exile[1]).unwrap().owner, B);
    }
    if c.id == 5078 {
        broker_action(&mut g, x, A, true);
        take(&mut g, B, x);
        assert!(g.can_player_look_at_face_down_exiled_card(one, A));
        choose(&mut g, true);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    if matches!(c.id, 37272 | 37273) {
        place(&mut g, &real("Island"), A, Zone::Hand);
        last(&mut g, x);
        assert!(g.battlefield.contains(&x));
        if c.id == 37272 {
            last(&mut g, x);
            choose(&mut g, true);
            assert!(!g.battlefield.contains(&x));
        } else {
            take(&mut g, B, x);
        }
        choose(&mut g, true);
        assert_eq!(g.exile.contains(&one), c.id == 37273);
        let hand = &g.player(A).unwrap().hand;
        assert_eq!(hand.len(), 1);
        assert_eq!(
            g.object(hand[0]).unwrap().name,
            if c.id == 37272 { "Forest" } else { "Island" }
        );
    }
}
fn bag(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let second = if c.id == 4873 {
        Some(add(&mut g, A, &c.def))
    } else {
        None
    };
    top(&mut g, A, &real("Forest"));
    fire(&mut g, x, true, 0, None);
    assert!(g.player(A).unwrap().hand.is_empty());
    let y = g.player(A).unwrap().graveyard[0];
    assert!(g.stack.is_empty());
    let q = pending(&mut g);
    assert_eq!(hits(&q, x), 1);
    stack(&mut g, q);
    if c.id == 4874 {
        g.move_object_by_effect(y, Zone::Hand).unwrap();
    }
    let holder = g.stack.last().unwrap().object_id;
    while !g.stack.is_empty() {
        choose(&mut g, true);
    }
    if c.id == 4874 {
        assert!(g.exile.is_empty());
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    } else {
        assert_eq!(g.exile.len(), 1);
        let old = g.exile[0];
        if let Some(other) = second {
            let loser = if holder == x { other } else { x };
            sacrifice(&mut g, loser);
            assert!(g.exile.contains(&old));
            sacrifice(&mut g, holder);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        if c.id == 4872 {
            let new = blink(&mut g, x);
            sacrifice(&mut g, new);
            assert!(g.exile.contains(&old));
            assert!(g.player(A).unwrap().hand.is_empty());
        }
        if c.id == 4871 {
            last(&mut g, x);
            remove(&mut g, x);
            choose(&mut g, true);
            assert_eq!(g.exile.len(), 1);
            assert!(!g.exile.contains(&old));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn linked(c: &Case) {
    let mut g = game();
    let src = if c.id == 59766 {
        place(&mut g, &c.def, A, Zone::Hand)
    } else {
        add(&mut g, A, &c.def)
    };
    match c.id {
        12236..=12238 => {
            let creature = if c.id == 12236 {
                g.create_token_object_from_definition(&piece(&[Creature]), A, Zone::Battlefield)
            } else {
                unit(&mut g, A)
            };
            fire(&mut g, src, true, 0, Some(creature));
            assert_eq!(g.exile.len(), 1);
            if c.id == 12237 {
                let next = blink(&mut g, src);
                sacrifice(&mut g, next);
                assert_eq!(g.exile.len(), 1);
            } else {
                if c.id == 12238 {
                    let y = add(&mut g, A, &real("Mutavault"));
                    animate(&mut g, y);
                    fire(&mut g, src, true, 0, Some(y));
                }
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                sacrifice(&mut g, src);
                assert_eq!(g.battlefield.len(), usize::from(c.id == 12238));
                assert_eq!(g.exile.len(), usize::from(c.id == 12238));
                if c.id == 12238 {
                    assert_eq!(g.object(g.exile[0]).unwrap().name, "Mutavault");
                }
            }
        }
        71299 | 71300 => {
            let x = place(&mut g, &real("Grizzly Bears"), A, Zone::Graveyard);
            fire(&mut g, src, false, 0, Some(x));
            assert_eq!(g.exile.len(), 1);
            let now = if c.id == 71299 {
                blink(&mut g, src)
            } else {
                take(&mut g, B, src);
                src
            };
            g.move_object_by_effect(now, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q);
            resolve(&mut g);
            if c.id == 71299 {
                assert_eq!(g.exile.len(), 1);
                assert!(g.battlefield.is_empty());
            } else {
                control(&g, names(&g, "Grizzly Bears")[0], B);
            }
        }
        70801 => {
            for _ in 0..2 {
                place(&mut g, &real("Myr Enforcer"), A, Zone::Hand);
                fire(&mut g, src, false, 0, None);
            }
            assert_eq!(g.exile.len(), 2);
            last(&mut g, src);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        59766 => {
            // Panharmonicon supplies two actual triggers with independent targets.
            let pan = add(&mut g, A, &real("Panharmonicon"));
            let a = add(&mut g, B, &real("Grizzly Bears"));
            let b = add(&mut g, B, &real("Llanowar Elves"));
            let src = g.move_object_by_effect(src, Zone::Battlefield).unwrap();
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == src);
            assert_eq!(q.entries.len(), 2);
            let mut second = TriggerQueue::new();
            second.entries.push(q.entries.pop().unwrap());
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(a)).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut second, &mut Aim(b)).unwrap();
            resolve(&mut g);
            resolve(&mut g);
            assert_eq!(g.exile.len(), 2);
            remove(&mut g, src);
            let q = pending(&mut g);
            stack(&mut g, q);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            let t = *g.battlefield.iter().find(|&&id| id != pan).unwrap();
            control(&g, t, B);
            assert_eq!(g.current_power(t), Some(3));
            assert_eq!(g.current_toughness(t), Some(3));
        }
        8070 => {
            place(&mut g, &real("Forest"), A, Zone::Hand);
            top(&mut g, B, &real("Island"));
            g.turn.active_player = B;
            step(&mut g, false);
            resolve(&mut g);
            assert_eq!(g.exile.len(), 1);
            take(&mut g, B, src);
            g.turn.turn_number += 2;
            step(&mut g, false);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(g.exile.len(), 1);
        }
        18973..=18975 => {
            for _ in 0..5 {
                top(&mut g, A, &real("Forest"));
            }
            fire(&mut g, src, false, 0, None);
            assert_eq!(g.exile.len(), 5);
            if c.id == 18973 {
                for &i in g.exile.iter() {
                    assert!(!g.can_player_look_at_face_down_exiled_card(i, A));
                }
            } else {
                take(&mut g, B, src);
                let q = pending(&mut g);
                assert_eq!(hits(&q, src), 1);
                stack(&mut g, q);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 5);
                assert!(g.exile.is_empty());
            }
        }
        20716 | 20717 => {
            top(&mut g, A, &real("Plains"));
            fire(&mut g, src, false, 0, None);
            assert_eq!(g.exile.len(), 1);
            if c.id == 20716 {
                blink(&mut g, src);
                let _ = pending(&mut g);
            } else {
                take(&mut g, B, src);
                g.turn.active_player = B;
            }
            step(&mut g, false);
            assert_eq!(g.stack.len(), 1);
            choose(&mut g, true);
            assert_eq!(g.exile.len(), 1);
        }
        _ => unreachable!(),
    }
}

fn mantle(c: &Case) {
    use ironsmith::{ColorSet, ability::ProtectionFrom};
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let red = StaticAbility::protection(ProtectionFrom::Color(ColorSet::RED));
    let blue = StaticAbility::protection(ProtectionFrom::Color(ColorSet::BLUE));
    if c.name == "Death-Mask Duplicant" {
        fund(&mut g, "2");
        for protection in [red.clone(), blue.clone()] {
            let mut d = piece(&[Creature]);
            d.abilities.push(Ability::static_ability(protection));
            let y = place(&mut g, &d, A, Zone::Graveyard);
            let a = options(&g, x).remove(0);
            act(&mut g, A, a, &mut Aim(y)).unwrap();
            resolve(&mut g);
        }
        assert_eq!(g.exile.len(), 2);
        assert!(g.object_has_ability(x, &red) && g.object_has_ability(x, &blue));
    } else {
        let mut d = piece(&[Creature]);
        d.abilities.push(Ability::static_ability(red.clone()));
        d.abilities
            .push(Ability::static_ability(StaticAbility::hexproof()));
        let y = add(&mut g, A, &d);
        attach(&mut g, x, y);
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        let q = pending(&mut g);
        stack(&mut g, q);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 1);
        let z = unit(&mut g, A);
        attach(&mut g, x, z);
        assert!(g.object_has_ability(z, &red));
        assert!(g.object_has_ability(z, &StaticAbility::hexproof()));
        if c.id == 19331 {
            let new = blink(&mut g, x);
            attach(&mut g, new, z);
            assert!(!g.object_has_ability(z, &red));
            assert_eq!(g.exile.len(), 1);
        }
    }
}
fn duplicate(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let z = unit(&mut g, B);
    let y = add(&mut g, B, &real("Crusader of Odric"));
    fire(&mut g, x, false, 0, Some(y));
    assert!(g.exile.len() == 1);
    assert_eq!(g.current_power(x), Some(1));
    unit(&mut g, B);
    assert_eq!(g.current_power(x), Some(2));
    assert_eq!(g.current_toughness(x), Some(2));
    remove(&mut g, z);
    assert_eq!(g.current_power(x), Some(1));
    if c.id == 18969 {
        let n = add(&mut g, A, &c.def);
        g.player_mut(B).unwrap().life = 5;
        let shadow = add(&mut g, B, &real("Death's Shadow"));
        assert_eq!(g.current_power(shadow), Some(8));
        fire(&mut g, n, false, 0, Some(shadow));
        assert_eq!(g.current_power(n), Some(13));
    }
}
fn urn(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let token = c.id == 12244;
    for turn in 0..if token { 1 } else { 3 } {
        g.turn.turn_number += 1;
        let y = if token {
            g.create_token_object_from_definition(&piece(&[Creature]), A, Zone::Battlefield)
        } else {
            unit(&mut g, A)
        };
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        let q = pending(&mut g);
        assert_eq!(hits(&q, x), 1);
        stack(&mut g, q);
        choose(&mut g, true);
        assert_eq!(g.exile.len(), if token { 0 } else { turn + 1 });
        step(&mut g, true);
        assert_eq!(g.stack.len(), usize::from(turn == 2));
    }
    if !token {
        if c.id == 12246 {
            take(&mut g, B, x);
        }
        resolve(&mut g);
        assert_eq!(g.exile.len(), if c.id == 12246 { 3 } else { 0 });
        assert_eq!(g.battlefield.contains(&x), c.id == 12246);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "copy" => copy(c),
        "aegis" => aegis(c),
        "cage" => cage(c),
        "gain" => gain(c),
        "cache" => cache(c),
        "bag" => bag(c),
        "linked" => linked(c),
        "mantle" => mantle(c),
        "duplicate" => duplicate(c),
        "urn" => urn(c),
        _ => unreachable!(),
    }
}
