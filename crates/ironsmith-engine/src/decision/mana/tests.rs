use super::*;
#[cfg(ironsmith_runtime_parser_tests)]
use crate::ability::AbilityKind;
use crate::alternative_cast::CastingMethod;
use crate::card::{CardBuilder, PowerToughness};
use crate::cards::builders::CardDefinitionBuilder;
use crate::ids::{CardId, PlayerId};
use crate::mana::{ManaCost, ManaSymbol};
use crate::target::{ObjectFilter, PlayerFilter};
#[cfg(ironsmith_runtime_parser_tests)]
use crate::types::Subtype;
use crate::types::{CardType, Supertype};
use crate::zone::Zone;

#[test]
fn shared_characteristic_cost_reduction_uses_candidate_spell_and_linked_exile_set() {
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    let mut comparison = ObjectFilter::default().in_zone(Zone::Exile);
    comparison
        .tagged_constraints
        .push(crate::target::TaggedObjectConstraint {
            tag: crate::tag::SOURCE_EXILED_TAG.into(),
            relation: crate::target::TaggedOpbjectRelation::IsTaggedObject,
        });
    let intersection = ironsmith_core::CostReductionCharacteristicIntersection::new(
        crate::ObjectCharacteristic::CardType,
        comparison,
    );
    let mut spell_filter = ObjectFilter::default();
    spell_filter.cast_by = Some(PlayerFilter::You);
    let reduction =
        crate::static_abilities::CostReduction::new(spell_filter, crate::effect::Value::Fixed(1))
            .with_characteristic_intersection(intersection);
    let source = CardDefinitionBuilder::new(CardId::new(), "Intersection Source")
        .card_types(vec![CardType::Creature])
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::new(reduction.clone()),
        ))
        .build();
    let source_id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
    let base_cost = ManaCost::from_symbols(vec![ManaSymbol::Generic(4)]);
    let spell = CardDefinitionBuilder::new(CardId::new(), "Artifact Creature Spell")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .mana_cost(base_cost.clone())
        .build();
    let spell_id = game.create_object_from_definition(&spell, alice, Zone::Stack);

    for (name, card_types) in [
        ("Exiled Artifact", vec![CardType::Artifact]),
        ("Exiled Creature", vec![CardType::Creature]),
        ("Duplicate Artifact", vec![CardType::Artifact]),
        ("Exiled Land", vec![CardType::Land]),
    ] {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(card_types)
            .build();
        let card_id = game.create_object_from_card(&card, alice, Zone::Exile);
        game.add_exiled_with_source_link(source_id, card_id);
    }

    let spell = game.object(spell_id).expect("candidate spell should exist");

    assert_eq!(
        resolve_cost_reduction_amount_for_caster(&game, spell, source_id, alice, alice, &reduction),
        2,
        "the duplicate artifact and unrelated land must not inflate the two shared spell card types"
    );
    let adjusted =
        calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            &game,
            alice,
            spell,
            &base_cost,
            &[],
            &CastingMethod::Normal,
            Zone::Hand,
        );
    assert_eq!(
        adjusted.to_oracle(),
        "{2}",
        "the battlefield source should apply one generic reduction for each of the two shared card types"
    );
}

#[test]
fn i006_available_mana_sources_require_a_snow_source_for_snow_pips() {
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    let nonsnow = CardDefinitionBuilder::new(CardId::new(), "Ordinary Mana Land")
        .card_types(vec![CardType::Land])
        .taps_for(ManaSymbol::Green)
        .build();
    game.create_object_from_definition(&nonsnow, alice, Zone::Battlefield);
    let spell = CardDefinitionBuilder::new(CardId::new(), "Snow-Cost Spell")
        .card_types(vec![CardType::Sorcery])
        .build();
    let spell_id = game.create_object_from_definition(&spell, alice, Zone::Hand);
    let cost = ManaCost::from_symbols(vec![ManaSymbol::Snow]);
    let policy = game.mana_spend_policy(alice, Some(spell_id));
    let view = DerivedGameView::new(&game);

    assert!(!can_pay_mana_cost_with_available_sources(
        &game,
        alice,
        Some(spell_id),
        &cost,
        0,
        crate::costs::PaymentReason::CastSpell,
        &policy,
        crate::mana::ManaLifePayments::NONE,
        &view,
    ));
    assert!(!view.can_potentially_pay_with_reason(
        alice,
        Some(spell_id),
        &cost,
        0,
        crate::costs::PaymentReason::CastSpell,
    ));

    drop(view);
    let snow = CardDefinitionBuilder::new(CardId::new(), "Snow Mana Land")
        .supertypes(vec![Supertype::Snow])
        .card_types(vec![CardType::Land])
        .taps_for(ManaSymbol::Green)
        .build();
    game.create_object_from_definition(&snow, alice, Zone::Battlefield);
    let view = DerivedGameView::new(&game);
    assert!(can_pay_mana_cost_with_available_sources(
        &game,
        alice,
        Some(spell_id),
        &cost,
        0,
        crate::costs::PaymentReason::CastSpell,
        &policy,
        crate::mana::ManaLifePayments::NONE,
        &view,
    ));
    assert!(view.can_potentially_pay_with_reason(
        alice,
        Some(spell_id),
        &cost,
        0,
        crate::costs::PaymentReason::CastSpell,
    ));
}

