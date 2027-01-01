use super::*;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::ZoneMoveActionAst;

/// "return <definite reference> and <definite reference> to <zone>": two
/// already-identified objects share one destination ("that card and the
/// sacrificed card" on Rescue from the Underworld, "that artifact and the
/// exiled card", "it and the discarded creature", "those cards and the
/// sacrificed land", "that card and the creature exiled with this"). Each is
/// its own return, read by the ordinary reference reader with the shared
/// destination; read as one phrase, the second reference would be dropped.
fn split_reference_pair_return(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, Vec<OwnedLexToken>)> {
    // A quoted rule or a declared target is not a pair of references.
    if tokens.iter().any(|token| {
        token.kind == crate::lexer::TokenKind::Quote || token.matches_any_word(&["target", "targets"])
    }) {
        return None;
    }
    let and_idx = tokens.iter().position(|token| token.matches_word("and"))?;
    let left_ref = &tokens[..and_idx];
    let right = &tokens[and_idx + 1..];
    // The shared destination begins at the first "to" after the second
    // reference.
    let to_idx = right.iter().position(|token| token.matches_word("to"))?;
    let right_ref = &right[..to_idx];
    // Both conjuncts name objects already identified: a pronoun or a
    // demonstrative/definite noun phrase. Quantified sets ("all", "each")
    // and fresh selections ("a", "target") keep their own grammar.
    let is_definite_reference = |reference: &[OwnedLexToken]| {
        let words = crate::lexer::token_word_refs(reference);
        match words.as_slice() {
            ["it" | "them" | "him" | "her"] => true,
            ["that" | "those" | "this" | "these" | "the", rest @ ..] => {
                !rest.is_empty()
                    && !rest.iter().any(|word| {
                        matches!(*word, "and" | "or" | "all" | "each" | "a" | "an" | "to")
                    })
            }
            _ => false,
        }
    };
    if !is_definite_reference(left_ref) || !is_definite_reference(right_ref) {
        return None;
    }
    // "Return this Saga and the exiled card to their owner's hand" (The
    // Aesir Escape Valhalla): the source and its linked card move together
    // in one return (the paired source-and-exiled reading), not as two
    // separate moves.
    if crate::util::is_source_reference_words(&crate::lexer::token_word_refs(left_ref)) {
        return None;
    }
    let destination = &right[to_idx..];
    if destination.len() < 2 {
        return None;
    }
    let mut left = left_ref.to_vec();
    left.extend_from_slice(destination);
    Some((left, right.to_vec()))
}

/// "return a creature card and a land card from your graveyard to your hand"
/// (Sudden Reclamation): two independently articled card selections share
/// one origin and destination. Each is its own return.
fn split_articled_card_pair_return(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, Vec<OwnedLexToken>)> {
    // An independently quantified second card is another selection,
    // not an alternative type within the first selection's maximum.
    let quantified = |phrase: &[OwnedLexToken]| {
        phrase.first().is_some_and(|t| t.is_any_word(&["a", "an"]))
            || matches!(phrase, [up, to, one, ..]
                if up.is_word("up") && to.is_word("to") && one.is_word("one"))
    };
    if !quantified(tokens)
        || tokens
            .iter()
            .any(|token| token.matches_any_word(&["target", "targets"]))
    {
        return None;
    }
    let and_idx = tokens.iter().position(|token| token.matches_word("and"))?;
    if and_idx < 2
        || !tokens[and_idx - 1].is_word("card")
        || !quantified(&tokens[and_idx + 1..])
    {
        return None;
    }
    let right = &tokens[and_idx + 1..];
    let right_card = right.iter().position(|token| token.matches_word("card"))?;
    let tail = &right[right_card + 1..];
    if !tail.first().is_some_and(|token| token.is_word("from"))
        || tokens[..and_idx].iter().any(|token| token.matches_word("from"))
    {
        return None;
    }
    let mut left = tokens[..and_idx].to_vec();
    left.extend_from_slice(tail);
    Some((left, right.to_vec()))
}

/// "Return half the creatures they control to their owner's hand, rounded
/// up." (Split the Party): choose that many of the matching permanents, then
/// return the chosen set.
fn parse_half_the_objects_return(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    if !(tokens.first().is_some_and(|token| token.is_word("half"))
        && tokens.get(1).is_some_and(|token| token.is_word("the")))
    {
        return Ok(None);
    }
    let len = tokens.len();
    let (rounded_up, body) = if len > 4
        && tokens[len - 2].is_word("rounded")
        && (tokens[len - 1].is_word("up") || tokens[len - 1].is_word("down"))
    {
        (
            tokens[len - 1].is_word("up"),
            trim_commas(&tokens[..len - 2]).to_vec(),
        )
    } else {
        return Ok(None);
    };
    let Some(to_idx) = body.iter().rposition(|token| token.matches_word("to")) else {
        return Ok(None);
    };
    let destination = crate::lexer::token_word_refs(&body[to_idx + 1..]);
    if !matches!(
        destination.as_slice(),
        ["their" | "its", "owner's" | "owners" | "owners'", "hand" | "hands"]
    ) {
        return Ok(None);
    }
    let filter_tokens = trim_commas(&body[2..to_idx]).to_vec();
    if filter_tokens.is_empty() {
        return Ok(None);
    }
    let mut filter = parse_object_filter(&filter_tokens, false)?;
    filter.zone = Some(Zone::Battlefield);
    use crate::effect::Value;
    let basis = Value::Count(filter.clone());
    let basis = if rounded_up {
        Value::Add(Box::new(basis), Box::new(Value::Fixed(1)))
    } else {
        basis
    };
    let tag = crate::util::helper_tag_for_tokens(tokens, "returned");
    Ok(Some(EffectAst::Sequence {
        effects: vec![
            EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                filter,
                count: crate::effect::ChoiceCount::dynamic_x(),
                count_value: Some(Value::HalfRoundedDown(Box::new(basis))),
                player: PlayerAst::You,
                tag: crate::tag::TagRef::of(tag.clone()),
            }),
            EffectAst::MoveTaggedGroupToZone {
                tag: crate::tag::TagRef::of(tag),
                zone: Zone::Hand,
            },
        ],
    }))
}

