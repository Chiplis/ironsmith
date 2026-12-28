//! Begin after target selection unless the ruling is about legal targets.
//! Probe the resulting land, counter layers and actions available to its controller.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, Effect, LegalAction, ManaCost, ObjectFilter,
    ResolutionProgram, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue,
    Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn put(g: &mut GameState, src: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let ab = &g.object(src).unwrap().abilities;
    let (i, program) = ab
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("animation program");
    let req = requirements(g, &program, A, Some(src), None);
    for (r, t) in req.iter().zip(&targets) {
        assert!(r.legal_targets.contains(t), "{t:?}");
    }
    let mut e = StackEntry::ability(src, A, program)
        .with_ability_index(i)
        .with_targets(targets)
        .with_x(3);
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
fn ability(g: &mut GameState, src: ObjectId, n: usize) {
    put(g, src, false, n, vec![]);
    solve(g);
}
fn plot(ty: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Unusual plot")
        .card_types(vec![Land, Artifact])
        .supertypes(vec![Supertype::Snow])
        .subtypes(vec![ty])
        .build()
}
fn land(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&plot(Subtype::Forest), p, Zone::Battlefield)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn queue(g: &mut GameState, id: ObjectId) {
    let mut q = pending(g, id);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn attach(g: &mut GameState, src: ObjectId, id: ObjectId) {
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
    g.refresh_continuous_state().unwrap();
}
fn clean(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, id: ObjectId, n: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn sickness(g: &mut GameState, id: ObjectId, land: bool) {
    g.turn.priority_player = Some(A);
    g.untap(id);
    for ready in [false, true] {
        if ready {
            g.remove_summoning_sickness(id)
        } else {
            g.set_summoning_sick(id)
        }
        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), g), ready);
        if land {
            assert_eq!(mana(g, id), ready);
        }
    }
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn turn(c: &Case) {
    let name = c.name.as_str();
    for variant in [false, true] {
        let mut g = game();
        let druid = name == "Awakener Druid";
        let koth = name == "Koth of the Hammer";
        let owner = if (druid || koth) && variant { B } else { A };
        let ty = if koth {
            Subtype::Mountain
        } else {
            Subtype::Forest
        };
        let l = g.create_object_from_definition(&plot(ty), owner, Zone::Battlefield);
        let layer = matches!(
            name,
            "Nissa's Zendikon" | "Obuun, Mul Daya Ancestor" | "Nissa of Shadowed Boughs"
        );
        let already = layer
            || matches!(
                name,
                "Cyclone Sire"
                    | "Wall of Resurgence"
                    | "Wakeroot Elemental"
                    | "Waker of the Wilds"
                    | "Vengeant Earth"
                    | "Elemental Uprising"
                    | "Embodiment of Fury"
                    | "Embodiment of Insight"
            );
        if already {
            change(&mut g, l, Modification::AddCardTypes(vec![Creature]));
            set(
                &mut g,
                l,
                if matches!(
                    name,
                    "Elemental Uprising"
                        | "Vengeant Earth"
                        | "Embodiment of Fury"
                        | "Embodiment of Insight"
                ) {
                    0
                } else {
                    8
                },
            );
            g.add_counters(l, PLUS, 3).unwrap();
        }
        if name == "Avalanche Caller" && variant {
            change(&mut g, l, Modification::SetColors(ColorSet::RED));
        }
        if !variant {
            g.tap(l);
        }
        let spell = c.def.card.is_instant() || c.def.card.is_sorcery();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let watch = CardDefinitionBuilder::new(CardId::new(), "Watch for creatures")
            .card_types(vec![Enchantment])
            .with_trigger(
                Trigger::enters_battlefield(ObjectFilter::creature(), None),
                vec![Effect::gain_life(1)],
            )
            .build();
        let w = g.create_object_from_definition(&watch, B, Zone::Battlefield);
        assert!(pending(&mut g, w).entries.is_empty());
        let trigger = matches!(
            name,
            "Anthousa, Setessan Hero"
                | "Cyclone Sire"
                | "Wall of Resurgence"
                | "Embodiment of Fury"
                | "Embodiment of Insight"
                | "Awakener Druid"
                | "Jolrael, Voice of Zhalfir"
                | "Obuun, Mul Daya Ancestor"
        );
        let idx = usize::from(matches!(
            name,
            "Clan Guildmage" | "Skarrg Guildmage" | "Llanowar Loamspeaker"
        ));
        if spell {
            g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(l)]));
        } else if name == "Nissa's Zendikon" {
            attach(&mut g, src, l);
        } else {
            put(&mut g, src, trigger, idx, vec![Target::Object(l)]);
        }
        if druid && variant {
            let mut early = g.clone();
            early.move_object_by_effect(src, Zone::Graveyard).unwrap();
            solve(&mut early);
            assert!(!early.current_is_creature(l));
        }
        if matches!(name, "Destiny Spinner" | "Vastwood Animist") {
            let mut early = g.clone();
            early.move_object_by_effect(src, Zone::Graveyard).unwrap();
            solve(&mut early);
            stats(&early, l, 0, 0);
            ironsmith::apply_state_based_actions(&mut early).unwrap();
            assert!(!early.battlefield.contains(&l));
        }
        if name == "Jolrael, Voice of Zhalfir" {
            for _ in 0..3 {
                g.create_object_from_definition(&plot(ty), A, Zone::Hand);
            }
        }
        if name == "Cyclone Sire" {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        if name != "Nissa's Zendikon" {
            solve(&mut g);
        }
        assert!(pending(&mut g, w).entries.is_empty());
        assert!(
            g.current_has_card_type(l, Land)
                && g.current_has_card_type(l, Artifact)
                && g.current_has_subtype(l, ty)
                && g.current_has_supertype(l, Supertype::Snow)
        );
        let power = match name {
            "Awakening of Vitu-Ghazi" => 9,
            "Tendril of the Mycotyrant" => 7,
            "Awakener Druid" | "Avalanche Caller" | "Koth of the Hammer" | "Clan Guildmage"
            | "Ignition Team" | "Skarrg Guildmage" => 4,
            "Balduvian Conjurer"
            | "Balduvian Frostwaker"
            | "Anthousa, Setessan Hero"
            | "Tawnos's Tinkering" => 2,
            "Jolrael, Voice of Zhalfir" | "Llanowar Loamspeaker" => 3,
            "Vastwood Animist" | "Destiny Spinner" | "Kamahl, Fist of Krosa" => 1,
            "Nissa, Vital Force" => 5,
            "Wakeroot Elemental" => 8,
            "Elemental Uprising" | "Vengeant Earth" | "Nissa's Zendikon" => 7,
            "Obuun, Mul Daya Ancestor" => g.current_power(src).unwrap() + 3,
            "Cyclone Sire"
            | "Wall of Resurgence"
            | "Waker of the Wilds"
            | "Nissa of Shadowed Boughs"
            | "Embodiment of Fury"
            | "Embodiment of Insight" => 6,
            _ => unreachable!(),
        };
        stats(&g, l, power, power + i32::from(druid));
        assert_eq!(g.current_controller(l), Some(owner));
        let untap = matches!(
            name,
            "Koth of the Hammer"
                | "Nissa of Shadowed Boughs"
                | "Nissa, Vital Force"
                | "Wakeroot Elemental"
                | "Tawnos's Tinkering"
        );
        assert_eq!(g.is_tapped(l), !variant && !untap);
        let expected = if name == "Awakening of Vitu-Ghazi" {
            "Vitu-Ghazi"
        } else {
            "Unusual plot"
        };
        assert_eq!(g.current_name(l).unwrap().to_string(), expected);
        if owner == A {
            g.untap(l);
            g.remove_summoning_sickness(l);
            assert!(mana(&g, l));
        }
        if matches!(
            name,
            "Anthousa, Setessan Hero"
                | "Vastwood Animist"
                | "Kamahl, Fist of Krosa"
                | "Ignition Team"
                | "Tawnos's Tinkering"
        ) || druid && owner == A
        {
            sickness(&mut g, l, true);
        }
        if layer {
            set(&mut g, l, 6);
            stats(&g, l, 9, 9);
        }
        match name {
            "Avalanche Caller" => assert_eq!(
                g.current_colors(l),
                Some(if variant {
                    ColorSet::RED
                } else {
                    ColorSet::COLORLESS
                })
            ),
            "Awakener Druid" => {
                if variant {
                    g.mark_damage(src, 30);
                    g.mark_damage(l, 30);
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert!(!g.battlefield.contains(&l) && !g.battlefield.contains(&src));
                } else {
                    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                    assert!(!g.current_is_creature(l));
                }
            }
            "Balduvian Conjurer" | "Balduvian Frostwaker" => {
                change(
                    &mut g,
                    l,
                    Modification::RemoveSupertypes(vec![Supertype::Snow]),
                );
                assert!(!g.current_has_supertype(l, Supertype::Snow));
                stats(&g, l, 2, 2);
                clean(&mut g);
                assert_eq!(g.current_is_creature(l), name == "Balduvian Frostwaker");
            }
            "Awakening of Vitu-Ghazi" | "Tendril of the Mycotyrant" | "Waker of the Wilds" => {
                if name == "Waker of the Wilds" {
                    g.move_object_by_effect(src, Zone::Exile).unwrap();
                }
                clean(&mut g);
                stats(&g, l, power, power);
            }
            "Destiny Spinner" => {
                let e = CardDefinitionBuilder::new(CardId::new(), "More enchantments")
                    .card_types(vec![Enchantment])
                    .build();
                g.create_object_from_definition(&e, A, Zone::Battlefield);
                stats(&g, l, 1, 1);
                put(&mut g, src, false, 0, vec![Target::Object(l)]);
                solve(&mut g);
                stats(&g, l, 2, 2);
            }
            "Jolrael, Voice of Zhalfir" => {
                g.create_object_from_definition(&plot(ty), A, Zone::Hand);
                stats(&g, l, 3, 3);
            }
            _ => (),
        }
    }
}

