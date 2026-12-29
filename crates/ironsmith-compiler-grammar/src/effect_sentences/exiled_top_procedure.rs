//! Exiled-collection procedures composed statement by statement.
//!
//! "Exile the top five cards of your library. You may cast spells with mana
//! value 3 or less from among them without paying their mana costs. Then put
//! the rest into your graveyard." is an exile statement that binds the exiled
//! collection, followed by statements over it: casting from among the
//! collection, putting some of it onto the battlefield, partitioning what was
//! not cast, or a permission to play the exiled card this turn with an event
//! that follows it. The exile sentence is the ordinary sentence grammar's,
//! whose exile-top action already tags the collection; this module carries that
//! tag to the sentences that follow, as [`super::looked_procedure`] carries a
//! viewed group.

use super::dispatch_entry::SentenceInput;
use super::sequence_rules::generic_subject_verb_sequences::exile_permission_followups::rebind_permission_tag;
use super::sequence_rules::generic_subject_verb_sequences::exiled_collections::{
    find_exiled_top_collection_tag, parse_collection_cast_filter,
    parse_exile_top_then_put_from_among_tokens, parse_remaining_exiled_partition,
};
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::{
    CardTextError, ConditionalEffectAst, DelayedEffectAst, EffectAst, GrantActionAst,
    IfResultPredicate, ObjectChoiceEffectAst, ObjectFilter, PlayerAst, SubjectVerbActionAst,
    SubjectVerbEffectAst, TriggerSpec,
};
use crate::grammar::effects::{
    ExilePermissionFollowupKind, clause_dispatch_shapes, parse_exile_permission_followup_shape,
};
use crate::lexer::OwnedLexToken;
use crate::permission_helpers::parse_cast_or_play_tagged_clause;
use crate::tag::TagKey;
use crate::target::{PlayerFilter, TaggedObjectConstraint, TaggedOpbjectRelation};
use crate::types::CardType;
use crate::util::helper_tag_for_tokens;
use crate::zone::Zone;

/// What has been said about the exiled collection so far.
enum Statements {
    FilteredResults,
    /// Only the exile.
    None,
    /// Some of the collection was cast; the rest may still be partitioned.
    Cast { chosen: TagKey, partitioned: bool },
    /// Some of the collection was put onto the battlefield.
    Battlefield,
    /// The exiled card may be played this turn; the event that follows it is
    /// awaited, and the permission is spelled with it.
    Permission(EffectAst),
    /// The permission and its event were spelled.
    PermissionWithEvent,
    /// "Choose one [of them]." selected one exiled card; the permission over
    /// "that card" is awaited.
    Chosen,
}

/// "Choose one [of them / of those cards]." over the exiled collection.
fn choose_one_statement(sentence: &SentenceInput) -> bool {
    use winnow::Parser as _;
    crate::grammar::primitives::probe_all(
        crate::lexer::trim_lexed_commas(sentence.lowered()),
        (
            crate::grammar::primitives::phrase(&["choose", "one"]),
            winnow::combinator::opt(crate::grammar::primitives::any_phrase(&[
                &["of", "them"],
                &["of", "those", "cards"],
            ])),
            crate::grammar::primitives::sentence_end(),
        )
            .void(),
        "exiled-collection-choose-one",
    )
    .is_some()
}

/// "You may cast Equipment spells this way without paying their mana
/// costs." (Nahiri, Forged in Fury): the play permission's free price,
/// limited to the named kind of spell.
fn free_cast_rider_filter(sentence: &SentenceInput) -> Result<Option<ObjectFilter>, CardTextError> {
    let tokens = crate::lexer::trim_lexed_commas(sentence.lowered());
    let Some(((), rest)) = crate::grammar::primitives::parse_prefix(
        tokens,
        crate::grammar::primitives::phrase(&["you", "may", "cast"]),
    ) else {
        return Ok(None);
    };
    let Some((filter_end, (), after)) = crate::grammar::primitives::find_prefix(rest, || {
        crate::grammar::primitives::phrase(&[
            "spells", "this", "way", "without", "paying", "their", "mana", "costs",
        ])
    }) else {
        return Ok(None);
    };
    if !after.iter().all(OwnedLexToken::is_period) || filter_end == 0 {
        return Ok(None);
    }
    crate::object_filters::parse_object_filter(&rest[..filter_end], false).map(Some)
}

