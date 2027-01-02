use super::*;

fn parse(raw: &str) -> ActivationCostCst {
    let tokens = lex_line(raw, 0).expect("activation-cost test surface should lex");
    parse_activation_cost_tokens(&tokens)
        .expect("activation-cost grammar should own the test surface")
}

#[test]
fn program_owns_loyalty_shorthand_and_preserves_full_cost_alternatives() {
    let loyalty = parse("[-X]");
    assert!(loyalty.is_loyalty_shorthand);
    assert!(matches!(
        loyalty.segments.as_slice(),
        [ActivationCostSegmentCst::RemoveCountersDynamic {
            counter_type: Some(CounterType::Loyalty),
            display_x: true,
            remove_all: false,
        }]
    ));

    let shard = parse("{W}, {T} or {U}, {T}");
    assert!(shard.segments.is_empty());
    assert_eq!(shard.alternative_branches.len(), 2);
    for branch in &shard.alternative_branches {
        assert!(matches!(
            branch.segments.as_slice(),
            [
                ActivationCostSegmentCst::Mana(_),
                ActivationCostSegmentCst::Tap
            ]
        ));
    }
}

#[test]
fn tap_payment_requires_the_complete_rate_and_resource_filter() {
    let text = "Pay {4} using any combination of mana and tapping untapped artifacts and creatures you control for {1} each";
    for payment in [text.to_owned(), text.replace("Pay ", ""), text.replace("Pay ", "pays ")] {
        let tokens = lex_line(&payment, 1).unwrap();
        let (result, claims) = crate::word_claims::scoped(|| parse_artifact_creature_tap_price(&tokens));
        assert!(result.unwrap().is_some());
        assert!(crate::word_claims::unclaimed_words(&tokens, &claims).is_empty());
    }
    for invalid in [
        text.replace("artifacts", "blue artifacts"),
        text.replace("you control", "an opponent controls"),
        text.replace("{1} each", "{2} each"),
    ] {
        let tokens = lex_line(&invalid, 1).unwrap();
        let (result, claims) = crate::word_claims::scoped(|| parse_artifact_creature_tap_price(&tokens));
        assert!(result.unwrap().is_none());
        assert!(claims.is_empty());
    }
    let colored = lex_line(&text.replace("{4}", "{U}"), 1).unwrap();
    assert!(parse_artifact_creature_tap_price(&colored).is_err());
}

#[test]
fn program_preserves_waterbend_generic_as_typed_cost_metadata() {
    let waterbend = parse("Waterbend {5}");
    assert_eq!(waterbend.waterbend_cost.as_ref().map(|cost| cost.waterbend_capacity(0)), Some(5));
    assert!(matches!(
        waterbend.segments.as_slice(),
        [ActivationCostSegmentCst::Mana(_)]
    ));

    assert_eq!(parse("{5}").waterbend_cost, None);
}

#[test]
fn program_preserves_named_card_commas_and_payment_alternatives() {
    let composite = parse("Discard a card named Mishra, Lost to Phyrexia, sacrifice a creature");
    assert_eq!(composite.segments.len(), 2);
    assert!(composite.alternative_branches.is_empty());

    let alternative = parse("Pay {3} or discard a card");
    assert!(alternative.segments.is_empty());
    assert_eq!(alternative.alternative_branches.len(), 2);
}

#[test]
fn token_and_raw_test_entrypoints_share_the_typed_program() {
    let raw = "{2}, {T}, sacrifice another creature";
    let tokens = lex_line(raw, 0).unwrap();
    assert_eq!(
        parse_activation_cost_tokens_rewrite(&tokens).unwrap(),
        parse_activation_cost_rewrite(raw).unwrap()
    );
}

#[test]
fn named_source_sacrifice_keeps_exact_short_name_surface() {
    let text = "{2}, Sacrifice ED-E";
    let tokens = lex_line(text, 0).expect("named-source activation cost should lex");
    let context =
        crate::parse_context::ParseContext::for_fragment("ED-E", Vec::new(), Vec::new(), text);
    let parsed = parse_activation_cost_tokens_with_context(context.view(), &tokens)
        .expect("activation-cost grammar should own the named-source surface");
    let [
        ActivationCostSegmentCst::Mana(_),
        ActivationCostSegmentCst::SacrificeSelf {
            surface: Some(surface),
        },
    ] = parsed.segments.as_slice()
    else {
        panic!("expected mana plus named-source sacrifice, got {parsed:?}");
    };
    assert_eq!(surface.display_text(), "ED-E");
}

#[test]
fn exile_creature_you_control_is_a_typed_activation_cost() {
    let parsed = parse("{6}{B}, {T}, Exile a creature you control");
    assert!(matches!(
        parsed.segments.as_slice(),
        [
            ActivationCostSegmentCst::Mana(_),
            ActivationCostSegmentCst::Tap,
            ActivationCostSegmentCst::ExileChosen { .. }
        ]
    ));
}