#[test]
fn life_permission_scan_is_needed_only_for_costs_with_a_colored_or_colorless_symbol() {
    use crate::mana::ManaLifePayments;
    let plain_black = ManaCost::from_pips(vec![vec![ManaSymbol::Black]]);
    let hybrid_black = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2), ManaSymbol::Black]]);
    let phyrexian_black = ManaCost::from_pips(vec![vec![ManaSymbol::Black, ManaSymbol::Life(2)]]);
    let red_x = ManaCost::from_pips(vec![vec![ManaSymbol::X], vec![ManaSymbol::Red]]);
    let generic_x = ManaCost::from_pips(vec![vec![ManaSymbol::X], vec![ManaSymbol::Generic(2)]]);

    assert!(ManaLifePayments::cost_may_use(&plain_black));
    assert!(ManaLifePayments::cost_may_use(&hybrid_black));
    assert!(ManaLifePayments::cost_may_use(&phyrexian_black));
    assert!(ManaLifePayments::cost_may_use(&red_x));
    assert!(!ManaLifePayments::cost_may_use(&generic_x));
}

#[test]
fn alternative_activation_cost_applies_all_mandatory_and_chosen_optional_reductions() {
    use crate::ability::Ability;
    use crate::static_abilities::{ActivatedAbilityCostReduction, StaticAbility};

    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let payer = PlayerId::from_index(0);
    let generic = |n| ManaCost::from_symbols(vec![ManaSymbol::Generic(n)]);
    let discount = |amount, optional| ActivatedAbilityCostReduction {
        optional,
        ..ActivatedAbilityCostReduction::new(ObjectFilter::source(), amount)
    };
    let mut card = CardDefinitionBuilder::new(CardId::new(), "Replacement source")
        .card_types(vec![CardType::Artifact]);
    for rule in [
        discount(3, true),
        discount(5, false),
        ActivatedAbilityCostReduction::replacement_mana_cost(ObjectFilter::source(), generic(9), "Pay {9}"),
        discount(2, false),
        discount(4, true),
    ] {
        card = card.with_ability(Ability::static_ability(StaticAbility::new(rule)));
    }
    let source = game.create_object_from_definition(&card.build(), payer, Zone::Battlefield);
    // CR 601.2f and 602.2b. The two mandatory discounts reduce {9} to {2}.
    for (limit, expected) in [(0, 2), (1, 1), (4, 0)] {
        let facts = ActivationCostAbility {
            optional_generic_reduction_limit: Some(limit),
            ..Default::default()
        };
        assert_eq!(optional_activation_reduction_capacity(&game, source, &[], &facts), 7);
        let total = calculate_effective_activation_total_cost_for_ability(
            &game, payer, source, &crate::cost::TotalCost::mana(generic(12)), &[], Some(&facts),
        );
        assert_eq!(total.mana_cost().map_or(0, ManaCost::mana_value), expected);
    }
}

#[test]
fn absent_optional_life_reduction_skips_dirty_layered_battlefield_scan() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardBuilder::new(CardId::new(), "Layered Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let creatures = (0..96)
        .map(|_| game.create_object_from_card(&creature, alice, Zone::Battlefield))
        .collect::<Vec<_>>();
    for card_type in [CardType::Artifact, CardType::Enchantment] {
        game.effect_store
            .continuous_effects
            .add_effect(crate::continuous::ContinuousEffect::new(
                creatures[0],
                alice,
                crate::continuous::EffectTarget::AllCreatures,
                crate::continuous::Modification::AddCardTypes(vec![card_type]),
            ));
    }

    let spell = CardBuilder::new(CardId::new(), "Stack Spell")
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Green]]))
        .card_types(vec![CardType::Instant])
        .build();
    let spell_id = game.create_object_from_card(&spell, alice, Zone::Stack);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    game.object_mut(spell_id)
        .expect("spell should exist")
        .optional_costs_paid = Default::default();

    let before = game.work_counters();
    let costs = optional_life_cost_reduction_costs_for_cast(
        &game,
        alice,
        spell_id,
        &CastingMethod::Normal,
        None,
    );
    let after = game.work_counters();

    assert!(costs.is_empty());
    assert_eq!(
        after.characteristics_full_recomputes, before.characteristics_full_recomputes,
        "absence should be established from the sparse modifier-source scan"
    );
    assert_eq!(
        after.dependency_sorts, before.dependency_sorts,
        "an absent optional-life reducer must not sort layers once per permanent"
    );
}