/// The exiled collection an exile statement bound, and the statements made
/// over it so far.
pub(super) struct ExiledTopGroup {
    effects: Vec<EffectAst>,
    tag: TagKey,
    /// The exile sentence's tokens: the battlefield statement reads the exile
    /// and itself as one clause.
    first_tokens: Vec<OwnedLexToken>,
    statements: Statements,
    pub(super) first_sentence: usize,
    pub(super) consumed: usize,
}

/// "You may cast <count> <filter> spells [with mana value N or less] from
/// among them without paying their mana costs."
fn cast_collection(
    sentence: &SentenceInput,
    exiled: &TagKey,
) -> Result<Option<(Vec<EffectAst>, TagKey)>, CardTextError> {
    let Some(shape) =
        clause_dispatch_shapes::parse_cast_tagged_collection_shape(sentence.lowered())
    else {
        return Ok(None);
    };
    let Some(mut filter) = parse_collection_cast_filter(&shape)? else {
        return Ok(None);
    };
    let mut cast = EffectAst::subject_verb_cast_tagged(
        crate::tag::CompilerReferenceTag::It.bind(),
        PlayerAst::You,
        false,
        false,
        true,
        None,
    );
    if let Some(cap) = &shape.total_mana_value
        && let EffectAst::SubjectVerb(effect) = &mut cast
        && let SubjectVerbActionAst::Stack(
            crate::cards::builders::StackActionAst::CastTagged { required_spell, .. },
        ) = &mut effect.action
    {
        // Measure the proposed spells on the stack, before adding the
        // exile zone and collection membership requirements for selection.
        let mut requirement = filter.clone();
        requirement.target_set_aggregate_constraint = Some(Box::new(
            crate::effect::ChoiceAggregateConstraint::total_mana_value_at_most(cap.clone()),
        ));
        *required_spell = Some(requirement);
        filter.castable_face_match = true;
    }
    filter.zone = Some(Zone::Exile);
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: exiled.clone(),
        relation: TaggedOpbjectRelation::IsTaggedObject,
    });
    let chosen_tag = helper_tag_for_tokens(sentence.lowered(), "cast_from_exiled_collection");
    let choose = match shape.total_mana_value.clone() {
        // "any number of spells with total mana value 10 or less" (Primeval
        // Spawn): the chosen spells' summed mana value is capped.
        Some(maximum) => EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
                filter,
                count: shape.count,
                player: PlayerAst::You,
                tag: crate::tag::TagRef::of(chosen_tag.clone()),
                constraint: crate::effect::ChoiceAggregateConstraint::total_mana_value_at_most(
                    maximum,
                ),
            },
        ),
        None => EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
            filter,
            count: shape.count,
            player: PlayerAst::You,
            tag: crate::tag::TagRef::of(chosen_tag.clone()),
            zone: Zone::Exile,
        }),
    };
    Ok(Some((
        vec![
            choose,
            EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                tag: crate::tag::TagRef::of(chosen_tag.clone()),
                effects: vec![cast],
            }),
        ],
        chosen_tag.key.clone(),
    )))
}

/// "You may play that card this turn.": the permission over the exiled card.
fn play_this_turn_permission(
    sentence: &SentenceInput,
    exiled: &TagKey,
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(permission) = parse_cast_or_play_tagged_clause(sentence.lowered())? else {
        return Ok(None);
    };
    let Some(permission) = rebind_permission_tag(permission, exiled.clone()) else {
        return Ok(None);
    };
    Ok(matches!(
        &permission,
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::Grants(
                GrantActionAst::GrantPlayTaggedUntilEndOfTurn { .. }
            ),
            ..
        })
    )
    .then_some(permission))
}

