use crate::word_primitives::WordWindows as _;
use super::*;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::LibraryActionAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use crate::cards::builders::PermissionEffectAst;
use crate::cards::builders::ZoneMoveActionAst;

pub fn parse_search_library_sentence_with_grammar_entrypoint_lexed(
    tokens: &[OwnedLexToken],
    subject_starts_effect_lexed: fn(&[OwnedLexToken]) -> bool,
    parse_leading_effects_lexed: fn(&[OwnedLexToken]) -> Result<Vec<EffectAst>, CardTextError>,
    parse_effect_clause_lexed: fn(&[OwnedLexToken]) -> Result<EffectAst, CardTextError>,
    carry_conjugated_search_player: fn(&[EffectAst], &mut [EffectAst]),
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    fn has_trailing_that_player_shuffle(tokens: &[OwnedLexToken]) -> bool {
        TRAILING_THAT_PLAYER_SHUFFLE_PHRASES
            .iter()
            .any(|phrase| primitives::find_phrase_start(tokens, phrase).is_some())
    }

    fn nested_iterated_object_filter(effect: &EffectAst) -> Option<ObjectFilter> {
        if let EffectAst::ForEach(ForEachEffectAst::ForEachObject { filter, .. }) = effect {
            return Some(filter.clone());
        }
        let mut found = None;
        crate::model::visit::for_each_nested_effects(effect, true, |nested| {
            if found.is_none() {
                found = nested.iter().find_map(nested_iterated_object_filter);
            }
        });
        found
    }

    if parse_each_chosen_player_search_put_top_shape(tokens).is_some() {
        let mut filter = ObjectFilter::default();
        filter.zone = Some(Zone::Library);
        return Ok(Some(vec![EffectAst::ForEach(
            ForEachEffectAst::ForEachPlayersFiltered {
                sequential: false,
                filter: PlayerFilter::target_player(),
                effects: vec![EffectAst::subject_verb_search_library(
                    filter,
                    Zone::Library,
                    PlayerAst::That,
                    PlayerAst::That,
                    SearchSelectionMode::Exact,
                    false,
                    None,
                    true,
                    ChoiceCount::exactly(1),
                    None,
                    Some(Value::Fixed(1)),
                    crate::effect::SearchResultReferenceSurface::ThatCard,
                    false,
                    false,
                    false,
                )],
            },
        )]));
    }

    let clause_display = render_token_slice(tokens);
    let Some(head_split) = split_search_library_sentence_head_lexed(tokens) else {
        return Ok(None);
    };

    // "search ... and reveal them, then roll a d20" (Druid of the Emerald
    // Grove): a trailing random-result action is its own instruction, which
    // the search program would otherwise drop. Leave the sentence to the
    // comma-then chain, which reads each part.
    if head_split.search_tokens.windows(3).any(|window| {
        window[0].is_comma()
            && window[1].matches_word("then")
            && window[2].matches_any_word(&["roll", "rolls", "flip", "flips"])
    }) {
        return Ok(None);
    }
    // A leading condition belongs to the complete search program. Let the
    // conditional grammar claim it rather than treating it as an actor.
    let leading_words = crate::lexer::token_word_refs(head_split.subject_tokens);
    if leading_words.starts_with(&["if"]) || leading_words.starts_with(&["then", "if"]) {
        return Ok(None);
    }

    let subject_prelude = if search_library_counted_colors_prelude_lexed(
        head_split.subject_tokens,
        head_split.search_tokens,
    ) {
        SearchLibraryLeadingPrelude {
            subject_tokens: &[],
            leading_effects: Vec::new(),
        }
    } else {
        parse_search_library_leading_effect_prelude_lexed(
            head_split.subject_tokens,
            subject_starts_effect_lexed,
            parse_leading_effects_lexed,
        )?
    };
    let subject_tokens = subject_prelude.subject_tokens;
    let sentence_has_direct_may = head_split.sentence_has_direct_may;
    let trailing_that_player_shuffle = has_trailing_that_player_shuffle(tokens);
    let mut leading_effects = subject_prelude.leading_effects;
    let wrap_each_target_player =
        search_library_subject_wraps_each_target_player_lexed(subject_tokens);
    let player_iteration_filter =
        search_library_subject_player_iteration_filter_lexed(subject_tokens);
    // "Each other player searches their library" already has a complete
    // subject. An additional object iterator would repeat the search once
    // per permanent and bind "their library" to the permanent's controller.
    let iterated_subject_filter = if player_iteration_filter.is_some() || wrap_each_target_player {
        crate::word_claims::claim_tokens(subject_tokens);
        None
    } else {
        parse_search_library_iterated_object_subject_lexed(subject_tokens)?
    };
    // A leading `for each <object>` clause is parsed as an effect prelude and
    // therefore removed from `subject_tokens`.  It still supplies the
    // contextual player for possessives in the search body (for example,
    // "that player's library" after iterating permanents a targeted opponent
    // controls).
    let leading_iterated_subject_filter = leading_effects
        .iter()
        .rev()
        .find_map(nested_iterated_object_filter);
    let chooser = if player_iteration_filter.is_some() {
        PlayerAst::That
    } else {
        match parse_subject(subject_tokens) {
            SubjectAst::Player(player) => player,
            _ => PlayerAst::Implicit,
        }
    };
    crate::parse_trace::event(format!(
        "effect-route: subject-verb verb=Search subject={}",
        if subject_tokens.is_empty() {
            "implicit"
        } else {
            "explicit"
        }
    ));

    let search_tokens = head_split.search_tokens;
    if !search_library_starts_with_search_verb_lexed(search_tokens) {
        return Ok(None);
    }
    if LexedClause::new(search_tokens).words().is_empty() {
        return Ok(None);
    }
    let Some(subject_routing) = derive_search_library_subject_routing_lexed(search_tokens, chooser)
    else {
        return Ok(None);
    };
    let player = subject_routing.player;
    let search_player_target = subject_routing.search_player_target;
    let mut forced_library_owner = subject_routing.forced_library_owner;
    // In an object iteration, "that player's library" refers to the
    // controller of the current iterand.  Preserve a statically constrained
    // controller (for example, a targeted opponent) so the collected search
    // results can be followed by one shuffle for that player; otherwise keep
    // the current object identity explicit through the scoped `__it__` tag.
    if let Some(iterated_filter) = iterated_subject_filter
        .as_ref()
        .or(leading_iterated_subject_filter.as_ref())
        && (matches!(forced_library_owner, Some(PlayerFilter::IteratedPlayer))
            || (forced_library_owner.is_none()
                && matches!(player, PlayerAst::That | PlayerAst::ItsController)))
    {
        forced_library_owner = Some(iterated_filter.controller.clone().unwrap_or_else(|| {
            PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
            ))
        }));
    }
    let search_zones_override = subject_routing.search_zones_override;
    let optional_search_zones = search_tokens.iter().take_while(|token| !token.matches_word("for")).any(|token| token.matches_word("and/or"));
    if search_library_has_unsupported_top_position_probe_lexed(search_tokens) {
        return Err(CardTextError::ParseError(format!(
            "unsupported search-library top-position clause (clause: '{}')",
            clause_display
        )));
    }

    let clause_markers = scan_search_library_clause_markers_lexed(search_tokens)
        .expect("grammar-owned search-library clause marker scan should produce defaults");
    let for_idx = clause_markers.for_idx;
    let put_idx = clause_markers.put_idx;
    let has_explicit_destination = clause_markers.has_explicit_destination;
    let filter_boundary = clause_markers.filter_boundary;

    let filter_end =
        find_search_library_filter_boundary_lexed(search_tokens, for_idx, filter_boundary)
            .filter_end;

    if filter_end <= for_idx + 1 {
        return Err(CardTextError::ParseError(format!(
            "missing search filter in search-library sentence (clause: '{}')",
            clause_display
        )));
    }

    let count_tokens = &search_tokens[for_idx + 1..filter_end];
    let count_prefix = parse_search_library_count_prefix_lexed(count_tokens);
    let mut count = count_prefix.count;
    let search_mode = count_prefix.search_mode;
    let mut count_used = count_prefix.count_used;
    let mut prefix_count_value = count_prefix.count_value;

    // A comparative player choice supplies both operands for a following
    // "number of ... equal to the difference" search. Bind the chosen-player
    // tag before lowering the ordinary dynamic-count search.
    let mut filter_end = filter_end;
    if primitives::parse_prefix(count_tokens, primitives::phrase(&["a", "number", "of"])).is_some()
        && let Some((suffix, _, rest)) = primitives::find_prefix(count_tokens, || {
            primitives::phrase(&["equal", "to", "the", "difference"])
        })
        && rest.is_empty()
        && suffix > 3
        && let Some(EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Choices(crate::cards::builders::ChoiceActionAst::ChoosePlayer {
                    filter: PlayerFilter::OpponentWithMoreControlledObjectsThan { player, filter, .. },
                    tag,
                    ..
                }),
            ..
        })) = leading_effects.last()
    {
        let mut chosen = filter.as_ref().clone();
        chosen.controller = Some(PlayerFilter::TaggedPlayer(tag.clone().into()));
        let mut reference = filter.as_ref().clone();
        reference.controller = Some(player.as_ref().clone());
        prefix_count_value = Some(
            Value::Add(
                Box::new(Value::Count(chosen)),
                Box::new(Value::Scaled(Box::new(Value::Count(reference)), -1)),
            )
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::Difference),
        );
        count = ChoiceCount::dynamic_x();
        count_used = 3;
        filter_end = for_idx + 1 + suffix;
    }

    let filter_start = for_idx + 1 + count_used;
    if filter_start >= filter_end {
        return Err(CardTextError::ParseError(format!(
            "missing object selector in search-library sentence (clause: '{}')",
            clause_display
        )));
    }

    let mut raw_filter_tokens = trim_commas(&search_tokens[filter_start..filter_end]).to_vec();
    if let Some(rest_len) =
        primitives::parse_prefix(&raw_filter_tokens, primitives::phrase(THAT_MANY_PREFIX))
            .map(|(_, rest)| rest.len())
    {
        prefix_count_value.get_or_insert(Value::Count(ObjectFilter::tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
        )));
        count = if search_mode == SearchSelectionMode::Optional {
            ChoiceCount::up_to_dynamic_x()
        } else {
            ChoiceCount::dynamic_x()
        };
        let consumed = raw_filter_tokens.len().saturating_sub(rest_len);
        raw_filter_tokens.drain(0..consumed);
    }
    // "search your library for a number of basic land cards equal to the
    // other result" (Wild Endeavor): a trailing "equal to <value>" sets the
    // dynamic count of a "a number of" search.
    if prefix_count_value.is_none()
        && let Some(equal_idx) = raw_filter_tokens
            .windows(2)
            .position(|window| window[0].matches_word("equal") && window[1].matches_word("to"))
        && equal_idx > 0
        && let Some((value, used)) =
            crate::grammar::shared_util::value_expr::parse_value_expr_tokens(
                &raw_filter_tokens[equal_idx + 2..],
            )
        && trim_commas(&raw_filter_tokens[equal_idx + 2 + used..]).is_empty()
    {
        let mut head = trim_commas(&raw_filter_tokens[..equal_idx]).to_vec();
        let words = crate::lexer::token_word_refs(&head);
        let number_of_len = match words.as_slice() {
            ["a", "number", "of", ..] => Some(3),
            ["number", "of", ..] => Some(2),
            _ => None,
        };
        // Only the consumed count prefix ("for a number of ...") may supply
        // the "number of" proof; the value after "equal to" ("the number of
        // lands you control") must not.
        let count_words =
            crate::lexer::token_word_refs(&count_tokens[..count_used.min(count_tokens.len())]);
        let counted_by_prefix = count_words.word_windows(2).any(|window| window == ["number", "of"]);
        // "with mana value less than or equal to <value>" and "power equal
        // to <value>" are comparisons inside the selector, not a count.
        let comparison_head = words.last().is_some_and(|word| {
            matches!(
                *word,
                "or" | "than" | "value" | "power" | "toughness" | "mana" | "lesser" | "greater"
            )
        });
        if !comparison_head && (number_of_len.is_some() || counted_by_prefix) {
            if let Some(len) = number_of_len {
                head.drain(..len);
            }
            // The "equal to" this count was split at.
            crate::word_claims::claim_tokens(&raw_filter_tokens[equal_idx..equal_idx + 2]);
            prefix_count_value = Some(value);
            count = if search_mode == SearchSelectionMode::Optional {
                ChoiceCount::up_to_dynamic_x()
            } else {
                ChoiceCount::dynamic_x()
            };
            raw_filter_tokens = head;
        }
    }
    let (filter_tokens, count_value) = if let Some((base_filter_tokens, count_value)) =
        split_search_library_count_value_clause_lexed(&raw_filter_tokens)?
    {
        (base_filter_tokens, Some(count_value))
    } else {
        (raw_filter_tokens, prefix_count_value)
    };
    let (filter_tokens, mana_constraint) = if let Some((base_filter_tokens, mana_constraint)) =
        extract_search_library_mana_constraint(&filter_tokens)
    {
        (base_filter_tokens, Some(mana_constraint))
    } else {
        (filter_tokens.to_vec(), None)
    };
    let (filter_tokens, distinct_names) =
        strip_search_library_different_names_clause_lexed(&filter_tokens);
    let mut basic_land_type_slots =
        parse_search_library_basic_land_type_slots_lexed(&filter_tokens);
    let same_name_split = if basic_land_type_slots.is_none() {
        parse_search_library_same_name_reference_lexed(
            &filter_tokens,
            filter_tokens.clone(),
            &clause_display,
        )?
    } else {
        SearchLibrarySameNameSplit {
            filter_tokens: filter_tokens.clone(),
            same_name_reference: None,
            same_name_relation: TaggedOpbjectRelation::SameNameAsTagged,
            same_name_antecedent_surface: None,
        }
    };
    let filter_tokens = same_name_split.filter_tokens;
    let same_name_reference = same_name_split.same_name_reference;
    let same_name_relation = same_name_split.same_name_relation;
    let same_name_antecedent_surface = same_name_split.same_name_antecedent_surface;
    let same_name_reference_requires_setup = matches!(
        same_name_reference,
        Some(SearchLibrarySameNameReference::Target(_))
            | Some(SearchLibrarySameNameReference::Choose { .. })
    );

    // A bare article count ("for a card named A and a card named B") leaves
    // the named items to supply their own one-card counts.
    let article_count_only = count_used == 1
        && count.is_single()
        && count_value.is_none()
        && search_tokens
            .get(for_idx + 1)
            .is_some_and(|token| token.is_word("a") || token.is_word("an"));
    let named_filters = if basic_land_type_slots.is_none() && (count_used == 0 || article_count_only)
    {
        split_search_named_item_filters_lexed(&filter_tokens, &clause_display)?
    } else {
        None
    };
    let mut filter = if basic_land_type_slots.is_none() {
        parse_search_library_object_filter_lexed(&filter_tokens, &clause_display)?
    } else {
        ObjectFilter::default()
    };
    // "with total mana value 6 or less" bounds the found set (CR 118.3).
    if filter.target_set_aggregate_constraint.is_none() {
        filter.target_set_aggregate_constraint =
            crate::grammar::shared_util::aggregate_constraints::lift_total_mana_value_choice_constraint(
                &filter_tokens,
                &mut filter,
            )
            .map(Box::new);
    }
    filter.distinct_names = distinct_names;
    if let Some(same_name_tag) = same_name_reference
        .as_ref()
        .map(|reference| match reference {
            SearchLibrarySameNameReference::Tagged(tag) => tag.clone(),
            SearchLibrarySameNameReference::Target(_) => {
                (crate::tag::CompilerReferenceTag::It.bind()).into()
            }
            SearchLibrarySameNameReference::Choose { tag, .. } => tag.clone(),
        })
    {
        filter.set_same_name_antecedent_surface(same_name_antecedent_surface);
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: same_name_tag.clone(),
            relation: same_name_relation,
        });
    }
    // "an instant or sorcery card you own" (Invasion of Arcavios): the
    // trailing ownership clause qualifies the whole union, not only the arm
    // it was read with.
    if filter.owner.is_none()
        && let [leading @ .., last] = filter.any_of.as_slice()
        && let Some(owner) = last.owner.clone()
        && !leading.is_empty()
        && leading.iter().all(|branch| branch.owner.is_none())
    {
        for branch in &mut filter.any_of {
            branch.owner = None;
        }
        filter.owner = Some(owner);
    }
    if filter.owner.is_none()
        && let Some(owner) = forced_library_owner.clone()
    {
        filter.owner = Some(owner);
    }
    normalize_search_library_filter(&mut filter);
    if let Some(mana_constraint) = mana_constraint {
        apply_search_library_mana_constraint(&mut filter, mana_constraint);
    }
    let search_zones_are_library_only = match search_zones_override.as_ref() {
        None => true,
        Some(zones) => zones.len() == 1 && zones[0] == Zone::Library,
    };
    if search_zones_are_library_only {
        filter.zone = Some(Zone::Library);
    }

    let discard_before_shuffle_followup =
        find_search_library_discard_before_shuffle_followup_lexed(search_tokens, put_idx);
    let discard_after_shuffle_followup =
        find_search_library_discard_after_shuffle_followup_lexed(search_tokens, put_idx);
    let trailing_discard_before_shuffle = discard_before_shuffle_followup.is_some();
    let effect_routing = derive_search_library_effect_routing_lexed(
        tokens,
        search_tokens,
        clause_markers,
        trailing_discard_before_shuffle,
    );
    let destination = effect_routing.destination;
    // A search that reaches another player's library hands the card to you only
    // when the put clause says so; otherwise the move preserves its controller.
    let searched_controller = if effect_routing.enters_under_your_control {
        // The put instruction's controller phrase is read here (Bribery).
        if let Some(index) = tokens.windows(3).position(|window| {
            window[0].matches_word("under") && window[1].matches_word("your") && window[2].matches_word("control")
        }) {
            crate::word_claims::claim_tokens(&tokens[index..index + 3]);
        }
        ReturnControllerAst::You
    } else {
        ReturnControllerAst::Preserve
    };
    let reveal = effect_routing.reveal;
    let face_down_exile = effect_routing.face_down_exile;
    let original_shuffle = effect_routing.shuffle;
    let trailing_create_followup = find_search_library_trailing_create_followup_lexed(
        search_tokens,
        put_idx.unwrap_or(filter_boundary),
    );
    let shuffle = original_shuffle && trailing_create_followup.is_none();
    let split_battlefield_and_hand = effect_routing.split_battlefield_and_hand;
    let library_position_from_top = effect_routing.library_position_from_top.clone();
    let attachment_target = search_put_attachment_target(search_tokens, clause_markers.put_idx)?;
    let mut handled_direct_may_in_iterated_search = false;
    let mut effects = if let Some(mut slots) = basic_land_type_slots.take() {
        if !has_explicit_destination || !search_zones_are_library_only {
            return Err(CardTextError::ParseError(format!(
                "unsupported each-basic-land-type search-library clause (clause: '{}')",
                clause_display
            )));
        }
        for slot in &mut slots {
            if slot.filter.owner.is_none()
                && let Some(owner) = forced_library_owner.clone()
            {
                slot.filter.owner = Some(owner);
            }
        }
        vec![EffectAst::subject_verb_search_library_slots(
            player,
            slots,
            destination,
            reveal,
            crate::tag::CompilerReferenceTag::SearchLibrarySlotsProgress.bind(),
        )]
    } else if !effect_routing.battlefield_entry_counters.is_empty() {
        vec![
            EffectAst::subject_verb_search_library(
                filter,
                destination,
                chooser,
                player,
                search_mode,
                reveal,
                effect_routing.reveal_reference_surface,
                shuffle,
                count,
                count_value.clone(),
                library_position_from_top,
                effect_routing.result_reference_surface,
                effect_routing.search_top_in_any_order_surface,
                destination == Zone::Battlefield && effect_routing.has_tapped_modifier,
                effect_routing.enters_under_your_control,
            )
            .with_search_zones(
                search_zones_override
                    .clone()
                    .unwrap_or_else(|| vec![Zone::Library]),
            )
            .with_search_battlefield_entry_counters(
                effect_routing.battlefield_entry_counters.clone(),
            ),
        ]
    } else if let Some(iterated_filter) = iterated_subject_filter.clone()
        && has_explicit_destination
        && named_filters.is_none()
        && !split_battlefield_and_hand
        && !(destination == Zone::Exile && face_down_exile)
    {
        let searched_tag: TagKey = (crate::tag::CompilerReferenceTag::Searched.bind()).into();
        let search_zones = search_zones_override.unwrap_or_else(|| vec![Zone::Library]);
        let battlefield_tapped =
            destination == Zone::Battlefield && effect_routing.has_tapped_modifier;
        // Always use the search subject `player` so the shuffle references
        // the searcher, not the last-referenced player from a preceding effect.
        let shuffle_player = player;

        let mut per_object_effects = vec![EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                optional_search_zones,
                filter,
                count,
                count_value: count_value.clone(),
                player: chooser,
                tag: crate::tag::TagRef::of(searched_tag.clone()),
                zones: search_zones.clone(),
                search_mode: Some(search_mode),
            },
        )];
        if sentence_has_direct_may {
            handled_direct_may_in_iterated_search = true;
            per_object_effects = vec![if matches!(chooser, PlayerAst::You | PlayerAst::Implicit) {
                EffectAst::Permissions(PermissionEffectAst::May {
                    effects: per_object_effects,
                })
            } else {
                EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    player: chooser,
                    effects: per_object_effects,
                })
            }];
        }

        let mut sequence = vec![EffectAst::ForEach(ForEachEffectAst::ForEachObject {
            filter: iterated_filter,
            effects: per_object_effects,
        })];
        if reveal {
            sequence.push(EffectAst::subject_verb_reveal_tagged(
                crate::tag::TagRef::of(searched_tag.clone()),
            ));
        }
        if shuffle && destination == Zone::Library && zones_have(&search_zones, Zone::Library) {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                shuffle_player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence.push(EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
            tag: crate::tag::TagRef::of(searched_tag.clone()),
            effects: vec![EffectAst::subject_verb_move_to_zone(
                TargetAst::Tagged(
                    crate::tag::TagRef::of(searched_tag),
                    span_from_tokens(tokens),
                ),
                destination,
                matches!(destination, Zone::Library),
                searched_controller,
                battlefield_tapped,
                None,
            )],
        }));
        if shuffle && !(destination == Zone::Library && zones_have(&search_zones, Zone::Library)) {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                shuffle_player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else if let Some(named_items) = named_filters {
        let searched_tag: TagKey = crate::tag::declared_key("searched_named").into();
        let zones = search_zones_override.unwrap_or_else(|| vec![Zone::Library]);
        // "a card named A and/or a card named B": up to one of each name.
        let (named_count, named_search_mode) = if named_items.each_optional {
            (ChoiceCount::up_to(1), SearchSelectionMode::Optional)
        } else {
            (ChoiceCount::exactly(1), SearchSelectionMode::Exact)
        };
        let mut sequence = Vec::new();
        for mut named_filter in named_items.filters {
            if named_filter.owner.is_none()
                && let Some(owner) = forced_library_owner.clone()
            {
                named_filter.owner = Some(owner);
            }
            normalize_search_library_filter(&mut named_filter);
            sequence.push(EffectAst::ObjectChoices(
                ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                    optional_search_zones,
                    filter: named_filter,
                    count: named_count,
                    count_value: None,
                    player: chooser,
                    tag: crate::tag::TagRef::of(searched_tag.clone()),
                    zones: zones.clone(),
                    search_mode: Some(named_search_mode),
                },
            ));
        }
        if reveal {
            sequence.push(EffectAst::subject_verb_reveal_tagged(
                crate::tag::TagRef::of(searched_tag.clone()),
            ));
        }
        sequence.push(EffectAst::subject_verb_move_to_zone(
            TargetAst::Tagged(
                crate::tag::TagRef::of(searched_tag),
                span_from_tokens(tokens),
            ),
            destination,
            matches!(destination, Zone::Library),
            searched_controller,
            destination == Zone::Battlefield && effect_routing.has_tapped_modifier,
            None,
        ));
        if shuffle && zones_have(&zones, Zone::Library) {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else if !has_explicit_destination {
        let chosen_tag: TagKey = (crate::tag::CompilerReferenceTag::Searched.bind()).into();
        let search_zones = search_zones_override.unwrap_or_else(|| vec![Zone::Library]);
        let mut sequence = vec![EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                optional_search_zones,
                filter,
                count,
                count_value: count_value.clone(),
                player: chooser,
                tag: crate::tag::TagRef::of(chosen_tag.clone()),
                zones: search_zones.clone(),
                search_mode: Some(search_mode),
            },
        )];
        if reveal {
            sequence.push(EffectAst::subject_verb_reveal_tagged(
                crate::tag::TagRef::of(chosen_tag.clone()),
            ));
        }
        if shuffle && zones_have(&search_zones, Zone::Library) {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else if let Some(search_zones) = search_zones_override
        .clone()
        .or_else(|| attachment_target.as_ref().map(|_| vec![Zone::Library]))
    {
        let chosen_tag: TagKey =
            (crate::tag::CompilerReferenceTag::SearchedMultiZone.bind()).into();
        let battlefield_tapped =
            destination == Zone::Battlefield && effect_routing.has_tapped_modifier;
        // Use the search subject `player` (e.g. Implicit/You) rather than
        // PlayerAst::That, which would resolve to the last referenced player
        // in a preceding effect (e.g. "target player" from a damage clause).
        let shuffle_player = player;
        let mut sequence = vec![EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                optional_search_zones,
                filter,
                count,
                count_value: count_value.clone(),
                player: chooser,
                tag: crate::tag::TagRef::of(chosen_tag.clone()),
                zones: search_zones.clone(),
                search_mode: Some(search_mode),
            },
        )];
        if reveal {
            sequence.push(EffectAst::subject_verb_reveal_tagged(
                crate::tag::TagRef::of(chosen_tag.clone()),
            ));
        }
        if shuffle
            && destination == Zone::Library
            && zones_have(&search_zones, Zone::Library)
            && !trailing_that_player_shuffle
        {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                shuffle_player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        if destination == Zone::Exile {
            // The selected cards are one exile action. Tag its actual outcome
            // separately from the searched set so source-zone follow-ups
            // exclude cards whose zone change was replaced.
            sequence.push(EffectAst::TagAffected {
                effect: Box::new(EffectAst::subject_verb_exile(
                    TargetAst::Tagged(
                        crate::tag::TagRef::of(chosen_tag.clone()),
                        span_from_tokens(tokens),
                    ),
                    face_down_exile,
                )),
                tag: helper_tag_for_tokens(tokens, "exiled"),
            });
        } else {
            let mut per_tag_effects = vec![EffectAst::subject_verb_move_to_zone(
                TargetAst::Tagged(
                    crate::tag::TagRef::of(chosen_tag.clone()),
                    span_from_tokens(tokens),
                ),
                destination,
                matches!(destination, Zone::Library),
                ReturnControllerAst::Preserve,
                battlefield_tapped,
                None,
            )];
            if destination == Zone::Battlefield
                && let Some(target) = attachment_target.clone()
            {
                per_tag_effects.push(EffectAst::subject_verb_attach(
                    TargetAst::Tagged(
                        crate::tag::TagRef::of(chosen_tag.clone()),
                        span_from_tokens(tokens),
                    ),
                    target,
                ));
            }
            // "search your graveyard, hand, and library for a card named ...,
            // put it onto the battlefield, then shuffle" (Kassandra): a single
            // searched card is moved directly; only a collection needs the
            // per-card loop. A put joined by "and" ("... for a Dragon card and
            // put it", Last Light of Durin's Day) keeps the loop, whose
            // renderer carries the authored conjunction.
            let put_joined_by_and = clause_markers
                .put_idx
                .and_then(|idx| idx.checked_sub(1))
                .and_then(|idx| search_tokens.get(idx))
                .is_some_and(|token| token.matches_word("and"));
            // "search your library, graveyard, and/or outside the game for an
            // instant or sorcery card you own, reveal it, and put it into your
            // hand" (Invasion of Arcavios): the single card moves directly and
            // keeps the authored destination owner.
            let put_into_your_hand = destination == Zone::Hand
                && clause_markers.put_idx.is_some_and(|idx| {
                    search_tokens[idx..].windows(2).any(|pair| {
                        pair[0].matches_word("your") && pair[1].matches_word("hand")
                    })
                });
            if put_into_your_hand
                && count.is_single()
                && let [EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                    action:
                        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                            destination_player_surface,
                            ..
                        }),
                    ..
                })] = per_tag_effects.as_mut_slice()
            {
                *destination_player_surface = Some(PlayerAst::You);
                sequence.extend(per_tag_effects);
            } else if destination == Zone::Battlefield
                && count.is_single()
                && per_tag_effects.len() == 1
                && !put_joined_by_and
            {
                sequence.extend(per_tag_effects);
            } else {
                sequence.push(EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                    tag: crate::tag::TagRef::of(chosen_tag.clone()),
                    effects: per_tag_effects,
                }));
            }
        }
        if shuffle
            && !(destination == Zone::Library && zones_have(&search_zones, Zone::Library))
            && !trailing_that_player_shuffle
        {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                shuffle_player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else if split_battlefield_and_hand {
        let battlefield_tapped = effect_routing.has_tapped_modifier;
        if filter.owner.is_none() && matches!(player, PlayerAst::You | PlayerAst::Implicit) {
            filter.owner = Some(PlayerFilter::You);
        }
        let searched_tag = helper_tag_for_tokens(tokens, "searched_split");
        let battlefield_tag = helper_tag_for_tokens(tokens, "searched_split_battlefield");
        let battlefield_filter = ObjectFilter::tagged(searched_tag.clone()).in_zone(Zone::Library);
        let battlefield_controller = if matches!(player, PlayerAst::You | PlayerAst::Implicit) {
            ReturnControllerAst::You
        } else {
            ReturnControllerAst::Owner
        };
        let mut sequence = vec![EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                optional_search_zones,
                filter,
                count,
                count_value: count_value.clone(),
                player: chooser,
                tag: crate::tag::TagRef::of(searched_tag.clone()),
                zones: vec![Zone::Library],
                search_mode: Some(search_mode),
            },
        )];
        if reveal {
            sequence.push(EffectAst::subject_verb_reveal_tagged(
                crate::tag::TagRef::of(searched_tag.clone()),
            ));
        }
        sequence.extend([
            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
                filter: battlefield_filter,
                count: ChoiceCount::exactly(1),
                player: chooser,
                tag: crate::tag::TagRef::of(battlefield_tag.clone()),
                zone: Zone::Library,
            }),
            EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                tag: crate::tag::TagRef::of(battlefield_tag.clone()),
                effects: vec![EffectAst::subject_verb_put_onto_battlefield(
                    chooser,
                    TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None),
                    battlefield_tapped,
                    battlefield_controller,
                )],
            }),
            EffectAst::subject_verb(
                SubjectVerbRoleAst::Actor,
                PlayerAst::Implicit,
                SubjectVerbActionAst::Library(LibraryActionAst::PutTaggedRemainderInZone {
                    tag: crate::tag::TagRef::of(searched_tag),
                    keep_tagged: crate::tag::TagRef::of(battlefield_tag),
                    zone: Zone::Hand,
                    surface: ironsmith_core::LibraryRemainderSurface::Rest,
                }),
            ),
        ]);
        if shuffle {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else if destination == Zone::Exile && face_down_exile {
        let searched_tag: TagKey = crate::tag::declared_key("searched_face_down").into();
        let mut sequence = vec![
            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                optional_search_zones,
                filter,
                count,
                count_value: count_value.clone(),
                player: chooser,
                tag: crate::tag::TagRef::of(searched_tag.clone()),
                zones: vec![Zone::Library],
                search_mode: Some(search_mode),
            }),
            EffectAst::subject_verb_exile_with_pile_shuffle(
                TargetAst::Tagged(crate::tag::TagRef::of(searched_tag), span_from_tokens(tokens)),
                true,
                effect_routing.shuffle_face_down_pile,
            ),
        ];
        if shuffle {
            sequence.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
        sequence
    } else {
        let battlefield_tapped =
            destination == Zone::Battlefield && effect_routing.has_tapped_modifier;
        vec![
            EffectAst::subject_verb_search_library(
                filter,
                destination,
                chooser,
                player,
                search_mode,
                reveal,
                effect_routing.reveal_reference_surface,
                shuffle,
                count,
                count_value.clone(),
                library_position_from_top,
                effect_routing.result_reference_surface,
                effect_routing.search_top_in_any_order_surface,
                battlefield_tapped,
                effect_routing.enters_under_your_control,
            )
            .with_search_battlefield_entry_counters(
                effect_routing.battlefield_entry_counters.clone(),
            ),
        ]
    };
    if effect_routing.enters_under_target_player_control {
        effects = effects
            .into_iter()
            .map(|effect| effect.with_search_battlefield_controller(PlayerAst::Target))
            .collect();
    }

    if let Some(discard_followup) = discard_before_shuffle_followup {
        let discard_tokens =
            trim_commas(&search_tokens[discard_followup.discard_idx..discard_followup.discard_end]);
        if !discard_tokens.is_empty() {
            effects.push(parse_effect_clause_lexed(&discard_tokens)?);
        }
        effects.push(EffectAst::subject_verb(
            SubjectVerbRoleAst::LibraryOwner,
            player,
            SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
        ));
    }

    if let Some(discard_tokens) = discard_after_shuffle_followup {
        let mut discard = parse_effect_clause_lexed(discard_tokens)?;
        // The strict boundary helper starts at the authored verb in
        // `..., shuffle, then discard ...`; its omitted subject is the search
        // actor, not a newly selected opponent inherited from an earlier
        // sentence. Preserve that actor explicitly before reference carry can
        // reinterpret the subjectless clause.
        if crate::lexer::parser_token_word_refs(discard_tokens)
            .first()
            .is_some_and(|word| *word == "discard")
            && let EffectAst::SubjectVerb(discard) = &mut discard
            && matches!(
                discard.action,
                SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Discard { .. })
            )
        {
            discard.subject.player = player;
        }
        effects.push(discard);
    }

    if trailing_that_player_shuffle {
        let mut has_existing_shuffle = false;
        for effect in &mut effects {
            if let EffectAst::SubjectVerb(subject_verb) = effect {
                match &subject_verb.action {
                    SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary) => {
                        has_existing_shuffle = true;
                        if matches!(
                            subject_verb.subject.player,
                            PlayerAst::You | PlayerAst::Implicit
                        ) {
                            subject_verb.subject.player = PlayerAst::That;
                        }
                    }
                    // A search with `shuffle: true` already lowers to its own
                    // library shuffle. Do not append a second effect merely
                    // because Oracle spells the same shuffle out as a trailing
                    // "Then that player shuffles" sentence.
                    SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::SearchLibrary {
                        shuffle: true,
                        ..
                    }) => {
                        has_existing_shuffle = true;
                    }
                    _ => {}
                }
            }
        }
        if !has_existing_shuffle {
            effects.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
    }

    if let Some(target) = search_player_target {
        effects.insert(0, EffectAst::subject_verb_target_only(target));
    }

    if let Some(trailing_tokens) = find_search_library_trailing_life_followup_lexed(
        search_tokens,
        put_idx.unwrap_or(filter_boundary),
    ) {
        let trailing_effect = parse_effect_clause_lexed(trailing_tokens)?;
        effects.push(trailing_effect);
    }

    if let Some(trailing_tokens) = trailing_create_followup {
        let trailing_effect = parse_effect_clause_lexed(trailing_tokens)?;
        effects.push(trailing_effect);
        if original_shuffle {
            effects.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::LibraryOwner,
                player,
                SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
            ));
        }
    }

    if let Some(reference) = same_name_reference {
        match reference {
            SearchLibrarySameNameReference::Tagged(_) => {}
            SearchLibrarySameNameReference::Target(target) => {
                effects.insert(0, EffectAst::subject_verb_target_only(target));
            }
            SearchLibrarySameNameReference::Choose { filter, tag } => {
                if same_name_relation == TaggedOpbjectRelation::DifferentNameFromTagged {
                    effects.insert(
                        0,
                        EffectAst::subject_verb_tag_matching_objects(
                            filter,
                            vec![Zone::Battlefield],
                            crate::tag::TagRef::of(tag),
                        ),
                    );
                } else {
                    effects.insert(
                        0,
                        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
                            filter,
                            count: ChoiceCount::exactly(1),
                            count_value: None,
                            player,
                            tag: crate::tag::TagRef::of(tag),
                        }),
                    );
                }
            }
        }
    }

    if sentence_has_direct_may && !handled_direct_may_in_iterated_search {
        effects = vec![if matches!(chooser, PlayerAst::You | PlayerAst::Implicit) {
            EffectAst::Permissions(PermissionEffectAst::May { effects })
        } else {
            EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                player: chooser,
                effects,
            })
        }];
    }

    if let Some(filter) = player_iteration_filter {
        effects = vec![match filter {
            PlayerFilter::Opponent => {
                EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })
            }
            PlayerFilter::Any => EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects }),
            other => EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
                sequential: false,
                filter: other,
                effects,
            }),
        }];
    }

    if let Some(iterated_filter) = iterated_subject_filter
        && !has_explicit_destination
        && !same_name_reference_requires_setup
    {
        effects = vec![EffectAst::ForEach(ForEachEffectAst::ForEachObject {
            filter: iterated_filter,
            effects,
        })];
    }

    if !leading_effects.is_empty() {
        // A conjugated search with no repeated subject belongs to the
        // preceding grammatical subject: "... that player loses 3 life,
        // searches their library ...". The search grammar deliberately
        // leaves that actor implicit, so carry it only for `searches`.
        // Imperative `search your library` starts a new actor and must remain
        // the ability controller even when another player was mentioned by a
        // leading effect.
        if search_tokens
            .first()
            .is_some_and(|token| token.is_word("searches"))
        {
            carry_conjugated_search_player(&leading_effects, &mut effects);
        }
        leading_effects.extend(effects);
        return Ok(Some(leading_effects));
    }

    if wrap_each_target_player {
        effects = vec![EffectAst::ForEach(
            ForEachEffectAst::ForEachPlayersFiltered {
                sequential: false,
                filter: PlayerFilter::target_player(),
                effects,
            },
        )];
    }

    Ok(Some(effects))
}
