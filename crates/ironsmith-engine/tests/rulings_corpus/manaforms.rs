//! Mana-producing abilities, payment provenance and zone-specific X values.
use super::*;
use ManaSymbol::{Black, Blue, Colorless, Generic, Green, Red, White, X};
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, EffectContext, ManaCost, ManaSymbol, StackEntry, Subtype,
    Target, TotalCost, UnifiedObjectSnapshot, Value,
    ability::ActivatedAbilityRuntimeExt,
    costs::{Cost, PaymentReason},
    decision::SelectFirstDecisionMaker,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    special_actions::perform_activate_mana_ability,
};

fn catalog(name: &str) -> CardDefinition {
    subject(&serde_json::json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn activate(g: &mut GameState, id: ObjectId, which: usize) {
    let index = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if a.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("missing mana ability");
    let before = g.stack.len();
    perform_activate_mana_ability(g, A, id, index, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), before);
}
fn mana(c: &Case, symbol: ManaSymbol) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    g.untap(src);
    let opponent = matches!(
        c.name.as_str(),
        "Exotic Orchard" | "Fellwar Stone" | "Benthic Explorers"
    );
    let owner = if opponent { B } else { A };
    let which = usize::from(c.name == "Plaza of Harmony");
    let extra = c.scenario == "extra";
    let artifact = matches!(
        c.name.as_str(),
        "Kinnan, Bonder Prodigy" | "Roxanne, Starfall Savant"
    );
    let mut expected = if extra { 2 } else { 1 };
    if matches!(c.scenario.as_str(), "pair" | "cycle" | "empty") {
        if c.scenario != "empty" {
            g.create_object_from_definition(&c.def, owner, Zone::Battlefield);
        }
        if c.scenario == "cycle" {
            g.create_object_from_definition(&catalog("Reflecting Pool"), B, Zone::Battlefield);
        }
        let mut without = g.clone();
        activate(&mut without, src, which);
        assert_eq!(without.player(A).unwrap().mana_pool.total(), 0);
        assert!(without.is_tapped(src));
        if c.scenario == "cycle" {
            g.create_object_from_definition(&catalog("Forest"), A, Zone::Battlefield);
        } else {
            g.create_object_from_definition(&catalog("Forest"), owner, Zone::Battlefield);
        }
        activate(&mut g, src, which);
    } else {
        let mut builder =
            CardDefinitionBuilder::new(CardId::new(), "Producer").card_types(vec![if artifact {
                CardType::Artifact
            } else {
                CardType::Land
            }]);
        if c.name == "Plaza of Harmony" {
            builder = builder.subtypes(vec![Subtype::Gate]);
        }
        let count = if c.scenario == "double" { 2 } else { 1 };
        let def = if c.scenario == "unrestricted" {
            catalog("Ancient Ziggurat")
        } else {
            builder
                .with_ability(Ability::mana(
                    TotalCost::from_costs(vec![Cost::tap()]),
                    vec![symbol; count],
                ))
                .build()
        };
        let producer = if artifact {
            g.create_token_object_from_definition(&def, owner, Zone::Battlefield)
        } else {
            g.create_object_from_definition(&def, owner, Zone::Battlefield)
        };
        if extra {
            activate(&mut g, producer, 0);
            // The low-level mana action publishes events. Process the
            // immediate mana triggers before inspecting the resulting pool.
            let mut q = ironsmith::TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            ironsmith::game_loop::put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
            assert!(g.stack.is_empty());
        } else {
            g.tap(producer);
            activate(&mut g, src, which);
            assert_eq!(g.is_tapped(producer), c.name != "Benthic Explorers");
        }
        if c.scenario == "unrestricted" {
            let d = CardDefinitionBuilder::new(CardId::new(), "Noncreature")
                .card_types(vec![CardType::Sorcery])
                .build();
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            assert!(
                g.try_pay_mana_cost_with_reason(
                    A,
                    Some(spell),
                    &ManaCost::from_generic(1),
                    0,
                    PaymentReason::CastSpell
                )
                .unwrap()
            );
            expected = 0;
        }
    }
    let p = &g.player(A).unwrap().mana_pool;
    let actual = match symbol {
        White => p.white,
        Blue => p.blue,
        Black => p.black,
        Red => p.red,
        Green => p.green,
        Colorless => p.colorless,
        _ => unreachable!(),
    };
    assert_eq!(actual, expected, "wrong quantity of {symbol:?}");
    assert_eq!(u64::from(p.total()), expected);
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn sunburst(c: &Case) {
    let counter = if matches!(c.name.as_str(), "Pentad Prism" | "Engineered Explosives") {
        CounterType::Charge
    } else {
        CounterType::PlusOnePlusOne
    };
    for distinct in [false, true] {
        let mut g = game();
        let cost = c.def.card.mana_cost.as_ref().unwrap();
        let x = if cost.has_x() { 3 } else { 0 };
        let total = cost.mana_value_with_x(x);
        assert!(total >= 2);
        let flexible = c.scenario == "as-though";
        if flexible {
            g.create_object_from_definition(&catalog("Mycosynth Lattice"), A, Zone::Battlefield);
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let stable = g.object(id).unwrap().stable_id;
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.add(
            if flexible {
                Red
            } else if c.name == "Springmantle Cleric" {
                Green
            } else {
                White
            },
            1,
        );
        pool.add(if distinct { Blue } else { Colorless }, total - 1);
        let spent = pool.clone();
        assert!(
            g.try_pay_mana_cost_with_reason(A, Some(id), cost, x, PaymentReason::CastSpell)
                .unwrap()
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        g.object_mut(id).unwrap().mana_spent_to_cast = spent;
        let mut e = StackEntry::new(id, A);
        if x != 0 {
            e.x_value = Some(x);
            g.object_mut(id).unwrap().x_value = Some(x);
        }
        g.push_to_stack(e);
        resolve(&mut g);
        let perm = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(perm).unwrap().zone, Zone::Battlefield);
        assert_eq!(g.counter_count(perm, counter), if distinct { 2 } else { 1 });
        if c.scenario == "empty-prism" {
            for _ in 0..g.counter_count(perm, counter) {
                activate(&mut g, perm, 0);
            }
            assert_eq!(g.counter_count(perm, counter), 0);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(g.object(perm).unwrap().zone, Zone::Battlefield);
        }
        if c.scenario == "uncast" {
            let other = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let new = g.move_object_by_effect(other, Zone::Battlefield).unwrap();
            assert_eq!(g.counter_count(new, counter), 0);
        }
    }
}
fn x_card(g: &mut GameState, owner: PlayerId, zone: Zone, high: bool) -> ObjectId {
    let def = CardDefinitionBuilder::new(CardId::new(), if high { "Large" } else { "Variable" })
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_symbols(if high {
            vec![Generic(6)]
        } else {
            vec![X, X, Blue]
        }))
        .build();
    let id = g.create_object_from_definition(&def, owner, zone);
    if !high && matches!(zone, Zone::Stack | Zone::Battlefield) {
        g.object_mut(id).unwrap().x_value = Some(4);
    }
    id
}
fn target(c: &Case) {
    let mut g = game();
    let grave = c.scenario.starts_with("grave-");
    let (owner, zone) = if grave {
        (A, Zone::Graveyard)
    } else {
        (B, Zone::Battlefield)
    };
    let low = x_card(&mut g, owner, zone, false);
    let high = x_card(&mut g, owner, zone, true);
    let parts: Vec<_> = c.scenario.split(':').collect();
    let mode = parts.get(2).map(|s| vec![s.parse::<usize>().unwrap()]);
    let mut req = Vec::new();
    if parts[0].ends_with("ability") {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for a in g.current_abilities(src).unwrap() {
            let program = match &a.kind {
                AbilityKind::Activated(x) => &x.effects,
                AbilityKind::Triggered(x) => &x.effects,
                _ => continue,
            };
            req.extend(extract_target_requirements_from_program_with_modes(
                &g,
                program,
                A,
                Some(src),
                None,
            ));
        }
    } else {
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        req = extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            mode.as_deref(),
        );
    }
    let legal = |id| {
        req.iter()
            .any(|r| r.legal_targets.contains(&Target::Object(id)))
    };
    assert_eq!(legal(low), parts[1] == "low", "variable mana value");
    assert_eq!(legal(high), parts[1] == "high", "control");
}
fn outcome(c: &Case) {
    let mut g = game();
    let zone = match c.scenario.as_str() {
        "reanimate" => Zone::Graveyard,
        "interpret" => Zone::Library,
        _ => Zone::Battlefield,
    };
    let id = x_card(&mut g, A, zone, false);
    let stable = g.object(id).unwrap().stable_id;
    let other = x_card(&mut g, B, zone, true);
    if c.scenario == "draw" {
        for _ in 0..10 {
            x_card(&mut g, A, Zone::Library, true);
        }
    }
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(spell, A);
    if c.name == "Gaze of Granite" {
        e.x_value = Some(1);
        g.object_mut(spell).unwrap().x_value = Some(1);
    }
    if matches!(
        c.name.as_str(),
        "Fatal Push" | "Command the Dreadhorde" | "Reanimate"
    ) {
        let req = extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        e.targets = vec![Target::Object(id)];
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(&mut g);
    let final_zone = g
        .object(g.find_object_by_stable_id(stable).unwrap())
        .unwrap()
        .zone;
    match c.scenario.as_str() {
        "draw" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        "interpret" => {
            assert!(!g.player(A).unwrap().attempted_draw_from_empty_library);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(final_zone, Zone::Hand);
        }
        "reanimate" => {
            assert_eq!(g.player(A).unwrap().life, 19);
            assert_eq!(final_zone, Zone::Battlefield);
        }
        _ => {
            assert_eq!(final_zone, Zone::Graveyard);
            assert_eq!(g.object(other).unwrap().zone, Zone::Battlefield);
        }
    }
}
fn shared(c: &Case, zone: Zone) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let variable = x_card(&mut g, A, Zone::Stack, false);
    let mut e = StackEntry::new(variable, A);
    e.x_value = Some(4);
    g.push_to_stack(e);
    let check = |g: &GameState, id, expected| {
        let v = Value::ManaValueOf(Box::new(ChooseSpec::SpecificObject(id)));
        assert_eq!(
            ironsmith::effects::helpers::resolve_value(g, &v, &EffectContext::new_default(src, A))
                .unwrap(),
            expected
        );
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(g, id)
                .unwrap()
                .mana_value(),
            expected as u32
        );
    };
    check(&g, variable, 9);
    let stable = g.object(variable).unwrap().stable_id;
    resolve(&mut g);
    let mut id = g.find_object_by_stable_id(stable).unwrap();
    if zone != Zone::Battlefield {
        id = g.move_object_by_effect(id, zone).unwrap();
    }
    assert_eq!(g.object(id).unwrap().zone, zone);
    check(&g, id, 1);
}
fn generic(c: &Case) {
    use ironsmith::{
        ColorSet, Effect, LegalAction, PriorityLoopState, PriorityResponse, TriggerQueue,
        decision::GameProgress,
        game_loop::{
            apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        },
        mana::ManaSpendingRestriction,
    };
    let color = match c.name.as_str() {
        "Thornscape Familiar" => Red,
        "Stormscape Familiar" => White,
        "Thunderscape Familiar" => Green,
        _ => Blue,
    };
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Variable price")
        .card_types(vec![CardType::Instant])
        .mana_cost(
            ManaCost::from_symbols(vec![X, color]).with_spending_restriction(
                ManaSpendingRestriction::OnX {
                    colors: ColorSet::BLACK,
                    maximum_per_color: None,
                },
            ),
        )
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.player_mut(A).unwrap().mana_pool.add(Black, 2);
    g.player_mut(A).unwrap().mana_pool.add(color, 1);
    let action = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|m| matches!(m,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut dm = SelectFirstDecisionMaker;
    respond(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    let mut p = respond(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::XValue(3),
        &mut dm,
    )
    .unwrap();
    for _ in 0..12 {
        if state.pending_cast.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("payment unavailable")
        };
        p = answer(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    assert_eq!(g.stack.last().unwrap().x_value, Some(3));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "generic" => generic(c),
        "types" | "extra" => {
            for symbol in [White, Blue, Black, Red, Green, Colorless] {
                mana(c, symbol)
            }
        }
        "pair" | "cycle" | "empty" | "double" | "tapped" | "unrestricted" => mana(c, Green),
        "sunburst" | "uncast" | "as-though" | "empty-prism" => sunburst(c),
        "interpret" | "reanimate" | "destroy" | "draw" => outcome(c),
        "shared:x:field" => shared(c, Zone::Battlefield),
        "shared:x:library" => shared(c, Zone::Library),
        "shared:x:hand" => shared(c, Zone::Hand),
        "shared:x:graveyard" => shared(c, Zone::Graveyard),
        "shared:x:exile" => shared(c, Zone::Exile),
        s if s.starts_with("target:") || s.starts_with("grave-") || s.starts_with("ability:") => {
            target(c)
        }
        _ => unreachable!(),
    }
}
