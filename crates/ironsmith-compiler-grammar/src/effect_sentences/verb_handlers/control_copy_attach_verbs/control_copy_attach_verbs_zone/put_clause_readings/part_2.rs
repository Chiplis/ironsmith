//! Readers 2 of 2 of the registry in the parent module.

use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use super::*;

/// "put that card onto the battlefield": the authored back-reference noun of
/// a singular tagged object, kept as presentation metadata so the move renders
/// the same noun instead of the bare pronoun.
fn singular_card_reference_surface(
    tokens: &[OwnedLexToken],
) -> Option<ironsmith_core::SearchResultReferenceSurface> {
    matches!(
        crate::lexer::token_word_refs(crate::util::trim_edge_punctuation_tokens(tokens)).as_slice(),
        ["that", "card"]
    )
    .then_some(ironsmith_core::SearchResultReferenceSurface::ThatCard)
}

/// Fixed source/tag references have no production that consumes mana tokens
/// or internal punctuation. Their word-only recognizers cannot establish raw
/// token ownership. Number tokens remain words; ordinary object filters retain
/// their own typed numeric/mana-qualification grammar.
fn validate_fixed_entry_reference_tokens(
    tokens: &[OwnedLexToken],
    target: &TargetAst,
) -> Result<(), CardTextError> {
    let fixed = match target {
        TargetAst::Source(_) | TargetAst::Tagged(..) => true,
        TargetAst::Object(filter, ..) => filter.source || !filter.tagged_constraints.is_empty(),
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, ..) => {
            return validate_fixed_entry_reference_tokens(tokens, inner);
        }
        _ => false,
    };
    if fixed && crate::util::trim_edge_punctuation_tokens(tokens).iter()
        .any(|token| token.as_word().is_none())
    {
        return Err(CardTextError::ParseError(
            "unsupported token in fixed battlefield-entry source reference".into(),
        ));
    }
    Ok(())
}