#[test]
fn cost_presence_payment_calculation_reuses_view_for_minimum_spell_mana_scan() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);

    let creature = CardBuilder::new(CardId::new(), "Cost Scan Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let mut sources = Vec::new();
    for _ in 0..32 {
        sources.push(game.create_object_from_card(&creature, alice, Zone::Battlefield));
    }
    for &source in sources.iter().take(6) {
        game.effect_store
            .continuous_effects
            .add_effect(crate::continuous::ContinuousEffect::new(
                source,
                alice,
                crate::continuous::EffectTarget::AllPermanents,
                crate::continuous::Modification::AddCardTypes(vec![CardType::Artifact]),
            ));
    }

    let base_cost = ManaCost::from_pips(vec![vec![ManaSymbol::Green]]);
    let spell = CardBuilder::new(CardId::new(), "Cost Scan Spell")
        .card_types(vec![CardType::Instant])
        .mana_cost(base_cost.clone())
        .build();
    let spell_id = game.create_object_from_card(&spell, alice, Zone::Hand);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    let before_public_query = game.work_counters();
    assert_eq!(game.minimum_total_spell_mana_payment(), None);
    let after_public_query = game.work_counters();
    assert_eq!(
        after_public_query.dependency_sorts, before_public_query.dependency_sorts,
        "the public minimum-spell-mana query should use the derived-view presence scan"
    );

    let before_payment = game.work_counters();
    let payment_adjusted = calculate_effective_mana_cost_for_payment_with_chosen_targets(
        &game,
        alice,
        game.object(spell_id).expect("spell should exist"),
        &base_cost,
        &[],
    );
    let after_payment = game.work_counters();

    assert_eq!(payment_adjusted, base_cost);
    assert_eq!(
        after_payment.dependency_sorts, before_payment.dependency_sorts,
        "payment-stage minimum-spell-mana discovery should reuse the cost view"
    );

    let before_final_validation = game.work_counters();
    let final_adjusted = calculate_effective_mana_cost_with_chosen_targets(
        &game,
        alice,
        game.object(spell_id).expect("spell should exist"),
        &base_cost,
        &[],
    );
    let after_final_validation = game.work_counters();

    assert_eq!(final_adjusted, base_cost);
    assert_eq!(
        after_final_validation.dependency_sorts, before_final_validation.dependency_sorts,
        "final cast validation should reuse the cost view instead of sorting once per permanent"
    );
}

#[test]
fn mana_search_uses_snapshotted_life_capacity_in_both_source_count_paths() {
    let game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let policy = game.mana_spend_policy(alice, None);
    let pips = vec![vec![ManaSymbol::Life(2)]];
    let pool = crate::player::ManaPool::default();
    let sources = Vec::<AvailableManaSource>::new();

    let small_search = |max_life_payment| {
        can_pay_expanded_pips(
            &game,
            alice,
            &pips,
            0,
            pool.clone(),
            crate::player::ManaPool::default(),
            &sources,
            0,
            0,
            max_life_payment,
            &policy,
            None,
            &mut std::collections::HashSet::new(),
        )
    };
    let large_search = |max_life_payment| {
        can_pay_expanded_pips_large_source_count(
            &game,
            alice,
            &pips,
            0,
            pool.clone(),
            crate::player::ManaPool::default(),
            &sources,
            &mut [],
            0,
            max_life_payment,
            &policy,
            None,
        )
    };

    assert!(!small_search(1));
    assert!(small_search(2));
    assert!(!large_search(1));
    assert!(large_search(2));
}

#[test]
fn cost_filter_spell_view_uses_the_authoritative_cast_origin() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let card = CardBuilder::new(CardId::new(), "Stack Spell")
        .card_types(vec![CardType::Instant])
        .build();
    let spell_id = game.create_object_from_card(&card, alice, Zone::Stack);
    let spell = game.object(spell_id).expect("spell should exist");

    let explicit_origin = spell_view_for_cost_filter_match(
        &game,
        alice,
        spell,
        &CastingMethod::Normal,
        Some(Zone::Graveyard),
    )
    .expect("a stack spell should produce an origin-zone view");
    assert_eq!(explicit_origin.zone, Zone::Graveyard);

    let inferred_origin =
        spell_view_for_cost_filter_match(&game, alice, spell, &CastingMethod::Normal, None)
            .expect("a stack spell should produce an inferred origin-zone view");
    assert_eq!(inferred_origin.zone, Zone::Hand);
}

#[test]
fn payment_cost_matching_threads_the_authoritative_cast_origin() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let mut filter = ObjectFilter::default();
    filter.cast_by = Some(PlayerFilter::You);
    filter.zone = Some(Zone::Graveyard);
    let reducer = CardDefinitionBuilder::new(CardId::new(), "Graveyard Reducer")
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::new(
                crate::static_abilities::CostReduction::new(filter, crate::effect::Value::Fixed(1)),
            ),
        ))
        .build();
    game.create_object_from_definition(&reducer, alice, Zone::Battlefield);

    let base_cost = ManaCost::from_symbols(vec![ManaSymbol::Generic(2)]);
    let spell = CardDefinitionBuilder::new(CardId::new(), "Stack Spell")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(base_cost.clone())
        .build();
    let spell_id = game.create_object_from_definition(&spell, alice, Zone::Stack);
    let spell = game.object(spell_id).expect("spell should exist");

    let cost =
        calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            &game,
            alice,
            spell,
            &base_cost,
            &[],
            &CastingMethod::Normal,
            Zone::Graveyard,
        );

    assert_eq!(cost.to_oracle(), "{1}");
}

