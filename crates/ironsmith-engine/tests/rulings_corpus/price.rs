//! CR 601.2b announcement and CR 601.2f cost quotes. Quotes start after
//! selecting a method and assume X=0 unless an X exercise casts the spell.
use super::*;
use ManaSymbol::{Black, Blue, Colorless, Green, Life, Red, Snow, White, X};
use ironsmith::decision::{
    ActivationCostAbility, GameProgress, SelectFirstDecisionMaker,
    calculate_effective_activation_total_cost_for_ability,
    calculate_effective_mana_cost_for_casting_method as quote, spell_mana_cost_for_cast,
};
use ironsmith::game_loop::{
    CastStage, apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
};
use ironsmith::static_abilities::{CostIncrease, CostReduction};
use ironsmith::{
    Ability, CastingMethod, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    OptionalCostsPaid, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Subtype,
    TotalCost, TriggerQueue, UnifiedObjectSnapshot, Value,
};
fn modifier(g: &mut GameState, tax: bool, amount: i32) {
    let amount = Value::Fixed(amount);
    let ability = if tax {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), amount))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), amount))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), if tax { "Tax" } else { "Discount" })
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ability))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
fn available(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn phyrexian(c: &Case) {
    let price = c.def.card.mana_cost.as_ref().unwrap();
    let pips: Vec<_> = price
        .pips()
        .iter()
        .filter(|p| p.contains(&Life(2)))
        .collect();
    assert!(!pips.is_empty());
    let mut g = game();
    let player = g.player_mut(A).unwrap();
    if c.scenario == "pool" {
        for p in &pips {
            for symbol in p.iter().copied() {
                let mut pool = player.mana_pool.clone();
                pool.add(symbol, 1);
                assert_eq!(pool.total(), if symbol == Life(2) { 0 } else { 1 });
                assert_eq!(pool.amount(Life(2)), 0);
            }
        }
        return;
    }
    // Supply all generic mana and all but one Phyrexian pip.
    player.mana_pool.add(Colorless, price.generic_mana_total());
    for pip in pips.iter().skip(1) {
        player
            .mana_pool
            .add(*pip.iter().find(|s| **s != Life(2)).unwrap(), 1);
    }
    // Provide all potential targets for the New Phyrexia cycle.
    creature(&mut g, "Ally", 1, 1);
    let body = CardDefinitionBuilder::new(CardId::new(), "Other")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .mana_cost(ManaCost::new())
        .build();
    g.create_object_from_definition(&body, B, Zone::Battlefield);
    g.create_object_from_definition(&body, A, Zone::Graveyard);
    if c.name == "Mental Misstep" {
        let spell = CardDefinitionBuilder::new(CardId::new(), "One")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .build();
        let target = g.create_object_from_definition(&spell, B, Zone::Stack);
        g.stack.push(StackEntry::new(target, B));
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    if c.scenario == "life" {
        for life in [1, 2] {
            g.player_mut(A).unwrap().life = life;
            assert_eq!(
                available(&g, id).is_some(),
                life == 2,
                "one life-payment required at life {life}"
            );
        }
        g.player_mut(A).unwrap().life = 1;
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(*pips[0].iter().find(|s| **s != Life(2)).unwrap(), 1);
        assert!(available(&g, id).is_some(), "pay entirely with mana");
    } else {
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(*pips[0].iter().find(|s| **s != Life(2)).unwrap(), 1);
        let action = available(&g, id).unwrap();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        let mut dm = SelectFirstDecisionMaker;
        respond(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(action),
            &mut dm,
        )
        .unwrap();
        if matches!(
            state.pending_cast.as_ref().unwrap().stage,
            CastStage::ChoosingX
        ) {
            respond(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(0),
                &mut dm,
            )
            .unwrap();
        }
        let pending = state.pending_cast.as_ref().unwrap();
        assert!(matches!(pending.stage, CastStage::AnnouncingCost));
        assert!(pending.chosen_targets.is_empty());
        assert_eq!(pending.pending_hybrid_pips.len(), pips.len());
        for ((_, actual), expected) in pending.pending_hybrid_pips.iter().zip(pips) {
            assert_eq!(actual, expected);
        }
        assert_eq!(g.player(A).unwrap().life, 20);
    }
}
fn snow() {
    let mut g = game();
    let spell = super::subject(
        &serde_json::json!({"route":"arcum-s-astrolabe","faces":["Arcum's Astrolabe"]}),
    )
    .remove(0);
    let id = g.create_object_from_definition(&spell, A, Zone::Hand);
    let cost = ManaCost::from_symbols(vec![Snow]);
    let check = |g: &GameState| {
        quote(
            g,
            A,
            g.object(id).unwrap(),
            spell.card.mana_cost.as_ref().unwrap(),
            &CastingMethod::Normal,
        )
    };
    assert_eq!(check(&g), cost);
    modifier(&mut g, true, 1);
    assert_eq!(check(&g).generic_mana_total(), 1);
    modifier(&mut g, false, 2);
    assert_eq!(check(&g), cost);
    let base = TotalCost::mana(cost.add_generic(1));
    let def = CardDefinitionBuilder::new(CardId::new(), "Snow activation")
        .card_types(vec![CardType::Creature])
        .with_activated(base.clone(), vec![Effect::gain_life(1)])
        .build();
    let src = g.create_object_from_definition(&def, A, Zone::Battlefield);
    let activation = |g: &GameState| {
        let facts = ActivationCostAbility::at(g, A, src, 0).unwrap();
        calculate_effective_activation_total_cost_for_ability(g, A, src, &base, &[], Some(&facts))
            .mana_cost()
            .cloned()
            .unwrap()
    };
    // Quoting an activated ability canonicalizes generic pips to the front.
    let initial = activation(&g);
    assert_eq!(initial.generic_mana_total(), 1);
    assert_eq!(initial.reduce_generic(1), cost);
    let zirda = super::subject(
        &serde_json::json!({"route":"zirda-the-dawnwaker","faces":["Zirda, the Dawnwaker"]}),
    )
    .remove(0);
    g.create_object_from_definition(&zirda, A, Zone::Battlefield);
    assert_eq!(activation(&g), cost);
}
fn named_spell(c: &Case, alt: bool) {
    let mut g = game();
    // Begin outside the turn-based discount condition.
    if matches!(c.name.as_str(), "Discontinuity" | "Mental Modulation") {
        g.turn.active_player = B;
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.stack.push(StackEntry::new(id, A));
    let (method, zone) = if alt {
        let route = c
            .def
            .alternative_casts
            .first()
            .expect("printed alternative price");
        g.object_mut(id).unwrap().cast_alternative_method = Some(Box::new(route.clone()));
        (CastingMethod::Alternative(0), route.cast_from_zone())
    } else {
        (CastingMethod::Normal, Zone::Hand)
    };
    let mut base = spell_mana_cost_for_cast(&g, A, g.object(id).unwrap(), &method, zone).unwrap();
    if c.scenario == "kicker" {
        let (i, opt) = c
            .def
            .optional_costs
            .iter()
            .enumerate()
            .find(|(_, p)| {
                matches!(
                    p.kind,
                    ironsmith_core::OptionalCostKind::Kicker
                        | ironsmith_core::OptionalCostKind::Multikicker
                )
            })
            .expect("kicker cost");
        let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(i, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid;
        if let Some(mana) = opt.cost.mana_cost() {
            let mut pips = base.pips().to_vec();
            pips.extend_from_slice(mana.pips());
            base = ManaCost::from_pips(pips);
        }
    }
    let mv = c
        .def
        .card
        .mana_cost
        .as_ref()
        .map_or(0, ManaCost::mana_value);
    let check = |g: &GameState, generic: u32| {
        let actual = quote(g, A, g.object(id).unwrap(), &base, &method);
        assert_eq!(actual.generic_mana_total(), generic, "quote for {method:?}");
        assert_eq!(
            actual.reduce_generic(generic).pips(),
            base.reduce_generic(base.generic_mana_total()).pips()
        );
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(g, id)
                .unwrap()
                .mana_value(),
            mv
        );
    };
    let initial = base.generic_mana_total();
    check(&g, initial);
    if c.name == "Mental Modulation" {
        g.turn.active_player = A;
        check(&g, 0);
        g.turn.active_player = B;
    }
    if c.name == "Discontinuity" {
        g.turn.active_player = A;
        let current = quote(&g, A, g.object(id).unwrap(), &base, &method);
        assert_eq!(current.generic_mana_total(), 1);
        assert_eq!(current.mana_value(), 2);
        g.turn.active_player = B;
    }
    // Exercise the actual printed discount with one qualifying resource.
    let resource = match c.name.as_str() {
        "Blasphemous Act" => Some((CardType::Creature, Zone::Battlefield, 1)),
        "Bolt Bend" | "The Great Henge" | "Volcanic Salvo" => Some((
            CardType::Creature,
            Zone::Battlefield,
            if c.name == "Bolt Bend" { 3 } else { 4 },
        )),
        "Brine Giant" => Some((CardType::Enchantment, Zone::Battlefield, 1)),
        "Bedlam Reveler" | "The Magic Mirror" | "Tolarian Terror" | "The Dawning Archaic" => {
            Some((CardType::Instant, Zone::Graveyard, 1))
        }
        "Molderhulk" | "Karador, Ghost Chieftain" | "Writhing Necromass" => {
            Some((CardType::Creature, Zone::Graveyard, 1))
        }
        "The Cauldron of Eternity" => Some((CardType::Creature, Zone::Graveyard, 2)),
        _ => None,
    };
    if let Some((ty, loc, n)) = resource {
        let d = CardDefinitionBuilder::new(CardId::new(), "Qualifying resource")
            .card_types(vec![ty])
            .power_toughness(PowerToughness::fixed(4, 4))
            .build();
        let mut active = g.clone();
        active.create_object_from_definition(&d, A, loc);
        check(&active, initial.saturating_sub(n));
    }
    if c.scenario == "party" {
        for (i, kind) in [
            Subtype::Cleric,
            Subtype::Cleric,
            Subtype::Wizard,
            Subtype::Warrior,
            Subtype::Rogue,
        ]
        .into_iter()
        .enumerate()
        {
            let d = CardDefinitionBuilder::new(CardId::new(), "Member")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![kind])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            check(&g, initial.saturating_sub([1, 1, 2, 3, 4][i]));
        }
        modifier(&mut g, true, 2);
        check(&g, (initial + 2).saturating_sub(4));
    } else {
        modifier(&mut g, false, initial as i32 + 1);
        check(&g, 0);
        modifier(&mut g, true, 2);
        check(&g, 1);
    }
}
fn x_spell(c: &Case, color: ManaSymbol) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Variable price")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![X, color]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.player_mut(A).unwrap().mana_pool.add(Colorless, 2);
    g.player_mut(A).unwrap().mana_pool.add(color, 1);
    let action = available(&g, id).unwrap();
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
fn reducer(c: &Case) {
    let p: Vec<_> = c.scenario.split(':').collect();
    let tax = c.scenario == "tax";
    let (color, kind, amount) = if tax {
        (Blue, "Instant", 1)
    } else {
        (
            match p[1] {
                "White" => White,
                "Blue" => Blue,
                "Black" => Black,
                "Red" => Red,
                "Green" => Green,
                _ => unreachable!(),
            },
            p[2],
            p[3].parse::<u32>().unwrap(),
        )
    };
    if c.comment.contains("has {X} in its mana cost") {
        x_spell(c, color);
    }
    for alt in [false, true] {
        let mut g = game();
        if c.name == "Mizzix of the Izmagnus" {
            g.player_mut(A).unwrap().experience_counters = 1;
        }
        let ty = match kind {
            "Instant" | "Flash" | "Lesson" => CardType::Instant,
            "Artifact" | "Equipment" | "Colorless" => CardType::Artifact,
            _ => CardType::Creature,
        };
        let fixed = if kind == "Colorless" {
            Colorless
        } else {
            color
        };
        let original = ManaCost::from_symbols(vec![fixed]);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Price probe")
            .card_types(vec![ty])
            .mana_cost(original.clone());
        if ty == CardType::Creature {
            d = d.power_toughness(PowerToughness::fixed(1, 1));
        }
        d = match kind {
            "Flying" => d.flying(),
            "Flash" => d.flash(),
            "Demon" => d.subtypes(vec![Subtype::Demon]),
            "Warrior" => d.subtypes(vec![Subtype::Warrior]),
            "Dragon" => d.subtypes(vec![Subtype::Dragon]),
            "Lesson" => d.subtypes(vec![Subtype::Lesson]),
            "Dinosaur" => d.subtypes(vec![Subtype::Dinosaur]),
            "Wizard" => d.subtypes(vec![Subtype::Wizard]),
            "Equipment" => d.subtypes(vec![Subtype::Equipment]),
            "Hydra" => d.subtypes(vec![Subtype::Hydra]),
            _ => d,
        };
        let (method, zone) = if alt {
            d = d.flashback(original.add_generic(amount + 1));
            (CastingMethod::Alternative(0), Zone::Graveyard)
        } else {
            (CastingMethod::Normal, Zone::Hand)
        };
        let id = g.create_object_from_definition(&d.build(), A, Zone::Stack);
        g.stack.push(StackEntry::new(id, A));
        let price = spell_mana_cost_for_cast(&g, A, g.object(id).unwrap(), &method, zone).unwrap();
        let check = |g: &GameState, n: u32| {
            let total = quote(g, A, g.object(id).unwrap(), &price, &method);
            assert_eq!(total.generic_mana_total(), n);
            assert_eq!(total.reduce_generic(n).pips(), original.pips());
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(g, id)
                    .unwrap()
                    .mana_value(),
                1
            );
        };
        let base = if alt { amount + 1 } else { 0 };
        check(&g, base);
        if tax {
            modifier(&mut g, false, base as i32 + 1);
        }
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        check(&g, if tax { 0 } else { base.saturating_sub(amount) });
        modifier(&mut g, true, (amount + 1) as i32);
        check(&g, if tax { amount + 1 } else { base + 1 });
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "pool" | "life" | "announce" => phyrexian(c),
        "shared:snow" => snow(),
        "both" => {
            named_spell(c, false);
            named_spell(c, true);
        }
        "self" | "party" | "kicker" => named_spell(c, false),
        "tax" => reducer(c),
        s if s.starts_with("reduce:") => reducer(c),
        _ => panic!("unknown price scenario"),
    }
}
