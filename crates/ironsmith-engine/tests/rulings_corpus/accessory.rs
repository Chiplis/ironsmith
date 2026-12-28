//! Attachment characteristics, equip and the source of granted abilities.
use super::myriad::{act, fund};
use super::*;
use Target::Object as O;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, LegalAction, StackEntry, StaticAbility, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
};
const BF: Zone = Zone::Battlefield;
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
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
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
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
fn host(g: &GameState, e: ObjectId) -> Option<ObjectId> {
    match g.object(e).unwrap().attached_to {
        Some(Object(x)) => Some(x),
        None => None,
        _ => panic!("unexpected attachment"),
    }
}
fn attach(g: &mut GameState, e: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(e, Object(x)));
    g.refresh_continuous_state().unwrap();
    assert_eq!(host(g, e), Some(x));
}
struct Pick {
    target: Option<ObjectId>,
    sac: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.target {
            assert!(
                c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&O(x)))
            );
            vec![O(x)]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .collect();
        ids.sort_by_key(|i| Some(*i) != self.sac);
        ids.truncate(c.min.max(1));
        ids
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(
        g,
        &mut Pick {
            target: None,
            sac: None,
        },
    )
    .unwrap()
    .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn options(g: &GameState, p: PlayerId, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect()
}
fn activate(g: &mut GameState, e: ObjectId, target: Option<ObjectId>, sac: Option<ObjectId>) {
    let a = options(g, A, e)
        .into_iter()
        .next()
        .expect("activation offered");
    act(g, A, a, &mut Pick { target, sac }).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, e);
}
fn program(
    g: &mut GameState,
    e: ObjectId,
    activated: bool,
    n: usize,
    ts: Vec<Target>,
    mode: Option<usize>,
) {
    let (idx, p) = g
        .current_abilities(e)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let entry = StackEntry::ability(e, A, p.clone())
        .with_ability_index(idx)
        .with_chosen_modes(mode.map(|m| vec![m]))
        .with_x(3);
    aim(g, entry, &p, ts);
}
struct Pilot(ObjectId);
impl DecisionMaker for Pilot {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.id == self.0 && x.legal));
        vec![self.0]
    }
}
fn crew(g: &mut GameState, x: ObjectId, pilot: ObjectId) {
    let i=g.current_abilities(x).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.mana_cost.costs().iter().any(|cost|cost.effect_ref().is_some_and(|e|e.downcast_ref::<ironsmith::effects::CrewCostEffect>().is_some())))).unwrap();
    g.turn.priority_player = Some(A);
    act(
        g,
        A,
        LegalAction::ActivateAbility {
            source: x,
            ability_index: i,
        },
        &mut Pilot(pilot),
    )
    .unwrap();
    assert!(g.is_tapped(pilot));
}
use CardType::{Artifact, Creature, Enchantment, Land};
use ironsmith::{
    ManaCost, ObjectKind, ability::ActivatedAbilityRuntimeExt,
    special_actions::perform_activate_mana_ability,
};
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Carrier")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 8))
        .build()
}
fn protect(g: &mut GameState, x: ObjectId) {
    change(
        g,
        x,
        Modification::AddAbility(StaticAbility::protection(
            ironsmith_core::ProtectionFrom::CardType(Artifact),
        )),
    );
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>, x: u32) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts).with_x(x));
}
fn token(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = add(g, A, d);
    g.object_mut(x).unwrap().kind = ObjectKind::Token;
    x
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn trigger(g: &mut GameState, s: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1, "trigger from {s:?}");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn returned(c: &Case) {
    let awakening = c.scenario.starts_with("shared:awakening");
    let d = if awakening {
        real("Abuelo's Awakening")
    } else {
        c.def.clone()
    };
    let size: i32 = if awakening { 1 } else { 4 };
    for other in [false, true] {
        let g = &mut game();
        let y = creature(g, "Test pilot", 2, 6);
        let donor = match c.id {
            242 | 15182 => real("Shuko"),
            243 | 15183 => {
                let mut obj = body();
                obj.card
                    .card_types
                    .push(if other { Enchantment } else { Artifact });
                obj.card.mana_cost = Some(ManaCost::from_generic(2));
                obj
            }
            _ => real("Sky Skiff"),
        };
        let old = g.create_object_from_definition(&donor, A, Zone::Graveyard);
        let key = g.object(old).unwrap().stable_id;
        let ordinary = matches!(c.id, 242 | 15182) && other;
        if ordinary {
            g.move_object_by_effect(old, BF).unwrap();
        } else {
            spell(g, &d, vec![O(old)], if awakening { 0 } else { 6 });
            resolve(g);
        }
        let s = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&s));
        if !ordinary {
            assert!(g.current_is_creature(s));
            assert_eq!(
                (g.current_power(s), g.current_toughness(s)),
                (Some(size), Some(size))
            );
        }
        match c.id {
            242 | 15182 => {
                activate(g, s, Some(y), None);
                resolve(g);
                assert_eq!(host(g, s), ordinary.then_some(y));
            }
            246 | 15186 => {
                if other {
                    change(g, s, Modification::AddCardTypes(vec![Creature]));
                    change(
                        g,
                        s,
                        Modification::SetPowerToughness {
                            power: 6.into(),
                            toughness: 7.into(),
                            sublayer: PtSublayer::Setting,
                        },
                    );
                } else {
                    crew(g, s, y);
                    resolve(g);
                }
                assert_eq!(
                    (g.current_power(s), g.current_toughness(s)),
                    if other {
                        (Some(6), Some(7))
                    } else {
                        (Some(size), Some(size))
                    }
                );
            }
            _ => assert!(g.current_has_card_type(s, if other { Enchantment } else { Artifact })),
        }
    }
}
fn produce(g: &mut GameState, id: ObjectId, last: bool) {
    let mut indices = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if t.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        });
    let i = if last { indices.last() } else { indices.next() }.unwrap();
    g.remove_summoning_sickness(id);
    perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
    assert!(g.is_tapped(id));
}
fn animate(c: &Case) {
    let g = &mut game();
    add(g, A, &c.def);
    let y = creature(g, "Recipient", 2, 6);
    let s = match c.id {
        3491 => add(g, A, &real("Red Herring")),
        3634 => {
            let mut blood = body();
            blood.card.card_types.push(Artifact);
            blood.card.subtypes.push(Subtype::Blood);
            token(g, &blood)
        }
        7432 | 15162 => {
            let converted = add(g, A, &real("Darksteel Citadel"));
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_subtype(converted, Subtype::Equipment));
            attach(g, converted, y);
            // An animated artifact no longer qualifies for either grant.
            change(g, converted, Modification::AddCardTypes(vec![Creature]));
            change(
                g,
                converted,
                Modification::SetPowerToughness {
                    power: 2.into(),
                    toughness: 2.into(),
                    sublayer: PtSublayer::Setting,
                },
            );
            sba(g);
            assert_eq!(host(g, converted), None);
            assert!(!g.current_has_subtype(converted, Subtype::Equipment));
            // A printed Equipment keeps the subtype and equip ability.
            let id = add(g, A, &real("Shuko"));
            attach(g, id, y);
            change(g, id, Modification::AddCardTypes(vec![Creature]));
            change(
                g,
                id,
                Modification::SetPowerToughness {
                    power: 2.into(),
                    toughness: 2.into(),
                    sublayer: PtSublayer::Setting,
                },
            );
            sba(g);
            assert_eq!(host(g, id), None);
            id
        }
        _ => add(g, A, &real("Darksteel Citadel")),
    };
    g.refresh_continuous_state().unwrap();
    assert!(g.current_has_subtype(s, Subtype::Equipment));
    if matches!(c.id, 7434 | 15170) {
        assert!(g.current_has_card_type(s, Land));
        assert!(g.object_has_ability(s, &StaticAbility::indestructible()));
        produce(g, s, false);
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
        activate(g, s, Some(y), None);
        resolve(g);
        assert_eq!(host(g, s), Some(y));
        assert_eq!(g.current_power(y), Some(if c.id == 15170 { 3 } else { 2 }));
    } else {
        assert!(g.current_is_creature(s));
        fund(g, "2");
        let a = options(g, A, s).pop().unwrap();
        act(
            g,
            A,
            a,
            &mut Pick {
                target: Some(y),
                sac: None,
            },
        )
        .unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
        resolve(g);
        assert_eq!(host(g, s), None);
    }
}
fn hone(c: &Case) {
    let g = &mut game();
    let a = add(g, A, &real("Shuko"));
    let b = add(g, A, &real("Bonesplitter"));
    let x = creature(g, "Carrier", 2, 7);
    attach(g, a, x);
    attach(g, b, x);
    assert_eq!(g.current_power(x), Some(5));
    for _ in 0..2 {
        spell(g, &c.def, vec![], 0);
        let key = g.object(g.stack[0].object_id).unwrap().stable_id;
        resolve(g);
        let s = g.find_object_by_stable_id(key).unwrap();
        trigger(g, s);
        resolve(g);
        remove(g, s);
    }
    let h = CounterType::Named("hone".into());
    for id in [a, b] {
        assert_eq!(g.counter_count(id, h.clone()), 2);
    }
    assert_eq!(g.current_power(x), Some(9));
    if c.id == 19106 {
        change(g, b, Modification::RemoveAllAbilities);
        assert_eq!(g.current_power(x), Some(7));
    } else if c.id == 19108 {
        for k in 0..3 {
            let mut branch = g.clone();
            match k {
                0 => {
                    assert!(branch.detach_object_from_current_target(b));
                }
                1 => remove(&mut branch, b),
                _ => {
                    branch.remove_counters(b, h.clone(), 2, None, None).unwrap();
                }
            }
            assert_eq!(branch.current_power(x), Some(if k == 2 { 7 } else { 5 }));
        }
    }
}
fn equipped(c: &Case) {
    let g = &mut game();
    let s = add(g, A, &c.def);
    let koll = matches!(c.id, 37336 | 37337);
    let x = if koll {
        token(g, &body())
    } else {
        add(g, A, &body())
    };
    let y = add(g, A, &body());
    let z = add(g, B, &body());
    let a = add(g, B, &real("Shuko"));
    let b = add(g, A, &real("Bonesplitter"));
    assert_eq!(g.current_power(x), Some(2));
    if c.id == 15124 {
        change(g, y, Modification::AddCardTypes(vec![Artifact]));
        change(g, y, Modification::AddSubtypes(vec![Subtype::Equipment]));
        assert!(g.current_has_subtype(y, Subtype::Equipment));
        assert!(!g.object_has_ability(y, &StaticAbility::flying()));
    }
    attach(g, a, x);
    assert_eq!(g.current_power(x), Some(if c.id == 15124 { 3 } else { 4 }));
    attach(g, b, x);
    if c.id == 15124 {
        for keyword in [StaticAbility::flying(), StaticAbility::haste()] {
            assert!(g.object_has_ability(x, &keyword));
            assert!(!g.object_has_ability(y, &keyword));
        }
    } else {
        assert_eq!(
            (g.current_power(x), g.current_toughness(x)),
            (Some(6), Some(9))
        );
        if koll {
            let aura = add(g, B, &real("Holy Strength"));
            attach(g, aura, x);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(7), Some(11))
            );
            attach(g, a, y);
            attach(g, b, y);
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(4), Some(11))
            );
            assert_eq!(g.current_power(y), Some(5));
        } else {
            if c.id == 62883 {
                change(g, s, Modification::AddCardTypes(vec![Artifact]));
                change(g, s, Modification::AddSubtypes(vec![Subtype::Equipment]));
                change(g, s, Modification::RemoveCardTypes(vec![Creature]));
                attach(g, s, y);
                assert_eq!(g.current_power(x), Some(6));
                assert_eq!(g.current_power(y), Some(3));
            }
            let other = add(g, A, &real("Shuko"));
            attach(g, other, z);
            assert_eq!(g.current_power(z), Some(3));
            g.create_object_from_definition(&body(), A, Zone::Library);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            trigger(g, s);
            resolve(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn granted(c: &Case) {
    for second in [false, true] {
        let g = &mut game();
        let s = add(g, A, &c.def);
        let x = add(g, A, &real("Grizzly Bears"));
        let mut recipient = body();
        recipient.card.subtypes.push(Subtype::Werewolf);
        let y = add(g, B, &recipient);
        let boom = matches!(c.id, 52323 | 52326);
        if !boom {
            protect(g, y);
        }
        g.remove_summoning_sickness(x);
        assert!(options(g, A, x).is_empty());
        attach(g, s, x);
        let list = options(g, A, x);
        let quiver = matches!(c.id, 75806 | 75808);
        assert_eq!(list.len(), if quiver { 2 } else { 1 });
        let k = usize::from(second && quiver);
        let a = list[k].clone();
        if c.id == 30339 && second {
            change(
                g,
                y,
                Modification::AddAbility(StaticAbility::protection(
                    ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN),
                )),
            );
            let ability = g
                .current_abilities(x)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Activated(a) => Some(a.effects),
                    _ => None,
                })
                .unwrap();
            let r = requirements(g, &ability, A, Some(x), None);
            assert!(!r[0].legal_targets.contains(&O(y)));
            assert!(r[0].legal_targets.contains(&O(x)));
            continue;
        }
        act(
            g,
            A,
            a,
            &mut Pick {
                target: Some(y),
                sac: None,
            },
        )
        .unwrap();
        assert_eq!(g.stack.last().unwrap().object_id, x);
        assert!(g.is_tapped(x));
        if boom {
            assert_eq!(host(g, s), None);
            if second {
                remove(g, s);
            }
        }
        resolve(g);
        assert_eq!(
            g.damage_on(y),
            if c.id == 30339 {
                2
            } else if k == 1 {
                3
            } else {
                1
            }
        );
        if boom {
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!second));
        }
    }
}
fn moving(c: &Case) {
    for blocked in [false, true] {
        let g = &mut game();
        let a = add(g, A, &real("Shuko"));
        let b = add(g, B, &real("Bonesplitter"));
        let old = add(g, B, &body());
        attach(g, a, old);
        if matches!(c.id, 12156 | 12159) {
            let s = add(g, A, &c.def);
            let y = add(g, A, &body());
            program(g, s, true, 1, vec![O(a), O(y)], None);
            if blocked {
                protect(g, y);
            }
            resolve(g);
            assert_eq!(host(g, a), Some(if blocked { old } else { y }));
        } else {
            spell(g, &c.def, vec![], 0);
            let key = g.object(g.stack[0].object_id).unwrap().stable_id;
            resolve(g);
            let s = g.find_object_by_stable_id(key).unwrap();
            trigger(g, s);
            if blocked {
                protect(g, s);
            }
            resolve(g);
            assert_eq!(host(g, a), Some(if blocked { old } else { s }));
            assert_eq!(host(g, b), (!blocked).then_some(s));
            assert_eq!(g.current_controller(b), Some(B));
        }
    }
}
fn exile(c: &Case) {
    for invalid in [false, true] {
        let g = &mut game();
        let x = add(g, B, &body());
        let y = add(g, A, &body());
        let e = add(g, A, &real("Shuko"));
        attach(g, e, x);
        let key = g.object(e).unwrap().stable_id;
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        aim(
            g,
            StackEntry::new(src, A),
            c.def.spell_effect.as_ref().unwrap(),
            vec![O(x), O(e)],
        );
        if invalid {
            if c.id == 23562 {
                attach(g, e, y);
            } else {
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            }
        }
        resolve(g);
        assert_eq!(
            g.exile.contains(&g.find_object_by_stable_id(key).unwrap()),
            !invalid
        );
        if !invalid || c.id == 23562 {
            assert_eq!(g.damage_on(x), 5);
        }
    }
}
fn grip(c: &Case) {
    for boost in [false, true] {
        let g = &mut game();
        let e = add(g, B, &real(if boost { "Short Sword" } else { "Shuko" }));
        spell(g, &c.def, vec![O(e)], 0);
        resolve(g);
        let t = tokens(g);
        assert_eq!(t.len(), 1);
        assert_eq!(host(g, e), Some(t[0]));
        assert_eq!(g.current_toughness(t[0]), Some(i32::from(boost)));
        sba(g);
        assert_eq!(tokens(g).len(), usize::from(boost));
        assert_eq!(g.current_controller(e), Some(A));
    }
}
fn counting(c: &Case) {
    for leaves in [false, true] {
        let g = &mut game();
        let s = add(g, A, &c.def);
        let e = add(g, B, &real("Shuko"));
        attach(g, e, s);
        let aura = add(g, B, &real("Holy Strength"));
        attach(g, aura, s);
        let wyleth = c.id == 76173;
        for _ in 0..3 {
            g.create_object_from_definition(&body(), A, Zone::Library);
        }
        program(g, s, false, 0, vec![], None);
        let other = add(g, A, &real("Bonesplitter"));
        attach(g, other, s);
        if leaves {
            remove(g, s);
        } else {
            g.detach_object_from_current_target(e);
        }
        resolve(g);
        let n = if leaves { 3 } else { 2 };
        if wyleth {
            assert_eq!(g.player(A).unwrap().hand.len(), n);
        } else {
            assert_eq!(tokens(g).len(), n);
        }
    }
}
fn tap_cost(c: &Case) {
    let g = &mut game();
    let flashback = c.id == 29004;
    let mut ids = vec![];
    for _ in 0..if flashback { 3 } else { 1 } {
        let x = add(g, A, &body());
        g.set_summoning_sick(x);
        ids.push(x);
    }
    let y = add(g, B, &body());
    g.tap(y);
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if flashback {
            Zone::Graveyard
        } else {
            Zone::Hand
        },
    );
    let key = g.object(id).unwrap().stable_id;
    if !flashback {
        fund(g, "w");
    }
    let offered = |state: &GameState| {
        ironsmith::compute_legal_actions(state, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
    };
    let mut short = g.clone();
    short.tap(ids[0]);
    assert!(offered(&short).is_none());
    let a = offered(g).expect("fresh creatures can pay tap cost");
    act(
        g,
        A,
        a,
        &mut Pick {
            target: (!flashback).then_some(y),
            sac: None,
        },
    )
    .unwrap();
    assert!(ids.iter().all(|&x| g.is_tapped(x)));
    assert!(g.battlefield.contains(&y));
    resolve(g);
    if flashback {
        assert_eq!(tokens(g).len(), 1);
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
    } else {
        assert_eq!(g.counter_count(ids[0], CounterType::PlusOnePlusOne), 1);
        assert!(!g.battlefield.contains(&y));
    }
}
fn mana(c: &Case) {
    use ironsmith::{
        costs::PaymentReason::{ActivateAbility, CastSpell},
        mana_payment::{
            ManaPaymentExecution, ManaPaymentFailure, ManaPaymentRequest,
            execute_mana_payment_plan, plan_first_mana_payment,
        },
    };
    for n in [0, 1] {
        let g = &mut game();
        let s = add(g, A, &c.def);
        let producer = if c.id == 45086 {
            add(g, A, &real("Forest"))
        } else {
            s
        };
        g.refresh_continuous_state().unwrap();
        produce(g, producer, c.id == 45086);
        let total = g.player(A).unwrap().mana_pool.total();
        assert_eq!(total, if c.id == 54930 { 4 } else { 2 });
        let request = |id, reason, cost| {
            let mut r = ManaPaymentRequest::new(A, id, reason, cost);
            r.allow_mana_abilities = false;
            r
        };
        let denied = |state: &GameState, r: &ManaPaymentRequest| {
            assert!(matches!(
                plan_first_mana_payment(state, r),
                Err(ManaPaymentFailure::NoLegalPlan)
            ))
        };
        let (valid, left) = if c.id == 12160 {
            let d = real(if n == 0 {
                "Short Sword"
            } else {
                "Flickering Ward"
            });
            let gear = add(g, A, &d);
            denied(
                g,
                &request(gear, ActivateAbility, d.card.mana_cost.clone().unwrap()),
            );
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            (
                request(spell, CastSpell, d.card.mana_cost.clone().unwrap()),
                1,
            )
        } else {
            let plain = g.create_object_from_definition(&real("Short Sword"), A, Zone::Hand);
            denied(g, &request(plain, CastSpell, ManaCost::from_generic(1)));
            let d = real("Soul Burn");
            let spell = g.create_object_from_definition(&d, A, Zone::Hand);
            // The payment planner receives a priced cost. Soul Burn's X
            // restriction is printed separately from its mana symbols.
            let cost = d.card.mana_cost.clone().unwrap().with_spending_restriction(
                ironsmith_core::mana::ManaSpendingRestriction::OnX {
                    colors: ColorSet::RED.union(ColorSet::BLACK),
                    maximum_per_color: None,
                },
            );
            let mut r = request(spell, CastSpell, cost);
            r.x_value = n;
            fund(g, "b");
            if n == 1 {
                denied(g, &r);
                fund(g, "r");
            }
            (r, total - 2)
        };
        let plan = plan_first_mana_payment(g, &valid)
            .unwrap_or_else(|e| panic!("eligible payment branch {n}: {e:?}"));
        assert_eq!(
            execute_mana_payment_plan(g, &valid, &plan, &mut First).unwrap(),
            ManaPaymentExecution::Paid
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), left);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shared:awakening:equip" | "shared:awakening:base" | "shared:awakening:crew" | "manse" => {
            returned(c)
        }
        "animate" => animate(c),
        "equipped" => equipped(c),
        "hone" => hone(c),
        "granted" => granted(c),
        "move" => moving(c),
        "exile" => exile(c),
        "grip" => grip(c),
        "count" => counting(c),
        "tap" => tap_cost(c),
        "mana" => mana(c),
        _ => unreachable!(),
    }
}