#[test]
fn play_from_permission_spell_tax_applies_only_for_its_casting_method() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source = crate::ids::ObjectId::from_raw(801);
    let base_cost = ManaCost::from_symbols(vec![ManaSymbol::Generic(2)]);
    let definition = CardDefinitionBuilder::new(CardId::new(), "Permission-Taxed Spell")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(base_cost.clone())
        .build();
    let spell_id = game.create_object_from_definition(&definition, alice, Zone::Exile);
    game.effect_store.grant_registry.grant_play_from_to_card(
        spell_id,
        Zone::Exile,
        alice,
        crate::grant_registry::PlayFromConstraints {
            spell_cost_increase: Some(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)])),
            spell_cost_reduction: None,
            lands_enter_tapped: false,
            ..Default::default()
        },
        crate::grant_registry::GrantSource::Effect {
            source_id: source,
            expires_end_of_turn: u32::MAX,
        },
    );
    let spell = game.object(spell_id).expect("exiled spell should exist");

    let through_permission =
        calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            &game,
            alice,
            spell,
            &base_cost,
            &[],
            &CastingMethod::PlayFrom {
                source,
                zone: Zone::Exile,
                use_alternative: None,
            },
            Zone::Exile,
        );
    let ordinary =
        calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            &game,
            alice,
            spell,
            &base_cost,
            &[],
            &CastingMethod::Normal,
            Zone::Exile,
        );

    assert_eq!(through_permission.to_oracle(), "{3}");
    assert_eq!(ordinary.to_oracle(), "{2}");
}

#[test]
fn target_count_without_a_target_predicate_can_match_zero_targets() {
    let game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let ctx = crate::filter::FilterContext::new(alice);
    let mut filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        target_count: Some(crate::effect::ChoiceCount::exactly(0)),
        ..Default::default()
    });

    assert!(chosen_targets_match_cost_filter(&game, &filter, &ctx, &[]));

    filter.target_count = Some(crate::effect::ChoiceCount::exactly(1));
    assert!(!chosen_targets_match_cost_filter(&game, &filter, &ctx, &[]));

    filter.target_count = Some(crate::effect::ChoiceCount::exactly(0));
    filter.targets_player = Some(PlayerFilter::Any);
    assert!(!chosen_targets_match_cost_filter(&game, &filter, &ctx, &[]));
}

#[test]
fn oversized_payments_cannot_become_free() {
    use crate::effects::ExecutionError;
    use ManaSymbol::{Blue, Generic, X};

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let payer = PlayerId::from_index(0);
    game.player_mut(payer).unwrap().mana_pool.add(Blue, 1);
    let limit = crate::mana_payment::PAYMENT_UNIT_LIMIT;
    let variable = ManaCost::from_pips(vec![vec![X]]);
    let expand = |x| GameState::expanded_payment_pips(
        &variable, x, crate::mana::ManaLifePayments::NONE,
    );
    assert!(expand(0).unwrap().is_empty());
    assert_eq!(expand(limit).unwrap().len(), limit as usize);
    assert!(game.can_pay_mana_cost(payer, None, &variable, 0));

    for (cost, x) in [
        (variable.clone(), limit + 1),
        (variable.clone(), u32::MAX),
        (variable.with_waterbend().bind_x_payment(limit + 1), 0),
        (ManaCost::from_pips(vec![vec![Blue], vec![X]]), limit),
        (ManaCost::from_pips(crate::mana::generic_mana_pips(limit + 1).collect()), 0),
        (ManaCost::from_pips(vec![vec![Generic(1)], vec![X], vec![X]]), limit / 2),
    ] {
        assert!(!game.can_pay_mana_cost(payer, None, &cost, x));
        assert!(matches!(
            game.try_pay_mana_cost(payer, None, &cost, x),
            Err(ExecutionError::ResourceLimitExceeded { resource: "mana payment units", .. })
        ));
        assert_eq!(game.player(payer).unwrap().mana_pool.blue, 1);
    }
}

#[test]
fn payment_pips_keep_bound_x_and_stable_payment_order() {
    use ManaSymbol::{Black, Generic, Life, Red, Snow, X};

    let cost = ManaCost::from_pips(vec![
        vec![Generic(0)],
        vec![Black],
        vec![X],
        vec![Generic(2), Red],
        vec![Snow],
    ])
    .with_waterbend()
    .bind_x_payment(2);

    // Payment uses the component's declaration and pays constrained pips first.
    assert_eq!(
        GameState::expanded_payment_pips(
            &cost,
            0,
            crate::mana::ManaLifePayments::single(Black, 2),
        ).unwrap(),
        [
            vec![Snow],
            vec![Black, Life(2)],
            vec![Generic(2), Red],
            vec![Generic(1)],
            vec![Generic(1)]
        ],
    );
    // The affordability solver supplies its own X and orders the result itself.
    assert_eq!(
        crate::mana::try_unit_payment_pips(&cost, 0, crate::mana::ManaLifePayments::NONE).unwrap(),
        [vec![Black], vec![Generic(2), Red], vec![Snow]],
    );
}

#[test]
fn mana_symbol_cost_modifiers_scale_by_target_count() {
    let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let filter = ObjectFilter::default();
    let ctx = crate::filter::FilterContext::new(PlayerId::from_index(0));
    let repetitions = |per_target, count| {
        cost_modifier_target_repetitions(&game, &filter, &ctx, per_target, count, &[])
    };
    assert_eq!(repetitions(false, 0), 1);
    assert_eq!(repetitions(false, 3), 1);
    assert_eq!(repetitions(true, 0), 0);
    assert_eq!(repetitions(true, 3), 3);
}

