//! Exercise compiled Eldrazi tokens and abilities on both sides of CR 605.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ColorSet, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Subtype, Target, TotalCost, TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    cards::tokens::food_token_definition,
    costs::{Cost, PaymentReason},
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::ObjectKind,
    special_actions::perform_activate_mana_ability,
};
fn card(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    let mut entry = StackEntry::new(id, A);
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
}
fn mana(g: &mut GameState, id: ObjectId, which: usize) {
    let index = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if x.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("must be a mana ability");
    let height = g.stack.len();
    assert!(ironsmith::compute_legal_actions(g, A).unwrap().contains(
        &LegalAction::ActivateManaAbility {
            source: id,
            ability_index: index
        }
    ));
    perform_activate_mana_ability(g, A, id, index, &mut First).unwrap();
    assert_eq!(
        g.stack.len(),
        height,
        "mana ability must resolve immediately"
    );
}
fn ordinary(g: &mut GameState, id: ObjectId) {
    ordinary_with_target(g, id, None)
}
fn ordinary_with_target(g: &mut GameState, id: ObjectId, target: Option<ObjectId>) {
    let act = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
        .expect("ordinary activation");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(act),
        &mut First,
    )
    .unwrap();
    for _ in 0..15 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("activation stalled")
        };
        if let Some(t) = target
            && matches!(
                &ctx,
                ironsmith::decisions::context::DecisionContext::Targets(_)
            )
        {
            p = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::Targets(vec![Target::Object(t)]),
                &mut First,
            )
            .unwrap();
        } else {
            p = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First).unwrap();
        }
    }
    assert!(state.pending_activation.is_none());
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
}
fn tokens(g: &GameState, ty: Subtype) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.current_has_subtype(x, ty))
        .collect()
}
fn verify(g: &mut GameState, ty: Subtype, n: usize) {
    let ids = tokens(g, ty);
    assert_eq!(ids.len(), n);
    for id in ids {
        assert_eq!(g.object(id).unwrap().kind, ObjectKind::Token);
        assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
        assert!(g.current_has_subtype(id, Subtype::Eldrazi) && g.current_is_creature(id));
        assert_eq!(g.current_power(id), Some(i32::from(ty == Subtype::Scion)));
        assert_eq!(g.current_toughness(id), Some(1));
        let before = g.player(A).unwrap().mana_pool.colorless;
        g.turn.priority_player = Some(A);
        mana(g, id, 0);
        assert!(!g.battlefield.contains(&id));
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, before + 1);
    }
}
fn scions(c: &Case, n: usize) {
    let mut g = game();
    match c.name.as_str() {
        "Adverse Conditions" | "Call the Scions" => spell(&mut g, &c.def, vec![]),
        "Grave Birthing" => {
            g.create_object_from_definition(&c.def, A, Zone::Library);
            assert!(g.player(B).unwrap().graveyard.is_empty());
            spell(&mut g, &c.def, vec![Target::Player(B)]);
        }
        "Void Attendant" | "Spawning Bed" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.name == "Void Attendant" {
                g.create_object_from_definition(&c.def, B, Zone::Exile);
                g.player_mut(A).unwrap().mana_pool.green = 2;
            } else {
                g.player_mut(A).unwrap().mana_pool.colorless = 6;
            }
            ordinary(&mut g, id);
        }
        _ => {
            // Begin at the printed token-making trigger, including the optional processor payment.
            let zone = match c.name.as_str() {
                "Blisterpod" | "Carrier Thrall" => Zone::Graveyard,
                "Blight Herder" => Zone::Stack,
                _ => Zone::Battlefield,
            };
            let src = g.create_object_from_definition(&c.def, A, zone);
            if c.name == "Blight Herder" {
                for _ in 0..2 {
                    g.create_object_from_definition(&c.def, B, Zone::Exile);
                }
            }
            let program = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, A, program));
        }
    }
    resolve(&mut g);
    if c.name == "Grave Birthing" {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    verify(&mut g, Subtype::Scion, n);
}
fn invalid(c: &Case) {
    let d = if c.name == "Adverse Conditions" {
        c.def.clone()
    } else {
        card("Adverse Conditions", "adverse-conditions")
    };
    for valid in 0..=2 {
        let mut g = game();
        let target = creature(&mut g, "First", 2, 2);
        let targets = if valid == 0 {
            vec![]
        } else {
            vec![Target::Object(target)]
        };
        spell(&mut g, &d, targets);
        if valid == 1 {
            g.move_object_by_effect(target, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        if valid == 2 {
            assert!(g.is_tapped(target));
        }
        verify(&mut g, Subtype::Scion, usize::from(valid != 1));
    }
}
fn spawn(c: &Case) {
    for control in [false, true] {
        let mut g = game();
        if c.name == "Growth Spasm" {
            if control {
                g.create_object_from_definition(&card("Forest", "forest"), A, Zone::Library);
            }
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g);
            let lands = tokens(&g, Subtype::Forest);
            assert_eq!(lands.len(), usize::from(control));
            if control {
                assert!(g.is_tapped(lands[0]));
            }
            verify(&mut g, Subtype::Spawn, 1);
        } else {
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g);
            let first = tokens(&g, Subtype::Spawn);
            assert_eq!(first.len(), 1);
            spell(&mut g, &c.def, vec![]);
            if !control {
                mana(&mut g, first[0], 0);
            }
            resolve(&mut g);
            verify(&mut g, Subtype::Spawn, if control { 4 } else { 1 });
        }
    }
}
fn spend_scion(c: &Case) {
    let mut g = game();
    spell(&mut g, &card("Call the Scions", "call-the-scions"), vec![]);
    resolve(&mut g);
    let ids = tokens(&g, Subtype::Scion);
    assert_eq!(ids.len(), 2);
    let returning = c.scenario == "return";
    if !returning {
        g.move_object_by_effect(ids[1], Zone::Exile).unwrap();
    }
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if returning {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    let mut short = g.clone();
    mana(&mut short, ids[0], 0);
    assert!(
        !ironsmith::compute_legal_actions(&short, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==src))
    );
    ordinary_with_target(&mut g, src, (!returning).then_some(src));
    if !returning {
        assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
    }
    assert!(tokens(&g, Subtype::Scion).is_empty());
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    if returning {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    } else {
        assert!(g.is_tapped(src));
    }
}

