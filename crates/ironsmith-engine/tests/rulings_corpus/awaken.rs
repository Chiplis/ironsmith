//! Use the printed resolution programs. As in the casting pipeline, awaken
//! overlays the normal spell program before assigning its targets.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaSymbol, ObjectFilter, PlayerFilter, ResolutionProgram, StackEntry, Subtype,
    Supertype, Target, TotalCost, Until,
    ability::ActivatedAbilityRuntimeExt,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effect::ManaSpendPermission,
    effects::{MoveToZoneEffect, RegisterManaSpendPermissionEffect},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    special_actions::perform_activate_mana_ability,
};
use ironsmith_core::value_model::ManaSpendMode;

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn land(name: &str, types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Land])
        .subtypes(types)
        .build()
}
fn artifact() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![CardType::Artifact])
        .build()
}

fn awaken(c: &Case, n: u32, alt: bool, lost: bool) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &land("Grove", vec![Subtype::Forest]),
        A,
        Zone::Battlefield,
    );
    let rival = g.create_object_from_definition(
        &land("Opposing", vec![Subtype::Forest]),
        B,
        Zone::Battlefield,
    );
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let witness = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let stable = g.object(witness).unwrap().stable_id;
    if c.name == "Sheer Drop" {
        g.tap(witness);
    }
    let first = match c.name.as_str() {
        "Scatter to the Winds" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Other spell")
                .card_types(vec![CardType::Instant])
                .build();
            let s = g.create_object_from_definition(&d, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B));
            Some(Target::Object(s))
        }
        "Mire's Malice" | "Encircling Fissure" => Some(Target::Player(B)),
        "Clutch of Currents" | "Earthen Arms" | "Roil Spout" | "Ruinous Path" | "Rush of Ice"
        | "Sheer Drop" => Some(Target::Object(witness)),
        _ => None,
    };
    for _ in 0..3 {
        g.create_object_from_definition(&artifact(), A, Zone::Library);
        g.create_object_from_definition(&artifact(), B, Zone::Hand);
    }
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let program = if alt {
        let effects = c
            .def
            .alternative_casts
            .iter()
            .find_map(|m| m.awaken_effects())
            .unwrap();
        let p = ResolutionProgram::from_effects(effects.to_vec());
        let obj = g.object_mut(spell).unwrap();
        obj.begin_stack_program_overlay();
        obj.spell_effect = Some(p.clone().into());
        p
    } else {
        c.def.spell_effect.clone().unwrap()
    };
    let req =
        extract_target_requirements_from_program_with_modes(&g, &program, A, Some(spell), None);
    let mut ts: Vec<_> = first.into_iter().collect();
    if alt {
        ts.push(Target::Object(id));
        assert!(
            !req.last()
                .unwrap()
                .legal_targets
                .contains(&Target::Object(rival))
        );
    }
    assert_eq!(req.len(), ts.len());
    for (r, t) in req.iter().zip(&ts) {
        assert_eq!(r.min_targets, 1);
        assert!(r.legal_targets.contains(t));
    }
    let mut entry = StackEntry::new(spell, A).with_targets(ts);
    entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    g.push_to_stack(entry);
    if lost {
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    }
    let works = !lost || first.is_some();
    let delayed = g.effect_store.delayed_triggers.len();
    resolve(&mut g);
    if !lost {
        assert!(g.current_has_card_type(id, CardType::Land));
        assert_eq!(g.current_is_creature(id), alt);
        assert_eq!(
            g.counter_count(id, CounterType::PlusOnePlusOne),
            if alt { n } else { 0 }
        );
    } else {
        assert!(!g.battlefield.contains(&id));
    }
    assert!(!g.current_is_creature(rival));
    match c.name.as_str() {
        "Boiling Earth" => assert_eq!(g.damage_on(witness), u32::from(works)),
        "Coastal Discovery" => {
            assert_eq!(g.player(A).unwrap().hand.len(), if works { 2 } else { 0 })
        }
        "Mire's Malice" => assert_eq!(g.player(B).unwrap().hand.len(), 1),
        "Earthen Arms" => assert_eq!(g.counter_count(witness, CounterType::PlusOnePlusOne), 2),
        "Rush of Ice" => assert!(g.is_tapped(witness)),
        "Rising Miasma" => assert_eq!(g.current_power(witness), Some(if works { 1 } else { 3 })),
        "Scatter to the Winds" => assert!(g.stack.is_empty()),
        "Part the Waterveil" => {
            g.next_turn();
            assert_eq!(g.turn.active_player, if works { A } else { B });
        }
        "Ondu Rising" => assert_eq!(
            g.effect_store.delayed_triggers.len(),
            delayed + usize::from(works)
        ),
        "Encircling Fissure" => assert!(!g.effect_store.prevention_effects.shields().is_empty()),
        _ => {
            let zone = match c.name.as_str() {
                "Clutch of Currents" => Zone::Hand,
                "Roil Spout" => Zone::Library,
                _ if !works => Zone::Battlefield,
                _ => Zone::Graveyard,
            };
            assert_eq!(
                g.object(g.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                zone
            );
        }
    }
}
struct Accept(bool);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(1)
            .map(|o| o.id)
            .collect()
    }
}
fn enter(g: &mut GameState, id: ObjectId, batch: bool, forced: bool, pay: bool) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let src = g.create_object_from_definition(&artifact(), A, Zone::Battlefield);
    let choose = if batch {
        ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Hand))
    } else {
        ChooseSpec::SpecificObject(id)
    };
    let mut mv = MoveToZoneEffect::new(choose, Zone::Battlefield, false);
    mv.enters_tapped = forced;
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(mv)]));
    resolve_stack_entry_with(g, &mut Accept(pay))
        .unwrap()
        .expect_complete();
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&new));
    new
}