#[test]
fn spell_and_battlefield_taxes_keep_their_caster_context_in_preview_and_payment() {
    use crate::ability::Ability;
    use crate::effect::Value;
    use crate::static_abilities::{CostIncrease, StaticAbility};

    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let caster = PlayerId::from_index(0);
    let opponent = PlayerId::from_index(1);
    game.player_mut(caster).unwrap().life = 3;
    game.player_mut(opponent).unwrap().life = 7;
    let tax = |player| {
        Ability::static_ability(StaticAbility::new(CostIncrease::new(
            ObjectFilter::default(),
            Value::LifeTotal(player),
        )))
    };
    let base = ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]);
    let spell = CardDefinitionBuilder::new(CardId::new(), "Taxed Spell")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(base.clone())
        .with_ability(tax(PlayerFilter::You).in_zones(vec![Zone::Hand]))
        .with_ability(tax(PlayerFilter::IteratedPlayer).in_zones(vec![Zone::Hand]))
        .build();
    let spell_id = game.create_object_from_definition(&spell, caster, Zone::Hand);
    let assert_cost = |game: &GameState, expected| {
        let spell = game.object(spell_id).unwrap();
        let preview = calculate_effective_mana_cost(game, caster, spell, &base);
        let payment = calculate_effective_mana_cost_for_payment_with_chosen_targets(
            game,
            caster,
            spell,
            &base,
            &[],
        );
        assert_eq!(preview.to_oracle(), expected);
        assert_eq!(payment, preview);
    };

    // The spell sees its controller. Only external modifiers bind the iterated caster.
    assert_cost(&game, "{4}");
    let source = CardDefinitionBuilder::new(CardId::new(), "Opponent's Tax")
        .card_types(vec![CardType::Enchantment])
        .with_ability(tax(PlayerFilter::IteratedPlayer))
        .build();
    game.create_object_from_definition(&source, opponent, Zone::Battlefield);
    assert_cost(&game, "{7}");
}

#[test]
fn battlefield_mana_symbol_cost_modifiers_repeat_for_each_target() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let mut filter = ObjectFilter::default();
    filter.cast_by = Some(PlayerFilter::You);
    let reducer = crate::static_abilities::CostReductionManaCost::new(
        filter.clone(),
        ManaCost::from_symbols(vec![ManaSymbol::White]),
    )
    .with_per_target();
    let tax = crate::static_abilities::CostIncreaseManaCost::new(
        filter,
        ManaCost::from_symbols(vec![ManaSymbol::Blue]),
    )
    .with_per_target();
    let source = CardDefinitionBuilder::new(CardId::new(), "Target Cost Source")
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::new(reducer),
        ))
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::new(tax),
        ))
        .build();
    game.create_object_from_definition(&source, alice, Zone::Battlefield);

    let base_cost = ManaCost::from_symbols(vec![
        ManaSymbol::White,
        ManaSymbol::White,
        ManaSymbol::White,
    ]);
    let spell = CardDefinitionBuilder::new(CardId::new(), "Targeted Spell")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(base_cost.clone())
        .build();
    let spell_id = game.create_object_from_definition(&spell, alice, Zone::Stack);
    let spell = game.object(spell_id).expect("spell should exist");
    let chosen_targets = [Target::Player(alice), Target::Player(bob)];

    let cost =
        calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            &game,
            alice,
            spell,
            &base_cost,
            &chosen_targets,
            &CastingMethod::Normal,
            Zone::Hand,
        );

    assert_eq!(cost.to_oracle(), "{W}{U}{U}");
}

#[cfg(ironsmith_runtime_parser_tests)]
fn cavern_hoard_dragon_definition() -> crate::cards::CardDefinition {
    CardDefinitionBuilder::new(CardId::from_raw(119_956), "Cavern-Hoard Dragon")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(7)],
                vec![ManaSymbol::Red],
                vec![ManaSymbol::Red],
            ]))
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Dragon])
            .power_toughness(PowerToughness::fixed(6, 6))
            .parse_text(
                "This spell costs {X} less to cast, where X is the greatest number of artifacts an opponent controls.\nFlying, trample, haste\nWhenever this creature deals combat damage to a player, you create a Treasure token for each artifact that player controls.",
            )
            .expect("Cavern-Hoard Dragon should parse for cost runtime test")
}

#[cfg(ironsmith_runtime_parser_tests)]
fn create_artifact(game: &mut GameState, owner: PlayerId, name: &str) {
    let card = CardBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact])
        .build();
    game.create_object_from_card(&card, owner, Zone::Battlefield);
}

