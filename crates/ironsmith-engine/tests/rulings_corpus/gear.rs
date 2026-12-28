//! Real equip costs and timing via the priority loop. Triggered moves use the
//! named program so a response can change the equipment, the host, or both.
use super::myriad::{act, fund};
use super::*;
use Target::Object as O;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Supertype,
    Target, TriggerQueue, Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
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
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    fire(g, q);
}
fn fire(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        resolve(g);
    }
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
fn equip(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    if c.id == 30055 {
        activate(&mut g, s, None, None);
        resolve(&mut g);
        assert!(g.current_is_creature(s));
    }
    let x = creature(&mut g, "Current", 3, 8);
    if c.id == 58821 {
        attach(&mut g, s, x);
        for _ in 0..2 {
            activate(&mut g, s, Some(x), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(x));
        }
        return;
    }
    if c.id == 38891 {
        attach(&mut g, s, x);
        let other = add(&mut g, A, &real("Shuko"));
        assert!(options(&g, A, s).is_empty() && options(&g, A, other).is_empty());
        let y = creature(&mut g, "New", 2, 8);
        activate(&mut g, s, Some(y), None);
        resolve(&mut g);
        activate(&mut g, other, Some(x), None);
        resolve(&mut g);
        assert_eq!(host(&g, other), Some(x));
        return;
    }
    let y = creature(&mut g, "New", 2, 8);
    match c.id {
        16525 => {
            attach(&mut g, s, x);
            activate(&mut g, s, Some(y), Some(x));
            assert!(!g.battlefield.contains(&x));
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(y));
        }
        30055 => {
            fund(&mut g, "4");
            activate(&mut g, s, Some(x), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), None);
        }
        38468 | 38469 => {
            let e = add(&mut g, A, &real("Shuko"));
            attach(&mut g, e, x);
            let mut h = g.clone();
            remove(&mut h, s);
            assert_eq!(options(&h, A, e).len(), 1);
            for combat in [true, false] {
                let mut a = g.clone();
                let mut b = h.clone();
                for j in [&mut a, &mut b] {
                    if combat {
                        j.turn.phase = Phase::Combat;
                        j.turn.step = Some(Step::DeclareBlockers);
                    } else {
                        let id = j.create_object_from_definition(&real("Shock"), B, Zone::Stack);
                        j.push_to_stack(
                            StackEntry::new(id, B).with_targets(vec![Target::Player(A)]),
                        );
                    }
                    j.turn.priority_player = Some(A);
                }
                assert!(options(&b, A, e).is_empty());
                activate(&mut a, e, Some(y), None);
                resolve(&mut a);
                assert_eq!(host(&a, e), Some(y));
            }
        }
        40044 | 40045 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(4)
                .build();
            let w = add(&mut g, A, &d);
            let other = add(&mut g, B, &d);
            fund(&mut g, "1");
            let mut h = g.clone();
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::BeginCombat);
            assert!(options(&h, A, s).is_empty());
            let p = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Activated(a) => Some(a.effects),
                    _ => None,
                })
                .unwrap();
            let r = requirements(&g, &p, A, Some(s), None);
            for t in [x, other] {
                assert!(!r[0].legal_targets.contains(&O(t)));
            }
            activate(&mut g, s, Some(w), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(w));
            assert!(
                g.current_is_creature(w) && !g.current_has_card_type(w, CardType::Planeswalker)
            );
            assert_eq!(
                (g.current_power(w), g.current_toughness(w)),
                (Some(4), Some(4))
            );
        }
        46073 | 46074 | 46075 => {
            fund(&mut g, "4");
            activate(&mut g, s, Some(y), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), None);
            activate(&mut g, s, Some(x), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(x));
            assert_eq!(g.current_power(x), Some(6));
            g.add_counters(x, CounterType::MinusOneMinusOne, 3);
            sba(&mut g);
            assert_eq!(host(&g, s), Some(x));
            g.add_counters(x, CounterType::MinusOneMinusOne, 1);
            sba(&mut g);
            assert_eq!(host(&g, s), None);
        }
        50829 | 50830 => {
            // Restrict targets to x, independently of how a forced choice is represented.
            for z in [s, y] {
                change(&mut g, z, Modification::AddAbility(StaticAbility::shroud()));
            }
            let e = add(&mut g, A, &real("Bonesplitter"));
            let spare = add(&mut g, A, &real("Shuko"));
            add(&mut g, A, &real("Shuko"));
            g.refresh_continuous_state().unwrap();
            let free = options(&g, A, e);
            assert_eq!(free.len(), 1);
            let mut h = g.clone();
            fund(&mut h, "1");
            let both = options(&h, A, e);
            assert_eq!(both.len(), 2);
            if c.id == 50830 {
                // The printed ability is the option unavailable at zero mana.
                let paid = both.into_iter().find(|a| !free.contains(a)).unwrap();
                act(
                    &mut h,
                    A,
                    paid,
                    &mut Pick {
                        target: Some(x),
                        sac: None,
                    },
                )
                .unwrap();
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(h.stack.last().unwrap().targets, vec![O(x)]);
                resolve(&mut h);
                assert_eq!(host(&h, e), Some(x));
                return;
            }
            activate(&mut g, e, Some(x), None);
            let announced = g.stack.last().unwrap().targets.clone();
            for id in [s, spare] {
                let mut t = g.clone();
                remove(&mut t, id);
                resolve(&mut t);
                assert_eq!(
                    host(&t, e),
                    Some(x),
                    "removed {id:?}, announced {announced:?}"
                );
            }
            assert_eq!(
                announced,
                vec![O(x)],
                "granted equip must target at activation"
            );
        }
        55906 => {
            attach(&mut g, s, x);
            g.set_chosen_color(s, ironsmith::Color::Green);
            fund(&mut g, "3");
            activate(&mut g, s, Some(x), None);
            resolve(&mut g);
            assert_eq!(g.chosen_color(s), Some(ironsmith::Color::Green));
        }
        59066 | 59067 => {
            assert!(options(&g, A, s).is_empty());
            g.add_counters(s, CounterType::Charge, 2);
            attach(&mut g, s, x);
            assert_eq!(g.current_power(x), Some(5));
            activate(&mut g, s, Some(y), None);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(host(&g, s), Some(x));
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(y));
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_power(y), Some(3));
        }
        64721 => {
            fund(&mut g, "2");
            activate(&mut g, s, Some(x), None);
            resolve(&mut g);
            assert_eq!(host(&g, s), Some(x));
        }
        _ => unreachable!(),
    }
}
fn moving(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Old", 2, 7);
    let y = creature(&mut g, "New", 3, 9);
    match c.id {
        17260 | 25366 => {
            let e = add(&mut g, B, &real("Shuko"));
            attach(&mut g, e, x);
            g.tap(y);
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let ts = if c.id == 17260 {
                vec![O(x)]
            } else {
                vec![O(x), O(y)]
            };
            aim(
                &mut g,
                StackEntry::new(id, A),
                c.def.spell_effect.as_ref().unwrap(),
                ts,
            );
            resolve(&mut g);
            assert_eq!(host(&g, e), None);
            assert!(g.battlefield.contains(&e));
            assert_eq!(g.current_controller(e), Some(B));
            if c.id == 25366 {
                assert!(g.is_tapped(x) && g.is_tapped(y));
            }
        }
        29718 | 29725 | 29728 => {
            let s = add(&mut g, A, &c.faces[0]);
            let e = add(&mut g, B, &real("Bonesplitter"));
            attach(&mut g, e, x);
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
            for dest in [x, y] {
                let mut h = g.clone();
                program(&mut h, s, false, 0, vec![O(e), O(dest)], None);
                resolve(&mut h);
                assert_eq!(host(&h, e), Some(dest));
            }
            program(&mut g, s, false, 0, vec![O(e), O(y)], None);
            for mask in 1..4 {
                let mut h = g.clone();
                if mask & 1 != 0 {
                    remove(&mut h, e);
                }
                if mask & 2 != 0 {
                    remove(&mut h, y);
                }
                assert_eq!(
                    validate_stack_entry_targets(&h, h.stack.last().unwrap())
                        .unwrap()
                        .2,
                    mask == 3
                );
                resolve(&mut h);
                if mask == 2 {
                    assert_eq!(host(&h, e), Some(x));
                } else if mask == 1 {
                    assert_eq!(h.current_power(y), Some(3));
                }
            }
        }
        12612 | 12617 | 34245 | 40730 | 40732 => {
            let e = if c.id == 34245 {
                let z = g.create_object_from_definition(&c.def, A, Zone::Hand);
                g.move_object_by_effect(z, BF).unwrap()
            } else {
                add(&mut g, A, &c.def)
            };
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            let mantle = matches!(c.id, 40730 | 40732);
            for prior in [false, true] {
                if prior && !mantle {
                    continue;
                }
                let mut h = g.clone();
                if prior {
                    attach(&mut h, e, x);
                }
                let dest = if c.id == 40732 && prior { x } else { y };
                if mantle {
                    program(&mut h, e, false, 0, vec![O(dest)], None);
                } else {
                    let mut q = TriggerQueue::new();
                    if c.id == 34245 {
                        try_drain_pending_trigger_events(&mut h, &mut q).unwrap();
                    } else {
                        let event = ironsmith::TriggerEvent::new_with_provenance(
                            ironsmith::events::TurnedFaceUpEvent::new(e, A).with_snapshot(
                                ironsmith::UnifiedObjectSnapshot::from_object_id(&h, e),
                            ),
                            Default::default(),
                        );
                        q.entries.extend(ironsmith::check_triggers(&h, &event));
                    }
                    q.entries
                        .retain(|t| t.source == e && !t.ability.choices.is_empty());
                    assert_eq!(q.entries.len(), 1);
                    put_triggers_on_stack_with_dm(
                        &mut h,
                        &mut q,
                        &mut Pick {
                            target: Some(dest),
                            sac: None,
                        },
                    )
                    .unwrap();
                    assert_eq!(h.stack.last().unwrap().targets, vec![O(dest)]);
                }
                let mut bad = h.clone();
                change(
                    &mut bad,
                    dest,
                    Modification::AddAbility(StaticAbility::shroud()),
                );
                resolve(&mut bad);
                assert!(bad.battlefield.contains(&e));
                assert_eq!(host(&bad, e), prior.then_some(x));
                resolve(&mut h);
                assert_eq!(host(&h, e), Some(dest));
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        _ => {
            let e = add(&mut g, A, &c.def);
            attach(&mut g, e, x);
            let jitte = c.id >= 70992;
            program(&mut g, e, c.id != 38341, 0, vec![], jitte.then_some(0));
            for moved in [true, false] {
                let mut h = g.clone();
                if moved {
                    attach(&mut h, e, y);
                } else {
                    h.detach_object_from_current_target(e);
                }
                if matches!(c.id, 16526 | 70993) {
                    remove(&mut h, e);
                }
                resolve(&mut h);
                assert_eq!(h.current_power(x), Some(2));
                let delta = if matches!(c.id, 16526 | 16528) { 3 } else { 2 };
                assert_eq!(h.current_power(y), Some(3 + if moved { delta } else { 0 }));
            }
        }
    }
}
fn entered(c: &Case) {
    let mut g = game();
    if matches!(c.id, 28772 | 28773) {
        let yours = (c.id == 28772).then(|| creature(&mut g, "Legal", 1, 3));
        add(&mut g, B, &real("Grizzly Bears"));
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let sid = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g);
        assert_eq!(host(&g, g.find_object_by_stable_id(sid).unwrap()), yours);
        return;
    }
    let e = add(&mut g, A, &c.def);
    if matches!(c.id, 54787 | 54788) {
        let d = if c.id == 54787 {
            CardDefinitionBuilder::new(CardId::new(), "Protected")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 3))
                .shroud()
                .build()
        } else {
            real("Goblin Brawler")
        };
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let x = g.move_object_by_effect(id, BF).unwrap();
        drain(&mut g);
        assert_eq!(host(&g, e), (c.id == 54787).then_some(x));
        return;
    }
    if matches!(c.id, 7234 | 75981) {
        let x = creature(&mut g, "Old", 3, 4);
        attach(&mut g, e, x);
        program(&mut g, e, false, 0, vec![], None);
        resolve(&mut g);
        if c.id == 75981 {
            assert!(g.battlefield.contains(&e) && !g.battlefield.contains(&x));
        } else {
            let token = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
                .unwrap();
            assert_eq!(host(&g, token), None);
            assert_eq!(host(&g, e), Some(x));
        }
        return;
    }
    for doubled in [true, false] {
        let mut h = g.clone();
        if doubled {
            add(&mut h, A, &real("Parallel Lives"));
        }
        program(&mut h, e, false, 0, vec![], None);
        assert!(host(&h, e).is_none());
        resolve(&mut h);
        let tokens: Vec<_> = h
            .battlefield
            .iter()
            .copied()
            .filter(|&i| {
                h.current_is_creature(i)
                    && h.object(i).unwrap().kind == ironsmith::ObjectKind::Token
            })
            .collect();
        assert_eq!(tokens.len(), if doubled { 2 } else { 1 });
        assert!(tokens.contains(&host(&h, e).unwrap()));
        assert!(h.stack.is_empty());
    }
}
fn steal(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::gain_control_with_duration(
            ChooseSpec::SpecificObject(x),
            Until::Forever,
        )],
    ));
    resolve(g);
    assert_eq!(g.current_controller(x), Some(B));
}
fn bonus(c: &Case) {
    let mut g = game();
    let e = add(&mut g, A, &c.def);
    if matches!(c.id, 30286 | 38456) {
        let victim = add(&mut g, B, &real("Grizzly Bears"));
        change(
            &mut g,
            victim,
            Modification::AddAbility(StaticAbility::protection(
                ironsmith_core::ProtectionFrom::CardType(CardType::Artifact),
            )),
        );
        for artifact in [false, true] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Source")
                .card_types(if artifact {
                    vec![CardType::Creature, CardType::Artifact]
                } else {
                    vec![CardType::Creature]
                })
                .power_toughness(PowerToughness::fixed(2, 3))
                .build();
            let src = add(&mut g, A, &d);
            attach(&mut g, e, src);
            let p = g
                .current_abilities(src)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Activated(a) => Some(a.effects),
                    _ => None,
                })
                .unwrap();
            let r = requirements(&g, &p, A, Some(src), None);
            assert_eq!(r[0].legal_targets.contains(&O(victim)), !artifact);
        }
        return;
    }
    let x = add(&mut g, A, &real("Grizzly Bears"));
    attach(&mut g, e, x);
    match c.id {
        8511 | 28963 => {
            let mate = add(
                &mut g,
                A,
                &real(if c.id == 8511 {
                    "Groom's Finery"
                } else {
                    "Bride's Gown"
                }),
            );
            let y = creature(&mut g, "Other", 2, 2);
            attach(&mut g, mate, y);
            assert_eq!(g.current_toughness(y), Some(4));
            steal(&mut g, x);
            assert_eq!(g.current_toughness(x), Some(4));
            assert_eq!(g.current_toughness(y), Some(2));
            assert_eq!(g.current_power(y), Some(4));
            assert!(g.object_has_ability(
                x,
                &if c.id == 8511 {
                    StaticAbility::first_strike()
                } else {
                    StaticAbility::deathtouch()
                }
            ));
        }
        15437 => {
            assert!(g.object_has_ability(e, &StaticAbility::indestructible()));
            assert!(!g.object_has_ability(x, &StaticAbility::indestructible()));
            g.mark_damage(x, 2);
            sba(&mut g);
            assert!(g.battlefield.contains(&e) && !g.battlefield.contains(&x));
        }
        27965 => {
            assert_eq!(g.current_power(x), Some(3));
            let extra = add(&mut g, A, &real("Bonesplitter"));
            attach(&mut g, extra, x);
            assert_eq!(g.current_power(x), Some(6));
        }
        55907 => {
            assert!(g.chosen_color(e).is_none());
            assert!(!g.object_has_ability(
                x,
                &StaticAbility::protection(ironsmith_core::ProtectionFrom::Colorless)
            ));
            assert_eq!(g.current_power(x), Some(4));
        }
        59292 => {
            assert!(g.current_has_card_type(x, CardType::Artifact));
            assert_eq!(g.current_colors(x), Some(ColorSet::GREEN));
        }
        _ => {
            let counter = CounterType::Named("hone".into());
            g.add_counters(e, counter.clone(), 2);
            assert_eq!(g.current_power(x), Some(4));
            match c.id {
                62722 => {
                    change(&mut g, e, Modification::RemoveAllAbilities);
                    assert_eq!(g.current_power(x), Some(4));
                }
                62723 => {
                    let other = add(&mut g, A, &real("Shuko"));
                    attach(&mut g, other, x);
                    g.add_counters(other, counter, 3);
                    assert_eq!(g.current_power(x), Some(8));
                }
                _ => {
                    for n in 0..3 {
                        let mut h = g.clone();
                        match n {
                            0 => {
                                h.detach_object_from_current_target(e);
                            }
                            1 => remove(&mut h, e),
                            _ => {
                                h.remove_counters(e, counter.clone(), 2, None, None)
                                    .unwrap();
                            }
                        }
                        assert_eq!(h.current_power(x), Some(2));
                    }
                }
            }
        }
    }
}
fn control(c: &Case) {
    let mut g = game();
    let e = add(&mut g, A, &c.def);
    let d = CardDefinitionBuilder::new(CardId::new(), "Test legend")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(2, 7))
        .build();
    let x = add(&mut g, A, &d);
    attach(&mut g, e, x);
    if matches!(c.id, 16051 | 45491) {
        fund(&mut g, "3");
        g.remove_summoning_sickness(x);
        assert_eq!(options(&g, A, x).len(), 1);
    }
    steal(&mut g, x);
    assert_eq!(g.current_controller(e), Some(A));
    assert_eq!(host(&g, e), Some(x));
    g.remove_summoning_sickness(x);
    match c.id {
        16051 | 45491 => {
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 3);
            assert!(options(&g, B, x).is_empty());
            steal(&mut g, e);
            assert_eq!(options(&g, B, x).len(), 1);
        }
        41108 => {
            let d = real("Shock");
            for p in [A, B] {
                let id = g.create_object_from_definition(&d, p, Zone::Stack);
                let r = requirements(&g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
                assert_eq!(r[0].legal_targets.contains(&O(x)), p == B);
            }
        }
        47698 => {
            g.player_mut(A).unwrap().life = 0;
            sba(&mut g);
            assert!(!g.player(A).unwrap().has_lost);
            g.detach_object_from_current_target(e);
            sba(&mut g);
            assert!(g.player(A).unwrap().has_lost);
        }
        75475 => {
            activate(&mut g, e, None, None);
            resolve(&mut g);
            assert!(!g.can_be_blocked(x));
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            assert!(!q.entries.is_empty());
            fire(&mut g, q);
            assert!(g.battlefield.contains(&x));
        }
        _ => {
            g.create_object_from_definition(&real("Grizzly Bears"), A, Zone::Library);
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            let mut q = TriggerQueue::new();
            apply_attacker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[AttackerDeclaration {
                    creature: x,
                    target: AttackTarget::Player(A),
                }],
            )
            .unwrap();
            g.combat = Some(combat.clone());
            fire(&mut g, q);
            match c.id {
                2233 => {
                    let spirits: Vec<_> = g
                        .battlefield
                        .iter()
                        .copied()
                        .filter(|&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
                        .collect();
                    assert_eq!(spirits.len(), 2);
                    for t in spirits {
                        assert!(
                            g.is_tapped(t)
                                && g.current_controller(t) == Some(A)
                                && !ironsmith::combat_state::is_attacking(
                                    g.combat.as_ref().unwrap(),
                                    t
                                )
                        );
                    }
                }
                47700 => {
                    assert_eq!(g.player(A).unwrap().life, 18);
                    assert_eq!(g.player(B).unwrap().life, 20);
                    assert_eq!(g.current_power(x), Some(4));
                }
                41114 => {
                    g.turn.step = Some(Step::CombatDamage);
                    let events =
                        ironsmith::game_loop::execute_combat_damage_step(&mut g, &combat, false);
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &events, &mut q);
                    fire(&mut g, q);
                }
                _ => unreachable!(),
            }
            if c.id != 2233 {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert!(g.player(B).unwrap().hand.is_empty());
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "equip" => equip(c),
        "move" => moving(c),
        "enter" => entered(c),
        "bonus" => bonus(c),
        "control" => control(c),
        _ => unreachable!(),
    }
}
