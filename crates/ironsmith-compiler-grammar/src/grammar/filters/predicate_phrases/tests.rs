use super::*;
use crate::CounterType;
use crate::effect::{ChoiceCount, ValueComparisonOperator};
use crate::filter::StackObjectKind;
use crate::lexer::lex_line;

const IF_WORD: &str = "if";

fn hand_origin(by_you: bool, outside_zone: bool) -> PredicateAst {
    PredicateAst::TurnHistory(TurnHistoryPredicateAst::CastFromZone(ironsmith_core::value_model::CastOriginCondition {
        zone: Zone::Hand, by_you, your_zone: true, outside_zone, triggering_object: false,
    }))
}

#[test]
fn counter_threshold_accepts_gendered_object_pronouns() {
    for pronoun in ["him", "her"] {
        let text = format!("there are three or more promotion counters on {pronoun}");
        let predicate = parse_predicate(&lex_line(&text, 0).unwrap()).unwrap();
        assert!(matches!(predicate,
            PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
                counter_type: CounterType::Named(name), count: 3, ..
            }) if name.as_str() == "promotion"));
    }
}

#[test]
fn counter_placement_result_count_preserves_kind_recipient_and_threshold() {
    let tokens = lex_line("you put two or more +1/+1 counters on creatures this way", 0).unwrap();
    let predicate = parse_predicate(&tokens).unwrap();
    let PredicateAst::ValueComparison {
        left: Value::PendingPriorEffectMetric(query),
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(2),
    } = predicate else { panic!("{predicate:?}") };
    assert_eq!(query.action, Some(ironsmith_core::PriorEffectAction::CountersPut));
    assert_eq!(query.metric, ironsmith_core::EffectMetric::CountersPut);
    assert_eq!(query.counter_type, Some(CounterType::PlusOnePlusOne));
    assert_eq!(query.filter, Some(ObjectFilter::creature()));
    for text in [
        "you put two or more +1/+1 counters on creatures this way and draw",
        "you put two or more +1/+1 counters on creatures this turn",
        "an opponent put two or more +1/+1 counters on creatures this way",
    ] {
        assert!(advanced::parse_counter_placement_result_count(&lex_line(text, 0).unwrap()).is_none(), "{text}");
    }
}

#[test]
fn graveyard_contractions_match_word_view_without_weakening_token_consumption() {
    for head in ["there's", "there’s", "theres"] {
        let tokens = lex_line(&format!("{head} a Lesson card in your graveyard"), 0).unwrap();
        assert_eq!(LexedClause::new(&tokens).word_refs()[0], "theres");
        let expected = ObjectFilter::default().with_subtype(crate::types::Subtype::Lesson)
            .in_zone(Zone::Graveyard).owned_by(PlayerFilter::You);
        assert_eq!(parse_predicate(&tokens).unwrap(),
            PredicateAst::Player(PlayerPredicateAst::PlayerControls {
                player: PlayerAst::You, filter: expected,
            }));
        for suffix in [" {2}", " +", " with an unknown qualification", " and a missing predicate",
            " or a missing predicate", " in exile"] {
            let invalid = format!("{head} a Lesson card in your graveyard{suffix}");
            assert!(parse_predicate(&lex_line(&invalid, 0).unwrap()).is_err(), "{invalid}");
        }
        let conjoined = format!("{head} an instant card and a sorcery card in your graveyard");
        assert!(matches!(parse_predicate(&lex_line(&conjoined, 0).unwrap()).unwrap(), PredicateAst::And(_, _)));
        assert!(parse_predicate(&lex_line(&format!("{conjoined} {{2}}"), 0).unwrap()).is_err());
    }
}

#[test]
fn contracted_graveyard_existence_keeps_owner_zone_and_subtype() {
    for text in ["there's a Lesson card in your graveyard", "there is a Lesson card in your graveyard"] {
        let tokens = lex_line(text, 0).unwrap();
        let PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) =
            parse_predicate(&tokens).unwrap() else { panic!("{text}") };
        assert_eq!(player, PlayerAst::You);
        assert_eq!(filter.zone, Some(Zone::Graveyard));
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.subtypes, vec![crate::types::Subtype::Lesson]);
        assert!(filter.card_types.is_empty());
    }
    let tokens = lex_line("there's an instant card and a sorcery card in your graveyard", 0).unwrap();
    assert!(matches!(parse_predicate(&tokens).unwrap(), PredicateAst::And(_, _)));
    for text in [
        "there's a Lesson card in your opponent's graveyard",
        "there's a Lesson card in your graveyard with an unknown qualification",
        "there's a Lesson card in your graveyard and a missing predicate",
        "there's a Lesson card in your graveyard {2}",
    ] {
        assert!(parse_predicate(&lex_line(text, 0).unwrap()).is_err(), "{text}");
    }
}

#[test]
fn team_other_subtype_existence_is_a_scoped_count_not_one_players_control() {
    let tokens = lex_line("your team controls another Warrior", 0).unwrap();
    let expected = ObjectFilter::default()
        .with_subtype(crate::types::Subtype::Warrior)
        .in_zone(Zone::Battlefield)
        .controlled_by(PlayerFilter::your_team());
    let mut source = expected.clone();
    source.source = true;
    assert_eq!(parse_predicate(&tokens).unwrap(), PredicateAst::ValueComparison {
        left: Value::Count(expected),
        operator: ValueComparisonOperator::GreaterThan,
        right: Value::Count(source),
    });
    for text in [
        "your team controls another unknownsubtype",
        "your team controls exactly another Warrior",
        "your team controls another Warrior with an unknown qualification",
        "your team controls another Warrior or a missing predicate",
        "your team controls another Warrior and a missing predicate",
        "your team controls another Warrior {2}",
    ] {
        assert!(parse_predicate(&lex_line(text, 0).unwrap()).is_err(), "{text}");
    }
}

fn predicate_tokens_after_if(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    tokens
        .iter()
        .filter(|token| !token_word_is(token, IF_WORD))
        .cloned()
        .collect()
}

fn parse_predicate_for_source(card_name: &str, text: &str) -> Result<PredicateAst, CardTextError> {
    let tokens = lex_line(text, 0)?;
    let context =
        crate::parse_context::ParseContext::for_fragment(card_name, Vec::new(), Vec::new(), text);
    let predicate_tokens = predicate_tokens_after_if(&tokens);
    crate::grammar::filters::parse_condition_predicate_lexed_with_context(
        context.view(),
        &predicate_tokens,
    )
}

#[test]
fn triggering_object_first_tap_predicate_is_per_object_history() -> Result<(), CardTextError> {
    for text in [
        "If it's the first time that creature has become tapped this turn",
        "If it is the first time that permanent has become tapped this turn",
    ] {
        let tokens = lex_line(text, 0)?;
        assert_eq!(
            parse_predicate(&predicate_tokens_after_if(&tokens))?,
            PredicateAst::Triggering(
                TriggeringPredicateAst::TriggeringObjectBecameTappedFirstTimeThisTurn
            ),
            "{text}"
        );
    }

    let near_miss = lex_line(
        "If it's the first time that creature has attacked this turn",
        0,
    )?;
    assert!(!matches!(
        parse_predicate(&predicate_tokens_after_if(&near_miss)),
        Ok(PredicateAst::Triggering(
            TriggeringPredicateAst::TriggeringObjectBecameTappedFirstTimeThisTurn
        ))
    ));
    Ok(())
}

#[test]
fn triggering_object_first_counter_predicate_is_per_object_history() -> Result<(), CardTextError> {
    for text in [
        "If it's the first time counters have been put on that creature this turn",
        "If it is the first time counters have been put on that permanent this turn",
    ] {
        let tokens = lex_line(text, 0)?;
        assert_eq!(
            parse_predicate(&predicate_tokens_after_if(&tokens))?,
            PredicateAst::Triggering(
                TriggeringPredicateAst::TriggeringObjectHadCountersPutFirstTimeThisTurn
            ),
            "{text}"
        );
    }

    let near_miss = lex_line(
        "If it's the first time counters have been removed from that creature this turn",
        0,
    )?;
    assert!(!matches!(
        parse_predicate(&predicate_tokens_after_if(&near_miss)),
        Ok(PredicateAst::Triggering(
            TriggeringPredicateAst::TriggeringObjectHadCountersPutFirstTimeThisTurn
        ))
    ));
    Ok(())
}

#[test]
fn sole_creature_card_in_your_graveyard_is_an_exact_count() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If this card is the only creature card in your graveyard",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left: Value::Count(filter),
        operator: ValueComparisonOperator::Equal,
        right: Value::Fixed(1),
    } = parsed
    else {
        panic!("expected an exact creature-card count, got {parsed:#?}");
    };
    assert_eq!(filter.zone, Some(Zone::Graveyard));
    assert_eq!(filter.owner, Some(PlayerFilter::You));
    assert_eq!(filter.card_types, vec![CardType::Creature]);
    assert!(filter.has_explicit_card_noun());

    let near_miss = lex_line("If this card is a creature card in your graveyard", 0)?;
    assert!(matches!(
        parse_predicate(&predicate_tokens_after_if(&near_miss))?,
        PredicateAst::Source(SourcePredicateAst::SourceMatches(_))
    ));
    Ok(())
}