#[cfg(ironsmith_runtime_parser_tests)]
#[test]
fn cavern_hoard_dragon_cost_reduction_uses_greatest_opponent_artifact_count() {
    let mut game = GameState::new(
        vec![
            "Alice".to_string(),
            "Bob".to_string(),
            "Charlie".to_string(),
        ],
        20,
    );
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);

    for idx in 0..7 {
        create_artifact(&mut game, alice, &format!("Alice Artifact {idx}"));
    }
    for idx in 0..2 {
        create_artifact(&mut game, bob, &format!("Bob Artifact {idx}"));
    }
    for idx in 0..5 {
        create_artifact(&mut game, charlie, &format!("Charlie Artifact {idx}"));
    }

    let def = cavern_hoard_dragon_definition();
    let dragon_id = game.create_object_from_definition(&def, alice, Zone::Hand);
    let dragon = game.object(dragon_id).expect("dragon should be in hand");
    let reduction = dragon
        .abilities
        .iter()
        .find_map(|ability| match &ability.kind {
            AbilityKind::Static(static_ability) => static_ability.this_spell_cost_reduction(),
            _ => None,
        })
        .expect("Cavern-Hoard Dragon should have a this-spell cost reduction");

    assert_eq!(
        resolve_this_spell_cost_reduction_value(&game, alice, dragon, reduction),
        5,
        "cost reduction should use the greatest single opponent artifact count, not your artifacts or all opponents combined"
    );

    let adjusted = apply_spell_cost_modifiers(
        &game,
        alice,
        dragon,
        dragon
            .mana_cost
            .as_ref()
            .expect("dragon should have a mana cost"),
        0,
        &[],
        &CastingMethod::Normal,
        None,
    );
    assert_eq!(
        adjusted.to_oracle(),
        "{2}{R}{R}",
        "{{7}}{{R}}{{R}} reduced by the greatest opponent artifact count of five should cost {{2}}{{R}}{{R}}"
    );
}

#[cfg(ironsmith_runtime_parser_tests)]
#[test]
fn cavern_hoard_dragon_cost_reduction_is_zero_without_opponent_artifacts() {
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    for idx in 0..3 {
        create_artifact(&mut game, alice, &format!("Alice Artifact {idx}"));
    }

    let def = cavern_hoard_dragon_definition();
    let dragon_id = game.create_object_from_definition(&def, alice, Zone::Hand);
    let dragon = game.object(dragon_id).expect("dragon should be in hand");
    let reduction = dragon
        .abilities
        .iter()
        .find_map(|ability| match &ability.kind {
            AbilityKind::Static(static_ability) => static_ability.this_spell_cost_reduction(),
            _ => None,
        })
        .expect("Cavern-Hoard Dragon should have a this-spell cost reduction");

    assert_eq!(
        resolve_this_spell_cost_reduction_value(&game, alice, dragon, reduction),
        0,
        "artifacts controlled by Cavern-Hoard Dragon's caster must not reduce its cost"
    );
}

#[test]
fn optional_and_x_proposals_reuse_characteristics_without_mutating_live_state() {
    for has_x in [false, true] {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Proposal Cache Probe")
            .card_types(vec![CardType::Sorcery])
            .build();
        let id = game.create_object_from_card(&card, alice, Zone::Hand);
        game.object_mut(id).unwrap().optional_costs = vec![crate::cost::OptionalCost::custom(
            "Optional probe",
            crate::cost::TotalCost::free(),
        )]
        .into();
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let spell = game.object(id).unwrap();
        let cost = has_x.then(|| ManaCost::from_symbols(vec![ManaSymbol::X]));
        let mut visited = Vec::new();
        assert!(!any_payable_optional_cost_proposal(
            &game,
            alice,
            spell,
            cost.as_ref(),
            &CastingMethod::Normal,
            |hypothetical, proposal, _, _| {
                visited.push(proposal.optional_costs_paid.was_paid(0));
                assert_eq!(proposal.x_value, has_x.then_some(0));
                let first = hypothetical.calculated_characteristics(id).unwrap();
                let before = hypothetical.work_counters().characteristics_full_recomputes;
                let second = hypothetical.calculated_characteristics(id).unwrap();
                assert_eq!(first.card_types, second.card_types);
                assert_eq!(
                    hypothetical.work_counters().characteristics_full_recomputes,
                    before,
                    "repeated queries within a proposal must reuse characteristics"
                );
                false
            },
        ));
        assert_eq!(visited, vec![false, true]);
        assert!(!game.object(id).unwrap().optional_costs_paid.any_paid());
        assert_eq!(game.object(id).unwrap().x_value, None);
    }
}

#[test]
fn composed_discard_costs_assign_distinct_cards_across_overlapping_filters() {
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::new(), "Creature spell")
        .card_types(vec![CardType::Creature])
        .build();
    let source = game.create_object_from_definition(&creature, alice, Zone::Hand);
    let broad = crate::costs::Cost::discard(1, None);
    let narrow = crate::costs::Cost::discard(1, Some(CardType::Creature));
    // The spell being cast cannot itself satisfy even an unrestricted discard.
    assert!(!can_pay_non_mana_cost_sequence_for_cast(
        &game,
        alice,
        source,
        vec![broad.clone()]
    ));
    game.create_object_from_definition(&creature, alice, Zone::Hand);
    assert!(!can_pay_non_mana_cost_sequence_for_cast(
        &game,
        alice,
        source,
        vec![broad.clone(), narrow.clone()]
    ));
    let artifact = CardDefinitionBuilder::new(CardId::new(), "Artifact card")
        .card_types(vec![CardType::Artifact])
        .build();
    game.create_object_from_definition(&artifact, alice, Zone::Hand);
    // The broad slot initially encounters the creature; it must be reassigned
    // to the artifact so the narrow slot can use the creature.
    for costs in [
        vec![broad.clone(), narrow.clone()],
        vec![narrow.clone(), broad.clone()],
    ] {
        assert!(can_pay_non_mana_cost_sequence_for_cast(
            &game, alice, source, costs
        ));
    }
    assert!(!can_pay_non_mana_cost_sequence_for_cast(
        &game,
        alice,
        source,
        vec![crate::costs::Cost::discard(2, None), narrow]
    ));
}