#[test]
fn source_bound_counter_cost_keeps_exile_it_on_that_source() {
    let parsed = parse("{T}, Remove X time counters from this artifact and exile it");
    assert!(matches!(
        parsed.segments.as_slice(),
        [
            ActivationCostSegmentCst::Tap,
            ActivationCostSegmentCst::RemoveCountersDynamic {
                counter_type: Some(CounterType::Time),
                display_x: true,
                remove_all: false,
            },
            ActivationCostSegmentCst::ExileSelf,
        ]
    ));
}

#[test]
fn source_plus_any_number_sacrifice_is_two_typed_cost_segments() {
    let parsed = parse("{T}, Sacrifice this artifact and any number of creatures you control");
    let [
        ActivationCostSegmentCst::Tap,
        ActivationCostSegmentCst::SacrificeSelf { surface: None },
        ActivationCostSegmentCst::SacrificeChosen { count, filter },
    ] = parsed.segments.as_slice()
    else {
        panic!("expected source and chosen sacrifice costs, got {parsed:?}");
    };
    assert!(count.is_any_number());
    assert_eq!(filter.card_types, [crate::types::CardType::Creature]);
    assert_eq!(filter.controller, Some(crate::target::PlayerFilter::You));
}

#[test]
fn chosen_set_then_source_sacrifice_is_two_typed_cost_segments_in_authored_order() {
    let parsed = parse("{T}, Sacrifice two lands and this artifact");
    let [
        ActivationCostSegmentCst::Tap,
        ActivationCostSegmentCst::SacrificeChosen { count, filter },
        ActivationCostSegmentCst::SacrificeSelf { surface: None },
    ] = parsed.segments.as_slice()
    else {
        panic!("expected chosen-land and source sacrifice costs, got {parsed:?}");
    };
    assert_eq!(count.min, 2);
    assert_eq!(count.max, Some(2));
    assert_eq!(filter.card_types, [crate::types::CardType::Land]);
    assert!(
        filter.any_of.is_empty(),
        "the source must not enter the land filter"
    );
}

#[test]
fn two_chosen_sacrifice_arms_remain_one_filter_union_near_miss() {
    let parsed = parse("Sacrifice two lands and artifacts");
    let [ActivationCostSegmentCst::SacrificeChosen { filter, .. }] = parsed.segments.as_slice()
    else {
        panic!("two ordinary chosen types should remain one cost: {parsed:?}");
    };
    assert!(filter.card_types.contains(&crate::types::CardType::Land));
    assert!(
        filter
            .card_types
            .contains(&crate::types::CardType::Artifact)
    );
}

#[test]
fn compound_keyword_costs_split_and_preserve_every_required_component() {
    let blight = parse("{1}{R}, {T}, Blight 1");
    assert!(matches!(
        blight.segments.as_slice(),
        [
            ActivationCostSegmentCst::Mana(_),
            ActivationCostSegmentCst::Tap,
            ActivationCostSegmentCst::Blight { count: 1, .. },
        ]
    ));
    let life = parse("Pay 1 life, Blight 2");
    assert!(matches!(
        life.segments.as_slice(),
        [
            ActivationCostSegmentCst::Life(_),
            ActivationCostSegmentCst::Blight { count: 2, .. },
        ]
    ));
    let forage = parse("{T}, Forage");
    assert!(matches!(
        forage.segments.as_slice(),
        [
            ActivationCostSegmentCst::Tap,
            ActivationCostSegmentCst::Forage
        ]
    ));
    let forage = parse("{2}, Forage, Sacrifice this artifact");
    assert!(matches!(
        forage.segments.as_slice(),
        [
            ActivationCostSegmentCst::Mana(_),
            ActivationCostSegmentCst::Forage,
            ActivationCostSegmentCst::SacrificeSelf { .. }
        ]
    ));
    for raw in [
        "{T}, Forage two",
        "Pay 1 life, Blight",
        "{T}, Blight 1 instead",
        "{T}, Forage from your hand",
    ] {
        assert!(
            parse_activation_cost_tokens(&lex_line(raw, 0).unwrap()).is_err(),
            "{raw}"
        );
    }
}

#[test]
fn waterbend_segments_preserve_other_costs_in_either_order_and_multiple_obligations() {
    for text in ["Waterbend {X}, {T}", "{T}, Waterbend {X}"] {
        let cost = parse(text);
        assert_eq!(cost.segments.len(), 2);
        assert!(cost.segments.iter().any(|segment| matches!(segment, ActivationCostSegmentCst::Tap)));
        let mana = cost.segments.iter().find_map(|segment| match segment {
            ActivationCostSegmentCst::Mana(mana) => Some(mana), _ => None,
        }).unwrap();
        assert_eq!(mana.waterbend_capacity(3), 3);
    }
    let cost = parse("Waterbend {2}, Waterbend {X}");
    let total = cost.segments.iter().filter_map(|segment| match segment {
        ActivationCostSegmentCst::Mana(mana) => Some(mana), _ => None,
    }).fold(crate::mana::ManaCost::new(), |total, mana| total.combined_with(mana));
    assert_eq!(total.waterbend_payment_scope().unwrap().obligations.len(), 2);
    assert_eq!(total.waterbend_capacity(3), 5);
}