/// "When you exile a nonland card this way, ..." / "When you play that card
/// this turn, ...": the event that follows the permission, with its effects.
fn permission_event(
    sentence: &SentenceInput,
) -> Result<Option<(ExilePermissionFollowupKind, Vec<EffectAst>)>, CardTextError> {
    let Some(shape) = parse_exile_permission_followup_shape(sentence.lowered()) else {
        return Ok(None);
    };
    let effects = super::parse_effect_chain(shape.effect_tokens)?;
    Ok((!effects.is_empty()).then_some((shape.kind, effects)))
}

// Consecutive "for each ... exiled this way" clauses all quantify the
// original result, even when one of their actions creates another collection.
fn filtered_result(sentence: &SentenceInput, tag: &TagKey) -> Option<EffectAst> {
    use crate::cards::builders::{DamageActionAst, PredicateAst};
    use crate::effect::Value;
    let mut parsed = crate::grammar::primitives::probe_shape(
        super::search_library::parse_for_each_exiled_this_way_sentence(sentence.lowered()),
    ).flatten()?;
    let [EffectAst::ForEach(ForEachEffectAst::ForEachTagged { tag: reference, effects })] =
        parsed.as_mut_slice() else { return None };
    let [EffectAst::Conditionals(ConditionalEffectAst::Conditional {
        predicate: PredicateAst::ItMatchedLastKnown(filter),
        if_true,
        if_false,
    })] = effects.as_mut_slice() else { return None };
    if !if_false.is_empty() {
        return None;
    }
    *reference = crate::tag::TagRef::of(tag.clone());
    // A single source dealing 1 damage to each opponent per matching
    // card deals that much damage in one event to each opponent.
    fn scale_damage(effects: &mut [EffectAst], count: &Value) -> bool {
        match effects {
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(
                    DamageActionAst::DealDamage { amount, .. }
                    | DamageActionAst::DealDamageEqualToPower { amount, .. }
                    | DamageActionAst::DealDamageToRecipients { amount, .. }
                ), ..
            })] if matches!(amount, Value::Fixed(1)) => {
                *amount = count.clone();
                true
            }
            [EffectAst::ForEach(
                ForEachEffectAst::ForEachPlayersFiltered { effects, .. }
                | ForEachEffectAst::ForEachOpponent { effects }
            )] =>
                scale_damage(effects, count),
            _ => false,
        }
    }
    let words = crate::lexer::token_word_refs(sentence.lowered());
    if words.ends_with(&["deals", "1", "damage", "to", "each", "opponent"])
        && !words.contains(&"it")
        && scale_damage(if_true, &Value::TaggedSnapshotCount {
            tag: tag.clone(),
            filter: filter.clone(),
        })
    {
        return if_true.pop();
    }
    parsed.pop()
}

/// Open a procedure at an exile-top sentence when the next sentence makes a
/// statement over the exiled collection.
pub(super) fn open(
    sentences: &[SentenceInput],
    sentence_idx: usize,
) -> Result<Option<ExiledTopGroup>, CardTextError> {
    let Some(sentence) = sentences.get(sentence_idx) else {
        return Ok(None);
    };
    let Some(next) = sentences.get(sentence_idx + 1) else {
        return Ok(None);
    };
    let Some(effects) = crate::grammar::primitives::probe_shape(
        super::parse_effect_sentence_lexed(sentence.lowered()),
    ) else {
        return Ok(None);
    };
    let Some(tag) = find_exiled_top_collection_tag(&effects) else {
        return Ok(None);
    };
    let following = sentences.get(sentence_idx + 2);
    let continues = (effects.len() == 1
        && choose_one_statement(next)
        && following.is_some_and(|following| {
            crate::grammar::primitives::probe_shape(play_this_turn_permission(following, &tag))
                .flatten()
                .is_some()
        }))
        || (effects.len() == 1
            && following.is_some_and(|following| {
                matches!(free_cast_rider_filter(following), Ok(Some(_)))
            })
            && crate::grammar::primitives::probe_shape(play_this_turn_permission(next, &tag))
                .flatten()
                .is_some())
        || filtered_result(next, &tag).is_some()
        || cast_collection(next, &tag)?.is_some()
        || parse_exile_top_then_put_from_among_tokens(sentence.lowered(), next.lowered())?
            .is_some()
        || (effects.len() == 1
            && sentences
                .get(sentence_idx + 2)
                .is_some_and(|following| matches!(permission_event(following), Ok(Some(_))))
            && crate::grammar::primitives::probe_shape(play_this_turn_permission(next, &tag))
                .flatten()
                .is_some());
    if !continues {
        return Ok(None);
    }
    Ok(Some(ExiledTopGroup {
        effects,
        tag,
        first_tokens: sentence.lowered().to_vec(),
        statements: Statements::None,
        first_sentence: sentence_idx,
        consumed: 1,
    }))
}