#[test]
fn printed_discard_cost_is_required_by_both_cast_legality_paths() {
    let alice = PlayerId::from_index(0);
    for spare in [false, true] {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        game.turn.active_player = alice;
        game.turn.priority_player = Some(alice);
        game.turn.phase = crate::game_state::Phase::FirstMain;
        let mut def = CardDefinitionBuilder::new(CardId::new(), "Discard-cost spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::new())
            .build();
        def.additional_cost = crate::cost::TotalCost::from_cost(
            crate::costs::Cost::try_effect(crate::effect::Effect::new(
                crate::effects::WithIdEffect::new(
                    crate::effect::EffectId(0),
                    crate::effect::Effect::new(crate::effects::DiscardEffect::you(1)),
                ),
            ))
            .unwrap(),
        );
        let spell_id = game.create_object_from_definition(&def, alice, Zone::Hand);
        if spare {
            let card = CardBuilder::new(CardId::new(), "Spare")
                .card_types(vec![CardType::Land])
                .build();
            game.create_object_from_card(&card, alice, Zone::Hand);
        }
        let spell = game.object(spell_id).unwrap();
        let view = DerivedGameView::new(&game);
        assert_eq!(
            can_cast_spell_with_view(&game, alice, spell, &CastingMethod::Normal, &view),
            spare
        );
        assert_eq!(
            can_cast_with_cost_with_view(
                &game,
                alice,
                spell,
                spell_id,
                Some(&ManaCost::new()),
                None,
                &AdditionalCastRequirements::default(),
                &view
            ),
            spare
        );
    }
}


#[test]
fn supplied_same_id_and_price_cast_views_do_not_share_root_payment_memo() {
    use crate::ability::{ManaPaymentPredicate as P, ManaPaymentPurpose, ManaUsageRestriction, RestrictedManaUnit};
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId(0);
    let definition = CardDefinitionBuilder::new(CardId::new(), "Physical creature")
        .card_types(vec![CardType::Creature]).mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue])).build();
    let source = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
    let card = game.create_object_from_definition(&definition, alice, Zone::Hand);
    game.player_mut(alice).unwrap().add_restricted_mana(RestrictedManaUnit {
        symbol: ManaSymbol::Blue, source, source_controller: Some(alice), source_chosen_creature_type: None,
        restrictions: vec![ManaUsageRestriction::PaymentTransaction {
            restriction: Some(P::All(vec![P::Purpose(ManaPaymentPurpose::CastSpell),
                P::SourceMatches(ObjectFilter::default().with_type(CardType::Instant))])), on_spend: vec![],
        }],
    });
    let denied = game.object(card).unwrap().clone();
    let mut admitted = denied.clone();
    admitted.card_types = vec![CardType::Instant].into();
    let cost = ManaCost::from_symbols(vec![ManaSymbol::Blue]);
    let compute = || {
        let view = DerivedGameView::new(&game);
        [&admitted, &denied, &admitted].map(|spell| mana_cost_can_be_paid_by_caster_or_assist_with_view(
            &game, alice, spell, &CastingMethod::Normal, &cost, &view))
    };
    assert_eq!(compute(), [true, false, true]);
    let mut session = ManaAnalysisSession::default();
    let (result, complete) = session.run_for_game(&game, 1, compute);
    assert!(complete, "supplied views use the exact synchronous hypothetical route");
    assert_eq!(result, [true, false, true]);
    assert_eq!(game.object(card).unwrap().card_types.as_slice(), &[CardType::Creature]);
}

#[test]
fn actual_any_color_policy_cannot_pay_three_colors_by_selecting_a_noop_reduction() {
    use crate::ability::Ability;
    let mut game=crate::tests::test_helpers::setup_two_player_game();let alice=PlayerId(0);
    let provider=CardBuilder::new(CardId::new(),"Independent present-color reduction").card_types(vec![CardType::Enchantment]).build();
    let provider=game.create_object_from_card(&provider,alice,Zone::Battlefield);
    let mut reduction=crate::static_abilities::CostReductionManaCost::new(ObjectFilter::default(),ManaCost::from_pips(vec![vec![ManaSymbol::White,ManaSymbol::Blue,ManaSymbol::Black,ManaSymbol::Red,ManaSymbol::Green]]));
    reduction.one_mana_of_any_color=true;
    game.object_mut(provider).unwrap().abilities_mut().push(Ability::static_ability(crate::static_abilities::StaticAbility::new(reduction)));
    let cost=ManaCost::from_symbols(vec![ManaSymbol::White,ManaSymbol::Blue,ManaSymbol::Black])
        .with_spending_restriction(ironsmith_core::mana::ManaSpendingRestriction::AtLeastColors(3));
    let spell=CardBuilder::new(CardId::new(),"Independent three-color payment constraint").card_types(vec![CardType::Instant]).mana_cost(cost.clone()).build();
    let id=game.create_object_from_card(&spell,alice,Zone::Hand);
    for color in [ManaSymbol::White,ManaSymbol::Blue,ManaSymbol::Black] {game.player_mut(alice).unwrap().mana_pool.add(color,1);}
    let spell=game.object(id).unwrap();
    let options=calculate_effective_mana_cost_options_for_payment_from_zone(&game,alice,spell,&cost,&[],&CastingMethod::Normal,Zone::Hand);
    assert_eq!(options.len(),3);
    assert!(options.iter().all(|cost|cost.mana_value()==2));
    assert!(options.iter().all(|cost|!spell_total_mana_option_is_payable(&game,alice,spell,&CastingMethod::Normal,cost)));
}