fn etb(c: &Case, key: &str, arg: &str) {
    let ty = match arg {
        "Plains" => Subtype::Plains,
        "Island" => Subtype::Island,
        "Swamp" => Subtype::Swamp,
        "Mountain" => Subtype::Mountain,
        _ => Subtype::Forest,
    };
    let matching = land("Matching nonbasic", vec![ty]);
    if key == "hideaway" {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let x = enter(&mut g, id, false, false, false);
        assert_eq!(g.is_tapped(x), arg == "tapped");
    } else if key.starts_with("show") {
        for (reveal, forced) in [(true, true), (false, false), (true, false)] {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let other = if reveal {
                matching.clone()
            } else {
                land("Nonmatching", vec![Subtype::Gate])
            };
            g.create_object_from_definition(&other, A, Zone::Hand);
            if key == "showbatch" {
                let mut control = g.clone();
                let single = enter(&mut control, id, false, forced, true);
                assert_eq!(
                    control.is_tapped(single),
                    !reveal || forced,
                    "matching land stays in hand"
                );
            }
            let x = enter(&mut g, id, key == "showbatch", forced, true);
            assert_eq!(
                g.is_tapped(x),
                !reveal || forced,
                "{key} reveal={reveal}, forced={forced}"
            );
            assert!(g.current_subtypes(x).unwrap().is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(key == "show"));
        }
    } else if arg == "shock" {
        thread_local! {static POOL:CardDefinition=super::subject(&json!({"route":"breeding-pool","faces":["Breeding Pool"]})).remove(0);}
        for (life, pay) in [(13, true), (14, true), (14, false)] {
            let mut g = game();
            g.player_mut(A).unwrap().life = life;
            POOL.with(|pool| g.create_object_from_definition(pool, A, Zone::Hand));
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let x = enter(&mut g, id, true, false, pay);
            assert_eq!(g.player(A).unwrap().life, life - if pay { 2 } else { 0 });
            assert_eq!(g.is_tapped(x), life > 13);
            assert!(g.player(A).unwrap().hand.is_empty());
        }
    } else {
        let other = match arg {
            "walker" => CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(4)
                .build(),
            "legend" => CardDefinitionBuilder::new(CardId::new(), "Legend")
                .card_types(vec![CardType::Creature])
                .supertypes(vec![Supertype::Legendary])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build(),
            _ => matching,
        };
        let threshold = match arg {
            "foe" => 8,
            "fast" => 3,
            "cave" => 2,
            _ if key == "three" => 3,
            _ => 1,
        };
        let owner = if arg == "foe" { B } else { A };
        for (prior, forced) in [
            (0, false),
            (threshold - 1, false),
            (threshold, false),
            (threshold, true),
        ] {
            let mut g = game();
            for _ in 0..prior {
                g.create_object_from_definition(&other, owner, Zone::Battlefield);
            }
            let marker = g.create_object_from_definition(&other, owner, Zone::Hand);
            let stable = g.object(marker).unwrap().stable_id;
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let x = enter(&mut g, id, true, forced, false);
            let m = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&m));
            assert_eq!(g.current_controller(m), Some(owner));
            let tapped = if matches!(arg, "fast" | "cave") {
                prior >= threshold
            } else {
                prior < threshold
            };
            assert_eq!(
                g.is_tapped(x),
                forced || tapped,
                "prior {prior} forced {forced}"
            );
        }
    }
}