#[test]
fn triggering_spell_ordinal_union_preserves_comma_separated_categories() -> Result<(), CardTextError>
{
    let tokens = lex_line(
        "If it's the first instant spell, the first sorcery spell, or the first Otter spell other than Alania you've cast this turn",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let debug = format!("{parsed:#?}");

    assert_eq!(debug.matches("ValueComparison").count(), 3, "{debug}");
    assert_eq!(
        debug.matches("before_triggering_spell: true").count(),
        3,
        "{debug}"
    );
    assert!(debug.contains("Instant"), "{debug}");
    assert!(debug.contains("Sorcery"), "{debug}");
    assert!(debug.contains("Otter"), "{debug}");
    assert!(debug.contains("exclude_source: true"), "{debug}");
    Ok(())
}

#[test]
fn triggering_spell_ordinal_union_does_not_split_one_type_disjunction() -> Result<(), CardTextError>
{
    let tokens = lex_line(
        "If it's the first instant or sorcery spell you've cast this turn",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let debug = format!("{parsed:#?}");

    assert!(
        matches!(parsed, PredicateAst::ValueComparison { .. }),
        "one ordinal category must remain one predicate: {debug}"
    );
    assert_eq!(debug.matches("ValueComparison").count(), 1, "{debug}");
    assert!(debug.contains("Instant"), "{debug}");
    assert!(debug.contains("Sorcery"), "{debug}");
    Ok(())
}

#[test]
fn parse_past_control_predicate_preserves_lki_mode_and_authored_noun() -> Result<(), CardTextError>
{
    let tokens = lex_line("If you controlled that permanent", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);
    let parsed = parse_predicate(&predicate_tokens)?;

    let PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches {
        player,
        tag,
        filter,
        mode,
    }) = parsed
    else {
        panic!("expected a tagged-object player predicate");
    };
    assert_eq!(player, PlayerAst::You);
    assert_eq!(tag.as_str(), crate::tag::CompilerReferenceTag::It.as_str());
    assert_eq!(mode, ironsmith_core::TaggedObjectMatchMode::LastKnown);
    assert_eq!(
        filter.demonstrative_antecedent_surface(),
        Some(ironsmith_core::DemonstrativeAntecedentSurface::Permanent)
    );
    Ok(())
}

#[test]
fn parse_predicate_paid_cost_labels_use_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If this spells surge cost was paid",
            PredicateAst::ThisSpellPaidLabel("Surge".into()),
        ),
        (
            "If this creature's spectacle cost was paid",
            PredicateAst::ThisSpellPaidLabel("Spectacle".into()),
        ),
        (
            "If {U} cost was paid",
            PredicateAst::ThisSpellPaidLabel("{U}".into()),
        ),
        (
            "If {2}{G} cost wasn't paid",
            PredicateAst::Not(Box::new(PredicateAst::ThisSpellPaidLabel("{2}{G}".into()))),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_opponent_would_begin_extra_turn() -> Result<(), CardTextError> {
    let tokens = lex_line("If an opponent would begin an extra turn", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerWouldBeginExtraTurn {
            player: PlayerAst::Opponent,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_x_value_comparison_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, operator, amount) in [
        ("If X is 3", ValueComparisonOperator::Equal, 3),
        (
            "If X is less than or equal to two",
            ValueComparisonOperator::LessThanOrEqual,
            2,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::ValueComparison {
                left: Value::X,
                operator,
                right: Value::Fixed(amount),
            },
            "{text}"
        );
    }

    let tokens = lex_line(
        "If X is greater than or equal to the number of cards in your library",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left: Value::X,
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Count(filter),
    } = parsed
    else {
        panic!("expected X-to-library-count comparison, got {parsed:?}");
    };
    assert_eq!(filter.zone, Some(Zone::Library));
    assert_eq!(filter.owner, Some(PlayerFilter::You));
    Ok(())
}

#[test]
fn parse_predicate_vote_results_use_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If death gets more votes",
            PredicateAst::VoteOptionGetsMoreVotes {
                option: "death".to_string(),
            },
        ),
        (
            "If torture gets more votes or the vote is tied",
            PredicateAst::VoteOptionGetsMoreVotesOrTied {
                option: "torture".to_string(),
            },
        ),
        (
            "If no creatures got votes",
            PredicateAst::NoVoteObjectsMatched {
                filter: ObjectFilter::creature(),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_secret_choices_match_uses_capture_parser() -> Result<(), CardTextError> {
    for text in ["If they match", "If those choices match"] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, PredicateAst::SecretChoicesMatch, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_source_identity_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If this enchantment isn't a creature", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::Not(Box::new(PredicateAst::Source(
            SourcePredicateAst::SourceMatches(ObjectFilter::creature())
        )))
    );

    let tokens = lex_line("If this source is not an artifact", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::Not(Box::new(PredicateAst::Source(
            SourcePredicateAst::SourceMatches(ObjectFilter::artifact())
        )))
    );

    let tokens = lex_line("If this permanent is red", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    match parsed {
        PredicateAst::Source(SourcePredicateAst::SourceMatches(filter)) => {
            assert!(filter.colors.is_some(), "{filter:?}");
        }
        other => panic!("expected source identity predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_source_attachment_count_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If this creature is enchanted by two or more Auras", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    match parsed {
        PredicateAst::Source(SourcePredicateAst::SourceHasAttachmentsMatching {
            filter,
            comparison,
            display,
        }) => {
            assert_eq!(
                comparison,
                crate::effect::Comparison::GreaterThanOrEqual(2),
                "{display}"
            );
            assert!(filter.subtypes.contains(&Subtype::Aura), "{filter:?}");
            assert_eq!(display, "this creature is enchanted by two or more auras");
        }
        other => panic!("expected source attachment predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_player_object_keywords_use_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If creatures you control have flying", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    match parsed {
        PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) => {
            assert_eq!(player, PlayerAst::You);
            assert_eq!(filter.controller, Some(PlayerFilter::You));
            assert!(
                filter.card_types.contains(&CardType::Creature),
                "{filter:?}"
            );
            assert!(
                filter
                    .static_abilities
                    .contains(&crate::static_abilities::StaticAbilityId::Flying),
                "{filter:?}"
            );
        }
        other => panic!("expected player-controls keyword predicate, got {other:?}"),
    }

    let tokens = lex_line("If nonland cards in your graveyard have escape", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    match parsed {
        PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) => {
            assert_eq!(player, PlayerAst::You);
            assert_eq!(filter.zone, Some(Zone::Graveyard));
            assert_eq!(filter.owner, Some(PlayerFilter::You));
            assert_eq!(
                filter.alternative_cast,
                Some(crate::filter::AlternativeCastKind::Escape),
                "{filter:?}"
            );
        }
        other => panic!("expected graveyard keyword predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_you_control_that_creature_keeps_tagged_reference() -> Result<(), CardTextError> {
    let tokens = lex_line("If you control that creature", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    match parsed {
        PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) => {
            assert_eq!(player, PlayerAst::You);
            assert_eq!(filter.controller, Some(PlayerFilter::You));
            assert!(
                filter.card_types.contains(&CardType::Creature),
                "{filter:?}"
            );
            assert!(
                filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                        && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                }),
                "{filter:?}"
            );
        }
        other => panic!("expected player-controls tagged predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_opponent_controls_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_filter) in [
        (
            "If opponent controls artifact",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                controller: Some(PlayerFilter::Opponent),
                card_types: vec![CardType::Artifact],
                ..Default::default()
            }),
        ),
        (
            "If an opponent controls another creature",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                controller: Some(PlayerFilter::Opponent),
                card_types: vec![CardType::Creature],
                other: true,
                ..Default::default()
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::Player(PlayerPredicateAst::PlayerControls {
                player: PlayerAst::Opponent,
                filter: expected_filter,
            }),
            "{text}"
        );
    }

    let tokens = lex_line("If an opponent controls more creatures than you", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(
            parsed,
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsMoreThanYou { .. })
        ),
        "{parsed:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_opponent_controls_tagged_object_uses_capture_parser() -> Result<(), CardTextError>
{
    for (text, filter) in [
        (
            "If an opponent controls it",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                controller: Some(PlayerFilter::Opponent),
                ..Default::default()
            }),
        ),
        (
            "If opponent controls that creature",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                controller: Some(PlayerFilter::Opponent),
                card_types: vec![CardType::Creature],
                ..Default::default()
            }),
        ),
        (
            "If an opponent controls that permanent",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                controller: Some(PlayerFilter::Opponent),
                ..Default::default()
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, PredicateAst::ItMatches(filter), "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_demonstrative_permanent_card_strips_article() -> Result<(), CardTextError> {
    let tokens = lex_line("If it's a permanent card", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    assert_eq!(
        parsed,
        PredicateAst::ItMatches(ObjectFilter::permanent_card())
    );
    Ok(())
}

#[test]
fn parse_predicate_demonstrative_permanent_spell_keeps_stack_domain() -> Result<(), CardTextError> {
    let tokens = lex_line("If it's a permanent spell", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ItMatches(filter) = parsed else {
        panic!("expected a typed demonstrative match predicate");
    };

    assert_eq!(filter.zone, Some(Zone::Stack));
    assert_eq!(filter.stack_kind, Some(StackObjectKind::Spell));
    assert_eq!(
        filter.card_types,
        crate::grammar::permission_facts::subject_filters::permanent_spell_filter().card_types
    );
    Ok(())
}

#[test]
fn parse_predicate_preserves_last_known_copula_and_negation() -> Result<(), CardTextError> {
    let creature = ObjectFilter::creature();
    let horror = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        zone: Some(Zone::Battlefield),
        ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default().with_subtype(Subtype::Horror))
    });
    let demon = ObjectFilter::default().with_subtype(Subtype::Demon);

    for (text, expected) in [
        (
            "If it was a creature",
            PredicateAst::ItMatchedLastKnown(creature),
        ),
        (
            "If that creature was a Horror",
            PredicateAst::ItMatchedLastKnown(horror),
        ),
        (
            "If it wasn't a Demon",
            PredicateAst::Not(Box::new(PredicateAst::ItMatchedLastKnown(demon))),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(parsed, expected, "{text}");
    }

    let tokens = lex_line("If its power was 3 or greater", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ItMatchedLastKnown(filter) = parsed else {
        panic!("expected last-known power predicate, got {parsed:?}");
    };
    assert_eq!(
        filter.power,
        Some(ironsmith_core::FilterComparison::GreaterThanOrEqual(3))
    );
    Ok(())
}

#[test]
fn parse_predicate_demonstrative_negated_land_card_keeps_it_reference() -> Result<(), CardTextError>
{
    for text in ["If it isn't a land card", "If it is not a land card"] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        let PredicateAst::Not(inner) = parsed else { panic!("missing negation: {text}") };
        let PredicateAst::ItMatches(filter) = *inner else { panic!("missing referenced-card predicate: {text}") };
        assert_eq!(filter.card_types, [CardType::Land], "{text}");
        assert!(filter.use_face_up_characteristics, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_negated_copula_scopes_over_coordinated_descriptor() -> Result<(), CardTextError>
{
    let expected = PredicateAst::Not(Box::new(PredicateAst::Or(
        Box::new(PredicateAst::ItMatches(ObjectFilter::creature())),
        Box::new(PredicateAst::ItMatches(
            ObjectFilter::default().with_subtype(Subtype::Vehicle),
        )),
    )));

    for text in [
        "If it isn't a creature or Vehicle",
        "If it is not a creature or Vehicle",
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_turn_timing_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        ("If it's your turn", PredicateAst::YourTurn),
        ("If your turn", PredicateAst::YourTurn),
        (
            "If it's not your turn",
            PredicateAst::Not(Box::new(PredicateAst::YourTurn)),
        ),
        (
            "If not your turn",
            PredicateAst::Not(Box::new(PredicateAst::YourTurn)),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_world_state_timing_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you or player you're attacking has initiative",
            PredicateAst::Or(
                Box::new(PredicateAst::Player(
                    PlayerPredicateAst::PlayerHasInitiative {
                        player: PlayerAst::You,
                    },
                )),
                Box::new(PredicateAst::Player(
                    PlayerPredicateAst::PlayerHasInitiative {
                        player: PlayerAst::Defending,
                    },
                )),
            ),
        ),
        (
            "If you or a player you're attacking has the initiative",
            PredicateAst::Or(
                Box::new(PredicateAst::Player(
                    PlayerPredicateAst::PlayerHasInitiative {
                        player: PlayerAst::You,
                    },
                )),
                Box::new(PredicateAst::Player(
                    PlayerPredicateAst::PlayerHasInitiative {
                        player: PlayerAst::Defending,
                    },
                )),
            ),
        ),
        ("If it's night", PredicateAst::ItIsNight),
        ("If it is night", PredicateAst::ItIsNight),
        ("If it night", PredicateAst::ItIsNight),
        (
            "If it's the first combat phase of the turn",
            PredicateAst::FirstCombatPhaseOfTurn,
        ),
        (
            "If it first combat phase of turn",
            PredicateAst::FirstCombatPhaseOfTurn,
        ),
        (
            "If you cast this spell during your main phase",
            PredicateAst::ThisSpellPaidLabel("CastDuringYourMainPhase".into()),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_object_on_battlefield_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If an artifact is on the battlefield",
        "If creatures are on battlefield",
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        match parsed {
            PredicateAst::ValueComparison {
                left,
                operator,
                right,
            } => {
                assert_eq!(operator, ValueComparisonOperator::GreaterThan, "{text}");
                assert_eq!(right, Value::Fixed(0), "{text}");
                match left {
                    Value::Count(filter) => {
                        assert_eq!(filter.zone, Some(Zone::Battlefield), "{text}")
                    }
                    other => panic!("expected count for {text}, got {other:?}"),
                }
            }
            other => panic!("expected battlefield count predicate for {text}, got {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_counted_battlefield_objects_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If there are three or more artifacts on the battlefield",
        "If there are two or more other creatures on battlefield",
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        match parsed {
            PredicateAst::ValueComparison {
                left,
                operator,
                right,
            } => {
                assert_eq!(
                    operator,
                    ValueComparisonOperator::GreaterThanOrEqual,
                    "{text}"
                );
                match right {
                    Value::Fixed(value) => assert!(value >= 2, "{text}"),
                    other => panic!("expected fixed count for {text}, got {other:?}"),
                }
                match left {
                    Value::Count(filter) => {
                        assert_eq!(filter.zone, Some(Zone::Battlefield), "{text}")
                    }
                    other => panic!("expected count for {text}, got {other:?}"),
                }
            }
            other => panic!("expected battlefield count predicate for {text}, got {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_empty_battlefield_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If no creatures are on the battlefield",
        "If no creature is on battlefield",
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::ValueComparison {
                left: Value::Count(ObjectFilter::creature().in_zone(Zone::Battlefield)),
                operator: ValueComparisonOperator::Equal,
                right: Value::Fixed(0),
            },
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_conjoined_control_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If you control an artifact and a creature", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    let PredicateAst::And(left, right) = parsed else {
        panic!("expected conjoined control predicate");
    };
    assert_eq!(
        *left,
        PredicateAst::Player(PlayerPredicateAst::PlayerControls {
            player: PlayerAst::You,
            filter: ObjectFilter::artifact().controlled_by(PlayerFilter::You),
        })
    );
    assert_eq!(
        *right,
        PredicateAst::Player(PlayerPredicateAst::PlayerControls {
            player: PlayerAst::You,
            filter: ObjectFilter::creature().controlled_by(PlayerFilter::You),
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_time_lord_control_uses_distinct_compound_subtype() -> Result<(), CardTextError> {
    let tokens = lex_line("If you control a Time Lord", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerControls {
            player: PlayerAst::You,
            filter: ObjectFilter::default()
                .with_subtype(Subtype::TimeLord)
                .controlled_by(PlayerFilter::You),
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_control_or_graveyard_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If you control a creature or there is a creature card in your graveyard",
        "If you control an artifact or artifact card in your graveyard",
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        let PredicateAst::Player(PlayerPredicateAst::PlayerControlsOrHasCardInGraveyard {
            player,
            control_filter,
            graveyard_filter,
        }) = parsed
        else {
            panic!("expected control-or-graveyard predicate for {text}");
        };
        assert_eq!(player, PlayerAst::You, "{text}");
        assert_eq!(control_filter.controller, Some(PlayerFilter::You), "{text}");
        assert_eq!(graveyard_filter.zone, Some(Zone::Graveyard), "{text}");
        assert_eq!(graveyard_filter.owner, Some(PlayerFilter::You), "{text}");
    }
    Ok(())
}

#[test]
fn control_or_returned_to_hand_keeps_independent_tagged_result() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you control a Squirrel or returned a Squirrel card to your hand this way",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::Or(left, right) = parsed else {
        panic!("expected independent control/result alternatives: {parsed:#?}");
    };
    let PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) = left.as_ref()
    else {
        panic!("left side should remain a control condition: {left:#?}");
    };
    assert_eq!(*player, PlayerAst::You);
    assert_eq!(filter.subtypes, [Subtype::Squirrel]);
    assert_eq!(filter.controller, Some(PlayerFilter::You));

    let PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches {
        player,
        tag,
        filter,
        mode,
    }) = right.as_ref()
    else {
        panic!("right side should observe the returned result: {right:#?}");
    };
    assert_eq!(*player, PlayerAst::You);
    assert_eq!(tag.as_str(), crate::tag::CompilerReferenceTag::It.as_str());
    assert_eq!(filter.subtypes, [Subtype::Squirrel]);
    assert_eq!(filter.zone, Some(Zone::Hand));
    assert_eq!(
        filter.prior_effect_action_surface(),
        Some(ironsmith_core::PriorEffectAction::Returned)
    );
    assert_eq!(
        *mode,
        ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown
    );

    let near_miss = lex_line(
        "If you control a Squirrel or returned a Squirrel card to the battlefield this way",
        0,
    )?;
    assert_ne!(
        parse_predicate(&predicate_tokens_after_if(&near_miss)).ok(),
        Some(PredicateAst::Or(left, right)),
        "a different destination must not acquire the return-to-hand result gate"
    );
    Ok(())
}

#[test]
fn parse_predicate_repeated_or_if_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If you have the initiative or if you're monarch", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    assert_eq!(
        parsed,
        PredicateAst::Or(
            Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerHasInitiative {
                    player: PlayerAst::You,
                }
            )),
            Box::new(PredicateAst::Player(PlayerPredicateAst::PlayerIsMonarch {
                player: PlayerAst::You,
            })),
        )
    );
    Ok(())
}

#[test]
fn parse_predicate_repeated_or_if_supports_value_reference_comparison() -> Result<(), CardTextError>
{
    let tokens = lex_line(
        "If that creature's power is 2 or less or if you control another Lizard",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::Or(left, right) = parsed else {
        panic!("expected or predicate");
    };
    assert!(matches!(
        *left,
        PredicateAst::ValueComparison {
            left: Value::PowerOf(_),
            operator: ValueComparisonOperator::LessThanOrEqual,
            right: Value::Fixed(2),
        }
    ));
    let PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) = *right else {
        panic!("expected player-controls predicate");
    };
    assert_eq!(player, PlayerAst::You);
    assert!(filter.subtypes.contains(&Subtype::Lizard), "{filter:?}");
    Ok(())
}

#[test]
fn parse_predicate_supports_most_common_color_constraint_clause() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If it shares a color with the most common color among all permanents or a color tied for most common",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::ItMatches(filter) = parsed else {
        panic!("expected it-matches predicate");
    };
    assert!(
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::SharesMostCommonPermanentColor
        }),
        "expected most-common-color relation, got {filter:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_preserves_shared_creature_type_with_source() -> Result<(), CardTextError> {
    let tokens = lex_line("If it shares a creature type with this creature", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let mut expected = ObjectFilter::creature();
    expected.shares_creature_type_with_source = true;
    assert_eq!(parsed, PredicateAst::ItMatches(expected));
    Ok(())
}

#[test]
fn parse_predicate_source_counter_or_cards_in_hand_uses_capture_parser() -> Result<(), CardTextError>
{
    let tokens = lex_line(
        "If there are twenty or more counters on it or you have twenty or more cards in hand",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    assert_eq!(
        parsed,
        PredicateAst::Or(
            Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceHasCountersAtLeast(20)
            )),
            Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerCardsInHandOrMore {
                    player: PlayerAst::You,
                    count: 20,
                }
            )),
        )
    );
    Ok(())
}

#[test]
fn parse_predicate_player_statuses_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you're monarch",
            PredicateAst::Player(PlayerPredicateAst::PlayerIsMonarch {
                player: PlayerAst::You,
            }),
        ),
        (
            "If you have the initiative",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasInitiative {
                player: PlayerAst::You,
            }),
        ),
        (
            "If you have maximum speed",
            PredicateAst::ValueComparison {
                left: Value::Speed(PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(4),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_controlled_creatures_total_power_uses_shared_capture_parser()
-> Result<(), CardTextError> {
    let tokens = lex_line("If creatures you control have total power 8 or greater", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::ValueComparison {
            left: Value::TotalPower(ObjectFilter::creature().you_control()),
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(8),
        }
    );
    Ok(())
}

#[test]
fn parse_predicate_control_conditions_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you control three or more artifacts",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasAtLeast {
                player: PlayerAst::You,
                filter: ObjectFilter::artifact().controlled_by(PlayerFilter::You),
                count: 3,
            }),
        ),
        (
            "If you control three or more creatures with different powers",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasAtLeast {
                player: PlayerAst::You,
                filter: ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    distinct_powers: true,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::creature().controlled_by(PlayerFilter::You))
                }),
                count: 3,
            }),
        ),
        (
            "If that player controls exactly two lands",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsExactly {
                player: PlayerAst::That,
                filter: ObjectFilter::land(),
                count: 2,
            }),
        ),
        (
            "If you control exactly one creature",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsExactly {
                player: PlayerAst::You,
                filter: ObjectFilter::creature().controlled_by(PlayerFilter::You),
                count: 1,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_each_global_greatest_power_compares_the_complete_set()
-> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you control each creature on the battlefield with the greatest power",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::ValueComparison {
        left: Value::Count(controlled),
        operator: ValueComparisonOperator::Equal,
        right: Value::Count(global),
    } = parsed
    else {
        panic!("expected greatest-power set comparison, got {parsed:?}");
    };
    assert_eq!(controlled.controller, Some(PlayerFilter::You));
    assert_eq!(global.controller, None);
    assert_eq!(controlled.card_types, vec![CardType::Creature]);
    assert_eq!(global.card_types, vec![CardType::Creature]);
    assert_eq!(controlled.zone, Some(Zone::Battlefield));
    assert_eq!(global.zone, Some(Zone::Battlefield));
    assert!(matches!(
        &controlled.power,
        Some(crate::filter::Comparison::EqualExpr(value))
            if matches!(value.as_ref(), Value::GreatestPower(filter)
                if filter.controller.is_none()
                    && filter.card_types == vec![CardType::Creature]
                    && filter.zone == Some(Zone::Battlefield))
    ));
    assert_eq!(controlled.power, global.power);
    Ok(())
}