pub(super) fn read_tagged_into_hand(
    input: &PutClause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let player = input.player;
    // "Put N of them into your hand and the rest on the bottom of your library in any order."
    // "Put N of them into your hand and the rest into your graveyard."
    // The chooser is typically the player whose hand is referenced.
    if let Some(put_shape) = cca_shapes::parse_tagged_into_hand_shape(tokens) {
        if put_shape.rest_destination == Some(cca_shapes::RestDestinationShape::BottomOfLibrary)
            && let Some(choice_count) = put_shape.count
            && let Some(bottom_order) = put_shape.bottom_order
        {
            let dest_player = cca_shapes::parse_destination_player(tokens).unwrap_or(player);
            let looked_tag = crate::util::helper_tag_for_tokens(tokens, "looked");
            let chosen_tag = crate::util::helper_tag_for_tokens(tokens, "chosen");

            return Ok(Some(EffectAst::Sequence {
                effects: EffectAst::compose_put_some_into_hand_rest_on_bottom_of_library(
                    dest_player,
                    choice_count,
                    crate::tag::TagRef::of(looked_tag),
                    crate::tag::TagRef::of(chosen_tag),
                    bottom_order,
                ),
            }));
        }

        if put_shape.rest_destination == Some(cca_shapes::RestDestinationShape::Graveyard)
            && let Some(choice_count) = put_shape.count
        {
            let dest_player = cca_shapes::parse_destination_player(tokens).unwrap_or(player);
            let looked_tag = crate::util::helper_tag_for_tokens(tokens, "looked");
            let chosen_tag = crate::util::helper_tag_for_tokens(tokens, "chosen");

            return Ok(Some(EffectAst::Sequence {
                effects: EffectAst::compose_put_some_into_hand_rest_into_graveyard(
                    dest_player,
                    choice_count,
                    crate::tag::TagRef::of(looked_tag),
                    crate::tag::TagRef::of(chosen_tag),
                ),
            }));
        }

        // "put it into its owner's hand" (The Creation of Avacyn): the
        // authored destination is the object's owner, not the actor.
        let destination_player = (!cca_shapes::explicitly_names_object_owner(tokens))
            .then(|| cca_shapes::parse_destination_player(tokens).unwrap_or(player));
        let tagged = TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            span_from_tokens(tokens),
        );
        let target = put_shape
            .count
            .map(|count| TargetAst::WithCount(Box::new(tagged.clone()), count))
            .unwrap_or(tagged);
        let effect = EffectAst::subject_verb_move_to_zone(
            target,
            Zone::Hand,
            false,
            ReturnControllerAst::Preserve,
            false,
            None,
        )
        .with_destination_player_surface(destination_player)
        .with_move_to_zone_actor_surface(player)
        .with_move_to_zone_plural_surface_if(put_shape.plural_reference);
        return Ok(Some(wrap_return_with_delayed_timing(
            effect,
            parse_put_into_hand_delayed_timing(tokens),
        )));
    }
    Ok(None)
}
pub(super) fn read_destination_first_battlefield(
    input: &PutClause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let subject = input.subject;
    // Support destination-first wording:
    // "Put onto the battlefield under your control all creature cards ..."
    if let Some(shape) = cca_shapes::parse_destination_first_battlefield_shape(tokens) {
        let battlefield_controller = shape
            .controller
            .map(cca_controller)
            .unwrap_or(ReturnControllerAst::Preserve);
        match shape.target {
            cca_shapes::DestinationFirstTargetShape::Attached {
                attachment_target_tokens,
                object_tokens,
            } => {
                let attachment_target = parse_target_phrase(attachment_target_tokens)?;
                let mut object_target = parse_target_phrase(object_tokens)?;
                object_target = expand_source_zone_disjunction(object_target, object_tokens);
                // Only an authored "target" announces a target; "any number
                // of Aura cards ... from your graveyard and/or hand" (Bruna,
                // Light of Alabaster) is chosen on resolution.
                if object_tokens.iter().any(|token| token.matches_word("target")) {
                    object_target = force_object_targeting(object_target, tokens[0].span());
                }
                return Ok(Some(EffectAst::subject_verb_move_to_zone(
                    object_target,
                    Zone::Battlefield,
                    false,
                    battlefield_controller,
                    shape.tapped,
                    Some(attachment_target),
                )));
            }
            cca_shapes::DestinationFirstTargetShape::Objects(target_tokens) => {
                if cca_shapes::starts_with_all_or_each(target_tokens) {
                    let filter = parse_object_filter(&target_tokens[1..], false)?;
                    return Ok(Some(EffectAst::subject_verb_put_all_onto_battlefield(
                        filter,
                        shape.tapped,
                        shape.face_down,
                        battlefield_controller,
                    )));
                }
                let span = tokens[0].span();
                let mut rewritten = target_tokens.to_vec();
                rewritten.push(OwnedLexToken::word("onto".to_string(), span));
                rewritten.push(OwnedLexToken::word("battlefield".to_string(), span));
                if shape.tapped {
                    rewritten.push(OwnedLexToken::word("tapped".to_string(), span));
                }
                if shape.face_down {
                    rewritten.push(OwnedLexToken::word("face".to_string(), span));
                    rewritten.push(OwnedLexToken::word("down".to_string(), span));
                }
                match shape.controller {
                    Some(cca_shapes::BattlefieldControllerShape::You) => {
                        rewritten.push(OwnedLexToken::word("under".to_string(), span));
                        rewritten.push(OwnedLexToken::word("your".to_string(), span));
                        rewritten.push(OwnedLexToken::word("control".to_string(), span));
                    }
                    Some(cca_shapes::BattlefieldControllerShape::Owner) => {
                        rewritten.push(OwnedLexToken::word("under".to_string(), span));
                        rewritten.push(OwnedLexToken::word("its".to_string(), span));
                        rewritten.push(OwnedLexToken::word("owner".to_string(), span));
                        rewritten.push(OwnedLexToken::word("control".to_string(), span));
                    }
                    None => {}
                }
                return parse_put_into_hand(&rewritten, subject).map(Some);
            }
        }
    }
    Ok(None)
}
pub(super) fn read_library_choice_destination(
    input: &PutClause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    if let Some(shape) = cca_shapes::parse_library_choice_destination_shape(tokens) {
        let target = if let Some(target) = parse_counted_card_target_prefix(shape.target_tokens)? {
            target
        } else {
            parse_target_phrase(shape.target_tokens)?
        };
        return Ok(Some(
            EffectAst::subject_verb_move_to_library_top_or_bottom_choice(target),
        ));
    }
    Ok(None)
}
pub(super) fn read_library_placement_destination(
    input: &PutClause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let player = input.player;
    let exiled_with_source_surface = input.exiled_with_source_surface.clone();
    if let Some(shape) = cca_shapes::parse_library_placement_destination_shape(tokens)
        && shape.placement == cca_shapes::LibraryPlacementShape::Bottom
        && let ["all", "but", kept, "of", "them"] = crate::lexer::token_word_refs(shape.target_tokens).as_slice()
        && let Some(kept) = crate::util::parse_number_word_u32(kept)
    {
        // "all but <n> of them": the subset complement compared above.
        crate::word_claims::claim_tokens(shape.target_tokens);
        // Keep the chosen subset in place and move its complement. Capturing
        // the pool first prevents the keep choice from replacing its antecedent.
        let pool = crate::util::helper_tag_for_tokens(tokens, "remainder_pool");
        let keep = crate::util::helper_tag_for_tokens(tokens, "remainder_keep");
        let capture = EffectAst::subject_verb_tag_matching_objects(
            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()).in_zone(Zone::Library),
            vec![Zone::Library],
            crate::tag::TagRef::of(pool.clone()),
        );
        let choose = EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
            filter: ObjectFilter::tagged(pool.clone()).in_zone(Zone::Library),
            count: crate::effect::ChoiceCount::exactly(kept as usize),
            player,
            tag: crate::tag::TagRef::of(keep.clone()),
            zone: Zone::Library,
        });
        let order = match shape.order {
            Some(cca_shapes::LibraryPlacementOrderShape::Random) => crate::cards::builders::LibraryBottomOrderAst::Random,
            _ => crate::cards::builders::LibraryBottomOrderAst::ChooserChooses,
        };
        let remainder = EffectAst::subject_verb_put_tagged_remainder_on_bottom_of_library_with_surface(
            crate::tag::TagRef::of(pool), Some(crate::tag::TagRef::of(keep)), order,
            cca_shapes::parse_destination_player(tokens).unwrap_or(player),
            ironsmith_core::LibraryRemainderSurface::Rest,
        );
        return Ok(Some(EffectAst::Sequence { effects: vec![capture, choose, remainder] }));
    }
    if let Some(shape) = cca_shapes::parse_library_placement_destination_shape(tokens)
        && let Some(split) = split_independent_reference_pair(shape.target_tokens)
    {
        // "Put this creature and target creature on top of their owners'
        // libraries" (Void Stalker): each named object is its own reference
        // (CR 115.1d: each "target" is a separate target), so the shared
        // destination applies to each operand independently instead of the
        // target reader keeping only one of them or a type union.
        let destination_start = shape.target_tokens.len();
        let destination = &tokens[destination_start..];
        let mut effects = Vec::with_capacity(2);
        for operand in [split.0, split.1] {
            let mut operand_tokens = operand.to_vec();
            operand_tokens.extend_from_slice(destination);
            effects.push(super::super::parse_put_into_hand(&operand_tokens, input.subject)?);
        }
        return Ok(Some(EffectAst::Coordinated {
            effects,
            leading_duration: false,
            result_conjunction: false,
        }));
    }
    if let Some(mut shape) = cca_shapes::parse_library_placement_destination_shape(tokens) {
        // "Put target creature on top of its owner's library, then fateseal
        // 2." (Spin into Myth): a ", then <instruction>" after the library
        // placement is its own instruction, not part of the destination.
        let mut followup = Vec::new();
        if let Some(then_idx) = shape
            .destination_tokens
            .windows(2)
            .position(|pair| pair[0].is_comma() && pair[1].matches_word("then"))
            && then_idx + 2 < shape.destination_tokens.len()
        {
            let (parsed, claims) = crate::word_claims::scoped(|| {
                crate::effect_sentences::parse_effect_sentence_lexed(
                    &shape.destination_tokens[then_idx + 2..],
                )
            });
            if let Ok(parsed) = parsed
                && !parsed.is_empty()
            {
                crate::word_claims::adopt(&claims);
                crate::word_claims::claim_tokens(
                    &shape.destination_tokens[then_idx + 1..then_idx + 2],
                );
                followup = parsed;
                shape.destination_tokens = &shape.destination_tokens[..then_idx];
            }
        }
        let (target_tokens, source_top_only) = strip_source_top_only_prefix(shape.target_tokens);
        // "put one of those cards back on top of your library" (Devourer of
        // Destiny): "back" restates the origin, not the moved object.
        let target_tokens = match target_tokens.split_last() {
            Some((last, rest)) if last.is_word("back") && !rest.is_empty() => rest,
            _ => target_tokens,
        };
        let target = if let Some(target) = parse_counted_card_target_prefix(target_tokens)? {
            target
        } else {
            parse_target_phrase(target_tokens)?
        };
        let moves_all = cca_shapes::starts_with_all_or_each(target_tokens)
            || cca_shapes::is_exhaustive_hand_collection(target_tokens);
        let order = shape.order.map(|order| match order {
            cca_shapes::LibraryPlacementOrderShape::Random => {
                crate::cards::builders::LibraryBottomOrderAst::Random
            }
            cca_shapes::LibraryPlacementOrderShape::ChooserChooses => {
                crate::cards::builders::LibraryBottomOrderAst::ChooserChooses
            }
        });
        let effect = if moves_all {
            EffectAst::subject_verb_move_all_to_zone(
                target,
                Zone::Library,
                shape.placement == cca_shapes::LibraryPlacementShape::Top,
                ReturnControllerAst::Preserve,
                false,
                None,
            )
        } else {
            EffectAst::subject_verb_move_to_zone(
                target,
                Zone::Library,
                shape.placement == cca_shapes::LibraryPlacementShape::Top,
                ReturnControllerAst::Preserve,
                false,
                None,
            )
        };
        let effect = effect
            .with_source_top_only(source_top_only)
            .with_library_order(order, player)
            .with_destination_player_surface(cca_shapes::parse_destination_player(
                shape.destination_tokens,
            ))
            .with_destination_player_reference_surface(
                cca_shapes::parse_destination_player_reference_surface(shape.destination_tokens),
            )
            .with_exiled_with_source_surface(exiled_with_source_surface.clone())
            .with_move_to_zone_actor_surface(player)
            .with_move_to_zone_plural_surface_if(
                cca_shapes::is_plural_tagged_object_reference(target_tokens),
            );
        if followup.is_empty() {
            return Ok(Some(effect));
        }
        let mut effects = vec![effect];
        effects.extend(followup);
        return Ok(Some(EffectAst::Sequence { effects }));
    }
    Ok(None)
}
/// "<all ...> from <zone A> and from <zone B>" -> a zone union whose branches
/// share the leading description.
fn parse_two_source_zone_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some(from_idx) = tokens.iter().position(|token| token.matches_word("from")) else {
        return Ok(None);
    };
    let Some(and_idx) = tokens
        .windows(2)
        .position(|pair| pair[0].matches_word("and") && pair[1].matches_word("from"))
        .filter(|idx| *idx > from_idx + 1)
    else {
        return Ok(None);
    };
    let base = parse_target_phrase(&tokens[..from_idx])?;
    let mut branches = Vec::new();
    for zone_tokens in [&tokens[from_idx..and_idx], &tokens[and_idx + 1..]] {
        let mut branch = base.clone();
        super::apply_explicit_source_location(&mut branch, zone_tokens);
        let TargetAst::Object(filter, _, _) = branch else {
            return Ok(None);
        };
        if filter.zone.is_none() {
            return Ok(None);
        }
        branches.push(filter);
    }
    if branches[0].zone == branches[1].zone {
        return Ok(None);
    }
    let mut filter = ObjectFilter::default();
    filter.any_of = branches;
    filter.set_conjunctive_set_surface(true);
    Ok(Some(filter))
}