fn animate_self(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    let l = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ride = name == "Ride the Shoopuf";
    let idx = usize::from(!ride);
    let permanent = ride || name == "Soulstone Sanctuary";
    let before = g.current_abilities(l).unwrap().len();
    if name == "Nantuko Monastery" {
        for _ in 0..7 {
            g.create_object_from_definition(&plot(Subtype::Forest), A, Zone::Graveyard);
        }
    }
    let barrens = name == "Crawling Barrens";
    let repeat = matches!(
        name,
        "Crawling Barrens" | "Raging Ravine" | "Restless Bivouac"
    );
    assert!(!g.current_is_creature(l));
    ability(&mut g, l, idx);
    assert!(g.current_is_creature(l));
    assert!(g.current_abilities(l).unwrap().len() >= before);
    if name == "Faceless Haven" {
        for ty in [Subtype::Goblin, Subtype::Elf, Subtype::Ally] {
            assert!(g.current_has_subtype(l, ty));
        }
        assert!(!g.object_has_ability(l, &StaticAbility::changeling()));
    }
    sickness(&mut g, l, !ride);
    if repeat {
        if barrens {
            stats(&g, l, 2, 2);
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Colorless, 4);
            assert!(
                ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==l))
            );
            ability(&mut g, l, idx);
            stats(&g, l, 4, 4);
        } else {
            g.add_counters(l, PLUS, 1).unwrap();
        }
        let n = g.counter_count(l, PLUS);
        let p = g.current_power(l).unwrap();
        clean(&mut g);
        assert!(!g.current_is_creature(l));
        assert_eq!(g.counter_count(l, PLUS), n);
        g.turn.turn_number += 1;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        ability(&mut g, l, idx);
        assert_eq!(g.current_power(l), Some(p + if barrens { 2 } else { 0 }));
    } else {
        clean(&mut g);
        assert_eq!(g.current_is_creature(l), permanent);
    }
}
fn declare(g: &mut GameState, x: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn combat(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Attacker", 2, 2);
    let l = land(&mut g, B);
    let aura = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    attach(&mut g, aura, l);
    assert!(g.current_is_creature(l));
    let (mut combat, mut q) = declare(&mut g, x);
    g.turn.step = Some(Step::DeclareBlockers);
    ironsmith::game_loop::apply_blocker_declarations(
        &mut g,
        &mut combat,
        &mut q,
        &[BlockerDeclaration {
            blocker: l,
            blocking: x,
        }],
        B,
    )
    .unwrap();
    assert!(ironsmith::combat_state::is_blocking(&combat, l));
    g.combat = Some(combat);
    g.move_object_by_effect(aura, Zone::Graveyard).unwrap();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert!(!g.current_is_creature(l));
    let cm = g.combat.as_ref().unwrap();
    assert!(!ironsmith::combat_state::is_blocking(cm, l));
    assert!(ironsmith::combat_state::is_blocked(cm, x));
}
fn attack(c: &Case) {
    for n in [1usize, 2] {
        let mut g = game();
        let l = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for _ in 0..n {
            ability(&mut g, l, 1);
        }
        let (cm, mut q) = declare(&mut g, l);
        g.combat = Some(cm);
        assert_eq!(q.entries.len(), n);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        for _ in 0..n {
            solve(&mut g);
        }
        if c.name == "Raging Ravine" {
            assert_eq!(g.counter_count(l, PLUS), n as u32);
        } else {
            assert_eq!(g.battlefield.len(), n + 1);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), n + 1);
        }
    }
}
fn tap(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let l = if c.name == "City of Brass" {
        src
    } else {
        let l = land(&mut g, B);
        g.tap(l);
        attach(&mut g, src, l);
        assert!(pending(&mut g, src).entries.is_empty());
        g.untap(l);
        l
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Opponent")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    let opponent = g.create_object_from_definition(&d, B, Zone::Battlefield);
    for _ in 0..5 {
        g.create_object_from_definition(&d, B, Zone::Library);
    }
    let other = land(&mut g, A);
    for id in [other, l, l] {
        // Resolve through the stack to deliver PermanentTappedEvent to
        // trigger processing. A raw execute_effect returns its events.
        g.push_to_stack(StackEntry::ability(
            other,
            A,
            vec![Effect::tap(ChooseSpec::SpecificObject(id))],
        ));
        solve(&mut g);
        assert!(g.is_tapped(id));
        if id == other {
            assert!(pending(&mut g, src).entries.is_empty());
        }
    }
    queue(&mut g, src);
    solve(&mut g);
    match c.name.as_str() {
        "City of Brass" => assert_eq!(g.player(A).unwrap().life, 19),
        "Chronic Flooding" => assert_eq!(g.player(B).unwrap().graveyard.len(), 3),
        "Uncontrolled Infestation" => assert!(!g.battlefield.contains(&l)),
        "Darksteel Garrison" => stats(&g, opponent, 2, 3),
        _ => assert_eq!(g.player(B).unwrap().life, 18),
    }
}
fn play(g: &mut GameState) {
    let id = g.create_object_from_definition(&plot(Subtype::Forest), A, Zone::Hand);
    ironsmith::special_actions::perform(
        ironsmith::special_actions::SpecialAction::PlayLand { card_id: id },
        g,
        A,
        &mut First,
    )
    .unwrap();
}
fn gear(c: &Case) {
    for mode in 0..if c.name == "Adventuring Gear" { 4 } else { 2 } {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = creature(&mut g, "First", 2, 2);
        let y = creature(&mut g, "Second", 3, 3);
        attach(&mut g, src, x);
        play(&mut g);
        queue(&mut g, src);
        if mode % 2 == 0 {
            assert!(g.detach_object_from_current_target(src));
        } else {
            attach(&mut g, src, y);
        }
        if mode >= 2 {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        solve(&mut g);
        if mode < 2 {
            attach(&mut g, src, x);
        }
        let p = if mode % 2 == 1 { 5 } else { 3 };
        stats(&g, x, 2, 2);
        stats(&g, y, p, p);
    }
}
fn grave(c: &Case) {
    for z in [Zone::Graveyard, Zone::Battlefield, Zone::Hand, Zone::Exile] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, z);
        play(&mut g);
        assert_eq!(
            pending(&mut g, src).entries.len(),
            usize::from(z == Zone::Graveyard),
            "{z:?}"
        );
    }
}
fn life(c: &Case) {
    for before in [4, 20] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.add_counters(src, CounterType::Charge, 9).unwrap();
        g.player_mut(A).unwrap().life = before;
        play(&mut g);
        queue(&mut g, src);
        g.add_counters(src, CounterType::Charge, 3).unwrap();
        solve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 12);
        let h = &g.turn_store.turn_history;
        assert_eq!(
            h.total_life_gained_for_players(&[A]),
            (12 - before).max(0) as u32
        );
        assert_eq!(
            h.total_life_lost_for_players(&[A]),
            (before - 12).max(0) as u32
        );
    }
}
fn awaken(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let l = land(&mut g, A);
        let body = creature(&mut g, "Plain creature", 6, 6);
        let both = land(&mut g, A);
        change(&mut g, both, Modification::AddCardTypes(vec![Creature]));
        set(&mut g, both, 5);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let p = if alt {
            let effects = c
                .def
                .alternative_casts
                .iter()
                .find_map(|m| m.awaken_effects())
                .unwrap();
            let p = ResolutionProgram::from_effects(effects.to_vec());
            let o = g.object_mut(spell).unwrap();
            o.begin_stack_program_overlay();
            o.spell_effect = Some(p.clone().into());
            p
        } else {
            c.def.spell_effect.clone().unwrap()
        };
        let req = requirements(&g, &p, A, Some(spell), None);
        let mut ts = vec![];
        if c.name == "Earthen Arms" {
            ts.push(Target::Object(l));
        }
        if alt {
            ts.push(Target::Object(l));
        }
        assert_eq!(req.len(), ts.len());
        for (r, t) in req.iter().zip(&ts) {
            assert!(r.legal_targets.contains(t));
        }
        let mut e = StackEntry::new(spell, A).with_targets(ts);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        solve(&mut g);
        assert_eq!(g.current_is_creature(l), alt);
        match c.name.as_str() {
            "Earthen Arms" => {
                assert_eq!(g.counter_count(l, PLUS), if alt { 6 } else { 2 });
                if alt {
                    stats(&g, l, 6, 6);
                } else {
                    change(&mut g, l, Modification::AddCardTypes(vec![Creature]));
                    set(&mut g, l, 3);
                    stats(&g, l, 5, 5);
                }
            }
            "Planar Outburst" => {
                assert!(!g.battlefield.contains(&body));
                stats(&g, both, 5, 5);
                if alt {
                    stats(&g, l, 4, 4);
                }
            }
            "Rising Miasma" => {
                stats(&g, both, 3, 3);
                stats(&g, body, 4, 4);
                if alt {
                    stats(&g, l, 3, 3);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn mass(c: &Case) {
    let mut g = game();
    let x = land(&mut g, A);
    let y = land(&mut g, A);
    let opp = land(&mut g, B);
    g.tap(x);
    let jol = c.name.starts_with("Jolrael");
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if jol { Zone::Battlefield } else { Zone::Stack },
    );
    if jol {
        put(&mut g, src, false, 0, vec![Target::Player(A)]);
    } else {
        g.push_to_stack(StackEntry::new(src, A));
    }
    solve(&mut g);
    let late = land(&mut g, A);
    for id in [late, opp] {
        assert!(!g.current_is_creature(id));
    }
    for id in [x, y] {
        assert_eq!(g.is_tapped(id), id == x);
        if jol {
            stats(&g, id, 3, 3);
            assert_eq!(g.current_subtypes(id).unwrap(), vec![Subtype::Forest]);
        } else {
            stats(&g, id, 2, 2);
            assert!(g.current_has_subtype(id, Subtype::Elemental));
        }
    }
}
fn bonus(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let l = land(&mut g, A);
    let body = creature(&mut g, "Not land", 2, 3);
    if c.name == "March of the Machines" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Ordinary artifact")
            .card_types(vec![Artifact])
            .mana_cost(ManaCost::from_generic(2))
            .build();
        let control = g.create_object_from_definition(&d, A, Zone::Battlefield);
        stats(&g, l, 0, 0);
        stats(&g, control, 2, 2);
        let key = g.object(l).unwrap().stable_id;
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
        assert!(g.battlefield.contains(&control));
    } else {
        let plain = land(&mut g, A);
        change(&mut g, l, Modification::AddCardTypes(vec![Creature]));
        set(&mut g, l, 2);
        match c.name.as_str() {
            "Sylvan Advocate" => {
                for _ in 0..3 {
                    land(&mut g, A);
                }
                stats(&g, l, 2, 2);
                land(&mut g, A);
                stats(&g, l, 4, 4);
                stats(&g, body, 2, 3);
                stats(&g, src, 4, 5);
            }
            "Muraganda Petroglyphs" => {
                stats(&g, l, 2, 2);
                stats(&g, body, 4, 5);
                g.remove_summoning_sickness(l);
                assert!(mana(&g, l));
            }
            _ => {
                let ab = if c.name.contains("Insight") {
                    StaticAbility::vigilance()
                } else {
                    StaticAbility::trample()
                };
                assert!(g.object_has_ability(l, &ab));
                assert!(!g.object_has_ability(plain, &ab));
                assert!(!g.object_has_ability(body, &ab));
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "turn" => turn(c),
        "self" => animate_self(c),
        "combat" => combat(c),
        "attack" => attack(c),
        "tap" => tap(c),
        "gear" => gear(c),
        "grave" => grave(c),
        "life" => life(c),
        "awaken" => awaken(c),
        "mass" => mass(c),
        "bonus" => bonus(c),
        _ => unreachable!(),
    }
}
