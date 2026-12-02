use super::*;
use crate::lexer::lex_line;

#[test]
fn parses_modal_result_predicates() {
    for (raw, expected) in [
        ("you do", IfResultPredicate::Did),
        ("you don't discard it this way", IfResultPredicate::DidNot),
        (
            "that creature dies this way",
            IfResultPredicate::DiesThisWay,
        ),
        (
            "result is 3",
            IfResultPredicate::Value(crate::effect::Comparison::Equal(3)),
        ),
        ("that player does", IfResultPredicate::Did),
        ("first player does", IfResultPredicate::Did),
        (
            "they searched their library this way",
            IfResultPredicate::SearchedLibrary,
        ),
        (
            "it connives this way",
            IfResultPredicate::PriorEffectResult(PriorEffectResultSurface::new(
                PriorEffectAction::Connived,
                crate::target::ObjectFilter::default(),
                PriorEffectResultActor::It,
                PriorEffectResultQuantifier::ActionOnly,
            )),
        ),
        (
            "one or more cards are exiled this way",
            IfResultPredicate::Did,
        ),
        (
            "a player is dealt damage this way",
            IfResultPredicate::DealtDamageToPlayer,
        ),
        (
            // The recipient description is a typed object filter, not a bare
            // "any excess damage" predicate (Rhino's Rampage).
            "excess damage is dealt to the creature an opponent controls this way",
            IfResultPredicate::ExcessDamageDealtToObjectMatching({
                let filter = crate::grammar::filters::parse_object_filter_with_grammar_entrypoint_lexed(
                    &lex_line("creature an opponent controls", 0).unwrap(),
                    false,
                )
                .unwrap();
                assert_eq!(filter.controller, Some(crate::target::PlayerFilter::Opponent));
                filter
            }),
        ),
        ("you lost the flip", IfResultPredicate::DidNot),
        ("that player doesn't", IfResultPredicate::DidNot),
        // Exact-power result clauses retain the typed threshold. General
        // success cannot substitute for the source reaching this value.
        ("its power becomes 3 this way", IfResultPredicate::SourcePowerBecomes(3)),
        (
            "you milled a card this way",
            IfResultPredicate::PriorEffectResult({
                let mut filter = crate::target::ObjectFilter::default();
                filter.set_explicit_card_noun(true);
                PriorEffectResultSurface::new(
                    PriorEffectAction::Milled,
                    filter,
                    PriorEffectResultActor::You,
                    PriorEffectResultQuantifier::One,
                )
            }),
        ),
        (
            "you reveal a nonland card this way",
            IfResultPredicate::PriorEffectResult({
                let mut filter = crate::target::ObjectFilter::default();
                filter.excluded_card_types = vec![crate::types::CardType::Land];
                filter.set_explicit_card_noun(true);
                PriorEffectResultSurface::new(
                    PriorEffectAction::Revealed,
                    filter,
                    PriorEffectResultActor::You,
                    PriorEffectResultQuantifier::One,
                )
            }),
        ),
        (
            "no counters were removed this way",
            IfResultPredicate::DidNot,
        ),
        // Springheart Nantuko gates its consolation token on whether the
        // antecedent token creation happened.
        (
            "you didn't create a token this way",
            IfResultPredicate::ResultObjectsMatch {filter:{let mut filter=crate::target::ObjectFilter::default();filter.token=true;filter},negated:true},
        ),
        ("you create a token this way", IfResultPredicate::ResultObjectsMatch {filter:{let mut filter=crate::target::ObjectFilter::default();filter.token=true;filter},negated:false}),
        (
            "you didn't create tokens this way",
            IfResultPredicate::ResultObjectsMatch {filter:{let mut filter=crate::target::ObjectFilter::default();filter.token=true;filter},negated:true},
        ),
    ] {
        let tokens = lex_line(raw, 0).unwrap();
        let actual = parse_if_result_predicate_lexed_tokens(&tokens);
        assert_eq!(actual, Some(expected));
    }
}

#[test]
fn positive_counter_removal_result_remains_typed_and_positive() {
    let tokens = lex_line("one or more counters were removed this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected a positive typed counter-removal result");
    };
    assert_eq!(surface.action, PriorEffectAction::Removed);
    assert_eq!(surface.actor, PriorEffectResultActor::Passive);
    assert_eq!(surface.quantifier, PriorEffectResultQuantifier::ActionOnly);
}

#[test]
fn typed_prior_result_preserves_chosen_name_comparison() {
    let tokens = lex_line("a card with the chosen name was milled this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected typed prior-effect result");
    };

    assert_eq!(surface.action, PriorEffectAction::Milled);
    assert!(surface.filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == "__chosen_name__"
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
    }));
}