fn pay(g: &mut GameState, rule: usize) {
    use PaymentReason::{ActivateAbility, CastSpell};
    let price = ManaCost::from_generic(1);
    let mut legal = vec![];
    for (kind, ty) in [
        (CardType::Artifact, None),
        (CardType::Creature, Some(Subtype::Elf)),
        (CardType::Creature, Some(Subtype::Goblin)),
    ] {
        let artifact = kind == CardType::Artifact;
        let elf = ty == Some(Subtype::Elf);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Mana consumer")
            .card_types(vec![kind])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_activated(TotalCost::mana(price.clone()), vec![Effect::gain_life(1)]);
        if let Some(ty) = ty {
            d = d.subtypes(vec![ty]);
        }
        let cost = if matches!(rule, 30417 | 30419 | 30420) && elf {
            ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Generic(1)])
        } else {
            price.clone()
        };
        let d = d.mana_cost(cost).build();
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        let obj = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let (cast, activate) = match rule {
            30417 | 30419 | 30420 => (elf, false),
            58130 => (!artifact, false),
            75868 => (elf, elf),
            14382 | 14383 => (false, true),
            50890 => (artifact, true),
            53182 | 53183 => (artifact, artifact),
            _ => unreachable!(),
        };
        assert_eq!(
            g.can_pay_mana_cost_with_reason(A, Some(spell), &price, 0, CastSpell),
            cast,
            "spell {kind:?} {ty:?}"
        );
        assert_eq!(
            g.can_pay_mana_cost_with_reason(A, Some(obj), &price, 0, ActivateAbility),
            activate,
            "activation {kind:?} {ty:?}"
        );
        assert!(!g.can_pay_mana_cost_with_reason(A, Some(obj), &price, 0, PaymentReason::Effect));
        if rule == 53183 && artifact {
            // Check the generic pip of a real graveyard activation, instead of
            // a battlefield-only ability on a card already in the graveyard.
            let dead = g.create_object_from_definition(
                &card("Scrapheap Scrounger", "scrapheap-scrounger"),
                A,
                Zone::Graveyard,
            );
            assert!(!g.can_pay_mana_cost_with_reason(A, Some(dead), &price, 0, ActivateAbility));
        }
        if activate {
            legal.push((obj, ActivateAbility));
        }
        if cast {
            legal.push((spell, CastSpell));
            if rule == 30420 {
                legal.push((
                    g.create_object_from_definition(&d, A, Zone::Stack),
                    CastSpell,
                ));
            }
        }
    }
    if matches!(rule, 14383 | 30420) {
        for (id, why) in legal.into_iter().take(2) {
            assert!(
                g.try_pay_mana_cost_with_reason(A, Some(id), &price, 0, why)
                    .unwrap()
            );
        }
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn immediate(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.untap(src);
    g.remove_summoning_sickness(src);
    let counter = CounterType::PlusOnePlusOne;
    let body = |name: &str| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
    };
    let mut life = 20;
    let n = match c.id {
        1846 | 1847 => {
            let mut no = g.clone();
            mana(&mut no, src, 0);
            assert_eq!(no.player(A).unwrap().life, 20);
            for _ in 0..2 {
                g.create_object_from_definition(
                    &body("God").subtypes(vec![Subtype::God]).build(),
                    A,
                    Zone::Battlefield,
                );
            }
            life += 1;
            1
        }
        4611 => {
            let mut no = g.clone();
            mana(&mut no, src, 0);
            assert_eq!(no.player(A).unwrap().life, 20);
            let d = CardDefinitionBuilder::new(CardId::new(), "Nissa")
                .card_types(vec![CardType::Planeswalker])
                .subtypes(vec![Subtype::Nissa])
                .loyalty(4)
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            life += 2;
            1
        }
        4017 => {
            g.add_counters(src, CounterType::Charge, 2);
            2
        }
        4650 | 47534 => {
            g.create_object_from_definition(
                &body("Guard").defender().build(),
                A,
                Zone::Battlefield,
            );
            2
        }
        4867 | 5673 => {
            for _ in 0..2 {
                g.create_token_object_from_definition(
                    &food_token_definition(),
                    A,
                    Zone::Battlefield,
                );
            }
            if c.id == 5673 { 1 } else { 2 }
        }
        6261 | 30807 | 57543 => {
            if c.id == 57543 {
                g.player_mut(A).unwrap().mana_pool.green = 1;
            }
            let mut zero = g.clone();
            let power = zero.current_power(src).unwrap();
            zero.add_counters(src, CounterType::MinusOneMinusOne, power as u32);
            assert_eq!(zero.current_power(src), Some(0));
            mana(&mut zero, src, 0);
            assert_eq!(zero.player(A).unwrap().mana_pool.total(), 0);
            if c.id == 30807 {
                1
            } else {
                creature(&mut g, "Largest", 5, 5);
                5
            }
        }
        11541 => {
            g.add_counters(src, CounterType::Storage, 3);
            3
        }
        14382 | 14383 => {
            g.add_counters(src, counter, 2);
            2
        }
        14384 => {
            life -= 1;
            1
        }
        18761 => {
            g.add_counters(src, CounterType::Charge, 2);
            mana(&mut g, src, 0);
            assert_eq!(g.counter_count(src, CounterType::Charge), 1);
            2
        }
        20166 | 50045 => {
            let elf = body("Elf").subtypes(vec![Subtype::Elf]).build();
            for p in [A, B] {
                g.create_object_from_definition(&elf, p, Zone::Battlefield);
            }
            if c.id == 20166 { 2 } else { 3 }
        }
        20560 => {
            g.add_counters(src, CounterType::Charge, 2);
            3
        }
        29470 => {
            g.add_counters(src, counter, 2);
            2
        }
        29839 => {
            g.create_object_from_definition(
                &body("Ally").subtypes(vec![Subtype::Ally]).build(),
                A,
                Zone::Battlefield,
            );
            2
        }
        30417 | 30419 | 30420 | 41102 | 43357 | 75868 => {
            g.add_counters(src, counter, 1);
            2
        }
        32430 => {
            creature(&mut g, "Large", 4, 4);
            2
        }
        35880 => {
            g.add_counters(src, counter, 1);
            g.current_power(src).unwrap() as u32
        }
        35929 => {
            g.create_object_from_definition(
                &body("Green")
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
                    .build(),
                A,
                Zone::Battlefield,
            );
            2
        }
        49092 | 49093 => {
            if c.id == 49093 {
                g.create_object_from_definition(
                    &card("Mana Reflection", "mana-reflection"),
                    A,
                    Zone::Battlefield,
                );
            }
            g.tap(src);
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            1
        }
        49813 => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            2
        }
        53182 | 53183 | 58130 => 2,
        55936 => {
            g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Enchantment")
                    .card_types(vec![CardType::Enchantment])
                    .build(),
                A,
                Zone::Battlefield,
            );
            2
        }
        56253 => {
            g.player_mut(A).unwrap().mana_pool.red = 1;
            3
        }
        57539 | 57540 => {
            for p in [1, 1, 2] {
                creature(&mut g, "Ally", p, 1);
            }
            3
        }
        59590 => {
            g.create_object_from_definition(&c.def, A, Zone::Hand);
            1
        }
        72847 => {
            g.force_next_die_roll(6);
            1
        }
        73422 => {
            g.add_counters(src, counter, 2);
            2
        }
        21531 | 50890 | 70446 => 1,
        _ => unreachable!(),
    };
    mana(&mut g, src, 0);
    let a = g.player(A).unwrap();
    assert_eq!(a.mana_pool.total(), n, "immediate mana output");
    assert_eq!(a.life, life);
    match c.id {
        14384 => assert_eq!(g.player(B).unwrap().life, 19),
        11541 => assert_eq!(g.counter_count(src, CounterType::Storage), 3),
        20560 => assert_eq!(g.counter_count(src, CounterType::Charge), 3),
        49092 | 49093 => assert!(!g.is_tapped(src)),
        18761 => assert_eq!(g.counter_count(src, CounterType::Charge), 0),
        56253 | 21531 => assert!(!g.battlefield.contains(&src)),
        59590 => assert!(a.hand.is_empty()),
        14382 | 14383 | 30417 | 30419 | 30420 | 50890 | 53182 | 53183 | 58130 | 75868 => {
            pay(&mut g, c.id);
            if matches!(c.id, 14382 | 53182 | 50890) {
                types(c, None);
            }
        }
        73422 => assert_eq!(a.mana_pool.blue + a.mana_pool.red, 2),
        _ => (),
    }
}
fn pending(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == src);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn triggered(c: &Case, entry: bool, n: u32) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if entry { Zone::Hand } else { Zone::Battlefield },
    );
    let new = g
        .move_object_by_effect(
            id,
            if entry {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            },
        )
        .unwrap();
    let source = if entry { new } else { id };
    assert_eq!(pending(&mut g, source), 1);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    // Resolve a response before the waiting ability.
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 21);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
}
fn delayed(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    match c.id {
        15956 => {
            g.create_object_from_definition(&card("Forest", "forest"), A, Zone::Graveyard);
        }
        52711 => {
            g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            g.create_object_from_definition(&c.def, B, Zone::Library);
        }
        76249 => {
            creature(&mut g, "First", 2, 2);
        }
        _ => unreachable!(),
    }
    ordinary(&mut g, src);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if c.id == 76249 {
        creature(&mut g, "Second", 2, 2);
    }
    resolve(&mut g);
    assert_eq!(
        g.player(A).unwrap().mana_pool.total(),
        if c.id == 76249 { 2 } else { 1 }
    );
}
fn druid(c: &Case) {
    let mut g = game();
    let mut d = c.def.clone();
    d.abilities.push(Ability::mana(
        TotalCost::from_cost(Cost::tap()),
        vec![ManaSymbol::Blue],
    ));
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    g.tap(id);
    assert_eq!(pending(&mut g, id), 0);
    g.untap(id);
    for which in [0, 1] {
        let mut t = g.clone();
        mana(&mut t, id, which);
        assert_eq!(t.player(A).unwrap().mana_pool.total(), 1);
        assert_eq!(pending(&mut t, id), 1);
        assert_eq!(t.player(B).unwrap().life, 20);
        resolve(&mut t);
        assert_eq!(t.player(B).unwrap().life, 19);
    }
}
fn types(c: &Case, printed: Option<usize>) {
    if let Some(n) = printed {
        let mut named = game();
        let id = named.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let classifications = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Activated(x) => Some(x.is_runtime_mana_ability(&named, id, A)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(classifications.len(), n);
        let expected = if matches!(c.id, 48622 | 64130) { n } else { 0 };
        assert_eq!(classifications.iter().filter(|&&x| x).count(), expected);
    }
    for (key, name, route, zone) in [
        (
            "boast",
            "Tuskeri Firewalker",
            "tuskeri-firewalker",
            Zone::Battlefield,
        ),
        (
            "unearth",
            "Dregscape Zombie",
            "dregscape-zombie",
            Zone::Graveyard,
        ),
        (
            "embalm",
            "Anointer Priest",
            "anointer-priest",
            Zone::Graveyard,
        ),
        ("cycling", "Street Wraith", "street-wraith", Zone::Hand),
    ] {
        if c.comment.contains(key) {
            let d = card(name, route);
            assert!(
                d.abilities
                    .iter()
                    .any(|a| a.functions_in(&zone) && matches!(a.kind, AbilityKind::Activated(_)))
            );
        }
    }

    let mut g = game();
    for (name, route, is_mana) in [
        ("Flayer Husk", "flayer-husk", false),
        ("Deathrite Shaman", "deathrite-shaman", false),
        ("Xenagos, the Reveler", "xenagos-the-reveler", false),
        ("Llanowar Elves", "llanowar-elves", true),
    ] {
        let d = card(name, route);
        let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let abilities = g.current_abilities(id).unwrap();
        let activated = abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Activated(x) => Some(x.is_runtime_mana_ability(&g, id, A)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(!activated.is_empty());
        assert!(activated.iter().all(|&x| x == is_mana));
        if name == "Flayer Husk" {
            assert_eq!(activated.len(), 1);
            assert!(
                abilities
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Triggered(_)))
            );
            assert!(
                abilities
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Static(_)))
            );
            creature(&mut g, "Equip target", 2, 2);
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            ordinary(&mut g, id);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g);
            assert!(g.object(id).unwrap().attached_to.is_some());
        }
    }
}
pub(super) fn run(c: &Case) {
    let pieces = c
        .scenario
        .trim_start_matches("shared:")
        .split(':')
        .collect::<Vec<_>>();
    match pieces.as_slice() {
        ["mana"] => immediate(c),
        ["druid"] => druid(c),
        ["ordinary"] => delayed(c),
        ["invalid"] => invalid(c),
        ["drowner" | "return"] => spend_scion(c),
        ["spawn"] => spawn(c),
        ["scion", n] => scions(c, n.parse().unwrap()),
        ["entry", n] => triggered(c, true, n.parse().unwrap()),
        ["dies", n] => triggered(c, false, n.parse().unwrap()),
        ["types"] => types(c, None),
        ["printed", n] => types(c, Some(n.parse().unwrap())),
        _ => panic!("unknown token or ability ruling"),
    }
}