pub(super) fn read_into_destination(
    input: &PutClause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let player = input.player;
    let exiled_with_source_surface = input.exiled_with_source_surface.clone();
    if let Some(shape) = cca_shapes::parse_into_destination_shape(tokens) {
        let destination_player_surface =
            cca_shapes::parse_destination_player(shape.destination_tokens);
        let destination_player_reference_surface =
            cca_shapes::parse_destination_player_reference_surface(shape.destination_tokens);
        let zone = if let Some(zone) = shape.zone {
            Some(zone)
        } else if let Some(position) =
            parse_library_nth_from_top_destination(shape.destination_tokens)
        {
            let target = parse_target_phrase(shape.target_tokens)?;
            return Ok(Some(EffectAst::subject_verb_move_to_library_nth_from_top(
                target, position,
            )));
        } else {
            None
        };

        if let Some(zone) = zone {
            if zone != Zone::Battlefield
                && let Some(crate::grammar::effects::ExileLibraryCardsShape {
                    player: crate::grammar::effects::ExileLibraryPlayerShape::Player(library_player),
                    ..
                }) = crate::grammar::effects::parse_exile_bottom_library_shape(shape.target_tokens, player)
            {
                // A positional source is a deterministic boundary selection,
                // not an unrestricted choice from that player's library.
                let tag = crate::util::helper_tag_for_tokens(shape.target_tokens, "bottom_card");
                let filter = ObjectFilter::default().in_zone(Zone::Library)
                    .owned_by(PlayerFilter::IteratedPlayer);
                return Ok(Some(EffectAst::Sequence { effects: vec![
                    EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseObjectsBottomOfLibrary {
                        filter,
                        count: crate::effect::ChoiceCount::exactly(1),
                        count_value: None,
                        player: library_player,
                        tag: tag.clone(),
                    }),
                    EffectAst::subject_verb_move_to_zone(
                        TargetAst::Tagged(tag, None), zone, false,
                        ReturnControllerAst::Preserve, false, None,
                    ).with_destination_player_surface(destination_player_surface)
                     .with_destination_player_reference_surface(destination_player_reference_surface)
                     .with_move_to_zone_actor_surface(player),
                ] }));
            }
            let delayed_hand_timing = if zone == Zone::Hand {
                parse_put_into_hand_delayed_timing(tokens)
            } else {
                None
            };
            // "the top card of the pile you exiled" (Parallel Thoughts): the
            // pile is a face-down exiled set linked to this source whose order
            // was randomized and is known to no one, so its top card is a
            // uniformly random member of the cards exiled with this source.
            if zone == Zone::Hand
                && matches!(
                    crate::lexer::token_word_refs(shape.target_tokens).as_slice(),
                    ["the", "top", "card", "of", "the", "pile", "you", "exiled"]
                        | ["the", "top", "card", "of", "the", "exiled", "pile"]
                )
            {
                crate::word_claims::claim_tokens(shape.target_tokens);
                let target = TargetAst::WithCount(
                    Box::new(TargetAst::Tagged(
                        crate::tag::CompilerReferenceTag::SourceExiled.bind(),
                        span_from_tokens(shape.target_tokens),
                    )),
                    crate::effect::ChoiceCount::exactly(1).at_random(),
                );
                return Ok(Some(
                    EffectAst::subject_verb_move_to_zone(
                        target,
                        zone,
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_destination_player_surface(destination_player_surface)
                    .with_destination_player_reference_surface(destination_player_reference_surface)
                    .with_move_to_zone_actor_surface(player)
                    .with_move_to_zone_target_reference_surface(
                        ironsmith_core::SearchResultReferenceSurface::TopCardOfExiledPile,
                    ),
                ));
            }
            if zone == Zone::Graveyard && cca_shapes::is_rest_reference(shape.target_tokens) {
                return Ok(Some(
                    EffectAst::subject_verb_move_to_zone(
                        TargetAst::Object(
                            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()),
                            None,
                            None,
                        ),
                        zone,
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_destination_player_surface(destination_player_surface)
                    .with_destination_player_reference_surface(destination_player_reference_surface)
                    .with_move_to_zone_actor_surface(player),
                ));
            }

            if zone == Zone::Hand
                && cca_shapes::parse_rest_destination(shape.destination_tokens)
                    == Some(cca_shapes::RestDestinationShape::Graveyard)
                && let Some(filter_tokens) =
                    singular_revealed_this_way_filter_tokens(shape.target_tokens)
                && let Some(filter) =
                    crate::effect_sentences::parse_looked_card_choice_filter(filter_tokens)
            {
                // "Put an artifact card revealed this way into your hand and
                // the rest into your graveyard." (Glint Raker)
                let dest_player = cca_shapes::parse_destination_player(tokens).unwrap_or(player);
                let looked_tag = crate::util::helper_tag_for_tokens(tokens, "looked");
                let chosen_tag = crate::util::helper_tag_for_tokens(tokens, "chosen");
                return Ok(Some(EffectAst::Sequence {
                    effects: compose_put_filtered_looked_cards_into_hand_rest_into_graveyard(
                        dest_player,
                        filter,
                        crate::effect::ChoiceCount::exactly(1),
                        (looked_tag).into(),
                        (chosen_tag).into(),
                    ),
                }));
            }

            if zone == Zone::Hand
                && cca_shapes::parse_rest_destination(shape.destination_tokens)
                    == Some(cca_shapes::RestDestinationShape::Graveyard)
                && let Some(filter_tokens) =
                    all_revealed_this_way_filter_tokens(shape.target_tokens)
                && let Some(mut filter) =
                    crate::effect_sentences::parse_looked_card_choice_filter(filter_tokens)
            {
                // "Put all cards of the chosen type revealed this way into
                // your hand and the rest into your graveyard" (Vigean
                // Intuition): every matching revealed card moves, then the
                // remainder of the revealed set goes to the graveyard.
                let looked_tag = crate::util::helper_tag_for_tokens(tokens, "looked");
                let chosen_tag = crate::util::helper_tag_for_tokens(tokens, "chosen");
                filter.zone = Some(Zone::Library);
                filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
                    tag: looked_tag.clone().into(),
                    relation: crate::target::TaggedOpbjectRelation::IsTaggedObject,
                });
                return Ok(Some(EffectAst::Sequence {
                    effects: vec![
                        EffectAst::SnapshotLastObjectTag {
                            into: looked_tag.clone(),
                        },
                        EffectAst::subject_verb_tag_matching_objects(
                            filter,
                            vec![Zone::Library],
                            chosen_tag.clone(),
                        ),
                        EffectAst::MoveTaggedGroupToZone {
                            tag: chosen_tag.clone(),
                            zone: Zone::Hand,
                        },
                        EffectAst::subject_verb(
                            crate::cards::builders::SubjectVerbRoleAst::Actor,
                            PlayerAst::Implicit,
                            crate::cards::builders::SubjectVerbActionAst::Library(
                                crate::cards::builders::LibraryActionAst::PutTaggedRemainderInZone {
                                    tag: looked_tag,
                                    keep_tagged: chosen_tag,
                                    zone: Zone::Graveyard,
                                    surface: ironsmith_core::LibraryRemainderSurface::Rest,
                                },
                            ),
                        ),
                    ],
                }));
            }

            if zone == Zone::Hand {
                if let Some(count) = cca_shapes::parse_counted_those_cards(shape.target_tokens)
                    && cca_shapes::parse_rest_destination(shape.destination_tokens)
                        == Some(cca_shapes::RestDestinationShape::Graveyard)
                {
                    let dest_player =
                        cca_shapes::parse_destination_player(tokens).unwrap_or(player);
                    let looked_tag = crate::util::helper_tag_for_tokens(tokens, "looked");
                    let chosen_tag = crate::util::helper_tag_for_tokens(tokens, "chosen");

                    return Ok(Some(EffectAst::Sequence {
                        effects: EffectAst::compose_put_some_into_hand_rest_into_graveyard(
                            dest_player,
                            crate::effect::ChoiceCount::exactly(count as usize),
                            crate::tag::TagRef::of(looked_tag),
                            crate::tag::TagRef::of(chosen_tag),
                        ),
                    }));
                }

                if cca_shapes::is_tagged_object_reference(shape.target_tokens) {
                    if cca_shapes::explicitly_names_object_owner(shape.destination_tokens) {
                        let effect = EffectAst::subject_verb_move_to_zone(
                            TargetAst::Tagged(
                                crate::tag::CompilerReferenceTag::It.bind(),
                                span_from_tokens(shape.target_tokens),
                            ),
                            Zone::Hand,
                            false,
                            ReturnControllerAst::Preserve,
                            false,
                            None,
                        )
                        .with_move_to_zone_actor_surface(player)
                        .with_move_to_zone_plural_surface_if(
                            cca_shapes::is_plural_tagged_object_reference(shape.target_tokens),
                        );
                        return Ok(Some(wrap_return_with_delayed_timing(
                            effect,
                            delayed_hand_timing,
                        )));
                    }
                    let destination_player = destination_player_surface.unwrap_or(player);
                    let effect = EffectAst::subject_verb_put_into_hand(
                        destination_player,
                        ObjectRefAst::Tagged(crate::tag::CompilerReferenceTag::It.bind()),
                    )
                    .with_move_to_zone_actor_surface(player)
                    .with_move_to_zone_plural_surface_if(
                        cca_shapes::is_plural_tagged_object_reference(shape.target_tokens),
                    );
                    return Ok(Some(wrap_return_with_delayed_timing(
                        effect,
                        delayed_hand_timing,
                    )));
                }
            }

            // "put that many cards from the top of your library into your
            // hand" (Scroll Rack): an ordered top-of-library selection whose
            // size is the prior instruction's result, not a filter over
            // cards already linked to this source.
            if zone != Zone::Battlefield
                && matches!(
                    crate::lexer::token_word_refs(shape.target_tokens).as_slice(),
                    ["that", "many", "cards", "from", "the", "top", "of", "your", "library"]
                )
            {
                // The selection phrase compared word for word above.
                crate::word_claims::claim_tokens(shape.target_tokens);
                let filter = ObjectFilter::default()
                    .in_zone(Zone::Library)
                    .owned_by(PlayerFilter::You);
                let target = TargetAst::WithCountValue(
                    Box::new(TargetAst::Object(filter, None, None)),
                    crate::effect::ChoiceCount::dynamic_x(),
                    crate::effect::Value::EventValue(crate::effect::EventValueSpec::Amount)
                        .with_surface_hint(ironsmith_core::ValueSurfaceHint::ThatManyCards),
                );
                let effect = EffectAst::subject_verb_move_to_zone(
                    target,
                    zone,
                    false,
                    ReturnControllerAst::Preserve,
                    false,
                    None,
                )
                .with_source_top_only(true)
                .with_destination_player_surface(destination_player_surface)
                .with_destination_player_reference_surface(destination_player_reference_surface)
                .with_move_to_zone_actor_surface(player);
                return Ok(Some(effect));
            }
            let (target_tokens, source_top_only) =
                strip_source_top_only_prefix(shape.target_tokens);
            // "all commanders you own from the command zone and from your
            // graveyard": one set drawn from two zones.
            if cca_shapes::starts_with_all_or_each(target_tokens)
                && let Some(filter) = parse_two_source_zone_filter(target_tokens)?
            {
                if zone == Zone::Hand {
                    // One bulk hand move per source zone, kept as one
                    // coordinated clause.
                    return Ok(Some(EffectAst::Coordinated {
                        effects: filter
                            .any_of.clone()
                            .into_iter()
                            .map(EffectAst::subject_verb_return_all_to_hand)
                            .collect(),
                        leading_duration: false,
                        result_conjunction: false,
                    }));
                }
                return Ok(Some(
                    EffectAst::subject_verb_move_all_to_zone(
                        TargetAst::Object(filter, None, span_from_tokens(target_tokens)),
                        zone,
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_destination_player_surface(destination_player_surface)
                    .with_destination_player_reference_surface(
                        destination_player_reference_surface,
                    )
                    .with_move_to_zone_actor_surface(player),
                ));
            }
            let mut target = preserve_exiled_with_source_subject_cardinality(
                parse_target_phrase(target_tokens)?,
                exiled_with_source_surface.as_ref(),
            );
            apply_explicit_source_location(&mut target, tokens);
            let effect = if cca_shapes::starts_with_all_or_each(target_tokens) {
                EffectAst::subject_verb_move_all_to_zone(
                    target,
                    zone,
                    false,
                    ReturnControllerAst::Preserve,
                    false,
                    None,
                )
            } else {
                EffectAst::subject_verb_move_to_zone(
                    target,
                    zone,
                    false,
                    ReturnControllerAst::Preserve,
                    false,
                    None,
                )
            }
            .with_source_top_only(source_top_only)
            .with_destination_player_surface(destination_player_surface)
            .with_destination_player_reference_surface(destination_player_reference_surface)
            .with_exiled_with_source_surface(exiled_with_source_surface.clone())
            .with_move_to_zone_actor_surface(player)
            .with_move_to_zone_plural_surface_if(
                cca_shapes::is_plural_tagged_object_reference(target_tokens),
            );
            return Ok(Some(if zone == Zone::Hand {
                wrap_return_with_delayed_timing(effect, delayed_hand_timing)
            } else {
                effect
            }));
        }
    }
    Ok(None)
}
pub(super) fn read_onto_clause(input: &PutClause<'_>) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let player = input.player;
    let subject = input.subject;
    let clause_words = input.clause_words;
    let exiled_with_source_surface = input.exiled_with_source_surface.clone();
    // An object-controller phrase needs a previously established
    // object antecedent; leave it to the ordinary target path when
    // the selected object itself would be circular.
    if let Some(onto_shape) = cca_shapes::parse_onto_clause_shape(tokens) {
        let target_tokens = onto_shape.target_tokens;
        let (destination_slice, trailing_predicate) =
            if let Some(spec) = split_trailing_if_clause_lexed(onto_shape.destination_tokens) {
                (spec.leading_tokens, Some(spec.predicate))
            } else {
                (onto_shape.destination_tokens, None)
            };
        let destination_shape = cca_shapes::parse_onto_battlefield_destination_shape(
            destination_slice,
        )
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported put destination after 'onto' (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
        let attached_to_target = destination_shape
            .attached_to_tokens
            .as_deref()
            .map(parse_target_phrase)
            .transpose()?;

        if let Some(rest_target_tokens) = destination_shape.rest_graveyard_target.as_deref() {
            if destination_shape.relative_controller
                || destination_shape.controller == Some(cca_shapes::BattlefieldControllerShape::Owner)
            {
                return Err(CardTextError::ParseError(
                    "explicit player/owner battlefield partition requires a complete partition owner".into(),
                ));
            }
            let primary_target = if cca_shapes::is_tagged_object_reference(target_tokens) {
                TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    span_from_tokens(target_tokens),
                )
            } else {
                parse_target_phrase(target_tokens)?
            };
            let primary_effect = EffectAst::subject_verb_move_to_zone_with_attacking(
                primary_target,
                Zone::Battlefield,
                false,
                ReturnControllerAst::Preserve,
                destination_shape.tapped,
                destination_shape.attacking,
                destination_shape.face_down,
                attached_to_target.clone(),
            )
            .with_exiled_with_source_surface(exiled_with_source_surface.clone())
            .with_move_to_zone_target_reference_surface_if(singular_card_reference_surface(
                target_tokens,
            ));
            let rest_target = parse_target_phrase(rest_target_tokens)?;
            let rest_effect = if cca_shapes::starts_with_all_or_each(rest_target_tokens) {
                EffectAst::subject_verb_move_all_to_zone(
                    rest_target,
                    Zone::Graveyard,
                    false,
                    ReturnControllerAst::Preserve,
                    false,
                    None,
                )
            } else {
                EffectAst::subject_verb_move_to_zone(
                    rest_target,
                    Zone::Graveyard,
                    false,
                    ReturnControllerAst::Preserve,
                    false,
                    None,
                )
            };
            let effect = EffectAst::Sequence {
                effects: vec![primary_effect, rest_effect],
            };
            return Ok(Some(if let Some(predicate) = trailing_predicate {
                EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                    predicate,
                    effects: vec![effect],
                })
            } else {
                effect
            }));
        }

        if !destination_shape.supported_tail {
            return Err(CardTextError::ParseError(format!(
                "unsupported put destination after 'onto' (clause: '{}')",
                clause_words.join(" ")
            )))
            .map(Some);
        }
        // Only the single-object entry below carries the transformed entry.
        if destination_shape.transformed
            && (destination_shape.relative_controller
                || cca_shapes::starts_with_all_or_each(target_tokens))
        {
            return Err(CardTextError::ParseError(format!(
                "unsupported transformed battlefield entry (clause: '{}')",
                clause_words.join(" ")
            )))
            .map(Some);
        }
        if destination_shape.relative_controller {
            // A player-relative controller belongs to the existing typed
            // PutOntoBattlefield owner. It must not become each card's owner.
            // This owner currently represents a plain/tapped entry; other
            // destination modifiers must stay on their complete native path.
            let destination_words = crate::lexer::token_word_refs(destination_slice);
            let destination_words = destination_words.iter().copied()
                .filter(|word| *word != "the").collect::<Vec<_>>();
            let plain_destination = matches!(destination_words.as_slice(),
                ["battlefield", "under", "their", "control"]
                | ["battlefield", "tapped", "under", "their", "control"]
                | ["battlefield", "under", "their", "control", "tapped"]
                | ["battlefield", "under", "that", "player" | "players" | "player's", "control"]
                | ["battlefield", "tapped", "under", "that", "player" | "players" | "player's", "control"]
                | ["battlefield", "under", "that", "player" | "players" | "player's", "control", "tapped"]
            );
            if !plain_destination || crate::util::trim_edge_punctuation_tokens(destination_slice).iter()
                .any(|token| token.as_word().is_none())
                || destination_shape.attacking || destination_shape.face_down
                || attached_to_target.is_some()
                || cca_shapes::starts_with_all_or_each(target_tokens)
            {
                return Err(CardTextError::ParseError(format!(
                    "relative-controller battlefield destination requires a complete entry owner (clause: '{}')",
                    clause_words.join(" ")
                )));
            }
            let mut target = if cca_shapes::is_tagged_object_reference(target_tokens) {
                TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span_from_tokens(target_tokens))
            } else {
                parse_target_phrase(target_tokens)?
            };
            validate_fixed_entry_reference_tokens(target_tokens, &target)?;
            target = expand_source_zone_disjunction(target, target_tokens);
            apply_explicit_source_location(&mut target, target_tokens);
            if !cca_shapes::target_names_unowned_shared_zone(target_tokens)
                && let Some(filter) = crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(&mut target)
            {
                crate::effect_sentences::zone_counter_helpers::apply_exile_subject_owner_context(filter, subject);
            }
            fn announced_target(target: &TargetAst) -> bool {
                match target {
                    TargetAst::Object(_, Some(_), _) => true,
                    TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, ..) => announced_target(inner),
                    _ => false,
                }
            }
            let fixed_reference = matches!(&target, TargetAst::Source(_) | TargetAst::Tagged(..))
                || matches!(&target, TargetAst::Object(filter, None, _) if filter.source);
            if !fixed_reference && !announced_target(&target) {
                return Err(CardTextError::ParseError(
                    "relative-controller battlefield put requires an announced target or fixed object reference; resolution choices need an actor-owned selection".into(),
                ));
            }
            let controller = match player {
                PlayerAst::Implicit | PlayerAst::You => PlayerAst::That,
                actor => actor,
            };
            let effect = EffectAst::subject_verb_put_onto_battlefield(
                controller, target, destination_shape.tapped, ReturnControllerAst::Preserve,
            );
            return Ok(Some(if let Some(predicate) = trailing_predicate {
                EffectAst::Conditionals(ConditionalEffectAst::TrailingIf { predicate, effects: vec![effect] })
            } else { effect }));
        }
        let battlefield_controller = destination_shape
            .controller
            .map(cca_controller)
            .unwrap_or(ReturnControllerAst::Preserve);

        if let Some(choice_shape) =
            crate::grammar::choices::parse_possessive_object_choice_tokens(target_tokens)
        {
            use crate::grammar::choices::PossessiveObjectChoiceActor;

            let chooser = match choice_shape.actor {
                PossessiveObjectChoiceActor::You => Some(PlayerAst::You),
                PossessiveObjectChoiceActor::SubjectPlayer => extract_subject_player(subject),
                PossessiveObjectChoiceActor::Opponent => Some(PlayerAst::Opponent),
                PossessiveObjectChoiceActor::ThatPlayer => Some(PlayerAst::That),
                PossessiveObjectChoiceActor::ObjectController
                | PossessiveObjectChoiceActor::DefendingPlayer => None,
            };
            if let Some(chooser) = chooser {
                let parsed_target = parse_target_phrase(&choice_shape.object_tokens)?;
                let (mut filter, count) = match parsed_target {
                    TargetAst::Object(filter, _, _) => {
                        (filter, crate::effect::ChoiceCount::exactly(1))
                    }
                    TargetAst::WithCount(inner, count) => match *inner {
                        TargetAst::Object(filter, _, _) => (filter, count),
                        _ => {
                            return Err(CardTextError::ParseError(format!(
                                "choice-owned battlefield move requires an object (clause: '{}')",
                                clause_words.join(" ")
                            )))
                            .map(Some);
                        }
                    },
                    _ => {
                        return Err(CardTextError::ParseError(format!(
                            "choice-owned battlefield move requires an object (clause: '{}')",
                            clause_words.join(" ")
                        )))
                        .map(Some);
                    }
                };
                if let Some(choice_owner) =
                    crate::activation_and_restrictions::controller_filter_for_token_player(chooser)
                {
                    if filter.owner == Some(PlayerFilter::IteratedPlayer) {
                        filter.owner = Some(choice_owner.clone());
                    }
                    if filter.controller == Some(PlayerFilter::IteratedPlayer) {
                        filter.controller = Some(choice_owner);
                    }
                }
                let tag = crate::util::helper_tag_for_tokens(target_tokens, "chosen");
                let choose = EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
                    filter,
                    count,
                    count_value: None,
                    player: chooser,
                    tag: crate::tag::TagRef::of(tag.clone()),
                });
                let move_chosen = EffectAst::subject_verb_move_to_zone_with_attacking(
                    TargetAst::Tagged(crate::tag::TagRef::of(tag), span_from_tokens(target_tokens)),
                    Zone::Battlefield,
                    false,
                    battlefield_controller,
                    destination_shape.tapped,
                    destination_shape.attacking,
                    destination_shape.face_down,
                    attached_to_target.clone(),
                )
                .with_battlefield_attack_target(destination_shape.attack_target)
        .with_battlefield_blocking(
            destination_shape
                .blocking_tokens
                .as_deref()
                .map(parse_target_phrase)
                .transpose()?,
        )
                .with_exiled_with_source_surface(exiled_with_source_surface.clone())
                .with_battlefield_transformed(destination_shape.transformed);
                let effect = EffectAst::Sequence {
                    effects: vec![choose, move_chosen],
                };
                return Ok(Some(if let Some(predicate) = trailing_predicate {
                    EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                        predicate,
                        effects: vec![effect],
                    })
                } else {
                    effect
                }));
            }
        }

        if cca_shapes::starts_with_all_or_each(target_tokens) {
            // ReturnAll carries tapped/face-down/controller entry options, but
            // has no attacking or attachment destination. Do not admit those
            // tails and quietly turn them into ordinary battlefield entries.
            if destination_shape.attacking || attached_to_target.is_some() {
                return Err(CardTextError::ParseError(
                    "all/each battlefield entry with attacking or attachment modifiers requires a complete entry owner".into(),
                ));
            }
            // "Put all commanders from the command zone onto the battlefield"
            // (Tevesh Szat): the source zone qualifies the whole set.
            let target_words = crate::lexer::token_word_refs(&target_tokens[1..]);
            let command_zone_suffix = [
                &["from", "the", "command", "zone"][..],
                &["from", "command", "zone"][..],
            ]
            .into_iter()
            .find(|suffix| target_words.len() > suffix.len() && target_words.ends_with(suffix))
            .map(|suffix| suffix.len());
            let filter_tokens = match command_zone_suffix {
                Some(suffix_len) => &target_tokens[1..target_tokens.len() - suffix_len],
                None => &target_tokens[1..],
            };
            let mut filter = parse_object_filter(filter_tokens, false)?;
            if command_zone_suffix.is_some() {
                filter.zone = Some(Zone::Command);
            }
            if cca_shapes::contains_from_it(&target_tokens[1..]) {
                filter.zone = Some(Zone::Hand);
                if filter.owner.is_none() {
                    filter.owner = Some(PlayerFilter::You);
                }
                filter.tagged_constraints.retain(|constraint| {
                    constraint.tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str()
                });
            }
            if cca_shapes::contains_among_them(tokens) {
                filter.zone = Some(Zone::Exile);
                if filter.owner.is_none() {
                    filter.owner = Some(PlayerFilter::IteratedPlayer);
                }
                if cca_shapes::contains_permanent(tokens) {
                    filter.card_types = vec![
                        CardType::Artifact,
                        CardType::Creature,
                        CardType::Enchantment,
                        CardType::Land,
                        CardType::Planeswalker,
                        CardType::Battle,
                    ];
                }
            }
            // "Put all permanent cards exiled with this enchantment onto the
            // battlefield" (Journey to the Lost City): an explicit source
            // link names the persistent linked set, even right after this
            // resolution exiled other cards. The source surface marks the
            // explicit link for reference resolution only.
            if let Some(ironsmith_core::ExiledWithSourceMoveSurface {
                source: ironsmith_core::ExiledWithSourceReferenceSurface::Source(source),
                ..
            }) = exiled_with_source_surface.as_ref()
                && !filter.source
                && filter.source_surface.is_none()
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str()
                        == crate::tag::CompilerReferenceTag::SourceExiled.as_str()
                })
            {
                filter.source_surface = Some(source.clone());
            }
            let effect = EffectAst::subject_verb_put_all_onto_battlefield(
                filter,
                destination_shape.tapped,
                destination_shape.face_down,
                battlefield_controller,
            )
            .with_exiled_with_source_surface(exiled_with_source_surface.clone());
            return Ok(Some(if let Some(predicate) = trailing_predicate {
                EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                    predicate,
                    effects: vec![effect],
                })
            } else {
                effect
            }));
        }

        // "put the top creature card of defending player's graveyard" (Bone
        // Dancer), "put the top two cards of that player's library"
        // (Cybership): only the topmost matching cards of that ordered zone.
        let (target_tokens, source_top_only) = if target_tokens.len() > 2
            && target_tokens[0].is_word("the")
            && target_tokens[1].is_word("top")
            && crate::lexer::token_word_refs(target_tokens)
                .iter()
                .any(|word| matches!(*word, "graveyard" | "library"))
        {
            (&target_tokens[2..], true)
        } else {
            (target_tokens, false)
        };
        let mut target = if cca_shapes::is_tagged_object_reference(target_tokens) {
            TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                span_from_tokens(target_tokens),
            )
        } else {
            parse_target_phrase(target_tokens)?
        };
        // Only the newly admitted per-card-owner spelling joins the relative
        // route's fixed-reference guard. Existing unrelated destinations keep
        // their established readers.
        if destination_shape.controller == Some(cca_shapes::BattlefieldControllerShape::Owner)
            && crate::grammar::permission_shapes::contains_tokens(
                destination_slice, &["control", "of", "that"],
            )
        {
            validate_fixed_entry_reference_tokens(target_tokens, &target)?;
        }
        // "If you do, put a permanent card from among them onto the
        // battlefield" (Winter, Cynical Opportunist): the choice is among the
        // cards the previous instruction acted on, wherever they now are,
        // never a permanent already on the battlefield.
        if crate::lexer::token_word_refs(target_tokens).ends_with(&["from", "among", "them"])
            && let Some(filter) =
                crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(
                    &mut target,
                )
            && filter.tagged_constraints.is_empty()
        {
            filter.zone = None;
            filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::It.key(),
                relation: crate::target::TaggedOpbjectRelation::IsTaggedObject,
            });
        }
        target = expand_source_zone_disjunction(target, target_tokens);
        apply_explicit_source_location(&mut target, target_tokens);
        if !cca_shapes::target_names_unowned_shared_zone(target_tokens)
            && let Some(filter) =
                crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(&mut target)
        {
            crate::effect_sentences::zone_counter_helpers::apply_exile_subject_owner_context(
                filter, subject,
            );
        }
        if destination_shape.source_from_command {
            apply_source_zone_constraint(&mut target, Zone::Command);
        }

        let effect = EffectAst::subject_verb_move_to_zone_with_attacking(
            target,
            Zone::Battlefield,
            false,
            battlefield_controller,
            destination_shape.tapped,
            destination_shape.attacking,
            destination_shape.face_down,
            attached_to_target,
        )
        .with_battlefield_attack_target(destination_shape.attack_target)
        .with_battlefield_blocking(
            destination_shape
                .blocking_tokens
                .as_deref()
                .map(parse_target_phrase)
                .transpose()?,
        )
        .with_exiled_with_source_surface(exiled_with_source_surface)
        .with_move_to_zone_actor_surface(player)
        .with_move_to_zone_plural_surface_if(
            cca_shapes::is_plural_tagged_object_reference(target_tokens),
        )
        .with_battlefield_transformed(destination_shape.transformed)
        .with_source_top_only(source_top_only)
        .with_move_to_zone_target_reference_surface_if(singular_card_reference_surface(
            target_tokens,
        ));
        return Ok(Some(if let Some(predicate) = trailing_predicate {
            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects: vec![effect],
            })
        } else {
            effect
        }));
    }
    Ok(None)
}

