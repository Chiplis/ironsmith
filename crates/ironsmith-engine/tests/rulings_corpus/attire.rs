//! Attachment transitions and granted abilities under independent control.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    CardType::*,
    ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    ObjectKind, SelectObjectsContext, StackEntry, StaticAbility, Step, Subtype, Supertype, Target,
    TriggerQueue, Until,
    ability::ProtectionFrom,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decisions::context::{BooleanContext, TargetsContext},
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget::Object,
};
const P: CounterType = CounterType::PlusOnePlusOne;
thread_local! {
 static AXE:CardDefinition=super::subject(&serde_json::json!({"route":"bonesplitter","faces":["Bonesplitter"]})).remove(0);
}
fn axe(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    AXE.with(|d| g.create_object_from_definition(d, p, z))
}
#[derive(Default)]
struct D {
    targets: Vec<Target>,
    pick: Option<ObjectId>,
}
impl DecisionMaker for D {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "not offered {t:?}"
            )
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(i) = self.pick {
            // Akiri may prompt for the wearer before choosing the Equipment.
            if let Some(Object(host)) = g.object(i).and_then(|o| o.attached_to)
                && c.candidates.iter().any(|v| v.legal && v.id == host)
                && !c.candidates.iter().any(|v| v.legal && v.id == i)
            {
                return vec![host];
            }
            assert!(c.candidates.iter().any(|x| x.id == i && x.legal));
            vec![i]
        } else {
            c.candidates
                .iter()
                .filter(|x| x.legal)
                .map(|x| x.id)
                .take(c.min)
                .collect()
        }
    }
}
fn finish(g: &mut GameState, d: &mut D) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
}
fn pop(g: &mut GameState) {
    finish(g, &mut D::default());
}
fn apply(g: &mut GameState, id: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    pop(g);
}
fn queue(g: &mut GameState, targets: Vec<Target>) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets,
            pick: None,
        },
    )
    .unwrap();
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, Zone::Hand);
    g.move_object_by_effect(i, Zone::Battlefield).unwrap()
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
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
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Wearer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let x = g.create_object_from_definition(&d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn actions(g: &mut GameState, p: PlayerId, id: ObjectId) -> Vec<LegalAction> {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn press(g: &mut GameState, p: PlayerId, id: ObjectId, targets: Vec<Target>) {
    let a = actions(g, p, id);
    assert_eq!(a.len(), 1, "expected one usable ability: {a:?}");
    act(
        g,
        p,
        a[0].clone(),
        &mut D {
            targets,
            pick: None,
        },
    )
    .unwrap();
}
fn mainphase(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
}
fn animate(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddCardTypes(vec![Creature]));
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: 4.into(),
            toughness: 5.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn copy(g: &mut GameState, id: ObjectId, donor: ObjectId) {
    apply(
        g,
        id,
        Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(id),
            RuntimeModification::CopyOf {
                source: ChooseSpec::SpecificObject(donor),
                preserve_source_abilities: false,
                name_override: None,
                name_override_surface: None,
                add_supertypes: vec![],
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        )),
    );
    assert_eq!(g.current_name(id), g.current_name(donor));
}
fn souls(c: &Case) {
    for reverse in [false, true] {
        let mut g = game();
        let blade = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut host = creature(&mut g, "Bearer", 1, 1);
        let original = creature(&mut g, "Pattern", 4, 6);
        let mut donor = original;
        if c.id == 6607 {
            apply(
                &mut g,
                blade,
                Effect::create_token_copy(ChooseSpec::SpecificObject(if reverse {
                    host
                } else {
                    donor
                })),
            );
            let token = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            if reverse { host = token } else { donor = token }
        }
        if c.id == 6608 {
            donor = creature(&mut g, "Temporary", 2, 3);
            copy(&mut g, donor, original);
        }
        if c.id == 6609 && reverse {
            let rock = CardDefinitionBuilder::new(CardId::new(), "Stone")
                .card_types(vec![Artifact])
                .build();
            donor = g.create_object_from_definition(&rock, A, Zone::Battlefield);
            animate(&mut g, donor);
        }
        let was_token = g.object(host).unwrap().kind == ObjectKind::Token;
        if reverse && c.id != 6609 {
            g.add_counters(host, P, 2).unwrap();
        }
        g.tap(donor);
        g.add_counters(donor, P, 3).unwrap();
        let equipment = axe(&mut g, A, Zone::Battlefield);
        attach(&mut g, equipment, donor);
        change(
            &mut g,
            donor,
            Modification::AddAbility(StaticAbility::flying()),
        );
        fund(&mut g, "2");
        press(&mut g, A, blade, vec![Target::Object(host)]);
        pop(&mut g);
        queue(&mut g, vec![Target::Object(donor)]);
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
        if c.id == 6609 && reverse {
            assert!(!g.current_is_creature(host));
            sba(&mut g);
            on(&g, blade, None);
            assert_eq!(g.current_name(host).unwrap(), "Bearer");
            continue;
        }
        assert_eq!(g.current_name(host).unwrap(), "Pattern");
        assert_eq!(g.current_power(host), Some(if reverse { 6 } else { 4 }));
        assert_eq!(g.counter_count(host, P), if reverse { 2 } else { 0 });
        assert_eq!(g.object(host).unwrap().kind == ObjectKind::Token, was_token);
        assert!(!g.is_tapped(host) && !g.object_has_ability(host, &StaticAbility::flying()));
        on(&g, equipment, Some(donor));
        on(&g, blade, Some(host));
        if c.id == 6612 && reverse {
            let other = creature(&mut g, "Changed", 7, 8);
            copy(&mut g, donor, other);
        }
        g.move_object_by_effect(donor, Zone::Exile).unwrap();
        assert_eq!(g.current_name(host).unwrap(), "Pattern");
        assert!(g.detach_object_from_current_target(blade));
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_name(host).unwrap(), "Bearer");
    }
}
fn blood(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let blade = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = body(&mut g, A);
        let y = body(&mut g, A);
        change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Vampire]));
        let z = body(&mut g, p);
        if c.id != 6615 || p == A {
            attach(&mut g, blade, x);
        }
        if c.id == 6616 {
            g.mark_damage(x, 4);
            g.mark_damage(z, 4);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
        } else {
            g.move_object_by_effect(if c.id == 6617 { x } else { z }, Zone::Graveyard)
                .unwrap();
        }
        queue(&mut g, vec![]);
        assert_eq!(g.stack.len(), if c.id == 6616 { 2 } else { 1 });
        if c.id == 6615 {
            g.move_object_by_effect(blade, Zone::Exile).unwrap();
        }
        if matches!(c.id, 6617 | 6619) && p == B {
            attach(&mut g, blade, y);
        }
        while !g.stack.is_empty() {
            pop(&mut g);
        }
        if c.id == 6618 {
            attach(&mut g, blade, y);
        }
        if g.battlefield.contains(&x) {
            assert_eq!(
                g.counter_count(x, P),
                u32::from(!(matches!(c.id, 6615 | 6619) && p == B))
            );
        }
        assert_eq!(
            g.counter_count(y, P),
            if matches!(c.id, 6617 | 6619) && p == B {
                2
            } else {
                0
            }
        );
        if c.id != 6615 {
            assert_eq!(g.counter_count(blade, P), 0);
        }
    }
}
fn commander(c: &Case) {
    for second in [false, true] {
        let mut g = game();
        let e = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let cmd = |g: &mut GameState, n: &str, m: ManaSymbol| {
            let d = CardDefinitionBuilder::new(CardId::new(), n)
                .card_types(vec![Creature])
                .supertypes(vec![Supertype::Legendary])
                .partner()
                .mana_cost(ManaCost::from_pips(vec![vec![m]]))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let i = g.create_object_from_definition(&d, A, Zone::Command);
            g.set_as_commander(i, A);
            g.move_object_by_effect(i, Zone::Battlefield).unwrap()
        };
        if c.id == 15215 {
            let wearer = if second {
                cmd(&mut g, "Red", ManaSymbol::Red)
            } else {
                creature(&mut g, "Ordinary", 2, 2)
            };
            let other = cmd(&mut g, "Blue", ManaSymbol::Blue);
            let plain = creature(&mut g, "Plain", 2, 2);
            attach(&mut g, e, wearer);
            for id in [wearer, other, plain] {
                assert_eq!(g.current_power(id), Some(if id == plain { 2 } else { 4 }));
                assert_eq!(
                    g.object_has_ability(id, &StaticAbility::lifelink()),
                    id != plain
                );
            }
            g.detach_object_from_current_target(e);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(other), Some(2));
            continue;
        }
        let host = match c.id {
            12508 => creature(&mut g, "Ordinary", 2, 2),
            12509 => {
                let r = cmd(&mut g, "Red", ManaSymbol::Red);
                let b = cmd(&mut g, "Blue", ManaSymbol::Blue);
                assert_eq!(
                    g.get_commander_color_identity(A),
                    ColorSet::RED.union(ColorSet::BLUE)
                );
                if second { r } else { b }
            }
            _ => cmd(&mut g, "Blank", ManaSymbol::Generic(2)),
        };
        attach(&mut g, e, host);
        assert_eq!(g.current_power(host), Some(5));
        assert_eq!(g.current_toughness(host), Some(5));
        for color in [
            ColorSet::RED,
            ColorSet::BLUE,
            ColorSet::GREEN,
            ColorSet::WHITE,
            ColorSet::BLACK,
        ] {
            let protected =
                c.id == 12510 || c.id == 12509 && color != ColorSet::RED && color != ColorSet::BLUE;
            assert_eq!(
                g.object_has_ability(
                    host,
                    &StaticAbility::protection(ProtectionFrom::Color(color))
                ),
                protected,
                "{color:?}"
            );
        }
    }
}
fn grant(c: &Case) {
    for crossed in [true, false] {
        let mut g = game();
        let e = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = body(&mut g, A);
        let victim = body(&mut g, A);
        attach(&mut g, e, x);
        let p = if crossed {
            change(&mut g, x, Modification::ChangeController(B));
            g.remove_summoning_sickness(x);
            B
        } else {
            A
        };
        mainphase(&mut g, p);
        on(&g, e, Some(x));
        assert_eq!(g.current_controller(e), Some(A));
        for q in [A, B] {
            g.player_mut(q).unwrap().mana_pool.add(ManaSymbol::White, 1);
        }
        let target = match c.id {
            64256 | 64257 => Target::Player(B),
            11531 => Target::Object(axe(&mut g, A, Zone::Battlefield)),
            _ => Target::Object(victim),
        };
        if c.id == 75807 {
            change(
                &mut g,
                victim,
                Modification::AddSubtypes(vec![Subtype::Werewolf]),
            );
        }
        assert!(actions(&mut g, if p == A { B } else { A }, x).is_empty());
        let options = actions(&mut g, p, x);
        if crossed && matches!(c.id, 11531 | 6762) {
            assert!(options.is_empty());
            continue;
        }
        if c.id == 75807 {
            assert_eq!(options.len(), 2);
            let mut hits = Vec::new();
            for a in options {
                let mut h = g.clone();
                act(
                    &mut h,
                    p,
                    a,
                    &mut D {
                        targets: vec![target],
                        pick: None,
                    },
                )
                .unwrap();
                pop(&mut h);
                hits.push(h.damage_on(victim));
            }
            hits.sort();
            assert_eq!(hits, vec![1, 3]);
            continue;
        }
        press(&mut g, p, x, vec![target]);
        assert!(g.is_tapped(x));
        if matches!(c.id, 6762 | 11531) {
            assert!(!g.battlefield.contains(&e));
        } else {
            on(&g, e, None);
        }
        pop(&mut g);
        match c.id {
            30287 | 30288 => assert!(!g.battlefield.contains(&victim)),
            38457 | 38458 => assert!(g.is_tapped(victim)),
            64256 | 64257 => assert_eq!(g.players[1].life, 17),
            6762 => assert_eq!(g.damage_on(victim), 2),
            11531 => {
                let Target::Object(id) = target else {
                    unreachable!()
                };
                assert!(!g.battlefield.contains(&id));
            }
            _ => unreachable!(),
        }
    }
}
fn quality(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let gwyn = c.name.starts_with("Syr Gwyn");
    let legend = c.name == "Blackblade Reforged";
    let e = if gwyn {
        axe(&mut g, A, Zone::Battlefield)
    } else {
        src
    };
    let x = body(&mut g, A);
    if !gwyn {
        fund(&mut g, if legend { "3" } else { "1" });
    }
    let ordinary = actions(&mut g, A, e);
    if !gwyn {
        assert!(ordinary.is_empty());
    }
    change(
        &mut g,
        x,
        if legend {
            Modification::AddSupertypes(vec![Supertype::Legendary])
        } else {
            Modification::AddSubtypes(vec![Subtype::Knight])
        },
    );
    if c.id == 64935 {
        fund(&mut g, "1");
        let options = actions(&mut g, A, e);
        assert_eq!(options.len(), 2);
        let mut costs = Vec::new();
        for a in options {
            let mut h = g.clone();
            act(
                &mut h,
                A,
                a,
                &mut D {
                    targets: vec![Target::Object(x)],
                    pick: None,
                },
            )
            .unwrap();
            pop(&mut h);
            on(&h, e, Some(x));
            costs.push(h.player(A).unwrap().mana_pool.total());
        }
        costs.sort();
        assert_eq!(costs, vec![0, 1]);
        return;
    }
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    assert!(actions(&mut g, A, e).is_empty());
    mainphase(&mut g, A);
    press(&mut g, A, e, vec![Target::Object(x)]);
    let remove = |h: &mut GameState| {
        change(
            h,
            x,
            if legend {
                Modification::RemoveSupertypes(vec![Supertype::Legendary])
            } else {
                Modification::RemoveSubtypes(vec![Subtype::Knight])
            },
        )
    };
    let mut bad = g.clone();
    remove(&mut bad);
    pop(&mut bad);
    on(&bad, e, None);
    if gwyn {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    pop(&mut g);
    on(&g, e, Some(x));
    remove(&mut g);
    sba(&mut g);
    on(&g, e, Some(x));
}
fn armed(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let d = CardDefinitionBuilder::new(CardId::new(), "Rock")
        .card_types(vec![Artifact])
        .build();
    let animated = matches!(c.id, 7433 | 15165);
    let (src, e) = if animated {
        (
            g.create_object_from_definition(&c.def, A, Zone::Battlefield),
            g.create_object_from_definition(&d, A, Zone::Battlefield),
        )
    } else {
        let src = enter(&mut g, c);
        queue(&mut g, vec![]);
        pop(&mut g);
        let e = *g
            .battlefield
            .iter()
            .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
            .unwrap();
        (src, e)
    };
    assert!(g.current_has_subtype(e, Subtype::Equipment));
    if animated {
        attach(&mut g, e, x);
        animate(&mut g, e);
    } else {
        let second = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        fund(&mut g, "2");
        let action=actions(&mut g,A,e).into_iter().find(|a|{
 let LegalAction::ActivateAbility{ability_index,..}=a else{return false};
 let abilities=g.current_abilities(e).unwrap();
 matches!(&abilities[*ability_index].kind,ironsmith::AbilityKind::Activated(t) if !t.choices.is_empty())
 }).expect("equip");
        act(
            &mut g,
            A,
            action,
            &mut D {
                targets: vec![Target::Object(x)],
                pick: None,
            },
        )
        .unwrap();
        pop(&mut g);
        on(&g, e, Some(x));
        assert_eq!(g.players[0].mana_pool.total(), 0);
        assert_eq!(g.current_power(x), Some(7));
        g.move_object_by_effect(second, Zone::Exile).unwrap();
        assert_eq!(g.current_power(x), Some(5));
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    sba(&mut g);
    on(&g, e, None);
    assert!(!g.current_has_subtype(e, Subtype::Equipment));
    assert_eq!(g.current_power(x), Some(3));
}
fn token(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let dread = matches!(c.id, 12727 | 14864 | 17458 | 36750);
        if dread {
            for _ in 0..2 {
                axe(&mut g, A, Zone::Library);
            }
        }
        let e = enter(&mut g, c);
        queue(&mut g, vec![]);
        assert_eq!(g.stack.len(), 1);
        if gone {
            g.move_object_by_effect(e, Zone::Exile).unwrap();
        }
        pop(&mut g);
        let x = *g.battlefield.iter().find(|&&id| id != e).unwrap();
        assert_eq!(g.battlefield.len(), if gone { 1 } else { 2 });
        if dread {
            assert!(g.is_face_down(x));
            assert_eq!(g.players[0].graveyard.len(), 1);
            assert!(g.players[0].library.is_empty());
        } else {
            assert_eq!(g.object(x).unwrap().kind, ObjectKind::Token);
            assert!(g.current_has_subtype(
                x,
                match c.id {
                    2137 => Subtype::Soldier,
                    5227 => Subtype::Thopter,
                    _ => Subtype::Wolf,
                }
            ));
        }
        if !gone {
            on(&g, e, Some(x));
        }
    }
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let i = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(i),
        None,
    );
    let mut e = StackEntry::new(i, A);
    e.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &targets, 0).unwrap();
    e.targets = targets;
    g.push_to_stack(e);
    pop(g);
}
fn naked(c: &Case) {
    for attached in [false, true] {
        let mut g = game();
        let x = body(&mut g, B);
        let e = axe(&mut g, B, Zone::Battlefield);
        if attached {
            attach(&mut g, e, x);
        }
        let mut targets = vec![Target::Object(x)];
        if c.id == 23975 {
            enter(&mut g, c);
            queue(&mut g, targets);
            pop(&mut g);
        } else {
            if c.id == 23560 {
                if attached {
                    targets.push(Target::Object(e));
                }
                let h = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "2r");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==h))
                    .expect("Fiery Annihilation legal with no Equipment");
                act(
                    &mut g,
                    A,
                    a,
                    &mut D {
                        targets: targets.clone(),
                        pick: None,
                    },
                )
                .unwrap_or_else(|error| panic!("Fiery Annihilation attached={attached}: {error}"));
                assert_eq!(g.stack.last().unwrap().targets, targets);
                pop(&mut g);
            } else {
                spell(&mut g, c, targets);
            }
        }
        assert_eq!(
            g.damage_on(x),
            match c.id {
                23975 => 2,
                38810 => 6,
                _ => 5,
            }
        );
        if c.id != 38810 {
            assert_eq!(g.battlefield.contains(&e), !attached);
        }
    }
}
fn presence(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let x = body(&mut g, A);
        let other = body(&mut g, A);
        axe(&mut g, B, Zone::Battlefield);
        for i in 0..n {
            let e = axe(&mut g, A, Zone::Battlefield);
            if i == 1 {
                attach(&mut g, e, other);
            }
        }
        if c.name == "Strength of Arms" {
            spell(&mut g, c, vec![Target::Object(x)]);
            assert_eq!(g.current_power(x), Some(5));
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.object(i).unwrap().kind == ObjectKind::Token
                        && g.current_has_subtype(i, Subtype::Soldier)
                        && g.current_has_subtype(i, Subtype::Human))
                    .count(),
                usize::from(n > 0)
            );
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert_eq!(g.current_power(x), Some(if n == 0 { 3 } else { 4 }));
        }
    }
}
fn movement(c: &Case) {
    struct No;
    impl DecisionMaker for No {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            false
        }
    }
    let mut g = game();
    let original = body(&mut g, B);
    let e = axe(&mut g, B, Zone::Battlefield);
    attach(&mut g, e, original);
    let host = if c.id == 40329 {
        let host = body(&mut g, A);
        spell(&mut g, c, vec![Target::Object(e), Target::Object(host)]);
        host
    } else {
        let e2 = axe(&mut g, B, Zone::Battlefield);
        attach(&mut g, e2, original);
        let host = enter(&mut g, c);
        if c.id == 3542 {
            let mut zero = g.clone();
            queue(&mut zero, vec![]);
            pop(&mut zero);
            on(&zero, e, Some(original));
            on(&zero, e2, Some(original));
        }
        queue(&mut g, vec![Target::Object(e), Target::Object(e2)]);
        if c.id == 3539 {
            let mut gone = g.clone();
            gone.move_object_by_effect(host, Zone::Exile).unwrap();
            pop(&mut gone);
            on(&gone, e, Some(original));
            on(&gone, e2, Some(original));
        }
        if c.id == 3542 {
            let mut declined = g.clone();
            resolve_stack_entry_with(&mut declined, &mut No)
                .unwrap()
                .expect_complete();
            on(&declined, e, Some(original));
            on(&declined, e2, Some(original));
        }
        pop(&mut g);
        on(&g, e2, Some(host));
        host
    };
    on(&g, e, Some(host));
    assert_eq!(g.current_controller(e), Some(B));
    fund(&mut g, "1");
    g.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    assert!(actions(&mut g, A, e).is_empty());
    assert!(actions(&mut g, B, e).is_empty());
    mainphase(&mut g, B);
    press(&mut g, B, e, vec![Target::Object(original)]);
    pop(&mut g);
    on(&g, e, Some(original));
}
fn limit(c: &Case) {
    for legal in [true, false] {
        let mut g = game();
        let (e, x) = if c.id == 27586 {
            let x = if legal {
                body(&mut g, A)
            } else {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield)
            };
            fund(&mut g, "1");
            (axe(&mut g, A, Zone::Battlefield), x)
        } else {
            let x = creature(&mut g, "Boundary", 2, 3);
            g.add_counters(x, P, 1).unwrap();
            fund(&mut g, "3");
            (
                g.create_object_from_definition(&c.def, A, Zone::Battlefield),
                x,
            )
        };
        let old = body(&mut g, A);
        attach(&mut g, e, old);
        press(&mut g, A, e, vec![Target::Object(x)]);
        if !legal && c.id != 27586 {
            g.remove_counters(x, P, 1, None, None).unwrap();
        }
        pop(&mut g);
        on(&g, e, Some(if legal { x } else { old }));
        if legal && c.id != 27586 {
            g.remove_counters(x, P, 1, None, None).unwrap();
            sba(&mut g);
            on(&g, e, None);
        }
    }
}
fn loss(c: &Case) {
    for mode in 0..=2 {
        let mut g = game();
        let x = body(&mut g, A);
        match c.id {
            4326 => {
                let item = axe(&mut g, A, Zone::Graveyard);
                let st = g.object(item).unwrap().stable_id;
                let src = enter(&mut g, c);
                queue(&mut g, vec![Target::Object(item)]);
                if mode > 0 {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
                pop(&mut g);
                on(
                    &g,
                    g.find_object_by_stable_id(st).unwrap(),
                    (mode == 0).then_some(src),
                );
            }
            6641 => {
                let e = enter(&mut g, c);
                queue(&mut g, vec![Target::Object(x)]);
                pop(&mut g);
                on(&g, e, Some(x));
                if mode == 1 {
                    g.detach_object_from_current_target(e);
                }
                if mode == 2 {
                    g.move_object_by_effect(e, Zone::Exile).unwrap();
                }
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert!(!g.object_has_ability(x, &StaticAbility::indestructible()));
            }
            24729 => {
                let e = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                attach(&mut g, e, x);
                let target = if mode == 2 {
                    None
                } else {
                    Some(body(&mut g, A))
                };
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                queue(&mut g, target.map(Target::Object).into_iter().collect());
                if let Some(t) = target {
                    if mode == 1 {
                        change(&mut g, t, Modification::AddAbility(StaticAbility::shroud()));
                    }
                    pop(&mut g);
                } else {
                    assert!(g.stack.is_empty());
                }
                on(&g, e, if mode == 0 { target } else { None });
            }
            _ => {
                let e = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                attach(&mut g, e, x);
                let d = CardDefinitionBuilder::new(CardId::new(), "New")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                let hand = g.create_object_from_definition(&d, A, Zone::Hand);
                let y = g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
                queue(&mut g, vec![]);
                if mode == 1 {
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                }
                if mode == 2 {
                    change(
                        &mut g,
                        y,
                        Modification::AddAbility(StaticAbility::protection(
                            ProtectionFrom::CardType(Artifact),
                        )),
                    );
                }
                pop(&mut g);
                on(&g, e, Some(if mode == 0 { y } else { x }));
            }
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    let x = body(&mut g, A);
    let y = body(&mut g, B);
    mainphase(&mut g, B);
    if c.id == 8302 {
        let e = axe(&mut g, A, Zone::Battlefield);
        fund(&mut g, "1");
        assert!(actions(&mut g, A, e).is_empty());
        press(&mut g, A, src, vec![Target::Object(e), Target::Object(x)]);
        pop(&mut g);
        on(&g, e, Some(x));
    } else if c.id == 13897 {
        fund(&mut g, "bb");
        press(&mut g, A, src, vec![Target::Object(x)]);
        pop(&mut g);
        on(&g, src, Some(x));
    } else {
        fund(&mut g, "2");
        assert!(actions(&mut g, A, src).is_empty());
        mainphase(&mut g, A);
        press(&mut g, A, src, vec![Target::Object(y)]);
        pop(&mut g);
        on(&g, src, Some(y));
        assert_eq!(g.current_controller(src), Some(A));
        mainphase(&mut g, B);
        g.player_mut(B)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
        assert!(actions(&mut g, B, src).is_empty());
        mainphase(&mut g, A);
        let next = body(&mut g, B);
        press(&mut g, A, src, vec![Target::Object(next)]);
        pop(&mut g);
        on(&g, src, Some(next));
        for i in [next, y] {
            g.move_object_by_effect(i, Zone::Exile).unwrap();
        }
        fund(&mut g, "1");
        assert!(actions(&mut g, A, src).is_empty());
    }
}
fn unattach(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = body(&mut g, if c.id == 28241 && alt { B } else { A });
        match c.id {
            1374 | 1375 => {
                let one = axe(&mut g, A, Zone::Battlefield);
                attach(&mut g, one, x);
                fund(&mut g, "w");
                let prog = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        ironsmith::AbilityKind::Activated(v) => Some(&v.effects),
                        _ => None,
                    })
                    .unwrap();
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    prog,
                    A,
                    Some(src),
                    None,
                );
                assert!(
                    req.is_empty(),
                    "Akiri has no announcement targets, got {:?}",
                    req.iter()
                        .map(|r| (&r.description, r.min_targets))
                        .collect::<Vec<_>>()
                );
                press(&mut g, A, src, vec![]);
                assert!(g.stack.last().unwrap().targets.is_empty());
                on(&g, one, Some(x));
                assert!(!g.is_tapped(x));
                let two = axe(&mut g, A, Zone::Battlefield);
                attach(&mut g, two, x);
                let (gone, kept) = if alt { (two, one) } else { (one, two) };
                finish(
                    &mut g,
                    &mut D {
                        targets: vec![],
                        pick: Some(gone),
                    },
                );
                on(&g, gone, None);
                on(&g, kept, Some(x));
                assert!(
                    g.is_tapped(x) && g.object_has_ability(x, &StaticAbility::indestructible())
                );
            }
            28241 => {
                attach(&mut g, src, x);
                assert!(g.detach_object_from_current_target(src));
                queue(&mut g, vec![]);
                pop(&mut g);
                assert_eq!(g.battlefield.contains(&x), alt);
            }
            64107 => {
                fund(&mut g, "rw");
                assert!(actions(&mut g, A, src).is_empty());
                attach(&mut g, src, x);
                press(&mut g, A, src, vec![]);
                on(&g, src, None);
                assert_eq!(g.stack.len(), 1);
            }
            5519 => {
                let key = g.object(src).unwrap().stable_id;
                fund(&mut g, "3");
                press(&mut g, A, src, vec![]);
                if alt {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
                pop(&mut g);
                let new = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(new).unwrap().zone,
                    if alt { Zone::Exile } else { Zone::Hand }
                );
                fund(&mut g, "3");
                assert!(actions(&mut g, A, new).is_empty());
            }
            5152 => {
                attach(&mut g, src, x);
                g.add_counters(src, CounterType::Charge, 2).unwrap();
                assert_eq!(g.current_power(x), Some(5));
                if alt {
                    assert!(g.detach_object_from_current_target(src));
                    assert_eq!(g.counter_count(src, CounterType::Charge), 2);
                }
                let y = body(&mut g, A);
                attach(&mut g, src, y);
                assert_eq!(g.current_power(x), Some(3));
                assert_eq!(g.current_power(y), Some(5));
                assert_eq!(g.counter_count(src, CounterType::Charge), 2);
            }
            17450 | 17456 => {
                if alt || c.id == 17456 {
                    attach(&mut g, src, x);
                }
                let target = body(&mut g, A);
                let cost = if c.id == 17450 {
                    target
                } else if alt {
                    x
                } else {
                    body(&mut g, A)
                };
                let a = actions(&mut g, A, src);
                assert_eq!(a.len(), 1);
                act(
                    &mut g,
                    A,
                    a[0].clone(),
                    &mut D {
                        targets: vec![Target::Object(target)],
                        pick: Some(cost),
                    },
                )
                .unwrap();
                assert!(!g.battlefield.contains(&cost));
                pop(&mut g);
                on(
                    &g,
                    src,
                    if c.id == 17456 {
                        Some(target)
                    } else {
                        alt.then_some(x)
                    },
                );
            }
            _ => unreachable!(),
        }
    }
}
fn suit(c: &Case) {
    let mut g = game();
    let pit = super::subject(&serde_json::json!({"route":"spawning-pit","faces":["Spawning Pit"]}))
        .remove(0);
    let outlet = g.create_object_from_definition(&pit, A, Zone::Battlefield);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = body(&mut g, A);
    assert!(!actions(&mut g, A, outlet).is_empty());
    attach(&mut g, src, x);
    assert!(!g.can_be_sacrificed(x));
    assert!(actions(&mut g, A, outlet).is_empty());
    apply(&mut g, src, Effect::sacrifice(ObjectFilter::creature(), 1));
    assert!(g.battlefield.contains(&x));
    let y = body(&mut g, A);
    assert!(!actions(&mut g, A, outlet).is_empty());
    apply(&mut g, src, Effect::sacrifice(ObjectFilter::creature(), 1));
    assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&y));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "souls" => souls(c),
        "blood" => blood(c),
        "commander" => commander(c),
        "grant" => grant(c),
        "quality" => quality(c),
        "armed" => armed(c),
        "token" => token(c),
        "naked" => naked(c),
        "presence" => presence(c),
        "move" => movement(c),
        "limit" => limit(c),
        "loss" => loss(c),
        "timing" => timing(c),
        "unattach" => unattach(c),
        "suit" => suit(c),
        _ => unreachable!(),
    }
}