#[test]
fn typed_prior_result_preserves_active_counted_sacrifice_surface() {
    let tokens = lex_line("you sacrifice one or more artifacts this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected typed prior-effect result");
    };

    assert_eq!(surface.action, PriorEffectAction::Sacrificed);
    assert_eq!(surface.actor, PriorEffectResultActor::You);
    assert_eq!(surface.quantifier, PriorEffectResultQuantifier::OneOrMore);
    assert_eq!(
        surface.filter.card_types,
        vec![crate::types::CardType::Artifact]
    );
}

#[test]
fn destination_qualified_return_is_a_typed_prior_result() {
    let tokens = lex_line("that card is returned to its owner's hand this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected a typed return-to-hand result");
    };

    assert_eq!(surface.action, PriorEffectAction::Returned);
    assert_eq!(surface.actor, PriorEffectResultActor::Passive);
    assert_eq!(surface.quantifier, PriorEffectResultQuantifier::One);
    assert_eq!(
        surface.filter.demonstrative_antecedent_surface(),
        Some(ironsmith_core::DemonstrativeAntecedentSurface::Card)
    );
}

#[test]
fn present_zone_state_is_not_a_prior_return_result() {
    let tokens = lex_line("that card is in its owner's hand", 0).unwrap();
    assert!(!matches!(
        parse_if_result_predicate_lexed_tokens(&tokens),
        Some(IfResultPredicate::PriorEffectResult(surface))
            if surface.action == PriorEffectAction::Returned
    ));
}

#[test]
fn typed_prior_result_preserves_independently_qualified_or_arms() {
    let tokens = lex_line(
        "a permanent you controlled or a token was destroyed this way",
        0,
    )
    .unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected typed prior-effect result");
    };

    assert_eq!(surface.action, PriorEffectAction::Destroyed);
    assert_eq!(surface.filter.any_of.len(), 2);
    assert_eq!(
        surface.filter.any_of[0].controller,
        Some(crate::target::PlayerFilter::You)
    );
    assert!(surface.filter.any_of[1].token);
    assert!(surface.filter.has_explicit_union_branch_articles());
}

#[test]
fn typed_prior_result_preserves_counted_shared_color_set_condition() {
    let tokens = lex_line(
        "two nonland cards that share a color were milled this way",
        0,
    )
    .unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("expected typed counted prior-effect result");
    };

    assert_eq!(surface.action, PriorEffectAction::Milled);
    assert_eq!(surface.required_count, Some(2));
    assert_eq!(
        surface.shared_characteristic,
        Some(ObjectCharacteristic::Color)
    );
    assert!(
        surface
            .filter
            .excluded_card_types
            .contains(&crate::types::CardType::Land)
    );
}

#[test]
fn passive_no_matching_results_preserves_filter_and_negation() {
    for (line, negated) in [
        ("no creature cards were revealed this way", true),
        ("a creature card was revealed this way", false),
        ("no blue creature cards were destroyed this way", true),
    ] {
        let tokens = lex_line(line, 0).unwrap();
        let Some(IfResultPredicate::PriorEffectResult(surface)) =
            parse_if_result_predicate_lexed_tokens(&tokens)
        else {
            panic!("missing prior-result predicate: {line}");
        };
        assert_eq!(surface.negated, negated, "{line}: {surface:?}");
        assert_eq!(
            surface.filter.card_types,
            [crate::types::CardType::Creature]
        );
        if line.contains("blue") {
            assert!(surface.filter.colors.is_some(), "{surface:?}");
        }
    }
}

#[test]
fn excess_damage_result_accepts_bare_and_permanent_scopes() {
    for text in [
        "excess damage was dealt this way",
        "excess damage is dealt this way",
        "excess damage was dealt to that permanent this way",
        "excess damage was dealt to that creature this way",
    ] {
        assert_eq!(
            parse_if_result_predicate_lexed_tokens(&lex_line(text, 0).unwrap()),
            Some(IfResultPredicate::ExcessDamageDealt),
            "{text}"
        );
    }
    for text in [
        "damage was dealt this way",
        "excess damage was dealt last turn",
    ] {
        assert_ne!(
            parse_if_result_predicate_lexed_tokens(&lex_line(text, 0).unwrap()),
            Some(IfResultPredicate::ExcessDamageDealt),
            "{text}"
        );
    }
}