fn names(c: &Case, mode: &str) {
    for n in [1, 3] {
        let mut g = game();
        for name in ["Alpha", "Beta", "Gamma"].into_iter().take(n) {
            for _ in 0..2 {
                g.create_object_from_definition(
                    &land(name, vec![Subtype::Forest]),
                    A,
                    Zone::Battlefield,
                );
            }
        }
        g.create_object_from_definition(
            &land("Ignored", vec![Subtype::Mountain]),
            B,
            Zone::Battlefield,
        );
        if mode == "cost" {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let obj = g.object(spell).unwrap();
            let cost = obj.mana_cost.as_ref().unwrap();
            let quote = ironsmith::decision::calculate_effective_mana_cost(&g, A, obj, cost);
            assert_eq!(
                quote.mana_value(),
                cost.mana_value() - cost.generic_mana_total().min(n as u32)
            );
            continue;
        }
        if mode == "ability" {
            use ironsmith::decision::{
                ActivationCostAbility, calculate_effective_activation_total_cost_for_ability,
            };
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let (index, base) = c
                .def
                .abilities
                .iter()
                .enumerate()
                .find_map(|(i, a)| match &a.kind {
                    AbilityKind::Activated(t) => Some((i, &t.mana_cost)),
                    _ => None,
                })
                .unwrap();
            let facts = ActivationCostAbility::at(&g, A, id, index).unwrap();
            let quote = calculate_effective_activation_total_cost_for_ability(
                &g,
                A,
                id,
                base,
                &[],
                Some(&facts),
            );
            assert_eq!(
                quote.mana_cost().unwrap().mana_value() + n as u32,
                base.mana_cost().unwrap().mana_value()
            );
            continue;
        }
        let witness = creature(&mut g, "Witness", 5, 5);
        for _ in 0..6 {
            for p in [A, B] {
                g.create_object_from_definition(&artifact(), p, Zone::Library);
            }
        }
        let spell = c.def.card.is_instant() || c.def.card.is_sorcery();
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        if mode == "power" {
            assert_eq!(g.current_power(id), Some(n as i32));
            if c.name != "The Traveler" {
                assert_eq!(g.current_toughness(id), Some(n as i32));
            }
            continue;
        }
        let before = g.battlefield.len();
        let mut entry = if spell {
            StackEntry::new(id, A)
        } else {
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    AbilityKind::Activated(t) if !t.is_mana_ability() => Some(t.effects.clone()),
                    _ => None,
                })
                .expect("named-land ability");
            StackEntry::ability(id, A, p)
        };
        if c.name == "Lieutenant Nyota Uhura" {
            entry = entry.with_targets(vec![Target::Player(B)]);
        }
        g.push_to_stack(entry);
        resolve(&mut g);
        match mode {
            "life" => assert_eq!(g.player(A).unwrap().life, 20 + n as i32),
            "draw" => assert_eq!(g.player(A).unwrap().hand.len(), n),
            "exile" => {
                // Resolution drains the pending queue. Inspect the retained
                // events instead. Uhura bottoms the uncast artifacts, while
                // Chekov leaves all unchosen nonlands in exile.
                let returned = if c.name == "Lieutenant Nyota Uhura" { n } else { 0 };
                let mut out = 0;
                let mut back = 0;
                for record in g.turn_store.turn_history.event_records.iter() {
                    if let Some(m) = record.event.downcast::<ironsmith::events::ZoneChangeEvent>() {
                        match (m.from, m.to) {
                            (Zone::Library, Zone::Exile) => out += m.objects.len(),
                            (Zone::Exile, Zone::Library) => back += m.objects.len(),
                            _ => {}
                        }
                    }
                }
                assert_eq!((out, back), (n, returned));
                assert_eq!(g.player(B).unwrap().library.len(), 6 - n + returned);
                assert_eq!(g.exile.len(), n - returned);
            }
            "put" | "officers" => assert_eq!(g.battlefield.len(), before + n),
            "fractal" => {
                let token = *g
                    .battlefield
                    .iter()
                    .find(|&&x| g.current_has_subtype(x, Subtype::Fractal))
                    .unwrap();
                assert_eq!(
                    g.counter_count(token, CounterType::PlusOnePlusOne),
                    n as u32
                );
            }
            "pump" => assert_eq!(g.current_power(witness), Some(5 + n as i32)),
            "shrink" => assert_eq!(g.current_power(witness), Some(5 - n as i32)),
            _ => unreachable!(),
        }
    }
}
fn geoscope(c: &Case) {
    for n in [0, 2, 5] {
        let mut g = game();
        g.create_object_from_definition(
            &land("Nonbasic", vec![Subtype::Gate]),
            A,
            Zone::Battlefield,
        );
        g.create_object_from_definition(
            &land("Ignored", vec![Subtype::Mountain]),
            B,
            Zone::Battlefield,
        );
        if n > 0 {
            for _ in 0..3 {
                g.create_object_from_definition(
                    &land("Duplicate", vec![Subtype::Forest, Subtype::Island]),
                    A,
                    Zone::Battlefield,
                );
            }
        }
        if n == 5 {
            g.create_object_from_definition(
                &land(
                    "Triple",
                    vec![Subtype::Mountain, Subtype::Swamp, Subtype::Plains],
                ),
                A,
                Zone::Battlefield,
            );
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.untap(src);
        let i=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g,src,A))).expect("mana action");
        perform_activate_mana_ability(&mut g, A, src, i, &mut First).unwrap();
        assert!(g.is_tapped(src));
        let pool = &g.player(A).unwrap().mana_pool;
        assert_eq!(pool.total(), n);
        assert_eq!(pool.colorless, 0);
    }
}
fn provenance(c: &Case) {
    for basic in [true, false] {
        let mut g = game();
        let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let mut permission = ManaSpendPermission::any_color(PlayerFilter::You);
        permission.mode = ManaSpendMode::AnyType;
        RegisterManaSpendPermissionEffect {
            permission,
            until: Until::EndOfTurn,
            display: "Any type".into(),
        }
        .execute(&mut g, &mut EffectContext::new_default(spell, A))
        .unwrap();
        for i in 0..4 {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Mana producer")
                .card_types(vec![CardType::Land])
                .with_ability(Ability::mana(
                    TotalCost::from_costs(vec![ironsmith::costs::Cost::tap()]),
                    vec![ManaSymbol::Blue],
                ));
            if basic || i < 3 {
                d = d.supertypes(vec![Supertype::Basic]);
            }
            let source = g.create_object_from_definition(&d.build(), A, Zone::Battlefield);
            perform_activate_mana_ability(&mut g, A, source, 0, &mut First).unwrap();
            assert!(g.is_tapped(source));
        }
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
        let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
        assert_eq!(
            legal
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell)),
            basic
        );
    }
}
pub(super) fn run(c: &Case) {
    let (key, arg) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match key {
        "both" | "slots" | "partial" | "fizzle" => {
            let n = arg.parse().unwrap();
            awaken(c, n, false, false);
            awaken(c, n, true, false);
            if matches!(key, "partial" | "fizzle") {
                awaken(c, n, true, true);
            }
        }
        "names" => names(c, arg),
        "geoscope" => geoscope(c),
        "source" => provenance(c),
        _ => etb(c, key, arg),
    }
}