/// "all cards of the chosen type revealed this way" -> "cards of the chosen
/// type".
fn all_revealed_this_way_filter_tokens(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    if tokens.len() < 5 || !tokens[0].is_word("all") {
        return None;
    }
    let end = tokens.len() - 3;
    let suffix_matches = tokens[end..]
        .iter()
        .zip(["revealed", "this", "way"])
        .all(|(token, word)| token.is_word(word));
    (suffix_matches && end > 1).then_some(&tokens[1..end])
}

/// "an artifact card revealed this way" -> "artifact card": the singular
/// revealed-card selection whose unchosen siblings form "the rest".
fn singular_revealed_this_way_filter_tokens(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    if tokens.len() < 5 || !tokens[0].is_any_word(&["a", "an"]) {
        return None;
    }
    let end = tokens.len() - 3;
    let suffix_matches = tokens[end..]
        .iter()
        .zip(["revealed", "this", "way"])
        .all(|(token, word)| token.is_word(word));
    (suffix_matches && end > 1).then_some(&tokens[1..end])
}

/// Two independently named objects joined by one top-level "and", each a
/// complete reference of its own ("this creature and target creature",
/// "target creature and target land"). A type list inside one reference
/// ("target artifact or enchantment") never matches.
fn split_independent_reference_pair(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], &[OwnedLexToken])> {
    let mut ands = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.matches_word("and"));
    let (and_idx, _) = ands.next()?;
    if ands.next().is_some() || tokens.iter().any(|token| token.is_comma()) {
        return None;
    }
    let (left, right) = (&tokens[..and_idx], &tokens[and_idx + 1..]);
    let left_is_reference = left.first().is_some_and(|token| token.is_word("target"))
        || (left.first().is_some_and(|token| token.is_word("this")) && left.len() <= 3);
    let right_is_target = right.first().is_some_and(|token| token.is_word("target"));
    (left_is_reference && right_is_target && left.len() > 1 && right.len() > 1)
        .then_some((left, right))
}