#[test]
fn fewer_discarded_cards_preserves_actual_result_action_and_threshold() {
    let tokens = lex_line("fewer than two cards were discarded this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) =
        parse_if_result_predicate_lexed_tokens(&tokens)
    else {
        panic!("typed result")
    };
    assert_eq!(surface.action, PriorEffectAction::Discarded);
    assert_eq!(surface.required_count, Some(2));
    assert!(surface.negated);
    assert!(surface.shared_characteristic.is_none());
}

#[test]
fn complete_put_into_your_hand_results_keep_destination_and_negation() {
    for (text, negated) in [("you put a card into your hand this way", false), ("you didn't put a card into your hand this way", true), ("you did not put a card into your hand this way", true)] {
        let tokens = lex_line(text, 0).unwrap();
        let Some(IfResultPredicate::PriorEffectResult(surface)) = parse_if_result_predicate_lexed_tokens(&tokens) else { panic!("typed result required: {text}"); };
        assert_eq!(surface.action, PriorEffectAction::PutIntoHand);
        assert_eq!(surface.actor, PriorEffectResultActor::You);
        assert_eq!(surface.negated, negated);
    }
    for text in ["you didn't put a card into your hand this way and draw", "you didn't put a card into your graveyard this way", "you didn't put a card into their hand this way"] {
        let tokens = lex_line(text, 0).unwrap();
        assert!(parse_direct_prior_effect_result_surface(&tokens).is_none(), "{text}");
    }
}

#[test]
fn counter_transfer_result_keeps_its_kind_and_only_accepts_a_complete_surface() {
    let tokens = lex_line("one or more +1/+1 counters are moved this way", 0).unwrap();
    let Some(IfResultPredicate::PriorEffectResult(surface)) = parse_if_result_predicate_lexed_tokens(&tokens) else {
        panic!("expected a typed moved-counter result");
    };
    assert_eq!(surface.action, PriorEffectAction::CountersMoved(ironsmith_core::counter::CounterType::PlusOnePlusOne));
    assert_eq!(surface.actor, PriorEffectResultActor::Passive);
    assert_eq!(surface.quantifier, PriorEffectResultQuantifier::ActionOnly);
    for text in ["one or more 2 counters are moved this way", "one or more +1/+1 counters are moved and drawn this way"] {
        assert!(parse_if_result_predicate_lexed_tokens(&lex_line(text, 0).unwrap()).is_none());
    }
}

#[test]
fn demonstrative_result_names_require_a_qualifying_subset_not_the_whole_collection() {
    assert_eq!(parse_if_result_predicate_lexed_tokens(&lex_line(
        "two or more of those cards have the same name", 0).unwrap()),
        Some(IfResultPredicate::AffectedObjectsShare {
            required_count: 2, characteristic: ObjectCharacteristic::Name,
        }));
    for text in ["two or more of those cards have the same name and color", "one of those cards has the same name"] {
        assert!(!matches!(parse_if_result_predicate_lexed_tokens(&lex_line(text, 0).unwrap()),
            Some(IfResultPredicate::AffectedObjectsShare { .. })));
    }
}

#[test]
fn counted_sharing_decomposes_filter_relation_and_authored_action_without_absorbing_words() {
    for (text, action, nonland) in [
        ("two cards that share a color were milled this way", PriorEffectAction::Milled, false),
        ("two nonland cards that share a color were exiled this way", PriorEffectAction::Exiled, true),
    ] {
        let Some(IfResultPredicate::PriorEffectResult(surface)) =
            parse_if_result_predicate_lexed_tokens(&lex_line(text, 0).unwrap()) else { panic!("{text}"); };
        assert_eq!(surface.required_count, Some(2));
        assert_eq!(surface.shared_characteristic, Some(ObjectCharacteristic::Color));
        assert_eq!(surface.action, action);
        assert_eq!(surface.filter.excluded_card_types.contains(&crate::types::CardType::Land), nonland);
    }
    for text in ["two cards that share a color and a name were milled this way", "two cards that share a color were milled this way yesterday"] {
        assert!(!matches!(parse_direct_prior_effect_result_surface(&lex_line(text, 0).unwrap()), Some(_)));
    }
}

#[test]
fn completed_token_creation_requires_typed_original_destination_results() {
    for text in ["you don't create a token this way","you did not create any tokens this way","you created tokens this way","you create any token this way"] {
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        let Some(IfResultPredicate::ResultObjectsMatch{filter,negated})=parse_if_result_predicate_lexed_tokens(&tokens) else {panic!("typed result: {text}")};
        assert!(filter.token);assert_eq!(negated,text.contains("don't")||text.contains("did not"));
        assert!(matches!(parse_if_result_predicate_tokens(&tokens),Some(IfResultPredicate::ResultObjectsMatch{..})));
    }
    for text in ["you don't create two tokens this way","they don't create a token this way","you create a token somewhere else"] {
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        assert!(parse_if_result_predicate_lexed_tokens(&tokens).is_none(),"unowned cardinality/actor/tail: {text}");
    }
}

#[test]
fn created_result_descriptor_keeps_the_complete_ordinary_object_filter() {
    for text in ["you create a Role this way", "you created any Role tokens this way", "you don't create an Aura token this way"] {
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        let Some(IfResultPredicate::ResultObjectsMatch {filter,negated})=parse_if_result_predicate_lexed_tokens(&tokens) else {panic!("{text}")};
        assert!(filter.token);
        assert_eq!(negated,text.contains("don't"));
        assert!(!filter.subtypes.is_empty(), "complete subtype predicate: {text}");
    }
    let tokens=crate::lexer::lex_line("you create two Role tokens this way",0).unwrap();
    assert!(parse_if_result_predicate_lexed_tokens(&tokens).is_none());
}