#[test]
fn independent_reduction_order_is_a_payer_choice_not_source_enumeration_order() {
    let totals=SpellCostModifierTotals {
        mana_reductions:vec![
            ManaReductionStep::Symbols{cost:ManaCost::from_symbols(vec![ManaSymbol::White]),spill:true},
            ManaReductionStep::OneManaOfAnyColor{generic_fallback:true},
        ],..Default::default()
    };
    let mut options=totals.apply_options(&ManaCost::from_symbols(vec![ManaSymbol::White,ManaSymbol::Blue,ManaSymbol::Black]))
        .iter().map(ManaCost::to_oracle).collect::<Vec<_>>();options.sort();
    assert_eq!(options,vec!["{B}","{U}","{U}{B}"]);
}

#[test]
fn resource_payment_previews_preserve_pips_and_tap_order() {
    use crate::color::ColorSet;
    use ManaSymbol::{Generic, Red, White};

    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    let mut permanents = Vec::new();
    for colors in [ColorSet::WHITE, ColorSet::RED, ColorSet::RED] {
        let card = CardBuilder::new(CardId::new(), "Helper")
            .card_types(vec![CardType::Creature, CardType::Artifact])
            .color_indicator(colors)
            .build();
        permanents.push(game.create_object_from_card(&card, alice, Zone::Battlefield));
    }

    let cost = ManaCost::from_pips(vec![
        vec![Generic(0)],
        vec![Generic(1)],
        vec![Red],
        vec![Generic(3)],
        vec![White, Red],
        vec![Generic(0)],
    ])
    .with_spending_restriction(crate::mana::ManaSpendingRestriction::Snow);
    let (creatures, after_convoke) = calculate_convoke_cost(&game, alice, &cost);
    assert_eq!(creatures, [permanents[1], permanents[0], permanents[2]]);
    assert_eq!(
        after_convoke,
        cost.with_pips(vec![vec![Generic(2)], vec![White, Red], vec![Generic(0)],])
    );
    let (artifacts, after_improvise) = calculate_improvise_cost(&game, alice, &cost);
    assert_eq!(artifacts, permanents);
    assert_eq!(
        after_improvise,
        cost.with_pips(vec![
            vec![Red],
            vec![Generic(1)],
            vec![White, Red],
            vec![Generic(0)],
        ])
    );
}

#[test]
fn tap_previews_apply_affinity_and_delve_before_assigning_permanents() {
    let mut game = crate::tests::test_helpers::setup_two_player_game();
    let alice = PlayerId::from_index(0);
    let definition = CardDefinitionBuilder::new(CardId::new(), "Shared price")
        .card_types(vec![CardType::Sorcery])
        .affinity_for_artifacts()
        .delve()
        .convoke()
        .improvise()
        .build();
    let spell = game.create_object_from_definition(&definition, alice, Zone::Hand);
    let helper = CardBuilder::new(CardId::new(), "Helper")
        .card_types(vec![CardType::Creature])
        .build();
    let creature = game.create_object_from_card(&helper, alice, Zone::Battlefield);
    game.create_object_from_card(&helper, alice, Zone::Graveyard);
    let artifact = CardBuilder::new(CardId::new(), "Tool")
        .card_types(vec![CardType::Artifact])
        .build();
    let artifact = game.create_object_from_card(&artifact, alice, Zone::Battlefield);
    let spell = game.object(spell).unwrap();
    for (generic, creatures, artifacts) in [
        (2, vec![], vec![]),
        (3, vec![creature], vec![]),
        (4, vec![creature], vec![artifact]),
    ] {
        let cost = ManaCost::from_symbols(vec![ManaSymbol::Generic(generic)]);
        assert_eq!(
            calculate_convoke_creatures_to_tap(&game, alice, spell, &cost),
            creatures
        );
        assert_eq!(
            calculate_improvise_artifacts_to_tap(&game, alice, spell, &cost),
            artifacts
        );
        let after_delve = ManaCost::from_symbols(vec![ManaSymbol::Generic(generic - 1)]);
        assert_eq!(
            calculate_optimal_delve(&game, alice, &cost),
            (1, after_delve.clone())
        );
        assert_eq!(calculate_delve_effective_cost(&cost, 1), after_delve);
    }
}