/// Continue an open procedure with the next sentence. Returns false, leaving
/// the group untouched, when the sentence is not one of its statements.
pub(super) fn continue_with(
    group: &mut ExiledTopGroup,
    sentence: &SentenceInput,
) -> Result<bool, CardTextError> {
    if matches!(&group.statements, Statements::None | Statements::FilteredResults)
        && let Some(action) = filtered_result(sentence, &group.tag)
    {
        group.effects.push(action);
        group.statements = Statements::FilteredResults;
        group.consumed += 1;
        return Ok(true);
    }
    match &group.statements {
        Statements::FilteredResults => return Ok(false),
        Statements::None if group.effects.len() == 1 && choose_one_statement(sentence) => {
            let chosen = helper_tag_for_tokens(sentence.lowered(), "exiled_choice");
            let mut filter = ObjectFilter::tagged(group.tag.clone());
            filter.zone = Some(Zone::Exile);
            group.effects.push(EffectAst::ObjectChoices(
                ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
                    filter,
                    count: crate::cards::builders::ChoiceCount::exactly(1),
                    player: PlayerAst::You,
                    tag: crate::tag::TagRef::of(chosen.clone()),
                    zone: Zone::Exile,
                },
            ));
            group.tag = chosen.key.clone();
            group.statements = Statements::Chosen;
        }
        Statements::Chosen => {
            let Some(permission) = crate::grammar::primitives::probe_shape(
                play_this_turn_permission(sentence, &group.tag),
            )
            .flatten() else {
                return Ok(false);
            };
            group.statements = Statements::Permission(permission);
        }
        Statements::None => {
            if let Some((effects, chosen)) = cast_collection(sentence, &group.tag)? {
                group.effects.extend(effects);
                group.statements = Statements::Cast {
                    chosen,
                    partitioned: false,
                };
            } else if let Some(effects) =
                parse_exile_top_then_put_from_among_tokens(&group.first_tokens, sentence.lowered())?
            {
                // The battlefield statement reads the exile and itself as one
                // clause and spells the exile itself.
                group.effects = effects;
                group.statements = Statements::Battlefield;
            } else if group.effects.len() == 1
                && let Some(permission) = crate::grammar::primitives::probe_shape(
                    play_this_turn_permission(sentence, &group.tag),
                )
                .flatten()
            {
                group.statements = Statements::Permission(permission);
            } else {
                return Ok(false);
            }
        }
        Statements::Cast {
            chosen,
            partitioned: false,
        } => {
            let Some(partition) =
                parse_remaining_exiled_partition(sentence.lowered(), &group.tag, chosen)?
            else {
                return Ok(false);
            };
            let chosen = chosen.clone();
            if sentence
                .lowered()
                .first()
                .is_some_and(|token| token.is_word("then"))
            {
                group.effects.push(EffectAst::SourceSentence {
                    effects: partition,
                    leading_then: true,
                    starting_with_controller: false,
                });
            } else {
                group.effects.extend(partition);
            }
            group.statements = Statements::Cast {
                chosen,
                partitioned: true,
            };
        }
        Statements::Permission(_) if matches!(free_cast_rider_filter(sentence), Ok(Some(_))) => {
            let Some(mut filter) = free_cast_rider_filter(sentence)? else {
                return Ok(false);
            };
            let Statements::Permission(permission) =
                std::mem::replace(&mut group.statements, Statements::PermissionWithEvent)
            else {
                unreachable!("matched a pending permission");
            };
            group.effects.push(permission);
            // The free price applies to the matching spells cast through the
            // permission just granted: narrow the exiled card to that kind
            // and grant the free cast over the narrowed set.
            let free_tag = helper_tag_for_tokens(sentence.lowered(), "free_cast_this_way");
            filter.zone = Some(Zone::Exile);
            filter.tagged_constraints.push(TaggedObjectConstraint {
                tag: group.tag.clone(),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            });
            group.effects.push(EffectAst::subject_verb_tag_matching_objects(
                filter,
                vec![Zone::Exile],
                crate::tag::TagRef::of(free_tag.clone()),
            ));
            group.effects.push(
                EffectAst::subject_verb_grant_play_tagged_until_end_of_turn_with_optional_surface(
                    crate::tag::TagRef::of(free_tag),
                    PlayerAst::Implicit,
                    false,
                    true,
                    ironsmith_core::value_model::ManaSpendMode::Normal,
                    None,
                ),
            );
        }
        Statements::Permission(_) => {
            let Some((kind, followup_effects)) = permission_event(sentence)? else {
                return Ok(false);
            };
            let Statements::Permission(permission) =
                std::mem::replace(&mut group.statements, Statements::PermissionWithEvent)
            else {
                unreachable!("matched a pending permission");
            };
            match kind {
                ExilePermissionFollowupKind::ReflexiveExileNonland => {
                    group
                        .effects
                        .push(EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
                            predicate: IfResultPredicate::AffectedObjectMatchesCardType {
                                card_type: CardType::Land,
                                negated: true,
                            },
                            effects: followup_effects,
                        }));
                    group.effects.push(permission);
                }
                ExilePermissionFollowupKind::DelayedPlayCard => {
                    group.effects.push(permission);
                    let tagged = ObjectFilter::tagged(group.tag.clone());
                    // "When you play a card this way" (Fires of Mount Doom)
                    // names a play made through the permission just granted,
                    // not any play of that card (Squee's own permission
                    // doesn't count): link the watcher to those exact grants.
                    let trigger = TriggerSpec::Either(
                        Box::new(TriggerSpec::SpellCast {
                            filter: Some(tagged.clone()),
                            mana_source_filter: None,
                            caster: PlayerFilter::You,
                            timing: None,
                            during_turn: None,
                            min_spells_this_turn: None,
                            exact_spells_this_turn: None,
                            from_not_hand: false,
                        }),
                        Box::new(TriggerSpec::PlayerPlaysLand {
                            player: PlayerFilter::You,
                            filter: tagged,
                        }),
                    );
                    let trigger =
                        TriggerSpec::PlayedOrCastThroughPreviousPermission(Box::new(trigger));
                    group.effects.push(EffectAst::Delayed(
                        DelayedEffectAst::DelayedTriggerThisTurn {
                            trigger,
                            effects: followup_effects,
                            one_shot: true,
                            until_end_of_combat: false,
                            attach_to_previous_ability: false,
                        },
                    ));
                }
            }
        }
        Statements::Cast {
            partitioned: true, ..
        }
        | Statements::Battlefield
        | Statements::PermissionWithEvent => return Ok(false),
    }
    group.consumed += 1;
    Ok(true)
}

/// The feature the registry programs these statements replace reported.
pub(super) fn feature_tag(group: &ExiledTopGroup) -> &'static str {
    match &group.statements {
        Statements::Cast {
            partitioned: true, ..
        } => "exiled-collection-cast-partition",
        Statements::Cast { .. } => "exiled-collection-cast-choice",
        Statements::Battlefield => "exiled-collection-battlefield",
        Statements::Permission(_) | Statements::PermissionWithEvent => "exile-play-event-followup",
        Statements::Chosen => "exiled-collection-choose-one",
        Statements::None | Statements::FilteredResults => "exiled-collection",
    }
}

/// Close the procedure: the exile, then its statements in order. A permission
/// whose event never arrived is spelled on its own.
pub(super) fn finish(group: ExiledTopGroup) -> Vec<EffectAst> {
    let mut effects = group.effects;
    if let Statements::Permission(permission) = group.statements {
        effects.push(permission);
    }
    effects
}
