//! Verify an Aura's host, stable identity and zone at distinct resolution checkpoints.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CastingMethod, ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction,
    ObjectFilter, ObjectKind, PlayerFilter, StackEntry, StaticAbility, Step, Subtype, Supertype,
    Target, TriggerQueue, Until,
    ability::ProtectionFrom,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
    triggers::Trigger,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn shroud(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Knight")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .supertypes(vec![Supertype::Legendary])
        .subtypes(vec![
            Subtype::Knight,
            Subtype::Rogue,
            Subtype::Wizard,
            Subtype::Soldier,
            Subtype::Warrior,
            Subtype::Shaman,
        ])
        .power_toughness(PowerToughness::fixed(3, 8))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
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
fn cast(g: &mut GameState, d: &CardDefinition, target: Target, bestow: bool) -> ObjectId {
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
fn set(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn pump(g: &mut GameState, id: ObjectId, power: i32, toughness: i32) {
    change(
        g,
        id,
        Modification::ModifyPowerToughness { power, toughness },
    );
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn shuffled(g: &mut GameState, x: ObjectId, n: usize) {
    assert_eq!(hits(&pending(g), x), n, "shuffle count");
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn attached(g: &GameState, id: ObjectId, x: ObjectId) {
    assert_eq!(g.object(id).unwrap().attached_to, Some(Object(x)));
}
fn protect(g: &mut GameState, x: ObjectId) {
    change(
        g,
        x,
        Modification::AddAbility(StaticAbility::protection(ProtectionFrom::Color(
            ColorSet::WHITE,
        ))),
    );
}
fn effect(g: &mut GameState, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn move_in(g: &mut GameState, x: ObjectId) {
    effect(
        g,
        Effect::new(ironsmith::effects::MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(x),
            Zone::Battlefield,
            false,
        )),
    );
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn aura(c: &Case) {
    for legal in [true, false] {
        let mut g = game();
        let x = body(&mut g, B);
        assert!(!g.is_tapped(x));
        g.create_object_from_definition(&c.def, A, Zone::Library);
        let s = cast(&mut g, &c.def, Target::Object(x), false);
        let k = key(&g, s);
        if !legal {
            shroud(&mut g, x);
        }
        assert_eq!(
            validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2,
            !legal
        );
        resolve(&mut g);
        trigger(&mut g);
        assert_eq!(
            zone(&g, k),
            if legal {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
        if legal {
            attached(&g, now(&g, k), x);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
        } else {
            assert!(g.stack.is_empty());
        }
        if c.id == 97 {
            assert_eq!(g.current_controller(x), Some(if legal { A } else { B }));
        } else {
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(legal));
        }
    }
}
fn elk(c: &Case) {
    for before in [true, false] {
        let mut g = game();
        let animation = g.new_object_id();
        let x = if c.id == 69789 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
                .card_types(vec![Artifact])
                .subtypes(vec![Subtype::Vehicle])
                .power_toughness(PowerToughness::fixed(2, 5))
                .build();
            let x = put(&mut g, &d);
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    animation,
                    A,
                    EffectTarget::Specific(x),
                    Modification::AddCardTypes(vec![Creature]),
                )
                .until(Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            x
        } else if c.id == 69783 && !before {
            creature(&mut g, "Small", 1, 2)
        } else {
            body(&mut g, A)
        };
        assert!(g.current_is_creature(x));
        let modify = |g: &mut GameState| match c.id {
            69784 => {
                pump(g, x, 2, 1);
                g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
                change(g, x, Modification::SwitchPowerToughness);
            }
            69786 => change(g, x, Modification::AddAbility(StaticAbility::flying())),
            69791 => set(g, x, 5, 6),
            _ => {}
        };
        if before {
            modify(&mut g);
        }
        match c.id {
            69783 if before => {
                g.mark_damage(x, 3);
                sba(&mut g);
                assert!(g.battlefield.contains(&x));
            }
            69787 => change(
                &mut g,
                x,
                Modification::AddSubtypes(vec![Subtype::Equipment, Subtype::Vehicle]),
            ),
            69790 => change(&mut g, x, Modification::SetColors(ColorSet::BLUE)),
            _ => {}
        }
        let spell = cast(&mut g, &c.def, Target::Object(x), true);
        let k = key(&g, spell);
        resolve(&mut g);
        g.refresh_continuous_state().unwrap();
        let aura = now(&g, k);
        attached(&g, aura, x);
        if !before {
            modify(&mut g);
        }
        match c.id {
            69783 => {
                if !before {
                    g.mark_damage(x, 2);
                    sba(&mut g);
                    assert!(g.battlefield.contains(&x));
                    g.move_object_by_effect(aura, Zone::Exile).unwrap();
                }
                sba(&mut g);
                assert!(!g.battlefield.contains(&x));
            }
            69784 => assert_eq!(pt(&g, x), (5, 6)),
            69786 => assert_eq!(g.object_has_ability(x, &StaticAbility::flying()), !before),
            69787 | 69790 => {
                assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Elk]);
                assert_eq!(g.current_card_types(x).unwrap(), vec![Creature]);
                assert_eq!(g.current_colors(x), Some(ColorSet::GREEN));
                assert!(
                    g.current_supertypes(x)
                        .unwrap()
                        .contains(&Supertype::Legendary)
                );
            }
            69789 => {
                g.effect_store
                    .continuous_effects
                    .remove_effects_from_source(animation);
                g.refresh_continuous_state().unwrap();
                sba(&mut g);
                attached(&g, aura, x);
                assert!(g.current_is_creature(x));
                assert_eq!(pt(&g, x), (3, 3));
                g.move_object_by_effect(aura, Zone::Exile).unwrap();
                g.refresh_continuous_state().unwrap();
                assert!(!g.current_is_creature(x));
            }
            69791 => assert_eq!(pt(&g, x), if before { (3, 3) } else { (5, 6) }),
            _ => panic!(),
        }
    }
}
fn sovereign(c: &Case) {
    for mode in 0..=if c.id == 61123 { 2 } else { 1 } {
        let mut g = game();
        let s = put(&mut g, &c.def);
        let x = body(&mut g, A);
        let w = watch(&mut g, A);
        let n = match (c.id, mode) {
            (61123, 0) => "Artifact Possession",
            (61123, 2) | (61125, 1) => "Spreading Seas",
            _ => "Holy Strength",
        };
        if c.id == 61123 {
            protect(&mut g, x);
        }
        if c.id == 61126 && mode == 1 {
            shroud(&mut g, x);
        }
        let id = g.create_object_from_definition(&fixture(n), A, Zone::Library);
        let k = key(&g, id);
        let mut q = attack(&mut g, &[x]);
        q.entries.retain(|t| t.source == s);
        assert_eq!(q.entries.len(), 2);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if c.id == 61124 && mode == 1 {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        assert!(g.stack.iter().all(|e| e.targets.is_empty()));
        resolve(&mut g);
        resolve(&mut g);
        let ok = mode == 0 || c.id == 61126;
        assert_eq!(
            zone(&g, k),
            if ok { Zone::Battlefield } else { Zone::Library },
            "mode {mode}"
        );
        if ok {
            attached(&g, now(&g, k), x);
        }
        shuffled(&mut g, w, 1);
    }
}
fn attachment(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let other = body(&mut g, B);
    let a = cast(&mut g, &fixture("Holy Strength"), Target::Object(x), false);
    let k = key(&g, a);
    resolve(&mut g);
    let a = now(&g, k);
    attached(&g, a, x);
    assert_eq!(hits(&pending(&mut g), x), 1);
    for (host, n) in [(other, 0), (x, 1), (x, 0)] {
        effect(
            &mut g,
            Effect::attach_objects(
                ChooseSpec::SpecificObject(a),
                ChooseSpec::SpecificObject(host),
            ),
        );
        attached(&g, a, host);
        assert_eq!(hits(&pending(&mut g), x), n);
    }
}
fn estrid(c: &Case) {
    for ok in [true, false] {
        let mut g = game();
        let src = put(&mut g, &c.def);
        match c.id {
            21454 => {
                let x = put(&mut g, &fixture("Glorious Anthem"));
                g.tap(x);
                if ok {
                    let a = put(&mut g, &fixture("Song of the Dryads"));
                    assert!(g.attach_object_to_target(a, Object(x)));
                }
                use_ability(&mut g, c, src, 0, vec![]);
                resolve(&mut g);
                assert_eq!(g.is_tapped(x), !ok);
            }
            21456 | 21457 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Host")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(2, 3));
                let d = if ok {
                    d
                } else {
                    // Estrid is white too. Only bar enchantments, so the planeswalker can still target the host.
                    d.protection_from_card_type(Enchantment)
                };
                let x = put(&mut g, &d.build());
                let p = ability(&c.def, 1);
                let r = requirements(&g, &p, A, Some(src), None);
                assert!(r[0].legal_targets.contains(&Target::Object(x)));
                assert!(!r[0].legal_targets.contains(&Target::Object(src)));
                use_ability(&mut g, c, src, 1, vec![Target::Object(x)]);
                resolve(&mut g);
                let masks: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&t| g.object(t).unwrap().kind == ObjectKind::Token)
                    .collect();
                assert_eq!(masks.len(), usize::from(ok));
                if ok {
                    let a = masks[0];
                    attached(&g, a, x);
                    effect(
                        &mut g,
                        Effect::attach_objects(
                            ChooseSpec::SpecificObject(a),
                            ChooseSpec::SpecificObject(src),
                        ),
                    );
                    sba(&mut g);
                    attached(&g, a, src);
                }
            }
            21453 => {
                let mut keys = vec![];
                for name in ["One", "Two"] {
                    let d = CardDefinitionBuilder::new(CardId::new(), name)
                        .card_types(vec![Enchantment])
                        .with_trigger(
                            Trigger::enters_battlefield(ObjectFilter::permanent(), None),
                            vec![Effect::gain_life(1)],
                        )
                        .build();
                    let x = g.create_object_from_definition(
                        &d,
                        A,
                        if ok { Zone::Graveyard } else { Zone::Library },
                    );
                    keys.push(key(&g, x));
                }
                use_ability(&mut g, c, src, 2, vec![]);
                resolve(&mut g);
                let q = pending(&mut g);
                for k in keys {
                    assert_eq!(zone(&g, k), Zone::Battlefield);
                    assert_eq!(hits(&q, now(&g, k)), 2);
                }
            }
            _ => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Enchantress")
                    .card_types(if ok {
                        vec![Enchantment, Creature]
                    } else {
                        vec![Enchantment]
                    })
                    .power_toughness(PowerToughness::fixed(1, 4))
                    .build();
                let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
                let k = key(&g, x);
                let a =
                    g.create_object_from_definition(&fixture("Holy Strength"), A, Zone::Graveyard);
                let ak = key(&g, a);
                use_ability(&mut g, c, src, 2, vec![]);
                resolve(&mut g);
                assert_eq!(zone(&g, k), Zone::Battlefield);
                assert_eq!(
                    zone(&g, ak),
                    if ok {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard
                    }
                );
                if ok {
                    attached(&g, now(&g, ak), now(&g, k));
                }
            }
        }
    }
}
fn returning(c: &Case) {
    for ok in [true, false] {
        let mut g = game();
        let origin = if matches!(c.id, 8113 | 39658 | 41301) {
            Zone::Library
        } else {
            Zone::Graveyard
        };
        let d = if c.id == 8113 {
            c.def.clone()
        } else {
            fixture("Holy Strength")
        };
        let a = g.create_object_from_definition(
            &d,
            if matches!(c.id, 34363 | 45718) { B } else { A },
            origin,
        );
        let ak = key(&g, a);
        let mut src = None;
        match c.id {
            8113 | 53519 => {}
            39658 | 41301 => {
                let x = put(&mut g, &c.def);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
            }
            2522 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
                let k = key(&g, x);
                super::myriad::fund(&mut g, "3rgw");
                let action = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
                    .expect("cast Annie from hand");
                super::myriad::act(&mut g, A, action, &mut First).unwrap();
                resolve(&mut g);
                src = Some(now(&g, k));
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
            }
            _ => {
                let x = put(&mut g, &c.def);
                src = Some(x);
                if c.id == 58431 {
                    let m = CardDefinitionBuilder::new(CardId::new(), "Mount")
                        .card_types(vec![Creature])
                        .subtypes(vec![Subtype::Mount])
                        .power_toughness(PowerToughness::fixed(2, 4))
                        .protection_from(ColorSet::WHITE)
                        .build();
                    put(&mut g, &m);
                }
                use_ability(&mut g, c, x, 0, vec![Target::Object(a)]);
            }
        }
        // Only the Aura itself was announced. Add the potential host after that announcement.
        if let Some(x) = src {
            if c.id != 34363 || !ok {
                protect(&mut g, x);
            }
        }
        let host = if c.id == 34363 {
            src.unwrap()
        } else {
            let x = body(&mut g, if c.id == 45718 { A } else { B });
            shroud(&mut g, x);
            if !ok {
                protect(&mut g, x);
            }
            x
        };
        match c.id {
            8113 => move_in(&mut g, a),
            53519 => spell(&mut g, &c.def, vec![]),
            _ => resolve(&mut g),
        }
        if ok {
            assert_eq!(zone(&g, ak), Zone::Battlefield);
            attached(&g, now(&g, ak), host);
            assert_eq!(g.current_controller(now(&g, ak)), Some(A));
        } else if c.id == 41301 {
            assert!(matches!(zone(&g, ak), Zone::Hand | Zone::Library));
        } else {
            assert_eq!(zone(&g, ak), origin);
        }
    }
}
fn brought(c: &Case) {
    for ok in [true, false] {
        let mut g = game();
        let x = body(&mut g, A);
        let a = put(&mut g, &fixture("Holy Strength"));
        assert!(g.attach_object_to_target(a, Object(x)));
        let ak = key(&g, a);
        let k = key(&g, x);
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        sba(&mut g);
        let x = now(&g, k);
        let a = now(&g, ak);
        let host = body(&mut g, B);
        shroud(&mut g, host);
        if !ok {
            protect(&mut g, host);
        }
        spell(&mut g, &c.def, vec![Target::Object(x), Target::Object(a)]);
        assert_eq!(zone(&g, k), Zone::Battlefield);
        assert_eq!(
            zone(&g, ak),
            if ok {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
        if ok {
            attached(&g, now(&g, ak), host);
        }
    }
}
fn retether(c: &Case) {
    for ok in [true, false] {
        let mut g = game();
        if c.id == 53548 {
            let x = put(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![Land])
                    .power_toughness(PowerToughness::fixed(2, 3))
                    .build(),
            );
            if ok {
                change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
            }
            let a = g.create_object_from_definition(&fixture("Spreading Seas"), A, Zone::Graveyard);
            let k = key(&g, a);
            spell(&mut g, &c.def, vec![]);
            assert_eq!(
                zone(&g, k),
                if ok {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                }
            );
            if ok {
                attached(&g, now(&g, k), x);
            }
        } else {
            let x = body(&mut g, A);
            let ward = fixture("Tattoo Ward");
            let buff = fixture("Holy Strength");
            let a =
                g.create_object_from_definition(if ok { &ward } else { &buff }, A, Zone::Graveyard);
            let b =
                g.create_object_from_definition(if ok { &buff } else { &ward }, A, Zone::Graveyard);
            let (w, k) = if ok {
                (key(&g, a), key(&g, b))
            } else {
                (key(&g, b), key(&g, a))
            };
            spell(&mut g, &c.def, vec![]);
            attached(&g, now(&g, w), x);
            attached(&g, now(&g, k), x);
            sba(&mut g);
            assert_eq!(zone(&g, k), Zone::Graveyard);
            attached(&g, now(&g, w), x);
        }
    }
}
fn danitha(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let d = fixture(if c.id == 15224 {
            "Bonesplitter"
        } else {
            "Holy Strength"
        });
        let a = g.create_object_from_definition(&d, A, Zone::Graveyard);
        let k = key(&g, a);
        use_ability(&mut g, c, x, 0, vec![]);
        if gone {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(
            zone(&g, k),
            if gone && c.id == 15225 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        assert_eq!(
            g.object(now(&g, k)).unwrap().attached_to,
            if gone { None } else { Some(Object(x)) }
        );
    }
}
fn copy(c: &Case) {
    struct CopyDonor(bool);
    impl DecisionMaker for CopyDonor {
        fn decide_options(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            if let Some(copy) = c.options.iter().find(|o| {
                o.legal && o.description.starts_with("Enter as a copy of")
            }) {
                self.0 = true;
                return vec![copy.index];
            }
            First.decide_options(g, c)
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            First.decide_objects(g, c)
        }
    }
    for stack in [false, true] {
        for legal in [true, false] {
            let mut g = game();
            let mut host = None;
            if c.id == 21447 {
                let d = CardDefinitionBuilder::new(CardId::new(), "Token template")
                    .card_types(vec![Enchantment, Creature])
                    .power_toughness(PowerToughness::fixed(2, 3))
                    .flying()
                    .build();
                effect(&mut g, Effect::create_tokens(d, 1));
                let t = g.battlefield[0];
                assert_eq!(g.object(t).unwrap().kind, ObjectKind::Token);
                if !legal {
                    pump(&mut g, t, 4, 1);
                    g.add_counters(t, CounterType::PlusOnePlusOne, 1).unwrap();
                }
            } else {
                let x = body(&mut g, A);
                host = Some(x);
                let aura = put(
                    &mut g,
                    &fixture(if legal {
                        "Holy Strength"
                    } else {
                        "Tattoo Ward"
                    }),
                );
                assert!(g.attach_object_to_target(aura, Object(x)));
                g.refresh_continuous_state().unwrap();
                sba(&mut g);
                attached(&g, aura, x);
            }
            let x = g.create_object_from_definition(
                &c.def,
                A,
                if stack { Zone::Stack } else { Zone::Hand },
            );
            let k = key(&g, x);
            if stack {
                g.push_to_stack(StackEntry::new(x, A));
            } else {
                let s = g.new_object_id();
                let entry = Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                    ChooseSpec::SpecificObject(x),
                    Zone::Battlefield,
                    false,
                ));
                g.push_to_stack(StackEntry::ability(s, A, vec![entry]));
            }
            let mut chooser = CopyDonor(false);
            resolve_stack_entry_with(&mut g, &mut chooser).unwrap().expect_complete();
            assert!(chooser.0, "must choose to copy the sole enchantment");
            if c.id == 21447 {
                let x = now(&g, k);
                assert!(g.battlefield.contains(&x));
                assert_ne!(g.object(x).unwrap().kind, ObjectKind::Token);
                assert_eq!(pt(&g, x), (2, 3));
                assert!(g.object_has_ability(x, &StaticAbility::flying()));
            } else if legal {
                attached(&g, now(&g, k), host.unwrap());
            } else {
                assert_eq!(
                    zone(&g, k),
                    if stack { Zone::Graveyard } else { Zone::Hand }
                );
            }
        }
    }
}
fn equipment(c: &Case) {
    for equip in [false, true] {
        let mut g = game();
        let x = creature(&mut g, "Host", 2, 6);
        let item = fixture(if c.id == 60728 && equip {
            "Holy Strength"
        } else {
            "Bonesplitter"
        });
        let id = g.create_object_from_definition(
            &item,
            A,
            if c.id == 21835 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let k = key(&g, id);
        if c.id != 21835 {
            assert!(g.attach_object_to_target(id, Object(x)));
            attached(&g, id, x);
        }
        match c.id {
            60728 => {
                cast(&mut g, &c.def, Target::Object(id), false);
                resolve(&mut g);
            }
            69967 | 55674 => {
                let donor = if equip {
                    put(&mut g, &fixture("Short Sword"))
                } else {
                    body(&mut g, A)
                };
                let ts = vec![Target::Object(id), Target::Object(donor)];
                if c.id == 69967 {
                    spell(&mut g, &c.def, ts);
                } else {
                    let s = put(&mut g, &c.def);
                    use_ability(&mut g, c, s, 1, ts);
                    resolve(&mut g);
                }
            }
            21835 => {
                let s = put(&mut g, &c.def);
                let mut q = attack(&mut g, &[s]);
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack[0].targets, vec![Target::Object(id)]);
                resolve(&mut g);
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
                g.turn.priority_player = Some(A);
            }
            _ => {
                let s = put(&mut g, &c.def);
                if c.id == 64740 {
                    use_ability(&mut g, c, s, 0, vec![Target::Object(id)]);
                } else {
                    let n = c
                        .def
                        .abilities
                        .iter()
                        .filter(|a| matches!(&a.kind, AbilityKind::Triggered(_)))
                        .count();
                    use_ability(&mut g, c, s, n - 1, vec![]);
                }
                resolve(&mut g);
            }
        }
        g.refresh_continuous_state().unwrap();
        sba(&mut g);
        let id = now(&g, k);
        assert!(g.battlefield.contains(&id));
        if matches!(c.id, 55674 | 69967) {
            assert_eq!(
                g.current_subtypes(id)
                    .unwrap()
                    .contains(&Subtype::Equipment),
                equip
            );
            assert_eq!(
                g.object(id).unwrap().attached_to,
                if equip { Some(Object(x)) } else { None }
            );
        } else {
            assert!(g.object(id).unwrap().attached_to.is_none());
            if c.id != 60728 {
                assert!(g.current_is_creature(id));
                super::myriad::fund(&mut g, "1");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
                    .expect("equip");
                struct Aim(ObjectId);
                impl DecisionMaker for Aim {
                    fn decide_targets(&mut self, _: &GameState, t: &TargetsContext) -> Vec<Target> {
                        assert!(
                            t.requirements[0]
                                .legal_targets
                                .contains(&Target::Object(self.0))
                        );
                        vec![Target::Object(self.0)]
                    }
                }
                super::myriad::act(&mut g, A, a, &mut Aim(x)).unwrap();
                resolve(&mut g);
                assert!(g.object(id).unwrap().attached_to.is_none());
            } else {
                assert_eq!(g.current_card_types(id).unwrap(), vec![Land]);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cast" => aura(c),
        "elk" => elk(c),
        "sovereign" => sovereign(c),
        "attachment" => attachment(c),
        "estrid" => estrid(c),
        "returning" => returning(c),
        "retether" => retether(c),
        "danitha" => danitha(c),
        "copy" => copy(c),
        "equipment" => equipment(c),
        "brought" => brought(c),
        _ => panic!(),
    }
}