#[test]
fn parse_predicate_control_of_a_global_greatest_power_creature_preserves_both_scopes()
-> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you control a creature with the greatest power among creatures on the battlefield",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::Player(PlayerPredicateAst::PlayerControls {
        player: PlayerAst::You,
        filter: controlled,
    }) = parsed
    else {
        panic!("expected a typed greatest-power control predicate, got {parsed:?}");
    };
    assert_eq!(controlled.controller, Some(PlayerFilter::You));
    assert_eq!(controlled.card_types, vec![CardType::Creature]);
    assert_eq!(controlled.zone, Some(Zone::Battlefield));
    assert!(matches!(
        &controlled.power,
        Some(crate::filter::Comparison::EqualExpr(value))
            if matches!(value.as_ref(), Value::GreatestPower(domain)
                if domain.controller.is_none()
                    && domain.card_types == vec![CardType::Creature]
                    && domain.zone == Some(Zone::Battlefield))
    ));
    Ok(())
}

#[test]
fn parse_predicate_source_attack_control_gate_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If this creature didn't attack or come under your control this turn",
        "If this creature didn't attack or came under your control this turn",
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::And(
                Box::new(PredicateAst::Not(Box::new(PredicateAst::Source(
                    SourcePredicateAst::SourceAttackedThisTurn
                ),))),
                Box::new(PredicateAst::Not(Box::new(PredicateAst::Source(
                    SourcePredicateAst::SourceCameUnderYourControlThisTurn
                ),))),
            ),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_source_states_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If this tapped",
            PredicateAst::Source(SourcePredicateAst::SourceIsTapped),
        ),
        (
            "If this creature is untapped",
            PredicateAst::Not(Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceIsTapped,
            ))),
        ),
        (
            "If this creature is enchanted",
            PredicateAst::Source(SourcePredicateAst::SourceIsEnchanted),
        ),
        (
            "If this creature isn't equipped",
            PredicateAst::Not(Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceIsEquipped,
            ))),
        ),
        (
            "If this permanent is saddled",
            PredicateAst::Source(SourcePredicateAst::SourceIsSaddled),
        ),
        (
            "If it isn't saddled",
            PredicateAst::Not(Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceIsSaddled,
            ))),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_negative_control_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you control no artifacts",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
                player: PlayerAst::You,
                filter: ObjectFilter::artifact().controlled_by(PlayerFilter::You),
            }),
        ),
        (
            "If an opponent controls no creatures",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
                player: PlayerAst::Opponent,
                filter: ObjectFilter::creature().controlled_by(PlayerFilter::Opponent),
            }),
        ),
        (
            "If a player controls no creatures",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
                player: PlayerAst::Any,
                filter: ObjectFilter::creature().controlled_by(PlayerFilter::Any),
            }),
        ),
        (
            "If you do not control another creature",
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
                player: PlayerAst::You,
                filter: ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    other: true,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::creature().controlled_by(PlayerFilter::You))
                }),
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_neither_control_keeps_tagged_relation() -> Result<(), CardTextError> {
    let tokens = lex_line("If you control neither creature", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    let mut expected_filter = ObjectFilter::creature().controlled_by(PlayerFilter::You);
    expected_filter = expected_filter.match_tagged(
        crate::tag::CompilerReferenceTag::It.bind(),
        TaggedOpbjectRelation::IsTaggedObject,
    );
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
            player: PlayerAst::You,
            filter: expected_filter,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_player_achievements_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you have city's blessing",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasCitysBlessing {
                player: PlayerAst::You,
            }),
        ),
        (
            "If you've completed a dungeon",
            PredicateAst::Player(PlayerPredicateAst::PlayerCompletedDungeon {
                player: PlayerAst::You,
                dungeon_name: None,
            }),
        ),
        (
            "If you have completed Lost Mine of Phandelver",
            PredicateAst::Player(PlayerPredicateAst::PlayerCompletedDungeon {
                player: PlayerAst::You,
                dungeon_name: Some("Lost Mine of Phandelver".to_string()),
            }),
        ),
        (
            "If you haven't completed Lost Mine of Phandelver",
            PredicateAst::Not(Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerCompletedDungeon {
                    player: PlayerAst::You,
                    dungeon_name: Some("Lost Mine of Phandelver".to_string()),
                },
            ))),
        ),
        ("If you have a full party", PredicateAst::YouHaveFullParty),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_inherits_it_for_bare_or_descriptor_tail() -> Result<(), CardTextError> {
    let tokens = lex_line("If it's a creature or planeswalker card", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    match parsed {
        PredicateAst::Or(left, right) => {
            assert!(
                matches!(*left, PredicateAst::ItMatches(ref filter) if filter.card_types == vec![CardType::Creature]),
                "expected creature left predicate, got {left:?}"
            );
            assert!(
                matches!(*right, PredicateAst::ItMatches(ref filter) if filter.card_types == vec![CardType::Planeswalker]),
                "expected planeswalker right predicate, got {right:?}"
            );
        }
        other => panic!("expected inherited-reference or predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_keeps_mana_value_constraint_on_only_its_or_branch() -> Result<(), CardTextError>
{
    let tokens = lex_line(
        "If it's a land card or a creature card with mana value less than or equal to the number of loyalty counters on this planeswalker",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    let PredicateAst::Or(left, right) = parsed else {
        panic!("expected independent disjunctive filters, got {parsed:?}");
    };
    assert!(
        matches!(left.as_ref(), PredicateAst::ItMatches(filter)
            if filter.card_types == vec![CardType::Land]
                && filter.mana_value.is_none()),
        "expected unconstrained land branch, got {left:?}"
    );
    assert!(
        matches!(right.as_ref(), PredicateAst::ItMatches(filter)
            if filter.card_types == vec![CardType::Creature]
                && filter.mana_value.is_some()),
        "expected mana-value-constrained creature branch, got {right:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_keeps_comma_type_list_disjunctive() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If it's an artifact, creature, enchantment, or land card",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    match parsed {
        PredicateAst::Or(left, right) => {
            assert!(
                matches!(left.as_ref(), PredicateAst::ItMatches(filter)
                        if filter.card_types == vec![
                            CardType::Artifact,
                            CardType::Creature,
                            CardType::Enchantment,
                        ] && filter.all_card_types.is_empty()),
                "expected disjunctive permanent-type list on left, got {left:?}"
            );
            assert!(
                matches!(right.as_ref(), PredicateAst::ItMatches(filter)
                        if filter.card_types == vec![CardType::Land]
                            && filter.all_card_types.is_empty()),
                "expected land-card filter on right, got {right:?}"
            );
        }
        other => panic!("expected inherited-reference type-list predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_if_you_dont_put_card_into_your_hand() -> Result<(), CardTextError> {
    let tokens = lex_line("If you don't put the card into your hand", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::Not(Box::new(PredicateAst::Player(
            PlayerPredicateAst::PlayerTaggedObjectMatches {
                player: PlayerAst::You,
                tag: crate::tag::CompilerReferenceTag::It.bind(),
                filter: ObjectFilter::default().in_zone(Zone::Hand),
                mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
            }
        )))
    );
    Ok(())
}

#[test]
fn parse_predicate_negative_put_tagged_object_uses_shared_capture_parser()
-> Result<(), CardTextError> {
    for (text, zone) in [
        ("If you did not put card into your hand", Zone::Hand),
        (
            "If you didn't put that card onto the battlefield",
            Zone::Battlefield,
        ),
        ("If you don't put it onto battlefield", Zone::Battlefield),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::Not(Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerTaggedObjectMatches {
                    player: PlayerAst::You,
                    tag: crate::tag::CompilerReferenceTag::It.bind(),
                    filter: ObjectFilter::default().in_zone(zone),
                    mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
                }
            ))),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_combat_damage_this_turn_uses_shared_capture_parser() -> Result<(), CardTextError>
{
    for (text, expected) in [
        (
            "if it dealt combat damage to a player this turn",
            PredicateAst::Source(SourcePredicateAst::SourceDealtCombatDamageToPlayerThisTurn),
        ),
        (
            "if a player was dealt combat damage by a Zombie this turn",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn {
                    player: PlayerAst::Any,
                    subtype: parse_subtype_word("zombie").expect("known subtype"),
                },
            ),
        ),
        (
            "if an opponent was dealt combat damage by a Dragon this turn",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn {
                    player: PlayerAst::Opponent,
                    subtype: parse_subtype_word("dragon").expect("known subtype"),
                },
            ),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_if_you_dont_put_it_into_your_hand() -> Result<(), CardTextError> {
    let tokens = lex_line("If you don't put it into your hand", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::Not(Box::new(PredicateAst::Player(
            PlayerPredicateAst::PlayerTaggedObjectMatches {
                player: PlayerAst::You,
                tag: crate::tag::CompilerReferenceTag::It.bind(),
                filter: ObjectFilter::default().in_zone(Zone::Hand),
                mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
            }
        )))
    );
    Ok(())
}

#[test]
fn parse_predicate_passive_battlefield_this_way_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, filter_text) in [
        (
            "If an Equipment is put onto the battlefield this way",
            "an Equipment",
        ),
        ("If an Aura is put onto the battlefield this way", "an Aura"),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;
        let filter_tokens = lex_line(filter_text, 0)?;
        let mut filter = parse_object_filter(&filter_tokens, false)?;
        filter.zone = Some(Zone::Battlefield);

        assert_eq!(
            parsed,
            PredicateAst::TaggedMatches(crate::tag::CompilerReferenceTag::It.bind(), filter),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_chosen_name_milled_this_way_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If a card with the chosen name was milled this way", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let mut filter = ObjectFilter::default();
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: crate::tag::CompilerReferenceTag::ChosenName.bind().into(),
        relation: TaggedOpbjectRelation::SameNameAsTagged,
    });
    assert_eq!(
        parsed,
        PredicateAst::TaggedMatches(crate::tag::CompilerReferenceTag::It.bind(), filter)
    );
    Ok(())
}

#[test]
fn parse_predicate_passive_sacrifice_keeps_event_reference() -> Result<(), CardTextError> {
    let tokens = lex_line("If a Saproling was sacrificed this way", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::TaggedMatches(tag, filter) = parsed else {
        panic!("expected tagged sacrifice predicate");
    };
    assert_eq!(
        tag,
        crate::tag::CompilerReferenceTag::ThisWaySacrificed.bind()
    );
    assert_eq!(filter.subtypes, vec![Subtype::Saproling]);
    Ok(())
}

#[test]
fn parse_predicate_supports_you_put_filtered_object_onto_battlefield_this_way()
-> Result<(), CardTextError> {
    let tokens = lex_line("If you put an artifact onto the battlefield this way", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let filter_tokens = lex_line("an artifact", 0)?;
    let mut filter = parse_object_filter(&filter_tokens, false)?;
    filter.zone = Some(Zone::Battlefield);
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches {
            player: PlayerAst::You,
            tag: crate::tag::CompilerReferenceTag::It.bind(),
            filter,
            mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_supports_that_player_discards_filtered_card_this_way()
-> Result<(), CardTextError> {
    let tokens = lex_line("If that player discards an artifact card this way", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    let artifact_filter_tokens = lex_line("an artifact card", 0)?;
    let mut artifact_filter = parse_object_filter(&artifact_filter_tokens, false)?;
    artifact_filter.zone = None;

    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches {
            player: PlayerAst::That,
            tag: crate::tag::CompilerReferenceTag::It.bind(),
            filter: artifact_filter,
            mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_supports_you_would_draw_card() -> Result<(), CardTextError> {
    let tokens = lex_line("If you would draw a card", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerWouldDrawCard {
            player: PlayerAst::You
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_player_would_actions_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you would draw a card",
            PredicateAst::Player(PlayerPredicateAst::PlayerWouldDrawCard {
                player: PlayerAst::You,
            }),
        ),
        (
            "If an opponent would draw card",
            PredicateAst::Player(PlayerPredicateAst::PlayerWouldDrawCard {
                player: PlayerAst::Opponent,
            }),
        ),
        (
            "If opponent would proliferate",
            PredicateAst::Player(PlayerPredicateAst::PlayerWouldProliferate {
                player: PlayerAst::Opponent,
            }),
        ),
        (
            "If an opponent would begin an extra turn",
            PredicateAst::Player(PlayerPredicateAst::PlayerWouldBeginExtraTurn {
                player: PlayerAst::Opponent,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_attacking_own_control_meld_uses_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If this creature and a creature named Midnight Scavengers are attacking and you both own and control them",
        "If this and creature named Phyrexian Dragon Engine are attacking, and you both own and control them, exile them",
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        let PredicateAst::And(left, right) = parsed else {
            panic!("expected attacking own-control conjoined predicate for {text}");
        };
        for side in [left, right] {
            let PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) = *side
            else {
                panic!("expected controls predicate for {text}");
            };
            assert_eq!(player, PlayerAst::You, "{text}");
            assert_eq!(filter.controller, Some(PlayerFilter::You), "{text}");
            assert_eq!(filter.owner, Some(PlayerFilter::You), "{text}");
            assert!(filter.attacking, "{text}");
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_you_both_own_and_control_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you both own and control this creature and a creature named Midnight Scavengers",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::And(left, right) = parsed else {
        panic!("expected own-and-control conjoined predicate");
    };
    let PredicateAst::Player(PlayerPredicateAst::PlayerControls {
        player: left_player,
        filter: left_filter,
    }) = *left
    else {
        panic!("expected left controls predicate");
    };
    let PredicateAst::Player(PlayerPredicateAst::PlayerControls {
        player: right_player,
        filter: right_filter,
    }) = *right
    else {
        panic!("expected right controls predicate");
    };
    assert_eq!(left_player, PlayerAst::You);
    assert_eq!(right_player, PlayerAst::You);
    assert_eq!(left_filter.controller, Some(PlayerFilter::You));
    assert_eq!(right_filter.controller, Some(PlayerFilter::You));
    assert_eq!(left_filter.owner, Some(PlayerFilter::You));
    assert_eq!(right_filter.owner, Some(PlayerFilter::You));
    Ok(())
}

#[test]
fn parse_predicate_implicit_subject_and_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_right) in [
        (
            "If you're monarch and you have the initiative",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasInitiative {
                player: PlayerAst::You,
            }),
        ),
        (
            "If you're monarch and have the initiative",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasInitiative {
                player: PlayerAst::You,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        assert_eq!(
            parsed,
            PredicateAst::And(
                Box::new(PredicateAst::Player(PlayerPredicateAst::PlayerIsMonarch {
                    player: PlayerAst::You,
                })),
                Box::new(expected_right),
            ),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_while_conjoined_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you would draw a card while you have no cards in hand",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::And(
            Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerWouldDrawCard {
                    player: PlayerAst::You,
                }
            )),
            Box::new(PredicateAst::YouHaveNoCardsInHand),
        )
    );
    Ok(())
}

#[test]
fn parse_predicate_cards_in_hand_counts_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you have no cards in hand",
            PredicateAst::YouHaveNoCardsInHand,
        ),
        (
            "If you have one or fewer cards in hand",
            PredicateAst::Player(PlayerPredicateAst::PlayerCardsInHandOrFewer {
                player: PlayerAst::You,
                count: 1,
            }),
        ),
        (
            "If an opponent has three or more cards in hand",
            PredicateAst::Player(PlayerPredicateAst::PlayerCardsInHandOrMore {
                player: PlayerAst::Opponent,
                count: 3,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_cards_in_hand_relations_use_shared_capture_parser() -> Result<(), CardTextError>
{
    for (text, expected) in [
        (
            "If an opponent has more cards in hand than you",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasMoreCardsInHandThanYou {
                player: PlayerAst::Opponent,
            }),
        ),
        (
            "If a player has more cards in hand than each other player",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerHasMoreCardsInHandThanEachOtherPlayer {
                    player: PlayerAst::Any,
                },
            ),
        ),
        (
            "If that player has more cards in their hand than you do",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasMoreCardsInHandThanYou {
                player: PlayerAst::That,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_turn_event_counts_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you drew two or more cards this turn",
            PredicateAst::ValueComparison {
                // The authored simple past is kept as a surface hint
                // (Archmage Ascension); the value is unchanged.
                left: Value::MaxCardsDrawnThisTurn(PlayerFilter::You).with_surface_hint(
                    ironsmith_core::ValueSurfaceHint::SimplePastCardsDrawn,
                ),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(2),
            },
        ),
        (
            "If an opponent has drawn three cards this turn",
            PredicateAst::ValueComparison {
                left: Value::MaxCardsDrawnThisTurn(PlayerFilter::Opponent),
                operator: ValueComparisonOperator::Equal,
                right: Value::Fixed(3),
            },
        ),
        (
            "If that player had two or fewer lands entered battlefield under their control this turn",
            PredicateAst::ValueComparison {
                left: Value::LandsEnteredBattlefieldThisTurn(PlayerFilter::IteratedPlayer),
                operator: ValueComparisonOperator::LessThanOrEqual,
                right: Value::Fixed(2),
            },
        ),
        (
            "If that player had two or more lands enter the battlefield under their control this turn",
            PredicateAst::ValueComparison {
                left: Value::LandsEnteredBattlefieldThisTurn(PlayerFilter::IteratedPlayer),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(2),
            },
        ),
        (
            "If that player had another land enter the battlefield under their control this turn",
            PredicateAst::ValueComparison {
                left: Value::LandsEnteredBattlefieldThisTurn(PlayerFilter::IteratedPlayer)
                    .with_surface_hint(
                        ironsmith_core::ValueSurfaceHint::AnotherLandEnteredThisTurn,
                    ),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(2),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_spell_context_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If that spells controller poisoned",
            PredicateAst::TargetSpellControllerIsPoisoned,
        ),
        (
            "If no mana was spent to cast that spell",
            PredicateAst::TargetSpellNoManaSpentToCast,
        ),
        (
            "If you control more creatures than its controller",
            PredicateAst::YouControlMoreCreaturesThanTargetSpellController,
        ),
        (
            "If you control more creatures than that spell's controller",
            PredicateAst::YouControlMoreCreaturesThanTargetSpellController,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_tagged_state_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_filter) in [
        (
            "If that permanent is black",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                colors: Some(ColorSet::BLACK),
                ..Default::default()
            }),
        ),
        (
            "If it's blocking",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                blocking: true,
                ..Default::default()
            }),
        ),
        (
            "If that creature is attacking",
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                attacking: true,
                ..Default::default()
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(parsed, PredicateAst::ItMatches(expected_filter), "{text}");
    }

    for (text, expected) in [
        (
            "If those cards remain exiled",
            PredicateAst::TaggedMatches(crate::tag::CompilerReferenceTag::It.bind(), {
                let mut filter = ObjectFilter::default().in_zone(Zone::Exile);
                filter.set_plural_pronoun_reference_surface(true);
                filter
            }),
        ),
        (
            "If it is paired with another creature",
            PredicateAst::ItIsSoulbondPaired,
        ),
        (
            "If it's paired with another creature",
            PredicateAst::ItIsSoulbondPaired,
        ),
        (
            "If it's paired with a creature",
            PredicateAst::ItIsSoulbondPaired,
        ),
        (
            "If you controlled that permanent",
            PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches {
                player: PlayerAst::You,
                tag: crate::tag::CompilerReferenceTag::It.bind(),
                filter: ObjectFilter::default(),
                mode: ironsmith_core::TaggedObjectMatchMode::LastKnown,
            }),
        ),
        (
            "If that card entered under your control",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerTaggedObjectEnteredBattlefieldThisTurn {
                    player: PlayerAst::You,
                    tag: crate::tag::CompilerReferenceTag::It.bind(),
                },
            ),
        ),
        (
            "If that creature was not blocking",
            PredicateAst::ItMatchedLastKnown(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                nonblocking: true,
                ..Default::default()
            })),
        ),
        (
            "If that creature was blue or black",
            PredicateAst::ItMatchedLastKnown(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                colors: Some(ColorSet::BLUE.union(ColorSet::BLACK)),
                ..Default::default()
            })),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(parsed, expected, "{text}");
    }

    let tokens = lex_line("If enchanted creature is a Zombie", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    match parsed {
        PredicateAst::TaggedMatches(tag, filter) => {
            assert_eq!(tag, crate::tag::CompilerReferenceTag::Enchanted.bind());
            assert!(
                !filter.subtypes.is_empty() || !filter.card_types.is_empty(),
                "{filter:?}"
            );
        }
        other => panic!("expected enchanted tagged predicate, got {other:?}"),
    }
    Ok(())
}

#[test]
fn parse_predicate_attached_tagged_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for text in [
        "If this permanent is attached to a creature",
        "If that permanent attached to an artifact creature",
        "If this permanent attached to an enchantment creature",
        "If that permanent is attached to a land creature",
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        match parsed {
            PredicateAst::TaggedMatches(tag, filter) => {
                assert_eq!(
                    tag,
                    crate::tag::CompilerReferenceTag::Enchanted.bind(),
                    "{text}"
                );
                assert!(!filter.card_types.is_empty(), "{text}: {filter:?}");
            }
            other => panic!("expected attached tagged predicate for {text}, got {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_independent_control_and_hand_conditions_preserve_polarity()
-> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you control no permanents other than this enchantment and have no cards in hand",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    // CR 110.4c: the battlefield noun "permanent" is zone-only.
    let mut permanent_filter = ObjectFilter::permanent().controlled_by(PlayerFilter::You);
    permanent_filter.other = true;
    permanent_filter.source_surface = Some(
        crate::target::SourceReferenceSurface::ThisPermanentType("this enchantment".to_string()),
    );

    assert_eq!(
        parsed,
        PredicateAst::And(
            Box::new(PredicateAst::Player(PlayerPredicateAst::PlayerControlsNo {
                player: PlayerAst::You,
                filter: permanent_filter,
            })),
            Box::new(PredicateAst::YouHaveNoCardsInHand),
        )
    );
    Ok(())
}

#[test]
fn parse_predicate_independent_positive_control_and_hand_conditions_stay_distinct()
-> Result<(), CardTextError> {
    let tokens = lex_line("If you control an artifact and have a card in hand", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::And(
            Box::new(PredicateAst::Player(PlayerPredicateAst::PlayerControls {
                player: PlayerAst::You,
                filter: ObjectFilter::artifact().controlled_by(PlayerFilter::You),
            })),
            Box::new(PredicateAst::Player(
                PlayerPredicateAst::PlayerCardsInHandOrMore {
                    player: PlayerAst::You,
                    count: 1,
                }
            )),
        )
    );
    Ok(())
}

#[test]
fn parse_predicate_mana_spent_uses_shared_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If {S} was spent to cast this spell", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(
            parsed,
            PredicateAst::ManaSpentToCastThisSpellAtLeast {
                amount: 1,
                symbol: Some(_),
            }
        ),
        "{parsed:?}"
    );

    let tokens = lex_line("If {R}{G} was spent to cast this spell", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(matches!(parsed, PredicateAst::And(_, _)), "{parsed:?}");

    let tokens = lex_line(
        "If at least three blue mana was spent to cast this spell",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(
            parsed,
            PredicateAst::ManaSpentToCastThisSpellAtLeast {
                amount: 3,
                symbol: Some(_),
            }
        ),
        "{parsed:?}"
    );

    let tokens = lex_line("If at least four mana was spent to cast it", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(
            parsed,
            PredicateAst::ManaSpentToCastThisSpellAtLeast {
                amount: 4,
                symbol: None,
            }
        ),
        "{parsed:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_preserves_mana_source_provenance() -> Result<(), CardTextError> {
    let tokens = lex_line("If mana from a Treasure was spent to cast it", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left:
            Value::ManaFromSourceSpentToCastThisSpell {
                source_filter,
                include_source_noun,
                reference,
            },
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = parsed
    else {
        panic!("expected a typed mana-source predicate, got {parsed:?}");
    };
    assert!(!include_source_noun);
    assert_eq!(reference, ironsmith_core::ManaSpentCastReferenceSurface::It);
    assert!(source_filter.subtypes.contains(&Subtype::Treasure));
    Ok(())
}

#[test]
fn parse_predicate_spell_lifecycle_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you cast this spell",
            PredicateAst::TurnHistory(TurnHistoryPredicateAst::SourceWasCastByController {
                surface: SourceReferenceSurface::ThisPermanentType("this spell".into()),
            }),
        ),
        (
            "If you cast it",
            PredicateAst::TurnHistory(TurnHistoryPredicateAst::SourceWasCastByController {
                surface: SourceReferenceSurface::ThisPermanentType("it".into()),
            }),
        ),
        (
            "If it was cast",
            PredicateAst::TaggedWasCast(crate::tag::CompilerReferenceTag::It.bind()),
        ),
        (
            "If this spell was cast from a graveyard",
            PredicateAst::ThisSpellWasCastFromZone(Zone::Graveyard),
        ),
        (
            "If this spell was cast from anywhere other than your hand",
            hand_origin(false, true),
        ),
        (
            "If you cast it from your hand",
            hand_origin(true, false),
        ),
        (
            "If you cast this spell from anywhere other than your hand",
            hand_origin(true, true),
        ),
        (
            "If no spells were cast last turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::NoSpellsWereCastLastTurn),
        ),
        (
            "If this spell was kicked",
            PredicateAst::TurnHistory(TurnHistoryPredicateAst::SourceWasKicked {
                surface: SourceReferenceSurface::ThisPermanentType("this spell".to_string()),
            }),
        ),
        (
            "If this spell was bargained",
            PredicateAst::ThisSpellPaidLabel("Bargain".into()),
        ),
        (
            "If it was bargained",
            PredicateAst::ThisSpellPaidLabel("Bargain".into()),
        ),
        (
            "If gift was promised",
            PredicateAst::ThisSpellPaidLabel("Gift".into()),
        ),
        (
            "If the gift was promised",
            PredicateAst::ThisSpellPaidLabel("Gift".into()),
        ),
        (
            "If gift was not promised",
            PredicateAst::Not(Box::new(PredicateAst::ThisSpellPaidLabel("Gift".into()))),
        ),
        (
            "If tribute was not paid",
            PredicateAst::Not(Box::new(PredicateAst::ThisSpellPaidLabel("Tribute".into()))),
        ),
        (
            "If tribute wasn't paid",
            PredicateAst::Not(Box::new(PredicateAst::ThisSpellPaidLabel("Tribute".into()))),
        ),
        ("If that was kicked", PredicateAst::TargetWasKicked),
        ("If that spell was kicked", PredicateAst::TargetWasKicked),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_conjoins_cast_origin_with_existential_count() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you cast it from your hand and there are five or more other creatures on the battlefield",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    assert!(
        matches!(
            &parsed,
            PredicateAst::And(left, right)
                if **left == hand_origin(true, false)
                    && matches!(**right, PredicateAst::ValueComparison { .. })
        ),
        "{parsed:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_combat_turn_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you attacked this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::YouAttackedThisTurn),
        ),
        (
            "If that creature had to attack this combat",
            PredicateAst::Triggering(TriggeringPredicateAst::TriggeringObjectHadToAttackThisCombat),
        ),
        (
            "If you attacked with exactly two other creatures this combat",
            PredicateAst::TurnEvents(
                TurnEventPredicateAst::YouAttackedWithExactlyNOtherCreaturesThisCombat(2),
            ),
        ),
        (
            "If this creature attacked or blocked this turn",
            PredicateAst::Source(SourcePredicateAst::SourceAttackedOrBlockedThisTurn),
        ),
        (
            "If this creature attacked or blocked this combat",
            PredicateAst::Source(SourcePredicateAst::SourceAttackedOrBlockedThisCombat),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_negative_attack_history_gates() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If this creature didn't attack this turn",
            PredicateAst::Not(Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceAttackedThisTurn,
            ))),
        ),
        (
            "If this creature did not attack this turn",
            PredicateAst::Not(Box::new(PredicateAst::Source(
                SourcePredicateAst::SourceAttackedThisTurn,
            ))),
        ),
        (
            "If you didn't attack with a creature this turn",
            PredicateAst::Not(Box::new(PredicateAst::TurnEvents(
                TurnEventPredicateAst::YouAttackedThisTurn,
            ))),
        ),
        (
            "If you did not attack with a creature this turn",
            PredicateAst::Not(Box::new(PredicateAst::TurnEvents(
                TurnEventPredicateAst::YouAttackedThisTurn,
            ))),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_spell_cast_this_turn_uses_shared_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If you cast another spell this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::ValueComparison {
            left: Value::SpellsCastThisTurnMatching {
                player: PlayerFilter::You,
                filter: ObjectFilter::spell(),
                exclude_source: true,
            },
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(1),
        }
    );

    for text in [
        "If you have cast two or more spells this turn",
        "If you've cast two or more spells this turn",
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        assert_eq!(
            parsed,
            PredicateAst::Player(PlayerPredicateAst::PlayerCastSpellsThisTurnOrMore {
                player: PlayerAst::You,
                count: 2,
            }),
            "{text}"
        );
    }

    let tokens = lex_line(
        "If you've cast three or more instant and sorcery spells this turn",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left:
            Value::SpellsCastThisTurnMatching {
                player,
                filter,
                exclude_source,
            },
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(3),
    } = parsed
    else {
        panic!("expected a threshold over the filtered spell count, got {parsed:?}");
    };
    assert_eq!(player, PlayerFilter::You);
    assert!(!exclude_source);
    assert!(filter.card_types.contains(&CardType::Instant));
    assert!(filter.card_types.contains(&CardType::Sorcery));

    let tokens = lex_line("If opponent has cast a creature spell this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left:
            Value::SpellsCastThisTurnMatching {
                player,
                filter,
                exclude_source,
            },
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = parsed
    else {
        panic!("expected spell-cast matching predicate, got {parsed:?}");
    };
    assert_eq!(player, PlayerFilter::Opponent);
    assert!(!exclude_source);
    assert!(filter.card_types.contains(&CardType::Creature));

    let tokens = lex_line("If you didnt cast a noncreature spell this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(&parsed, PredicateAst::Not(inner) if matches!(
            inner.as_ref(),
            PredicateAst::ValueComparison {
                left: Value::SpellsCastThisTurnMatching { player: PlayerFilter::You, .. },
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(1),
            }
        )),
        "expected negated spell-cast matching predicate, got {parsed:?}"
    );

    let tokens = lex_line("If that player hasn't cast a creature spell this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(matches!(&parsed, PredicateAst::Not(inner) if matches!(
        inner.as_ref(),
        PredicateAst::ValueComparison {
            left: Value::SpellsCastThisTurnMatching { player: PlayerFilter::IteratedPlayer, .. },
            ..
        }
    )));

    let tokens = lex_line("If you haven't cast a spell from your hand this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::Not(inner) = parsed else {
        panic!("expected negated hand-origin spell-cast predicate, got {parsed:?}");
    };
    let PredicateAst::ValueComparison {
        left:
            Value::SpellsCastThisTurnMatching {
                player,
                filter,
                exclude_source,
            },
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = *inner
    else {
        panic!("expected hand-origin spell-cast value comparison, got {inner:?}");
    };
    assert_eq!(player, PlayerFilter::You);
    assert_eq!(filter.zone, Some(Zone::Hand));
    assert!(!exclude_source);

    Ok(())
}

#[test]
fn parse_predicate_preserves_cast_or_graveyard_activation_history() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you've cast a spell from a graveyard or activated an ability of a card in a graveyard this turn",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::Or(
            Box::new(PredicateAst::TurnHistory(
                TurnHistoryPredicateAst::PlayerCastSpellFromZoneThisTurn {
                    player: PlayerAst::You,
                    zone: Zone::Graveyard,
                },
            )),
            Box::new(PredicateAst::TurnHistory(
                TurnHistoryPredicateAst::PlayerActivatedAbilityOfCardInZoneThisTurn {
                    player: PlayerAst::You,
                    zone: Zone::Graveyard,
                },
            )),
        )
    );

    for (text, expected) in [
        (
            "If you've cast a spell from exile this turn",
            TurnHistoryPredicateAst::PlayerCastSpellFromZoneThisTurn {
                player: PlayerAst::You,
                zone: Zone::Exile,
            },
        ),
        (
            "If you activated an ability of a card in your graveyard this turn",
            TurnHistoryPredicateAst::PlayerActivatedAbilityOfCardInZoneThisTurn {
                player: PlayerAst::You,
                zone: Zone::Graveyard,
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        assert_eq!(
            parse_predicate(&predicate_tokens_after_if(&tokens))?,
            PredicateAst::TurnHistory(expected),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_you_would_proliferate() -> Result<(), CardTextError> {
    let tokens = lex_line("If you would proliferate", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerWouldProliferate {
            player: PlayerAst::You
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_supports_you_have_more_life_than_opponent() -> Result<(), CardTextError> {
    let tokens = lex_line("if you have more life than an opponent", 0)?;

    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerHasLessLifeThanYou {
            player: PlayerAst::Opponent,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_life_relations_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "if an opponent has more life than you",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasMoreLifeThanYou {
                player: PlayerAst::Opponent,
            }),
        ),
        (
            "if you have more life than each opponent",
            PredicateAst::Or(
                Box::new(PredicateAst::ValueComparison {
                    left: Value::CountPlayers(PlayerFilter::Opponent),
                    operator: ValueComparisonOperator::Equal,
                    right: Value::Fixed(0),
                }),
                Box::new(PredicateAst::ValueComparison {
                    left: Value::LifeTotal(PlayerFilter::You),
                    operator: ValueComparisonOperator::GreaterThan,
                    right: Value::MaximumLifeTotal(PlayerFilter::Opponent),
                }),
            ),
        ),
        (
            "if no opponent has more life than that player",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasNoOpponentWithMoreLifeThan {
                player: PlayerAst::That,
            }),
        ),
        (
            "if a player has more life than each other player",
            PredicateAst::Player(PlayerPredicateAst::PlayerHasMoreLifeThanEachOtherPlayer {
                player: PlayerAst::Any,
            }),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_having_most_life_or_being_tied() -> Result<(), CardTextError> {
    let tokens = lex_line("if you have the most life or are tied for most life", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    assert_eq!(
        parse_predicate(&predicate_tokens)?,
        PredicateAst::ValueComparison {
            left: Value::LifeTotal(PlayerFilter::You),
            operator: ValueComparisonOperator::Equal,
            right: Value::MaximumLifeTotal(PlayerFilter::Any),
        }
    );

    let near_miss = lex_line("if you have the lowest life or are tied for lowest life", 0)?;
    assert!(
        super::advanced::parse_player_life_relation_predicate(&predicate_tokens_after_if(
            &near_miss,
        ))
        .is_none(),
        "a lowest-life condition must not inherit the most-life semantics"
    );
    Ok(())
}

#[test]
fn parse_predicate_life_totals_use_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you have five or less life",
            PredicateAst::ValueComparison {
                left: crate::effect::Value::LifeTotal(PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::LessThanOrEqual,
                right: crate::effect::Value::Fixed(5),
            },
        ),
        (
            "If your life total is five or less",
            PredicateAst::ValueComparison {
                left: crate::effect::Value::LifeTotal(PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::LessThanOrEqual,
                right: crate::effect::Value::Fixed(5),
            },
        ),
        (
            "If an opponent has ten or more life",
            PredicateAst::ValueComparison {
                left: crate::effect::Value::LifeTotal(PlayerFilter::Opponent),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: crate::effect::Value::Fixed(10),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_life_change_this_turn_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If you gained life this turn",
            PredicateAst::Player(PlayerPredicateAst::PlayerGainedLifeThisTurnOrMore {
                player: PlayerAst::You,
                count: 1,
            }),
        ),
        (
            "If you gained three or more life this turn",
            PredicateAst::Player(PlayerPredicateAst::PlayerGainedLifeThisTurnOrMore {
                player: PlayerAst::You,
                count: 3,
            }),
        ),
        (
            "If you lost two or more life this turn",
            PredicateAst::ValueComparison {
                left: Value::LifeLostThisTurn(PlayerFilter::You),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(2),
            },
        ),
        (
            "If one or more opponents lost life this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::OpponentLostLifeThisTurn),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_ring_bearer_temptation_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If this creature is your Ring-bearer",
            PredicateAst::Source(SourcePredicateAst::SourceIsRingBearer {
                player: PlayerAst::You,
            }),
        ),
        (
            "If Ring has tempted you one or more time this game",
            PredicateAst::Player(PlayerPredicateAst::PlayerRingTemptedThisGameOrMore {
                player: PlayerAst::You,
                count: 1,
            }),
        ),
        (
            "If this is your Ring-bearer and the Ring has tempted you two or more times this game",
            PredicateAst::And(
                Box::new(PredicateAst::Source(
                    SourcePredicateAst::SourceIsRingBearer {
                        player: PlayerAst::You,
                    },
                )),
                Box::new(PredicateAst::Player(
                    PlayerPredicateAst::PlayerRingTemptedThisGameOrMore {
                        player: PlayerAst::You,
                        count: 2,
                    },
                )),
            ),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_creature_card_put_into_your_graveyard_this_turn()
-> Result<(), CardTextError> {
    let tokens = lex_line(
        "If a creature card was put into your graveyard from anywhere this turn",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    assert_eq!(
        parsed,
        PredicateAst::TurnEvents(TurnEventPredicateAst::CreatureCardPutIntoYourGraveyardThisTurn)
    );
    Ok(())
}

#[test]
fn parse_predicate_supports_descended_this_turn() -> Result<(), CardTextError> {
    for (text, expected_player) in [
        ("If you descended this turn", PlayerAst::You),
        ("If that player descended this turn", PlayerAst::That),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        assert_eq!(
            parse_predicate(&predicate_tokens)?,
            PredicateAst::Player(PlayerPredicateAst::PlayerDescendedThisTurn {
                player: expected_player,
            }),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_battlefield_change_this_turn_uses_shared_capture_parser()
-> Result<(), CardTextError> {
    let cases = [
        (
            "If no permanents left battlefield this turn",
            PredicateAst::Not(Box::new(PredicateAst::TurnEvents(
                TurnEventPredicateAst::PermanentLeftBattlefieldThisTurn,
            ))),
        ),
        (
            "If a permanent left battlefield this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::PermanentLeftBattlefieldThisTurn),
        ),
        (
            "If a nonland permanent left the battlefield this turn or a spell was warped this turn",
            PredicateAst::Or(
                Box::new(PredicateAst::TurnEvents(
                    TurnEventPredicateAst::NonlandPermanentLeftBattlefieldThisTurn,
                )),
                Box::new(PredicateAst::TurnEvents(
                    TurnEventPredicateAst::SpellWasWarpedThisTurn,
                )),
            ),
        ),
        (
            "If lands you controlled were put into graveyard from battlefield this turn",
            PredicateAst::TurnEvents(
                TurnEventPredicateAst::ObjectPutIntoGraveyardFromBattlefieldThisTurn(
                    ObjectFilter::land().controlled_by(PlayerFilter::You),
                ),
            ),
        ),
    ];

    for (text, expected) in cases {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }

    // A typed object noun keeps its type: "creatures left" counts creatures
    // that left under your control, not any permanent.
    let tokens = lex_line("If creatures left battlefield under your control this turn", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert!(
        matches!(
            &parsed,
            PredicateAst::ValueComparison {
                left: crate::effect::Value::TurnHistoryCount(
                    ironsmith_core::TurnHistoryCount::MovedZones {
                        filter,
                        from: Some(crate::zone::Zone::Battlefield),
                        to: None,
                    }
                ),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: crate::effect::Value::Fixed(1),
            } if filter.card_types == vec![crate::types::CardType::Creature]
                && filter.controller == Some(crate::target::PlayerFilter::You)
        ),
        "{parsed:?}"
    );
    Ok(())
}

#[test]
fn parse_predicate_object_death_this_turn_uses_shared_capture_parser() -> Result<(), CardTextError>
{
    let cases = [
        (
            "If a creature died this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::CreatureDiedThisTurn),
        ),
        (
            "If seven or more creatures died this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::CreatureDiedThisTurnOrMore(7)),
        ),
        (
            "If a creature died under your control this turn",
            PredicateAst::ValueComparison {
                left: Value::CreaturesDiedThisTurnControlledBy(PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(1),
            },
        ),
        (
            "If a creature card was put into your graveyard from anywhere this turn",
            PredicateAst::TurnEvents(
                TurnEventPredicateAst::CreatureCardPutIntoYourGraveyardThisTurn,
            ),
        ),
    ];

    for (text, expected) in cases {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_battlefield_entry_uses_shared_capture_parser() -> Result<(), CardTextError> {
    let cases = [
        (
            "If you had another creature entered the battlefield under your control last turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::ObjectEnteredBattlefieldLastTurn(
                ObjectFilter::creature()
                    .controlled_by(PlayerFilter::You)
                    .other(),
            )),
        ),
        (
            "If artifacts entered battlefield under your control this turn",
            PredicateAst::TurnEvents(TurnEventPredicateAst::ObjectEnteredBattlefieldThisTurn(
                ObjectFilter::artifact().controlled_by(PlayerFilter::You),
            )),
        ),
        (
            "If you had lands entered battlefield under your control this turn",
            PredicateAst::Player(PlayerPredicateAst::PlayerHadLandEnterBattlefieldThisTurn {
                player: PlayerAst::You,
            }),
        ),
    ];

    for (text, expected) in cases {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_card_in_your_graveyard_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If there is an Elf card in your graveyard", 0)?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;

    let mut expected_filter = ObjectFilter::default()
        .with_subtype(parse_subtype_word("elf").expect("elf subtype"))
        .in_zone(Zone::Graveyard);
    expected_filter.owner = Some(PlayerFilter::You);
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerControls {
            player: PlayerAst::You,
            filter: expected_filter,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_independently_articled_graveyard_cards_are_conjunctive()
-> Result<(), CardTextError> {
    for text in [
        "If there is an instant card and a sorcery card in your graveyard",
        "If an instant card and a sorcery card are in your graveyard",
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        let PredicateAst::And(left, right) = parsed else {
            panic!("expected two independent graveyard existentials for {text}: {parsed:?}");
        };
        let expected = [CardType::Instant, CardType::Sorcery];
        for (predicate, expected_type) in [left, right].into_iter().zip(expected) {
            let PredicateAst::Player(PlayerPredicateAst::PlayerControls { player, filter }) =
                *predicate
            else {
                panic!("expected each existential arm to be a controls predicate");
            };
            assert_eq!(player, PlayerAst::You);
            assert_eq!(filter.zone, Some(Zone::Graveyard));
            assert_eq!(filter.owner, Some(PlayerFilter::You));
            assert_eq!(filter.card_types, vec![expected_type]);
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_targets_only_source_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_card_types) in [
        (
            "If that spell targets only this creature",
            vec![CardType::Creature],
        ),
        ("If spell targets only this permanent", vec![]),
        ("If it targets only it", vec![]),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        let PredicateAst::ItMatches(filter) = parsed else {
            panic!("expected spell target predicate for {text}");
        };
        assert_eq!(filter.zone, Some(Zone::Stack), "{text}");
        assert_eq!(filter.stack_kind, Some(StackObjectKind::Spell), "{text}");
        assert_eq!(filter.target_count, None, "{text}");
        let Some(target_filter) = filter.targets_only_object.as_deref() else {
            panic!("expected targets-only object filter for {text}");
        };
        assert!(target_filter.source, "{text}");
        assert_eq!(target_filter.zone, Some(Zone::Battlefield), "{text}");
        assert_eq!(target_filter.card_types, expected_card_types, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_stack_object_targets_object_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If that spell targets a commander you control", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::ItMatches(filter) = parsed else {
        panic!("expected spell targeting predicate");
    };
    assert_eq!(filter.zone, Some(Zone::Stack));
    assert_eq!(filter.stack_kind, Some(StackObjectKind::Spell));
    let Some(target_filter) = filter.targets_object.as_deref() else {
        panic!("expected targeted object filter");
    };
    assert!(target_filter.is_commander, "{target_filter:?}");
    assert_eq!(target_filter.controller, Some(PlayerFilter::You));
    Ok(())
}

#[test]
fn parse_predicate_stack_object_targets_object_or_player_keeps_both_domains()
-> Result<(), CardTextError> {
    let tokens = lex_line("If it targets a permanent or player", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::ItMatches(filter) = parsed else {
        panic!("expected spell targeting predicate");
    };
    assert_eq!(filter.zone, Some(Zone::Stack));
    assert_eq!(filter.stack_kind, Some(StackObjectKind::Spell));
    assert!(filter.targets_any_of);
    assert_eq!(filter.targets_player, Some(PlayerFilter::Any));
    let Some(target_filter) = filter.targets_object.as_deref() else {
        panic!("expected permanent target domain");
    };
    assert_eq!(target_filter.zone, Some(Zone::Battlefield));
    assert!(target_filter.card_types.is_empty(), "{target_filter:#?}");
    Ok(())
}

#[test]
fn parse_predicate_source_zone_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_zone) in [
        ("If it's on the battlefield", Zone::Battlefield),
        ("If this creature is still on the battlefield", Zone::Battlefield),
        ("If this enchantment is still on the battlefield", Zone::Battlefield),
        ("If this card is in your hand", Zone::Hand),
        ("If this creature is in your graveyard", Zone::Graveyard),
        ("If this is in exile", Zone::Exile),
        ("If this card is in the command zone", Zone::Command),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        assert_eq!(
            parsed,
            PredicateAst::Source(SourcePredicateAst::SourceIsInZone(expected_zone)),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_preserves_ordered_graveyard_cards_above_source() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If this card is in your graveyard with three or more creature cards above it",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::Source(SourcePredicateAst::SourceInGraveyardWithCardsAbove { filter, count, .. }) =
        parsed
    else {
        panic!("expected ordered-graveyard source predicate: {parsed:#?}");
    };
    assert_eq!(count, 3);
    assert_eq!(filter.card_types, vec![CardType::Creature]);
    assert_eq!(filter.zone, None);

    let near_miss = lex_line(
        "If this card is in your graveyard with three or more creature cards below it",
        0,
    )?;
    assert!(parse_predicate(&predicate_tokens_after_if(&near_miss)).is_err());
    Ok(())
}

#[test]
fn parse_predicate_revealed_or_controlled_subtype_retains_cast_evidence() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If you revealed a Dragon card or controlled a Dragon as you cast this spell",
        0,
    )?;
    let predicate_tokens = predicate_tokens_after_if(&tokens);

    let parsed = parse_predicate(&predicate_tokens)?;
    let mut filter = ObjectFilter::default().with_subtype(Subtype::Dragon);
    filter.set_as_you_cast_this_turn_surface(true);

    assert_eq!(
        parsed,
        PredicateAst::Or(
            Box::new(PredicateAst::ThisSpellPaidLabel(
                crate::cost::OptionalCostRef::reveal_from_hand_subtype(Subtype::Dragon),
            )),
            Box::new(PredicateAst::Player(PlayerPredicateAst::PlayerControls {
                player: PlayerAst::You,
                filter,
            })),
        )
    );
    Ok(())
}

#[test]
fn past_control_predicate_preserves_as_cast_surface() -> Result<(), CardTextError> {
    let tokens = lex_line("If you controlled a Mount as you cast this spell", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::Player(PlayerPredicateAst::PlayerControls {
        player: PlayerAst::You,
        filter,
    }) = parsed
    else {
        panic!("expected a player-control predicate, got {parsed:#?}");
    };
    assert_eq!(filter.subtypes, vec![Subtype::Mount]);
    assert!(filter.has_as_you_cast_this_turn_surface());

    let near_miss = lex_line("If you control a Mount", 0)?;
    let near_miss = parse_predicate(&predicate_tokens_after_if(&near_miss))?;
    let filter = match &near_miss {
        PredicateAst::Player(PlayerPredicateAst::PlayerControls { filter, .. })
        | PredicateAst::Player(PlayerPredicateAst::PlayerControlsExactly { filter, .. }) => filter,
        _ => panic!("expected an ordinary player-control predicate, got {near_miss:#?}"),
    };
    assert!(!filter.has_as_you_cast_this_turn_surface());
    Ok(())
}

#[test]
fn parse_predicate_beheld_subtype_preserves_optional_cost_discriminator()
-> Result<(), CardTextError> {
    for (text, subtype) in [
        ("If a Dragon was beheld", Subtype::Dragon),
        ("If an Angel was beheld", Subtype::Angel),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        assert_eq!(
            parsed,
            PredicateAst::ThisSpellPaidLabel(crate::cost::OptionalCostRef::with_discriminator(
                crate::cost::OptionalCostKind::Behold,
                subtype.to_string(),
            ),),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_triggering_object_counters_use_shared_capture_parser()
-> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If it had no stun counters on it",
            PredicateAst::Triggering(TriggeringPredicateAst::TriggeringObjectHadNoCounter(
                CounterType::Stun,
            )),
        ),
        (
            "If that creature had a +1/+1 counter on it",
            PredicateAst::Triggering(TriggeringPredicateAst::TriggeringObjectHadCounterAtLeast {
                counter_type: CounterType::PlusOnePlusOne,
                count: 1,
            }),
        ),
        (
            "If it had counters on it",
            PredicateAst::ValueComparison {
                left: Value::CountersOn(
                    Box::new(crate::target::ChooseSpec::Tagged(TagKey::from(
                        "triggering",
                    ))),
                    None,
                ),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(1),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_controls_more_than_you_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_player, expected_filter) in [
        (
            "If an opponent controls more creatures than you",
            PlayerAst::Opponent,
            ObjectFilter::creature(),
        ),
        (
            "If target opponent controls more artifacts than you do",
            PlayerAst::TargetOpponent,
            ObjectFilter::artifact(),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::Player(PlayerPredicateAst::PlayerControlsMoreThanYou {
                player: expected_player,
                filter: expected_filter,
            }),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_controls_fewer_than_you_uses_typed_counts() -> Result<(), CardTextError> {
    let tokens = lex_line("If that player controls fewer creatures than you", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left: Value::Count(left),
        operator: ValueComparisonOperator::LessThan,
        right: Value::Count(right),
    } = parsed
    else {
        panic!("expected a relative object-count predicate, got {parsed:?}");
    };

    assert_eq!(
        left,
        ObjectFilter::creature().controlled_by(PlayerFilter::IteratedPlayer)
    );
    assert_eq!(
        right,
        ObjectFilter::creature().controlled_by(PlayerFilter::You)
    );
    Ok(())
}

#[test]
fn parse_predicate_graveyard_card_counts_use_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line("If you have seven or more cards in your graveyard", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::Player(PlayerPredicateAst::PlayerHasAtLeast {
            player: PlayerAst::You,
            filter: ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: Some(Zone::Graveyard),
                ..Default::default()
            }),
            count: 7,
        })
    );

    let tokens = lex_line("If twenty or more creature cards are in your graveyard", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left: Value::Count(filter),
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(20),
    } = parsed
    else {
        panic!("expected quantified graveyard object-count predicate, got {parsed:?}");
    };
    assert_eq!(filter.zone, Some(Zone::Graveyard));
    assert_eq!(filter.owner, Some(PlayerFilter::You));
    assert!(filter.card_types.contains(&CardType::Creature));

    for (text, expected_player, expected_operator, expected_count) in [
        (
            "If an opponent has fewer than three cards in their graveyard",
            PlayerFilter::Opponent,
            ValueComparisonOperator::LessThan,
            3,
        ),
        (
            "If target opponent has exactly two card in their graveyard",
            PlayerFilter::target_opponent(),
            ValueComparisonOperator::Equal,
            2,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::ValueComparison {
                left: Value::CardsInGraveyard(expected_player),
                operator: expected_operator,
                right: Value::Fixed(expected_count),
            },
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_colors_among_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_count) in [
        ("If there are five colors among permanents you control", 5),
        ("If there were one color among permanent you control", 1),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::ValueComparison {
                left: Value::ColorsAmong(ObjectFilter::permanent().you_control()),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(expected_count),
            },
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_counted_source_exiled_objects_uses_capture_parser() -> Result<(), CardTextError>
{
    for (text, expected_count, expected_card_type) in [
        (
            "If there are four or more creature cards exiled with this artifact",
            4,
            Some(CardType::Creature),
        ),
        (
            "If three or more cards have been exiled with this artifact",
            3,
            None,
        ),
        (
            "If exactly two creature cards have been exiled with this",
            2,
            Some(CardType::Creature),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

        let PredicateAst::ValueComparison {
            left: Value::Count(filter),
            right: Value::Fixed(count),
            ..
        } = parsed
        else {
            panic!("expected counted source-exiled predicate for {text}");
        };
        assert_eq!(count, expected_count, "{text}");
        assert_eq!(filter.zone, Some(Zone::Exile), "{text}");
        assert!(
            filter
                .tagged_constraints
                .iter()
                .any(|constraint| constraint.tag.as_str()
                    == crate::tag::CompilerReferenceTag::SourceExiled.as_str()),
            "{text}"
        );
        if let Some(card_type) = expected_card_type {
            assert!(filter.card_types.contains(&card_type), "{text}");
        }
    }
    Ok(())
}

#[test]
fn parse_predicate_counted_objects_with_counters_uses_capture_parser() -> Result<(), CardTextError>
{
    let tokens = lex_line("If two or more creatures have +1/+1 counters", 0)?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;

    let PredicateAst::ValueComparison {
        left: Value::Count(filter),
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(2),
    } = parsed
    else {
        panic!("expected counted object-with-counter predicate");
    };
    assert_eq!(filter.card_types, vec![CardType::Creature]);
    assert_eq!(filter.zone, Some(Zone::Battlefield));
    assert!(filter.with_counter.is_some());
    Ok(())
}

#[test]
fn parse_predicate_card_types_among_uses_capture_parser() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If there are six or more card types among permanents you control and/or cards in your graveyard",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    let PredicateAst::ValueComparison {
        left: Value::CardTypesAmong(filter),
        operator: ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(6),
    } = parsed
    else {
        panic!("expected card-types-among value comparison, got {parsed:#?}");
    };
    assert_eq!(filter.any_of.len(), 2);
    assert!(
        filter
            .any_of
            .contains(&ObjectFilter::permanent().you_control())
    );
    assert!(filter.any_of.iter().any(|filter| {
        filter.zone == Some(Zone::Graveyard) && filter.owner == Some(PlayerFilter::You)
    }));

    let tokens = lex_line(
        "If there are two or more card types among sacrificed permanents",
        0,
    )?;
    let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
    assert_eq!(
        parsed,
        PredicateAst::ValueComparison {
            left: Value::PendingPriorEffectMetric(
                ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::AffectedObjects,
                    ironsmith_core::EffectMetric::CardTypesAmong,
                )
                .with_action(ironsmith_core::PriorEffectAction::Sacrificed),
            ),
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(2),
        }
    );
    Ok(())
}

#[test]
fn parse_predicate_graveyard_card_types_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_player, expected_count) in [
        (
            "If there are six or more card types among cards in your graveyard",
            PlayerAst::You,
            6,
        ),
        (
            "If you have four or more card types among cards in your graveyard",
            PlayerAst::You,
            4,
        ),
        (
            "If there are three or more card type among card in target player's graveyard",
            PlayerAst::Target,
            3,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::Player(PlayerPredicateAst::PlayerHasCardTypesInGraveyardOrMore {
                player: expected_player,
                count: expected_count,
            }),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_basic_land_types_uses_capture_parser() -> Result<(), CardTextError> {
    for (text, expected) in [
        (
            "If there are two or more basic land types among lands you control",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerControlsBasicLandTypesAmongLandsOrMore {
                    player: PlayerAst::You,
                    count: 2,
                },
            ),
        ),
        (
            "If there are three basic land types among lands that player controls",
            PredicateAst::Player(
                PlayerPredicateAst::PlayerControlsBasicLandTypesAmongLandsOrMore {
                    player: PlayerAst::That,
                    count: 3,
                },
            ),
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }
    Ok(())
}

#[test]
fn parse_predicate_source_counters_use_shared_capture_parser() -> Result<(), CardTextError> {
    let counted_counter_tokens = lex_line("If it three or more +1/+1 counters on it", 0)?;
    assert_eq!(
        parse_source_verbless_counted_counter_predicate(&predicate_tokens_after_if(
            &counted_counter_tokens
        )),
        Some(PredicateAst::ValueComparison {
            left: Value::CountersOn(
                Box::new(crate::target::ChooseSpec::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind().into()
                )),
                Some(CounterType::PlusOnePlusOne),
            ),
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(3),
        })
    );

    for (text, expected) in [
        (
            "If this has no stun counters on it",
            PredicateAst::Source(SourcePredicateAst::SourceHasNoCounter(CounterType::Stun)),
        ),
        (
            "If there are no more scream counters on it",
            PredicateAst::Source(SourcePredicateAst::SourceHasNoCounter(CounterType::Scream)),
        ),
        (
            "If there are two counters on this creature",
            PredicateAst::Source(SourcePredicateAst::SourceHasCountersAtLeast(2)),
        ),
        (
            "If there are three stun counters on this",
            PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
                counter_type: CounterType::Stun,
                count: 3,
                surface: crate::SourceCounterThresholdSurface::ThereAreOn(
                    crate::target::SourceReferenceSurface::ThisPermanentType("this".to_string()),
                ),
            }),
        ),
        (
            "If this creature has a +1/+1 counter on it",
            PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
                counter_type: CounterType::PlusOnePlusOne,
                count: 1,
                surface: crate::SourceCounterThresholdSurface::SourceHas,
            }),
        ),
        (
            "If this creature doesn't have a flying counter on it",
            PredicateAst::Source(SourcePredicateAst::SourceHasNoCounter(CounterType::Flying)),
        ),
        (
            "If this creature has two stun counters on it",
            PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
                counter_type: CounterType::Stun,
                count: 2,
                surface: crate::SourceCounterThresholdSurface::SourceHas,
            }),
        ),
        (
            "If it has three or more +1/+1 counters on it",
            PredicateAst::ValueComparison {
                left: Value::CountersOn(
                    Box::new(crate::target::ChooseSpec::Tagged(
                        crate::tag::CompilerReferenceTag::It.bind().into(),
                    )),
                    Some(CounterType::PlusOnePlusOne),
                ),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(3),
            },
        ),
        (
            "If it has a +1/+1 counter on it",
            PredicateAst::ValueComparison {
                left: Value::CountersOn(
                    Box::new(crate::target::ChooseSpec::Tagged(
                        crate::tag::CompilerReferenceTag::It.bind().into(),
                    )),
                    Some(CounterType::PlusOnePlusOne),
                ),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                // "a +1/+1 counter" and "one or more +1/+1 counters" compare
                // the same way; the hint is what keeps the two surfaces apart
                // for the renderer.
                right: Value::Fixed(1)
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::IndefiniteCounterPresence),
            },
        ),
        (
            "If it has exactly one +1/+1 counter on it",
            PredicateAst::ValueComparison {
                left: Value::CountersOn(
                    Box::new(crate::target::ChooseSpec::Tagged(
                        crate::tag::CompilerReferenceTag::It.bind().into(),
                    )),
                    Some(CounterType::PlusOnePlusOne),
                ),
                operator: ValueComparisonOperator::Equal,
                right: Value::Fixed(1),
            },
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(parsed, expected, "{text}");
    }

    let parsed = parse_predicate_for_source(
        "Sarulf, Realm Eater",
        "If Sarulf has one or more +1/+1 counters on it",
    )?;
    assert_eq!(
        parsed,
        PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
            counter_type: CounterType::PlusOnePlusOne,
            count: 1,
            surface: crate::SourceCounterThresholdSurface::SourceHasOneOrMore,
        })
    );
    Ok(())
}

#[test]
fn parse_predicate_source_power_uses_shared_capture_parser() -> Result<(), CardTextError> {
    for (text, expected_count, surface) in [
        ("If this has power 7 or greater", 7, crate::SourcePowerThresholdSurface::Has),
        (
            "If this creature's power is 1 or more",
            1,
            crate::SourcePowerThresholdSurface::PossessiveOrMore,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        assert_eq!(
            parsed,
            PredicateAst::Source(SourcePredicateAst::SourcePowerAtLeast(expected_count, surface)),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_supports_source_has_keyword() -> Result<(), CardTextError> {
    for (text, ability) in [
        (
            "If this creature has defender",
            crate::static_abilities::StaticAbilityId::Defender,
        ),
        (
            "If it has defender",
            crate::static_abilities::StaticAbilityId::Defender,
        ),
        (
            "If this source has flying",
            crate::static_abilities::StaticAbilityId::Flying,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate_tokens = predicate_tokens_after_if(&tokens);

        let parsed = parse_predicate(&predicate_tokens)?;

        let mut expected_filter = ObjectFilter::default();
        expected_filter.static_abilities.push(ability);
        if text == "If it has defender" {
            let PredicateAst::ItMatches(filter) = parsed else {
                panic!("{parsed:#?}");
            };
            assert_eq!(filter.static_abilities, vec![ability]);
            assert!(filter.card_types.is_empty());
            assert_eq!(filter.controller, None);
        } else {
            assert_eq!(
                parsed,
                PredicateAst::Source(SourcePredicateAst::SourceMatches(expected_filter)),
                "{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn source_keyword_condition_filter_requires_one_complete_source_keyword_clause() {
    let defender = lex_line("it has defender", 0).expect("condition fixture should lex");
    let filter = parse_source_keyword_condition_filter(&defender)
        .expect("source keyword condition should parse");
    assert_eq!(
        filter.static_abilities,
        vec![crate::static_abilities::StaticAbilityId::Defender]
    );

    for text in ["creatures have defender", "it has defender and flying"] {
        let tokens = lex_line(text, 0).expect("negative condition fixture should lex");
        assert!(
            parse_source_keyword_condition_filter(&tokens).is_none(),
            "unexpected source keyword condition parse for {text:?}"
        );
    }
}

#[test]
fn parse_predicate_intervening_if_low_score_cohort_is_typed() {
    let cases = [
        ("Adrestia", "an Assassin crewed it this turn"),
        ("Anti-Venom, Horrifying Healer", "he was cast"),
        (
            "Balthier and Fran",
            "it's the first combat phase of the turn",
        ),
        (
            "Call of the Full Moon",
            "a player cast two or more spells last turn",
        ),
        (
            "Chainer, Nightmare Adept",
            "you didn't cast it from your hand",
        ),
        ("Cryptolith Fragment", "each player has 10 or less life"),
        ("Earthbind", "enchanted creature has flying"),
        (
            "Exterminator Magmarch",
            "another opponent controls one or more nonland permanents that spell could target",
        ),
        ("Feast on the Fallen", "an opponent lost life last turn"),
        ("First Response", "you lost life last turn"),
        ("Glademuse", "it's not their turn"),
        ("Harsh Mentor", "it isn't a mana ability"),
        (
            "Historian's Wisdom",
            "enchanted permanent is a creature with the greatest power among creatures on the battlefield",
        ),
        ("Hixus, Prison Warden", "Hixus entered this turn"),
        (
            "Inga and Esika",
            "three or more mana from creatures was spent to cast it",
        ),
        ("Jace, Mirror Mage", "Jace was kicked"),
        (
            "Liberator, Urza's Battlethopter",
            "the amount of mana spent to cast that spell is greater than Liberator's power",
        ),
        ("March of the World Ooze", "it's not their turn"),
        ("Mercadian Atlas", "you didn't play a land this turn"),
        (
            "O-Kagachi, Vengeful Kami",
            "that player attacked you during their last turn",
        ),
        ("Paladin of Atonement", "you lost life last turn"),
        ("Palani's Hatcher", "you control one or more Eggs"),
        ("Phage the Untouchable", "you didn't cast it from your hand"),
        ("Pollywog Symbiote", "it has mutate"),
        ("Price of Glory", "it's not that player's turn"),
        (
            "Ran and Shaw",
            "you cast them and there are three or more Dragon and/or Lesson cards in your graveyard",
        ),
        ("Rapid Augmenter", "it wasn't cast"),
        ("Ray of Frost", "enchanted creature is red"),
        ("Regna, the Redeemer", "your team gained life this turn"),
        (
            "Satoru, the Infiltrator",
            "none of them were cast or no mana was spent to cast them",
        ),
        ("Scytheclaw Raptor", "it's not their turn"),
        ("Taeko, the Patient Avalanche", "it didn't die"),
        ("Taigam, Ojutai Master", "Taigam attacked this turn"),
        (
            "Tokka & Rahzar, Terrible Twos",
            "the amount of mana spent to cast it was less than its mana value",
        ),
        (
            "Triskaidekaphile",
            "you have exactly thirteen cards in your hand",
        ),
        (
            "Vazi, Keen Negotiator",
            "mana from a Treasure was spent to cast it or activate it",
        ),
        (
            "Visions of Phyrexia",
            "you didn't play a card from exile this turn",
        ),
        ("Volition Reins", "enchanted permanent is tapped"),
        (
            "Wall of Caltrops",
            "at least one other Wall creature is blocking that creature and no non-Wall creatures are blocking that creature",
        ),
    ];

    let failures = cases
        .into_iter()
        .filter_map(|(card_name, text)| {
            let result = parse_predicate_for_source(card_name, text);
            result.err().map(|error| format!("{card_name}: {error}"))
        })
        .collect::<Vec<_>>();

    assert!(
        failures.is_empty(),
        "unmodeled intervening-if predicates:\n{}",
        failures.join("\n")
    );
}

#[test]
fn parse_predicate_supports_player_life_tie_count() -> Result<(), CardTextError> {
    let tokens = lex_line("If two or more players are tied for lowest life total", 0)?;
    assert_eq!(
        parse_predicate(&predicate_tokens_after_if(&tokens))?,
        PredicateAst::ValueComparison {
            left: Value::CountPlayers(PlayerFilter::LowestLifeTied),
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(2),
        }
    );
    Ok(())
}

#[test]
fn parse_predicate_compares_object_count_with_source_counter_count() -> Result<(), CardTextError> {
    let tokens = lex_line(
        "If the number of attacking creatures is greater than the number of quest counters on this creature",
        0,
    )?;
    let mut attacking_creatures = ObjectFilter::creature();
    attacking_creatures.attacking = true;

    let PredicateAst::ValueComparison {
        left,
        operator,
        right,
    } = parse_predicate(&predicate_tokens_after_if(&tokens))?
    else {
        panic!("expected a value comparison predicate");
    };
    assert_eq!(left, Value::Count(attacking_creatures));
    assert_eq!(operator, ValueComparisonOperator::GreaterThan);
    let Value::CountersOn(spec, Some(CounterType::Quest)) = right else {
        panic!("expected quest counters on the source, got {right:?}");
    };
    assert!(matches!(spec.base(), crate::target::ChooseSpec::Source));
    Ok(())
}

#[test]
fn explicit_additional_cost_object_predicates_use_stable_alias() -> Result<(), CardTextError> {
    for (text, expected_action, expected_kind) in [
        (
            "the sacrificed permanent was an artifact",
            ironsmith_core::AdditionalCostObjectAction::Sacrificed,
            ironsmith_core::SacrificedObjectKind::Permanent,
        ),
        (
            "the exiled creature was a Thrull",
            ironsmith_core::AdditionalCostObjectAction::Exiled,
            ironsmith_core::SacrificedObjectKind::Creature,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let PredicateAst::TaggedMatchedLastKnown(tag, filter) = parse_predicate(&tokens)? else {
            panic!("expected tagged cost-object predicate for {text}");
        };
        assert_eq!(
            tag.as_str(),
            crate::tag::CompilerReferenceTag::AdditionalCostObject.as_str(),
            "{text}"
        );
        assert_eq!(
            filter.additional_cost_object_surface(),
            Some(ironsmith_core::AdditionalCostObjectSurface::new(
                expected_action,
                expected_kind,
            )),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn explicit_demonstrative_condition_keeps_its_authored_noun() -> Result<(), CardTextError> {
    for (text, surface, other) in [
        (
            "that land is a Swamp",
            ironsmith_core::DemonstrativeAntecedentSurface::Land,
            false,
        ),
        (
            "that creature is an Ally",
            ironsmith_core::DemonstrativeAntecedentSurface::Creature,
            false,
        ),
        (
            "that creature is another Hero",
            ironsmith_core::DemonstrativeAntecedentSurface::Creature,
            true,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let PredicateAst::ItMatches(filter) = parse_predicate(&tokens)? else {
            panic!("expected a demonstrative identity predicate for {text}");
        };
        assert_eq!(
            filter.demonstrative_antecedent_surface(),
            Some(surface),
            "{text}"
        );
        assert_eq!(filter.other, other, "{text}");
    }

    let pronoun_tokens = lex_line("it is a Swamp", 0)?;
    let PredicateAst::ItMatches(pronoun_filter) = parse_predicate(&pronoun_tokens)? else {
        panic!("expected a pronoun identity predicate");
    };
    assert_eq!(pronoun_filter.demonstrative_antecedent_surface(), None);
    Ok(())
}

#[test]
fn demonstrative_characteristic_predicates_keep_their_authored_noun() -> Result<(), CardTextError> {
    let toxic_tokens = lex_line("that creature has toxic", 0)?;
    let PredicateAst::ItMatches(toxic_filter) = parse_predicate(&toxic_tokens)? else {
        panic!("expected a current tagged-object predicate");
    };
    assert_eq!(toxic_filter.ability_markers, ["toxic"]);
    assert_eq!(
        toxic_filter.demonstrative_antecedent_surface(),
        Some(ironsmith_core::DemonstrativeAntecedentSurface::Creature)
    );

    let power_tokens = lex_line("that creature had power 2 or less", 0)?;
    let PredicateAst::ItMatchedLastKnown(power_filter) = parse_predicate(&power_tokens)? else {
        panic!("expected a last-known tagged-object predicate");
    };
    assert!(matches!(
        power_filter.power,
        Some(ironsmith_core::FilterComparison::LessThanOrEqual(2))
    ));
    assert_eq!(
        power_filter.demonstrative_antecedent_surface(),
        Some(ironsmith_core::DemonstrativeAntecedentSurface::Creature)
    );
    Ok(())
}

#[test]
fn parse_predicate_rejects_entered_from_zone_as_bare_it_matches() {
    // "entered from <zone>" is zone-motion provenance the object-filter
    // grammar cannot model. Absorbing such a demonstrative descriptor into a
    // bare it-matches filter silently drops the "entered from" constraint
    // (Grist / Prized Amalgam-style origin clauses belong to the trigger).
    for text in [
        "If it entered from your graveyard",
        "If that creature entered from a graveyard",
        "If it entered the battlefield from your graveyard",
    ] {
        let tokens = lex_line(text, 0).expect("entered-from predicate should lex");
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens));
        assert!(
            !matches!(
                &parsed,
                Ok(PredicateAst::ItMatches(_) | PredicateAst::ItMatchedLastKnown(_))
            ),
            "'{text}' must not be absorbed into a bare it-matches filter, got {parsed:?}"
        );
    }
}

#[test]
fn exiled_source_state_is_a_zone_predicate() -> Result<(), CardTextError> {
    assert_eq!(
        parse_predicate(&lex_line("it's exiled", 0)?)?,
        PredicateAst::ItMatches(ObjectFilter::default().in_zone(Zone::Exile))
    );
    assert_eq!(
        parse_predicate_for_source("Semantic Probe", "If it's exiled")?,
        PredicateAst::ItMatches(ObjectFilter::default().in_zone(Zone::Exile))
    );
    for text in ["If this card is exiled", "If this card is in exile"] {
        assert_eq!(
            parse_predicate_for_source("Semantic Probe", text)?,
            PredicateAst::Source(SourcePredicateAst::SourceIsInZone(Zone::Exile))
        );
    }
    Ok(())
}

#[test]
fn intrinsic_counter_condition_rejects_other_subjects_and_extra_actions() {
    for text in [
        "it has five or more +1/+1 counters on it",
        "this creature has exactly five +1/+1 counters on it",
    ] {
        let tokens = lex_line(text, 0).unwrap();
        assert!(
            parse_intrinsic_source_counter_condition(&tokens).is_some(),
            "{text}"
        );
    }
    for text in [
        "that creature has five or more +1/+1 counters on it",
        "it has five or more +1/+1 counters on that creature",
        "it has five or more +1/+1 counters on it and pay {2}",
    ] {
        let tokens = lex_line(text, 0).unwrap();
        assert!(
            parse_intrinsic_source_counter_condition(&tokens).is_none(),
            "{text}"
        );
    }
}

#[test]
fn discarded_cost_card_type_predicates_keep_cost_reference_and_negation()
-> Result<(), CardTextError> {
    for (text, negated) in [
        ("the discarded card was a land card", false),
        ("the discarded card wasn't a land card", true),
        ("discarded card was not a land card", true),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate = parse_predicate(&tokens)?;
        let predicate = if negated {
            let PredicateAst::Not(inner) = predicate else {
                panic!("missing negation: {text}");
            };
            *inner
        } else {
            predicate
        };
        let PredicateAst::TaggedMatches(tag, filter) = predicate else {
            panic!("wrong predicate: {text}");
        };
        assert_eq!(
            tag.as_str(),
            crate::tag::CompilerReferenceTag::DiscardedCost.as_str()
        );
        assert_eq!(filter.card_types, vec![crate::types::CardType::Land]);
        assert_eq!(
            filter.zone, None,
            "cost characteristics are independent of zone"
        );
    }
    Ok(())
}

#[test]
fn parse_predicate_tron_control_conjunction_keeps_compound_urzas_subtypes()
-> Result<(), CardTextError> {
    for (text, left_subtype, right_subtype) in [
        (
            "If you control an Urza's Mine and an Urza's Power-Plant",
            Subtype::Mine,
            Subtype::PowerPlant,
        ),
        (
            "If you control an Urza's Power-Plant and an Urza's Tower",
            Subtype::PowerPlant,
            Subtype::Tower,
        ),
        (
            "If you control an Urza's Mine and an Urza's Tower",
            Subtype::Mine,
            Subtype::Tower,
        ),
    ] {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&predicate_tokens_after_if(&tokens))?;
        let PredicateAst::And(left, right) = parsed else {
            panic!("expected conjoined control predicate for {text}: {parsed:#?}");
        };
        for (side, subtype) in [(left, left_subtype), (right, right_subtype)] {
            let PredicateAst::Player(PlayerPredicateAst::PlayerControls { filter, .. }) = *side
            else {
                panic!("expected control predicate for {text}");
            };
            assert!(filter.subtypes.is_empty(), "{text}: {filter:#?}");
            assert_eq!(
                filter.all_subtypes,
                vec![Subtype::Urzas, subtype],
                "{text}: {filter:#?}"
            );
        }
    }
    Ok(())
}

#[test]
fn strict_hand_comparison_retains_the_authored_operand_for_difference() {
    let tokens = lex_line("If you have fewer than seven cards in hand", 0).unwrap();
    let predicate = parse_predicate(&predicate_tokens_after_if(&tokens)).unwrap();
    assert!(matches!(
        predicate,
        PredicateAst::ValueComparison {
            left: Value::CardsInHand(PlayerFilter::You),
            operator: crate::effect::ValueComparisonOperator::LessThan,
            right: Value::Fixed(7),
        }
    ));
}

#[test]
fn strict_hand_comparisons_preserve_existential_player_group_scopes() {
    let tokens = lex_line("If an opponent has fewer than three cards in hand", 0).unwrap();
    assert!(matches!(
        parse_predicate(&predicate_tokens_after_if(&tokens)).unwrap(),
        PredicateAst::Player(PlayerPredicateAst::PlayerCardsInHandOrFewer {
            player: PlayerAst::Opponent,
            count: 2
        })
    ));
}

#[test]
fn a_ring_choice_predicate_authenticates_the_source_and_keeps_historical_choice_semantics() {
    for (name, text) in [
        (
            "Aragorn, Company Leader",
            "you chose a creature other than Aragorn as your Ring-bearer",
        ),
        (
            "Gandalf, Friend of the Shire",
            "you chose a creature other than Gandalf as your Ring-bearer",
        ),
        (
            "Ring witness",
            "you chose a creature other than this creature as your Ring-bearer",
        ),
    ] {
        assert_eq!(
            parse_predicate_for_source(name, text).unwrap(),
            PredicateAst::Triggering(TriggeringPredicateAst::YouChoseAnotherRingBearer)
        );
    }
    assert!(
        parse_predicate_for_source(
            "Ring witness",
            "you chose a creature other than Unknown Creature as your Ring-bearer"
        )
        .is_err()
    );
}

#[test]
fn dynamic_life_conditions_keep_strictness_offsets_and_article_player_scope() {
    for (text, operator, right) in [
        (
            "If your life total is greater than your starting life total",
            ValueComparisonOperator::GreaterThan,
            Value::StartingLifeTotal(PlayerFilter::You),
        ),
        (
            "If your life total is less than your starting life total",
            ValueComparisonOperator::LessThan,
            Value::StartingLifeTotal(PlayerFilter::You),
        ),
        (
            "If your life total is at least 10 greater than your starting life total",
            ValueComparisonOperator::GreaterThanOrEqual,
            Value::Add(
                Box::new(Value::StartingLifeTotal(PlayerFilter::You)),
                Box::new(Value::Fixed(10)),
            ),
        ),
    ] {
        assert_eq!(
            parse_predicate_for_source("Life condition witness", text).unwrap(),
            PredicateAst::ValueComparison {
                left: Value::LifeTotal(PlayerFilter::You),
                operator,
                right
            }
        );
    }
    assert_eq!(
        parse_predicate_for_source(
            "Life condition witness",
            "If a player's life total is less than or equal to half their starting life total"
        )
        .unwrap(),
        PredicateAst::Player(PlayerPredicateAst::PlayerLifeAtMostHalfStartingLifeTotal {
            player: PlayerAst::Any
        }),
    );
    assert_eq!(
        parse_predicate_for_source(
            "Life condition witness",
            "If an opponent's life total is less than half their starting life total"
        )
        .unwrap(),
        PredicateAst::Player(
            PlayerPredicateAst::PlayerLifeLessThanHalfStartingLifeTotal {
                player: PlayerAst::Opponent
            }
        ),
    );
}

#[test]
fn ring_bearer_control_predicate_keeps_the_typed_designation() {
    let predicate =
        parse_predicate_for_source("Dúnedain Rangers", "you don't control a Ring-bearer").unwrap();
    let debug = format!("{predicate:?}");
    assert!(debug.contains("ring_bearer: true"), "{debug}");
    assert!(debug.contains("PlayerControlsNo"), "{debug}");
}

#[test]
fn referenced_characteristics_keep_current_and_historical_frames_distinct()
-> Result<(), CardTextError> {
    let cases = [
        ("that creature is 1/1", false),
        ("it had no counters on it", true),
        ("it didn't have decayed", true),
        ("its power was different from its base power", true),
        ("an Aura you controlled was attached to it", true),
        ("they were a creature", true),
    ];
    for (text, past) in cases {
        let tokens = lex_line(text, 0)?;
        let parsed = parse_predicate(&tokens)?;
        let filter = match (&parsed, past) {
            (PredicateAst::ItMatches(filter), false)
            | (PredicateAst::ItMatchedLastKnown(filter), true) => filter,
            _ => panic!("wrong time frame for {text}: {parsed:?}"),
        };
        if text.contains("1/1") {
            assert_eq!(filter.power, Some(crate::filter::Comparison::Equal(1)));
            assert_eq!(filter.toughness, Some(crate::filter::Comparison::Equal(1)));
        } else if text.contains("no counters") {
            assert_eq!(
                filter.without_counter,
                Some(crate::filter::CounterConstraint::Any)
            );
        } else if text.contains("decayed") {
            assert_eq!(filter.excluded_ability_markers, vec!["decayed".to_string()]);
        } else if text.contains("base power") {
            assert_eq!(
                filter.power_comparison_to_base,
                Some(ValueComparisonOperator::NotEqual)
            );
        } else if text.contains("Aura") {
            let attachment = filter.with_attached_object.as_ref().unwrap();
            assert_eq!(attachment.controller, Some(PlayerFilter::You));
            assert!(attachment.subtypes.contains(&Subtype::Aura));
        }
    }
    for text in [
        "that creature is 1/unknown",
        "its power was different from their life",
        "they were a player",
    ] {
        let tokens = lex_line(text, 0)?;
        assert!(parse_predicate(&tokens).is_err(), "{text}");
    }
    Ok(())
}

#[test]
fn passive_was_blocked_history_does_not_mean_the_object_declared_a_block()
-> Result<(), CardTextError> {
    let tokens = lex_line("it was blocked this turn", 0)?;
    let PredicateAst::ItMatches(filter) = parse_predicate(&tokens)? else {
        panic!("past combat query")
    };
    assert!(filter.was_blocked_this_turn);
    assert!(!filter.blocked_this_turn);
    assert!(
        !filter.blocked,
        "current combat state is insufficient after combat ends"
    );
    Ok(())
}

#[test]
fn untyped_counter_absence_preserves_present_or_past_tense() -> Result<(), CardTextError> {
    for (text, frame) in [
        ("it has no counters on it", "current"),
        ("this creature has no counters on it", "source"),
        ("it had no counters on it", "past"),
        ("that creature had no counters on it", "past"),
    ] {
        let tokens = lex_line(text, 0)?;
        let predicate = parse_predicate(&tokens)?;
        let filter = match (&predicate, frame) {
            (PredicateAst::ItMatches(filter), "current")
            | (PredicateAst::Source(SourcePredicateAst::SourceMatches(filter)), "source")
            | (PredicateAst::ItMatchedLastKnown(filter), "past") => filter,
            _ => panic!("wrong frame for {text}: {predicate:?}"),
        };
        assert_eq!(
            filter.without_counter,
            Some(crate::filter::CounterConstraint::Any)
        );
    }
    Ok(())
}

#[test]
fn monarch_at_turn_begin_is_a_historical_predicate_not_current_designation() {
    for (text, player) in [
        ("you were the monarch as the turn began", PlayerAst::You),
        (
            "that player was the monarch as the turn began",
            PlayerAst::That,
        ),
    ] {
        let tokens = crate::lexer::lex_line(text, 0).unwrap();
        assert_eq!(
            parse_predicate(&tokens).unwrap(),
            PredicateAst::Player(PlayerPredicateAst::PlayerWasMonarchAtTurnStart { player })
        );
    }
    let tokens = crate::lexer::lex_line("you are the monarch", 0).unwrap();
    assert_eq!(
        parse_predicate(&tokens).unwrap(),
        PredicateAst::Player(PlayerPredicateAst::PlayerIsMonarch {
            player: PlayerAst::You
        })
    );
    let tokens = crate::lexer::lex_line("you were the monarch during an unknown time", 0).unwrap();
    assert!(parse_predicate(&tokens).is_err());
}

#[test]
fn foretold_spell_predicate_is_distinct_from_exile_and_payment() -> Result<(), CardTextError> {
    let tokens = lex_line("If this spell was foretold", 0)?;
    assert_eq!(parse_predicate(&predicate_tokens_after_if(&tokens))?, PredicateAst::ThisSpellWasForetold);
    for text in ["If this spell was cast from exile", "If this spell was kicked"] {
        let tokens = lex_line(text, 0)?;
        assert!(!matches!(parse_predicate(&predicate_tokens_after_if(&tokens))?, PredicateAst::ThisSpellWasForetold));
    }
    Ok(())
}

#[test]
fn suspected_predicates_distinguish_source_pronoun_and_paid_history() {
    for text in ["it's suspected", "it is suspected", "any of them are suspected"] {
        let predicate = parse_predicate(&lex_line(text, 0).unwrap()).unwrap();
        assert!(matches!(predicate, PredicateAst::ItMatches(filter) if filter.suspected), "{text}");
    }
    assert!(matches!(parse_predicate(&lex_line("this creature is suspected", 0).unwrap()).unwrap(), PredicateAst::Source(SourcePredicateAst::SourceSuspected)));
    let predicate = parse_predicate(&lex_line("the sacrificed creature was suspected", 0).unwrap()).unwrap();
    assert!(matches!(predicate, PredicateAst::TaggedMatchedLastKnown(tag, filter) if filter.suspected && tag.as_str() == crate::tag::CompilerReferenceTag::AdditionalCostObject.as_str()));
}

#[test]
fn alternative_payment_tails_consume_and_preserve_the_temporal_bound() -> Result<(), CardTextError> {
    for text in ["her sneak cost was paid this turn", "this creature's sneak cost was paid this turn"] {
        assert_eq!(parse_predicate(&lex_line(text, 0)?)?, PredicateAst::ThisSpellPaidLabel(
            crate::cost::OptionalCostRef::from("Sneak").this_turn()));
    }
    for text in ["her sneak cost was paid last turn", "her sneak cost was paid this turn or last turn",
        "her sneak cost was paid instead discard your hand"] {
        assert!(advanced::parse_paid_cost_label_predicate(&lex_line(text, 0)?).is_none());
    }
    Ok(())
}

#[test]
fn public_paid_predicate_reader_rejects_tokens_hidden_by_word_projection() -> Result<(), CardTextError> {
    for text in [
        "her sneak cost was paid {R} this turn",
        "her sneak cost was paid this turn {R}",
        "her sneak cost was paid (this turn)",
        "her sneak cost was paid: this turn",
        "her sneak cost was paid this; turn",
        "her sneak cost was paid this turn;",
        "her sneak: cost was paid this turn",
        "her sneak cost was paid this turn)",
    ] {
        assert!(parse_predicate(&lex_line(text, 0)?).is_err(), "{text}");
    }
    for text in ["her sneak cost was paid this turn.", "her sneak cost was paid this turn,"] {
        assert_eq!(parse_predicate(&lex_line(text, 0)?)?, PredicateAst::ThisSpellPaidLabel(
            crate::cost::OptionalCostRef::from("Sneak").this_turn()));
    }
    for text in ["her sneak cost wasn't paid this turn", "her sneak cost was not paid this turn"] {
        assert_eq!(parse_predicate(&lex_line(text, 0)?)?, PredicateAst::Not(Box::new(PredicateAst::ThisSpellPaidLabel(
            crate::cost::OptionalCostRef::from("Sneak").this_turn()))));
    }
    Ok(())
}

#[test]
fn activation_threshold_requires_the_exact_ability_current_turn_and_complete_predicate() {
    for (word, count) in [("four", 4), ("7", 7)] {
        let tokens = lex_line(&format!("this ability has been activated {word} or more times this turn"), 0).unwrap();
        assert_eq!(super::parse_this_ability_activation_count_predicate(&tokens),
            Some(PredicateAst::TurnEvents(TurnEventPredicateAst::ThisAbilityActivatedThisTurnAtLeast(count))));
        assert_eq!(parse_predicate(&tokens).unwrap(),
            PredicateAst::TurnEvents(TurnEventPredicateAst::ThisAbilityActivatedThisTurnAtLeast(count)));
    }
    for text in [
        "this ability has resolved four or more times this turn",
        "an ability has been activated four or more times this turn",
        "this ability has been activated four or more times last turn",
        "this ability has been activated four or more times this turn or was copied",
    ] {
        assert!(super::parse_this_ability_activation_count_predicate(&lex_line(text, 0).unwrap()).is_none(), "{text}");
    }
}
#[test]
fn named_cast_history_conjoins_with_the_current_spells_cast_origin() {
    for pronoun in ["you've", "youve", "you have"] {
        let text = format!("this spell was cast from your hand and {pronoun} cast another spell named Approach of the Second Sun this game");
        let tokens = crate::lexer::lex_line(&text, 0).unwrap();
        let predicate = super::parse_predicate(&tokens).unwrap();
        let crate::cards::builders::PredicateAst::And(left, right) = predicate else {
            panic!("expected conjunction: {predicate:?}");
        };
        assert_eq!(*left, hand_origin(false, false));
        let crate::cards::builders::PredicateAst::Bound(condition) = *right else {
            panic!("expected bound named-cast predicate: {right:?}");
        };
        assert!(matches!(*condition, crate::ConditionExpr::YouCastSpellNamedThisGameAtLeast {
            name: Some(ref name), count: 1, excluding_source: true,
        } if name.eq_ignore_ascii_case("Approach of the Second Sun")));
    }
}


#[test]
fn coordinated_card_types_share_the_trailing_card_noun() {
    let tokens = crate::lexer::lex_line("it is an instant or sorcery card", 0).unwrap();
    let PredicateAst::Or(left, right) = parse_predicate(&tokens).unwrap() else {
        panic!("expected two card-type alternatives");
    };
    for (branch, expected) in [(left, CardType::Instant), (right, CardType::Sorcery)] {
        let PredicateAst::ItMatches(filter) = *branch else { panic!("expected object predicate"); };
        assert_eq!(filter.card_types, vec![expected]);
        assert!(filter.use_face_up_characteristics);
        assert!(filter.nontoken);
    }
}

#[test]
fn demonstrative_greater_power_than_source_preserves_the_comparison() -> Result<(), CardTextError> {
    for text in [
        "that creature has greater power than this creature",
        "it has greater power than this creature",
    ] {
        let tokens = lex_line(text, 0)?;
        let PredicateAst::ItMatches(filter) = parse_predicate(&tokens)? else {
            panic!("expected object comparison: {text}");
        };
        assert_eq!(
            filter.power,
            Some(crate::filter::Comparison::GreaterThanExpr(Box::new(Value::SourcePower))),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn singular_counter_placement_receipt_keeps_the_referenced_recipient() {
    for text in [
        "you put a +1/+1 counter on it this way",
        "you put +1/+1 counter on it this way",
        "you put a menace counter on that creature this way",
    ] {
        let predicate = parse_predicate(&lex_line(text, 0).unwrap()).unwrap();
        let PredicateAst::ValueComparison {
            left: Value::PendingPriorEffectMetric(query),
            operator: ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(1),
        } = predicate else { panic!("{text}: {predicate:?}"); };
        assert_eq!(query.metric, ironsmith_core::EffectMetric::CountersPut);
        assert_eq!(query.action, Some(ironsmith_core::PriorEffectAction::CountersPut));
        assert_eq!(query.counter_type, Some(if text.contains("menace") { CounterType::Menace } else { CounterType::PlusOnePlusOne }));
        let filter = query.filter.unwrap();
        assert!(filter.tagged_constraints.iter().any(|constraint|
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()),
            "the recipient must be an identity reference, not a broad creature filter: {filter:?}");
    }
}

#[test]
fn custom_identity_had_reads_historical_evidence_without_performing_a_program() -> Result<(), CardTextError> {
    let tokens=lex_line("If it had custom keyword \"growwise\"",0)?;
    let PredicateAst::ItMatchedLastKnown(filter)=parse_predicate(&predicate_tokens_after_if(&tokens))? else {panic!("expected historical membership");};
    assert_eq!(filter.ability_markers,vec!["growwise"]);
    Ok(())
}