pub fn parse_return(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    // "return it to the battlefield flipped" (Homura, Human Ascendant): the
    // returned flip card is flipped as part of the same instruction.
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    if let Some((last, head)) = trimmed.split_last()
        && last.is_word("flipped")
        && head.iter().any(|token| token.matches_word("battlefield"))
    {
        let returned = parse_return(head)?;
        return Ok(EffectAst::Sequence {
            effects: vec![
                returned,
                EffectAst::subject_verb_flip(TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    None,
                )),
            ],
        });
    }
    if let Some(effect) = parse_half_the_objects_return(tokens)? {
        return Ok(effect);
    }
    if let Some((left, right)) = split_articled_card_pair_return(tokens)
        .or_else(|| split_reference_pair_return(tokens))
    {
        return Ok(EffectAst::Sequence {
            effects: vec![parse_return(&left)?, parse_return(&right)?],
        });
    }
    if let Some(shape) = crate::grammar::effects::parse_return_create_tail_shape(tokens) {
        let mut effects = vec![parse_return(shape.return_tokens)?];
        effects.extend(crate::effect_sentences::parse_effect_chain(
            shape.create_tokens,
        )?);
        return Ok(EffectAst::Sequence { effects });
    }
    if let Some(for_each_idx) = crate::slice_primitives::find_last_window_by(tokens, 2, |window| {
        window[0].is_word("for") && window[1].is_word("each")
    }) {
        let count_words = crate::lexer::token_word_refs(&tokens[for_each_idx..]);
        if let Some((count, used_words)) =
            crate::util::parse_for_each_count_value_words(&count_words)
            && used_words == count_words.len()
        {
            let base_tokens = trim_commas(&tokens[..for_each_idx]);
            if !base_tokens.is_empty() {
                return Ok(EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                    count,
                    effects: vec![parse_return(&base_tokens)?],
                }));
            }
        }
    }

    // Entry orientation is chosen only after the player elects to
    // return the card. Both alternatives use ordinary return semantics.
    if let Some(at) = tokens.windows(5).position(|part|
        crate::lexer::token_word_refs(part) == ["face", "up", "or", "face", "down"])
    {
        use crate::cards::builders::{ChooseOneModeAst, ObjectChoiceEffectAst};
        crate::word_claims::claim_tokens(&tokens[at..at + 5]);
        let mut up = tokens.to_vec();
        up.drain(at..at+5);
        let mut down = tokens.to_vec();
        down.drain(at..at+3);
        return Ok(EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOf {
            chooser: PlayerFilter::You,
            modes: vec![
                ChooseOneModeAst { description: "Face up".into(), effects: vec![parse_return(&up)?] },
                ChooseOneModeAst { description: "Face down".into(), effects: vec![parse_return(&down)?] },
            ],
        }));
    }
    let clause_text = crate::lexer::token_word_refs(tokens).join(" ");
    if let Some(unless_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.is_word("unless"))
    {
        let return_effect = parse_return(&trim_commas(&tokens[..unless_idx]))?;
        return crate::effect_sentences::subject_verb_primitives::try_build_unless(
            vec![return_effect],
            SubjectVerbPrimitiveClause::new(tokens),
            unless_idx,
        )?
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported return-unless clause (clause: '{clause_text}')"
            ))
        });
    }
    // "return all cards you own exiled with this artifact to your hand"
    // (Bottled Cloister): the ownership qualifier sits between the noun and
    // its exiled-with relation. Parse the relation, then restrict the
    // returned cards to the ones you own.
    if let Some(you_idx) = crate::slice_primitives::find_window_by(tokens, 4, |window| {
        window[0].is_word("you")
            && window[1].is_word("own")
            && window[2].is_word("exiled")
            && window[3].is_word("with")
    }) {
        let mut stripped = tokens[..you_idx].to_vec();
        stripped.extend_from_slice(&tokens[you_idx + 2..]);
        let mut effect = parse_return(&stripped)?;
        let mut applied = false;
        if let EffectAst::SubjectVerb(subject) = &mut effect
            && let SubjectVerbActionAst::ZoneMoves(
                ZoneMoveActionAst::ReturnAllToHand { filter, .. }
                | ZoneMoveActionAst::ReturnAllToBattlefield { filter, .. },
            ) = &mut subject.action
        {
            filter.owner = Some(PlayerFilter::You);
            applied = true;
        }
        fn bind_owned_target(target: &mut TargetAst) -> bool {
            match target {
                TargetAst::Object(filter, ..) => {
                    filter.owner = Some(PlayerFilter::You);
                    true
                }
                TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, ..) => {
                    bind_owned_target(inner)
                }
                _ => false,
            }
        }
        if let EffectAst::SubjectVerb(subject) = &mut effect
            && let SubjectVerbActionAst::ZoneMoves(
                ZoneMoveActionAst::ReturnToHand { target, .. }
                | ZoneMoveActionAst::ReturnToBattlefield { target, .. }
                | ZoneMoveActionAst::MoveToZone { target, .. },
            ) = &mut subject.action
        {
            applied |= bind_owned_target(target);
        }
        if applied {
            return Ok(effect);
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported owned exiled-with return clause (clause: '{clause_text}')"
        )));
    }
    let mut exiled_with_source_surface =
        crate::effect_sentences::verb_handlers::parse_exiled_with_source_return_tail_surface(
            tokens,
        )
        .or_else(|| {
            crate::effect_sentences::verb_handlers::parse_exiled_with_source_move_surface(tokens)
        });
    if let Some(surface) = &mut exiled_with_source_surface {
        surface.verb = ironsmith_core::ExiledWithSourceMoveVerbSurface::Return;
    }
    let shape = crate::grammar::effects::parse_return_clause_shape(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "missing return destination (clause: '{clause_text}')"
        ))
    })?;
    debug_assert!(!shape.has_unless);

    let destination_first = shape.destination_first;
    // A `with ... counter(s) on it` tail names what the returned object enters
    // with. Parse the return itself without that tail, then pair it with the
    // counters it names; lowering fuses the pair into one entry-counter move.
    if let Some(entry_counter_tokens) = shape.destination.entry_counter_tokens.clone() {
        let mut base_tokens = tokens.to_vec();
        let split = base_tokens.len() - entry_counter_tokens.len() - 1;
        base_tokens.truncate(split);
        let base = parse_return(&trim_commas(&base_tokens))?;
        // "with the noted number and kind of counters on it" (Tawnos's
        // Coffin): the counters an earlier note recorded are part of this
        // return's own entry event.
        if matches!(
            crate::lexer::token_word_refs(&entry_counter_tokens).as_slice(),
            [
                "the",
                "noted",
                "number",
                "and",
                "kind" | "kinds",
                "of",
                "counters",
                "on",
                "it" | "them"
            ]
        ) {
            let mut base = base;
            // The noted-counters entry tail and its "with", word for word.
            crate::word_claims::claim_tokens(&entry_counter_tokens);
            if let Some(with) = tokens.get(split) {
                if with.parser_text() == "with" {
                    crate::word_claims::claim_tokens(std::slice::from_ref(with));
                }
            }
            if !base.set_return_noted_counters(crate::util::noted_counters_tag()) {
                return Err(CardTextError::ParseError(format!(
                    "unsupported noted-counter return clause (clause: '{clause_text}')"
                )));
            }
            return Ok(base);
        }
        let mut counters = crate::effect_sentences::zone_counter_helpers::parse_put_counters(
            &entry_counter_tokens,
        )?;
        // "with X additional +1/+1 counters on it" (Abuelo's Awakening): the
        // entry counters add to any it would otherwise enter with, which is
        // what an entry put already does.
        if let Some(counter_noun) = entry_counter_tokens
            .iter()
            .position(|token| matches!(token.as_word(), Some("counter" | "counters")))
        {
            for token in &entry_counter_tokens[..counter_noun] {
                if token.as_word() == Some("additional") {
                    crate::word_claims::claim_tokens(std::slice::from_ref(token));
                }
            }
        }
        fn mark_entry(effect: &mut EffectAst) {
            if let EffectAst::SubjectVerb(subject) = effect
                && let SubjectVerbActionAst::Counters(
                    crate::cards::builders::CounterActionAst::PutCounters { count, .. },
                ) = &mut subject.action
            {
                *count = count.clone().with_surface_hint(
                    ironsmith_core::ValueSurfaceHint::InlineBattlefieldEntryCounter,
                );
            }
            crate::effect_ast_traversal::for_each_nested_effects_mut(effect, true, |effects| {
                for effect in effects {
                    mark_entry(effect);
                }
            });
        }
        mark_entry(&mut counters);
        return Ok(EffectAst::Sequence {
            effects: vec![base, counters],
        });
    }
    let destination = shape.destination;
    if destination.has_unparsed_timing_words {
        return Err(CardTextError::ParseError(format!(
            "unsupported delayed return timing clause (clause: '{clause_text}')"
        )));
    }
    let delayed_timing = destination.timing.map(|timing| match timing {
        crate::grammar::effects::ReturnTimingShape::NextEndStep(player) => {
            // "under its owner's control ... that player's next end step"
            // names the returned card's owner, not a previous target player.
            let player = if player == PlayerFilter::IteratedPlayer
                && destination.controller == crate::grammar::effects::ReturnControllerShape::Owner
            {
                PlayerFilter::OwnerOf(crate::target::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::It.key()))
            } else { player };
            DelayedReturnTimingAst::NextEndStep(player)
        }
        crate::grammar::effects::ReturnTimingShape::NextUpkeep(player) => {
            DelayedReturnTimingAst::NextUpkeep(player)
        }
        crate::grammar::effects::ReturnTimingShape::EndOfCombat => {
            DelayedReturnTimingAst::EndOfCombat
        }
        crate::grammar::effects::ReturnTimingShape::NextDeclareAttackersStep(player) => {
            DelayedReturnTimingAst::NextDeclareAttackersStep(player)
        }
        crate::grammar::effects::ReturnTimingShape::UpcomingDeclareAttackersStep(player) => {
            // "under its owner's control ... at the beginning of that player's
            // next declare attackers step" (Noctis): the returned card's owner.
            let player = if player == PlayerFilter::IteratedPlayer
                && destination.controller == crate::grammar::effects::ReturnControllerShape::Owner
            {
                PlayerFilter::OwnerOf(crate::target::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::It.key()))
            } else { player };
            DelayedReturnTimingAst::UpcomingDeclareAttackersStep(player)
        }
    });
    let under_chosen_opponent_control =
        destination.controller == crate::grammar::effects::ReturnControllerShape::AnOpponent;
    let under_that_player_control = under_chosen_opponent_control
        || destination.controller == crate::grammar::effects::ReturnControllerShape::ThatPlayer;
    let return_controller = match destination.controller {
        crate::grammar::effects::ReturnControllerShape::Preserve => ReturnControllerAst::Preserve,
        crate::grammar::effects::ReturnControllerShape::You => ReturnControllerAst::You,
        crate::grammar::effects::ReturnControllerShape::Owner => ReturnControllerAst::Owner,
        crate::grammar::effects::ReturnControllerShape::ThatPlayer
        | crate::grammar::effects::ReturnControllerShape::AnOpponent => {
            // The exact player is carried by the actor of the generic
            // PutOntoBattlefield action below, so no new controller model is
            // needed here.
            ReturnControllerAst::Preserve
        }
    };
    let attached_to_target = destination
        .attached_to_tokens
        .as_deref()
        .map(|tokens| {
            let mut target = parse_return_back_reference_target(tokens)?;
            if crate::grammar::filters::reference_tag_stage::has_plural_object_head_surface(tokens)
                && let Some(filter) =
                    crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(
                        &mut target,
                    )
            {
                filter.set_plural_object_noun_surface(true);
            }
            Ok::<_, CardTextError>(target)
        })
        .transpose()?;

    let mut choice_prefix = Vec::new();
    let effect = match shape.target {
        crate::grammar::effects::ReturnTargetShape::PairedSourceAndExiled { source_subtype } => {
            let mut source_filter = ObjectFilter::source();
            if let Some(subtype) = source_subtype {
                source_filter.subtypes.push(subtype);
            }
            let exiled_filter =
                ObjectFilter::tagged(crate::tag::CompilerReferenceTag::SourceExiled.bind())
                    .in_zone(Zone::Exile);
            let mut filter = ObjectFilter::default();
            filter.any_of = vec![source_filter, exiled_filter];
            EffectAst::subject_verb_return_all_to_hand(filter)
        }
        crate::grammar::effects::ReturnTargetShape::UntargetedExiledCards {
            filter_tokens,
            count,
        } => {
            let has_explicit_source_link =
                exiled_with_source_surface.as_ref().is_some_and(|surface| {
                    !matches!(
                        surface.source,
                        ironsmith_core::ExiledWithSourceReferenceSurface::Omitted
                    )
                });
            let (filter_tokens, excludes_source) = strip_except_this_card_suffix(&filter_tokens);
            // The `exiled with this <source>` relative clause identifies the
            // source-linked set; it is not a characteristic restriction on
            // the returned cards. Parse only the authored noun phrase before
            // `exiled`, then represent the relationship with crate::tag::CompilerReferenceTag::SourceExiled.as_str().
            // This prevents a source type such as "Vehicle" or "Saga" from
            // leaking into the selected-card filter.
            let source_linked_subject = exiled_with_source_surface
                .as_ref()
                .filter(|_| has_explicit_source_link)
                .and_then(|_| {
                    crate::slice_primitives::select_position(filter_tokens, |token| {
                        token.is_word("exiled")
                    })
                })
                .map(|exiled_idx| &filter_tokens[..exiled_idx])
                .unwrap_or(filter_tokens);
            // "up to X cards from among cards exiled with this artifact" (Bag
            // of Devouring): the scope phrase restates the source-linked set.
            let source_linked_subject = match source_linked_subject
                .windows(2)
                .position(|pair| pair[0].matches_word("from") && pair[1].matches_word("among"))
            {
                Some(from_idx)
                    if has_explicit_source_link
                        && from_idx > 0
                        && source_linked_subject[from_idx + 2..].iter().all(|token| {
                            token.is_any_word(&["the", "those", "card", "cards"])
                        })
                        && source_linked_subject[from_idx + 2..]
                            .iter()
                            .any(|token| token.matches_any_word(&["card", "cards"])) =>
                {
                    crate::word_claims::claim_tokens(&source_linked_subject[from_idx..]);
                    &source_linked_subject[..from_idx]
                }
                _ => source_linked_subject,
            };
            let source_linked_excludes_current = has_explicit_source_link
                && source_linked_subject
                    .iter()
                    .any(|token| token.matches_word("other"));
            let omitted_exiled_set = exiled_with_source_surface.as_ref().is_some_and(|surface| {
                matches!(
                    surface.subject,
                    ironsmith_core::ExiledWithSourceSubjectSurface::TheExiledCard
                        | ironsmith_core::ExiledWithSourceSubjectSurface::TheExiledCards
                )
            });
            let mut filter = if omitted_exiled_set {
                ObjectFilter::default()
            } else {
                parse_object_filter(source_linked_subject, false)?
            };
            if has_explicit_source_link {
                // The dedicated move surface owns the authored `card(s)` noun.
                // Keeping the same presentation bit on the executable filter
                // would make an otherwise identical source-linked set compare
                // differently in structural renderers.
                filter.set_explicit_card_noun(false);
                filter.zone = Some(Zone::Exile);
                // In "each other card exiled with this source", `other`
                // excludes the object produced by the immediately preceding
                // exile result. It is not the ordinary source-relative
                // `ObjectFilter::other` predicate.
                filter.other = false;
            }
            // Both an explicit source link and "the exiled cards" refer to
            // objects currently in exile, including across separate abilities.
            filter.zone = Some(Zone::Exile);
            // "Return all exiled cards with aegis counters on them" (Livio):
            // without a source link, a counter-qualified set is every such
            // card in exile, not the cards this source exiled.
            let global_set = !has_explicit_source_link
                && !omitted_exiled_set
                && (filter.with_counter.is_some() || filter.name.is_some());
            // "The exiled cards" can appear in a later ability of the same
            // source. Do not let its generic `it` placeholder bind to an
            // unrelated local action (for example, a sacrifice immediately
            // before the return). Exile execution already records the
            // source/object link represented by crate::tag::CompilerReferenceTag::SourceExiled.as_str().
            filter
                .tagged_constraints
                .retain(|constraint| constraint.relation != TaggedOpbjectRelation::IsTaggedObject);
            if !global_set {
                filter = filter.match_tagged(
                    crate::tag::CompilerReferenceTag::SourceExiled.bind(),
                    TaggedOpbjectRelation::IsTaggedObject,
                );
            }
            if source_linked_excludes_current {
                filter = filter.not_tagged(crate::tag::CompilerReferenceTag::It.bind());
            }
            filter.other |= excludes_source;
            match destination.zone {
                crate::grammar::effects::ReturnZoneShape::Battlefield => {
                    if let Some(attached_to) = attached_to_target.clone() {
                        if destination.face_down {
                            return Err(CardTextError::ParseError(format!(
                                "unsupported face-down attached return-all clause (clause: '{clause_text}')"
                            )));
                        }
                        // A return-all instruction with an attachment
                        // destination must keep the returned collection and
                        // the preexisting attachment target as two distinct
                        // references. The generic move-all lowering already
                        // tags every returned object before emitting one
                        // AttachObjectsEffect, so use that typed path instead
                        // of dropping the attachment from ReturnAll.
                        let target = TargetAst::Object(filter, None, None);
                        let effect = if let Some(count) = count {
                            EffectAst::subject_verb_move_to_zone(
                                TargetAst::WithCount(Box::new(target), count),
                                Zone::Battlefield,
                                false,
                                return_controller,
                                destination.tapped,
                                Some(attached_to),
                            )
                        } else {
                            EffectAst::subject_verb_move_all_to_zone(
                                target,
                                Zone::Battlefield,
                                false,
                                return_controller,
                                destination.tapped,
                                Some(attached_to),
                            )
                        };
                        effect.with_move_to_zone_verb_surface(
                            ironsmith_core::MoveToZoneVerbSurface::Return,
                        )
                    } else if global_set && filter.name.is_some() && count.is_some() {
                        // "An exiled card named ..." is chosen at resolution
                        // from all matching cards, regardless of who exiled it.
                        let tag = crate::util::helper_tag_for_tokens(tokens, "returned_choice");
                        choice_prefix.push(EffectAst::ObjectChoices(
                            crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                                filter,
                                count: count.expect("checked counted return"),
                                count_value: None,
                                player: PlayerAst::You,
                                tag: crate::tag::TagRef::of(tag.clone()),
                            },
                        ));
                        EffectAst::subject_verb_move_to_zone(
                            TargetAst::Tagged(crate::tag::TagRef::of(tag), None),
                            Zone::Battlefield,
                            false,
                            return_controller,
                            destination.tapped,
                            None,
                        )
                        .with_move_to_zone_verb_surface(ironsmith_core::MoveToZoneVerbSurface::Return)
                    } else if count.is_some() || has_explicit_source_link {
                        if destination.face_down {
                            return Err(CardTextError::ParseError(format!(
                                "unsupported counted/source-linked face-down return clause (clause: '{clause_text}')"
                            )));
                        }
                        let target = TargetAst::Object(filter, None, None);
                        let effect = if let Some(count) = count {
                            EffectAst::subject_verb_move_to_zone(
                                TargetAst::WithCount(Box::new(target), count),
                                Zone::Battlefield,
                                false,
                                return_controller,
                                destination.tapped,
                                None,
                            )
                        } else {
                            EffectAst::subject_verb_move_all_to_zone(
                                target,
                                Zone::Battlefield,
                                false,
                                return_controller,
                                destination.tapped,
                                None,
                            )
                        };
                        effect.with_move_to_zone_verb_surface(
                            ironsmith_core::MoveToZoneVerbSurface::Return,
                        )
                    } else {
                        EffectAst::subject_verb_return_all_to_battlefield(
                            filter,
                            destination.tapped,
                            destination.face_down,
                            return_controller,
                        )
                    }
                }
                returned_zone @ (crate::grammar::effects::ReturnZoneShape::Graveyard
                    | crate::grammar::effects::ReturnZoneShape::Command) => {
                    EffectAst::subject_verb_move_to_zone(
                        TargetAst::Object(filter, None, None),
                        if returned_zone == crate::grammar::effects::ReturnZoneShape::Command {
                            Zone::Command
                        } else {
                            Zone::Graveyard
                        },
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_move_to_zone_verb_surface(ironsmith_core::MoveToZoneVerbSurface::Return)
                }
                crate::grammar::effects::ReturnZoneShape::Hand => {
                    if let Some(count) = count {
                        EffectAst::subject_verb_return_to_hand(
                            TargetAst::WithCount(
                                Box::new(TargetAst::Object(filter, None, None)),
                                count,
                            ),
                            shape.random,
                        )
                    } else {
                        EffectAst::subject_verb_return_all_to_hand(filter)
                    }
                }
            }
        }
        crate::grammar::effects::ReturnTargetShape::MultiTargetUnsupported => {
            return Err(CardTextError::ParseError(format!(
                "unsupported multi-target return clause (clause: '{clause_text}')"
            )));
        }
        crate::grammar::effects::ReturnTargetShape::All {
            set_quantifier_surface,
            raw_filter_tokens,
            filter_tokens,
            chosen_this_way_excluded,
            chosen_creature_type,
            excluded_chosen_creature_type,
            chosen_type_this_way_surface,
            discarded_or_cycled_this_turn_by,
            unsupported_qualifier,
        } => {
            if unsupported_qualifier {
                return Err(CardTextError::ParseError(format!(
                    "unsupported qualified return-all filter (clause: '{clause_text}')"
                )));
            }
            if raw_filter_tokens.is_empty() {
                return Err(CardTextError::ParseError(
                    "missing return-all filter".to_string(),
                ));
            }
            if destination.zone == crate::grammar::effects::ReturnZoneShape::Hand
                && let Some((choice_idx, consumed)) =
                    find_color_choice_phrase(SubjectVerbPrimitiveClause::new(&raw_filter_tokens))
            {
                let base_filter_tokens = trim_commas(&raw_filter_tokens[..choice_idx]);
                let trailing = trim_commas(&raw_filter_tokens[choice_idx + consumed..]);
                if !trailing.is_empty() {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported trailing color-choice return-all clause (clause: '{clause_text}')"
                    )));
                }
                if base_filter_tokens.is_empty() {
                    return Err(CardTextError::ParseError(format!(
                        "missing return-all filter before color-choice clause (clause: '{clause_text}')"
                    )));
                }
                let mut filter = parse_object_filter(&base_filter_tokens, false)?;
                filter.set_return_destination_first_surface(destination_first);
                for subtype in &destination.excluded_subtypes {
                    if filter
                        .excluded_subtypes
                        .iter()
                        .all(|existing| existing != subtype)
                    {
                        filter.excluded_subtypes.push(*subtype);
                    }
                }
                for card_type in &destination.excluded_card_types {
                    if !filter.excluded_card_types.contains(card_type) {
                        filter.excluded_card_types.push(*card_type);
                    }
                }
                return Ok(wrap_return_with_delayed_timing(
                    EffectAst::subject_verb_return_all_to_hand_of_chosen_color(filter),
                    delayed_timing,
                ));
            }
            // "Return all Auras attached to target permanent you own to their
            // owners' hands" (Scarab of the Unseen): the host is a real
            // target. Declare it, then relate the returned objects to it.
            let attached_target_split = filter_tokens.windows(3).position(|window| {
                window[0].matches_word("attached")
                    && window[1].matches_word("to")
                    && window[2].matches_word("target")
            });
            let mut attachment_target_prelude = None;
            let mut filter = if let Some(split) = attached_target_split {
                let head_tokens = trim_commas(&filter_tokens[..split]);
                let host_tokens = trim_commas(&filter_tokens[split + 2..]);
                let host = parse_target_phrase(&host_tokens)?;
                let host_tag =
                    crate::util::helper_tag_for_tokens(&host_tokens, "attachment_target");
                attachment_target_prelude = Some(EffectAst::TagAffected {
                    effect: Box::new(EffectAst::subject_verb_explicit_target_only(host)),
                    tag: host_tag.clone(),
                });
                let filter = parse_object_filter(&head_tokens, false)?
                    .match_tagged(host_tag, TaggedOpbjectRelation::AttachedToTaggedObject);
                // "attached to", found by the scan above: the attachment relation.
                crate::word_claims::claim_tokens(&filter_tokens[split..split + 2]);
                filter
            } else {
                parse_object_filter(&filter_tokens, false)?
            };
            filter.set_set_quantifier_surface(Some(set_quantifier_surface));
            filter.set_return_destination_first_surface(destination_first);
            filter.chosen_creature_type |= chosen_creature_type;
            filter.excluded_chosen_creature_type |= excluded_chosen_creature_type;
            if chosen_type_this_way_surface {
                filter.set_chosen_type_this_way_surface(true);
            }
            filter.discarded_or_cycled_this_turn_by = discarded_or_cycled_this_turn_by;
            for subtype in &destination.excluded_subtypes {
                if filter
                    .excluded_subtypes
                    .iter()
                    .all(|existing| existing != subtype)
                {
                    filter.excluded_subtypes.push(*subtype);
                }
            }
            for card_type in &destination.excluded_card_types {
                if !filter.excluded_card_types.contains(card_type) {
                    filter.excluded_card_types.push(*card_type);
                }
            }
            if let Some(excluded) = chosen_this_way_excluded {
                filter = if excluded {
                    filter.not_tagged(crate::tag::CompilerReferenceTag::It.bind())
                } else {
                    filter.match_tagged(
                        crate::tag::CompilerReferenceTag::It.bind(),
                        TaggedOpbjectRelation::IsTaggedObject,
                    )
                };
            }
            let return_all = match destination.zone {
                crate::grammar::effects::ReturnZoneShape::Battlefield => {
                    EffectAst::subject_verb_return_all_to_battlefield(
                        filter,
                        destination.tapped,
                        destination.face_down,
                        return_controller,
                    )
                }
                // "Target player returns each commander they control from the
                // battlefield to the command zone" (Leadership Vacuum): a
                // return-all moves the whole set, not one chosen object.
                returned_zone @ (crate::grammar::effects::ReturnZoneShape::Graveyard
                    | crate::grammar::effects::ReturnZoneShape::Command) => {
                    EffectAst::subject_verb_move_all_to_zone(
                        TargetAst::Object(filter, None, None),
                        if returned_zone == crate::grammar::effects::ReturnZoneShape::Command {
                            Zone::Command
                        } else {
                            Zone::Graveyard
                        },
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_move_to_zone_verb_surface(ironsmith_core::MoveToZoneVerbSurface::Return)
                }
                crate::grammar::effects::ReturnZoneShape::Hand => {
                    EffectAst::subject_verb_return_all_to_hand(filter)
                }
            };
            match attachment_target_prelude {
                Some(prelude) => EffectAst::Sequence {
                    effects: vec![prelude, return_all],
                },
                None => return_all,
            }
        }
        crate::grammar::effects::ReturnTargetShape::Singular {
            target_tokens,
            source_from_graveyard_tokens,
            source_from_graveyard_or_exile_tokens,
            dynamic_count,
            back_reference,
            top_only,
        } => {
            let choice =
                crate::grammar::choices::parse_possessive_object_choice_tokens(&target_tokens)
                    .filter(|choice| {
                        choice.actor
                            == crate::grammar::choices::PossessiveObjectChoiceActor::Opponent
                    });
            let target_tokens = choice
                .as_ref()
                .map(|choice| choice.object_tokens.clone())
                .unwrap_or(target_tokens);
            if !destination.excluded_subtypes.is_empty()
                || !destination.excluded_card_types.is_empty()
            {
                return Err(CardTextError::ParseError(format!(
                    "unsupported return exception on non-return-all clause (clause: '{clause_text}')"
                )));
            }
            let source_from_graveyard_target =
                source_from_graveyard_tokens
                    .as_deref()
                    .and_then(|prefix_tokens| match parse_target_phrase(prefix_tokens) {
                        Ok(TargetAst::Source(span)) => Some(TargetAst::Source(span)),
                        _ => None,
                    });
            let source_from_graveyard_or_exile_target = source_from_graveyard_or_exile_tokens
                .as_deref()
                .and_then(|prefix_tokens| match parse_target_phrase(prefix_tokens) {
                    Ok(TargetAst::Source(span)) => Some(TargetAst::Source(span)),
                    Ok(TargetAst::Object(filter, None, span)) if filter.source => {
                        Some(TargetAst::Source(span))
                    }
                    _ => None,
                });
            let graveyard_or_exile_source = source_from_graveyard_or_exile_target.is_some();
            let mut target = if let Some(target) = source_from_graveyard_or_exile_target {
                target
            } else if let Some(target) = source_from_graveyard_target {
                target
            } else if back_reference {
                parse_return_back_reference_target(&target_tokens)?
            } else {
                parse_target_phrase(&target_tokens)?
            };
            let words = crate::lexer::token_word_refs(tokens);
            if let Some(from) = target_tokens.iter().position(|token| token.matches_word("from"))
                && let Some(owner) =
                    crate::effect_sentences::zone_handlers::parse_graveyard_owner_prefix_lexed(
                        &target_tokens[from + 1..],
                    )
                && matches!(owner.player, PlayerAst::ItsOwner | PlayerAst::ItsController)
                && let Some(filter) =
                    crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(
                        &mut target,
                    )
            {
                let reference =
                    crate::filter::ObjectRef::tagged(crate::tag::CompilerReferenceTag::It.bind());
                filter.zone = Some(Zone::Graveyard);
                filter.owner = Some(if owner.player == PlayerAst::ItsOwner {
                    PlayerFilter::OwnerOf(reference)
                } else {
                    PlayerFilter::ControllerOf(reference)
                });
            }
            if destination.zone == crate::grammar::effects::ReturnZoneShape::Battlefield
                && crate::word_primitives::sequence_occurs(&words, &["from", "your", "graveyard"])
                && let Some(filter) =
                    crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(
                        &mut target,
                    )
            {
                // A historical attachment predicate defaults to the
                // battlefield for ordinary "attached to" queries. In a
                // return instruction, an explicit later origin phrase owns
                // the selected-card zone and owner instead.
                filter.zone = Some(Zone::Graveyard);
                filter.owner = Some(PlayerFilter::You);
                if source_from_graveyard_tokens
                    .as_deref()
                    .is_some_and(|tokens| {
                        crate::grammar::effects::parse_return_back_reference_shape(tokens)
                            == Some(crate::grammar::effects::ReturnBackReferenceShape::It)
                    })
                {
                    filter.set_singular_pronoun_reference_surface(true);
                }
            }
            let count_value = dynamic_count.then_some(crate::effect::Value::EventValue(
                crate::effect::EventValueSpec::Amount,
            ));
            if dynamic_count {
                target =
                    TargetAst::WithCount(Box::new(target), crate::effect::ChoiceCount::dynamic_x());
            }
            // The shape parser removes the selection modifier before parsing
            // the noun phrase. Preserve it as executable count metadata for
            // zone moves, just as ReturnToHand preserves its random flag.
            if shape.random
                && destination.zone != crate::grammar::effects::ReturnZoneShape::Hand
            {
                target = match target {
                    TargetAst::WithCount(inner, count) => {
                        TargetAst::WithCount(inner, count.at_random())
                    }
                    TargetAst::WithCountValue(inner, count, value) => {
                        TargetAst::WithCountValue(inner, count.at_random(), value)
                    }
                    target => TargetAst::WithCount(
                        Box::new(target),
                        crate::effect::ChoiceCount::exactly(1).at_random(),
                    ),
                };
            }
            if choice.is_some() && target_tokens.iter().any(|token| token.matches_word("target")) {
                choice_prefix.push(EffectAst::subject_verb_explicit_target_only_for_chooser(
                    target,
                    PlayerAst::Opponent,
                ));
                target = TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None);
            } else if choice.is_some() {
                let (inner, count) = match target {
                    TargetAst::WithCount(inner, count) => (*inner, count),
                    target => (target, crate::effect::ChoiceCount::exactly(1)),
                };
                let TargetAst::Object(filter, _, _) = inner else {
                    return Err(CardTextError::ParseError(
                        "opponent choice requires an object filter".into(),
                    ));
                };
                let tag = crate::util::helper_tag_for_tokens(tokens, "returned_choice");
                choice_prefix.push(EffectAst::ObjectChoices(
                    crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                        filter,
                        count,
                        count_value: count_value.clone(),
                        player: PlayerAst::Opponent,
                        tag: crate::tag::TagRef::of(tag.clone()),
                    },
                ));
                target = TargetAst::Tagged(crate::tag::TagRef::of(tag), None);
            }
            set_return_destination_first_surface(&mut target, destination_first);
            match destination.zone {
                crate::grammar::effects::ReturnZoneShape::Battlefield => {
                    if destination.face_down && (destination.transformed || destination.converted) {
                        return Err(CardTextError::ParseError(format!(
                            "unsupported face-down transformed/converted return clause (clause: '{clause_text}')"
                        )));
                    }
                    if under_that_player_control {
                        if destination.attacking
                            || destination.face_down
                            || destination.transformed
                            || destination.converted
                            || attached_to_target.is_some()
                        {
                            return Err(CardTextError::ParseError(format!(
                                "unsupported modified return under that player's control (clause: '{clause_text}')"
                            )));
                        }
                        if under_chosen_opponent_control {
                            // The chosen opponent is the "that player"
                            // antecedent of the put action below.
                            choice_prefix.push(EffectAst::subject_verb_choose_player(
                                PlayerAst::You,
                                PlayerFilter::Opponent,
                                crate::tag::CompilerReferenceTag::It.bind(),
                                false,
                                0,
                            ));
                        }
                        EffectAst::subject_verb_put_onto_battlefield(
                            PlayerAst::That,
                            target,
                            destination.tapped,
                            ReturnControllerAst::Preserve,
                        )
                    } else if let Some(attached_to) = attached_to_target {
                        // "return it to the battlefield transformed under your
                        // control attached to target opponent" (Curse DFCs):
                        // the transformed entry and the attachment compose
                        // (CR 712.14a, 303.4f); converted or counted returns
                        // remain unsupported.
                        if destination.converted || count_value.is_some() {
                            return Err(CardTextError::ParseError(format!(
                                "unsupported transformed/converted/dynamic return attached clause (clause: '{clause_text}')"
                            )));
                        }
                        let moved = EffectAst::subject_verb_move_to_zone_with_attacking(
                            target,
                            Zone::Battlefield,
                            false,
                            return_controller,
                            destination.tapped,
                            false,
                            destination.face_down,
                            Some(attached_to),
                        )
                        .with_move_to_zone_verb_surface(
                            ironsmith_core::MoveToZoneVerbSurface::Return,
                        );
                        if destination.transformed {
                            moved.with_move_to_zone_transformed()
                        } else {
                            moved
                        }
                    } else if destination.attacking || destination.face_down {
                        EffectAst::subject_verb_move_to_zone_with_attacking(
                            target,
                            Zone::Battlefield,
                            false,
                            return_controller,
                            destination.tapped,
                            destination.attacking,
                            destination.face_down,
                            None,
                        )
                        .with_move_to_zone_verb_surface(
                            ironsmith_core::MoveToZoneVerbSurface::Return,
                        )
                    } else {
                        let effect = EffectAst::subject_verb_return_to_battlefield(
                            target,
                            destination.tapped,
                            destination.transformed,
                            destination.converted,
                            return_controller,
                            count_value,
                        )
                        .with_top_only_return_choice(top_only);
                        if graveyard_or_exile_source {
                            effect.with_graveyard_or_exile_return_origin()
                        } else {
                            effect
                        }
                    }
                }
                returned_zone @ (crate::grammar::effects::ReturnZoneShape::Graveyard
                    | crate::grammar::effects::ReturnZoneShape::Command) => {
                    EffectAst::subject_verb_move_to_zone(
                        target,
                        if returned_zone == crate::grammar::effects::ReturnZoneShape::Command {
                            Zone::Command
                        } else {
                            Zone::Graveyard
                        },
                        false,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )
                    .with_move_to_zone_verb_surface(ironsmith_core::MoveToZoneVerbSurface::Return)
                }
                crate::grammar::effects::ReturnZoneShape::Hand => {
                    EffectAst::subject_verb_return_to_hand(target, shape.random)
                }
            }
        }
    };
    let retained_exiled_with_source_surface = exiled_with_source_surface.filter(|surface| {
        !matches!(
            surface.source,
            ironsmith_core::ExiledWithSourceReferenceSurface::Omitted
        )
    });
    let mut effect = effect.with_exiled_with_source_surface(retained_exiled_with_source_surface);
    effect = if destination.zone == crate::grammar::effects::ReturnZoneShape::Hand {
        effect.with_return_destination_player_surface(destination.destination_player_surface)
    } else {
        effect
    };
    if destination.zone == crate::grammar::effects::ReturnZoneShape::Battlefield
        && destination.destination_player_surface == Some(PlayerAst::That)
        && let EffectAst::SubjectVerb(subject_verb) = &mut effect
        && let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToBattlefield {
            target,
            ..
        }) = &mut subject_verb.action
        && let Some(filter) =
            crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(target)
    {
        // This surface fact distinguishes an authored "under their control"
        // destination from the ordinary rules-default owner controller. The
        // owner filter remains the executable identity of "their".
        filter.set_enters_under_controller_surface(true);
    }
    if destination.as_non_aura {
        // "return this card to the battlefield ... as a non-Aura enchantment"
        // (Takklemaggot) is part of the entry itself; never drop it.
        effect = effect.with_return_as_non_aura();
        if !matches!(
            &effect,
            EffectAst::SubjectVerb(subject_verb)
                if matches!(
                    subject_verb.action,
                    SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToBattlefield {
                        as_non_aura: true,
                        ..
                    })
                )
        ) {
            return Err(CardTextError::ParseError(format!(
                "unsupported non-Aura return clause (clause: '{clause_text}')"
            )));
        }
    }
    let effect = wrap_return_with_delayed_timing(effect, delayed_timing);
    if choice_prefix.is_empty() {
        Ok(effect)
    } else {
        choice_prefix.push(effect);
        Ok(EffectAst::Sequence {
            effects: choice_prefix,
        })
    }
}
