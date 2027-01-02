{
    /// Whether a repeated process is, or runs for each player, an
    /// instruction with an "unless" alternative.
    fn repeated_process_has_unless_clause(effects: &[Effect]) -> bool {
        effects.iter().any(|effect| {
            let effect = structural_unwrap_render_wrappers(effect);
            effect
                .downcast_ref::<crate::effects::UnlessPaysEffect>()
                .is_some()
                || effect
                    .downcast_ref::<crate::effects::UnlessActionEffect>()
                    .is_some()
                || effect
                    .downcast_ref::<crate::effects::ForPlayersEffect>()
                    .is_some_and(|for_players| {
                        repeated_process_has_unless_clause(&for_players.effects)
                    })
                || effect
                    .downcast_ref::<crate::effects::SequenceEffect>()
                    .is_some_and(|sequence| {
                        repeated_process_has_unless_clause(&sequence.effects)
                    })
        })
    }

    fn unwrap_modal_common_suffix_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return unwrap_modal_common_suffix_effect(&tagged.effect);
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return unwrap_modal_common_suffix_effect(&with_id.effect);
        }
        effect
    }

    fn collect_modal_continuous_effects<'a>(
        effects: &'a [Effect],
        out: &mut Vec<&'a crate::effects::ApplyContinuousEffect>,
    ) -> bool {
        for effect in effects {
            let effect = unwrap_modal_common_suffix_effect(effect);
            if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
                if !collect_modal_continuous_effects(&sequence.effects, out) {
                    return false;
                }
            } else if let Some(apply) =
                effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            {
                out.push(apply);
            } else {
                return false;
            }
        }
        true
    }

    /// Modes that are bare characteristic lists ("2/2 white Fox with
    /// vigilance.") share one printed instruction in the header: the token
    /// they each create (Genku), or the base P/T, creature type, and ability
    /// each one gives the same target (Wild Shape).
    fn describe_modal_shared_characteristics_body(
        choose_mode: &crate::effects::ChooseModeEffect,
    ) -> Option<String> {
        if choose_mode.modes.len() < 2
            || !choose_mode.common_prefix_effects.is_empty()
            || choose_mode.common_suffix_effect_count != 0
            || !choose_mode.modes.iter().all(|mode| {
                mode.source_text
                    .trim()
                    .chars()
                    .next()
                    .is_some_and(|first| first.is_ascii_digit())
            })
        {
            return None;
        }
        if choose_mode.modes.iter().all(|mode| {
            matches!(mode.effects.as_slice(), [only]
                if unwrap_modal_common_suffix_effect(only)
                    .downcast_ref::<crate::effects::CreateTokenEffect>()
                    .is_some_and(|create| {
                        matches!(create.count.unhinted(), Value::Fixed(1))
                            && create.controller == PlayerFilter::You
                    }))
        }) {
            // Colors every blueprint shares are printed once in the header
            // (Outlaws' Merriment's "red and white creature token").
            let colors = choose_mode
                .modes
                .iter()
                .map(|mode| {
                    mode.effects.first().and_then(|only| {
                        unwrap_modal_common_suffix_effect(only)
                            .downcast_ref::<crate::effects::CreateTokenEffect>()
                            .and_then(|create| create.token.card.color_indicator)
                    })
                })
                .collect::<Vec<_>>();
            let shared_colors = match colors.first() {
                Some(Some(first))
                    if !first.is_empty() && colors.iter().all(|colors| *colors == Some(*first)) =>
                {
                    format!(
                        "{} ",
                        crate::compiled_text::normalize_common::describe_token_color_words(
                            *first, false
                        )
                    )
                }
                _ => String::new(),
            };
            return Some(format!(
                "Create a {shared_colors}creature token with those characteristics."
            ));
        }
        let mut shared_target: Option<&ChooseSpec> = None;
        for mode in &choose_mode.modes {
            let mut applies = Vec::new();
            if !collect_modal_continuous_effects(&mode.effects, &mut applies) {
                return None;
            }
            let [animate, grant] = applies.as_slice() else {
                return None;
            };
            let (animate, grant) = (*animate, *grant);
            let target = animate.target_spec.as_ref()?;
            if animate.until != Until::EndOfTurn
                || grant.until != Until::EndOfTurn
                || !matches!(target, ChooseSpec::Target(_))
                || !animate.additional_modifications.iter().any(|modification| {
                    matches!(modification, crate::continuous::Modification::SetPowerToughness { .. })
                })
                || !animate.additional_modifications.iter().any(|modification| {
                    matches!(modification, crate::continuous::Modification::AddSubtypes(_))
                })
                || !matches!(
                    grant.modification.as_ref(),
                    Some(crate::continuous::Modification::AddAbility(_))
                )
                || shared_target.is_some_and(|shared| shared != target)
            {
                return None;
            }
            shared_target = Some(target);
        }
        Some(format!(
            "Until end of turn, {} has that base power and toughness, becomes that creature type, and gains that ability.",
            describe_choose_spec(shared_target?)
        ))
    }

    /// Under the shared "Create a [colors] creature token with those
    /// characteristics." header, each mode is the token's characteristic
    /// list alone: its blueprint without the article, the "creature token"
    /// noun the header prints, or the colors every blueprint shares.
    fn describe_modal_token_characteristics(
        choose_mode: &crate::effects::ChooseModeEffect,
    ) -> Option<Vec<String>> {
        describe_modal_shared_characteristics_body(choose_mode)?;
        let creates = choose_mode
            .modes
            .iter()
            .map(|mode| match mode.effects.as_slice() {
                [only] => unwrap_modal_common_suffix_effect(only)
                    .downcast_ref::<crate::effects::CreateTokenEffect>(),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let first_colors = creates.first()?.token.card.color_indicator;
        let shared_colors = match first_colors {
            Some(first)
                if !first.is_empty()
                    && creates
                        .iter()
                        .all(|create| create.token.card.color_indicator == Some(first)) =>
            {
                Some(format!(
                    "{} ",
                    crate::compiled_text::normalize_common::describe_token_color_words(
                        first, false
                    )
                ))
            }
            _ => None,
        };
        creates
            .iter()
            .map(|create| {
                let blueprint = describe_create_token_blueprint(create);
                let body = blueprint.as_str();
                let (head, tail) = body.split_once(" creature token")?;
                let head = match shared_colors.as_deref() {
                    Some(colors) => head.replacen(colors, "", 1),
                    None => head.to_string(),
                };
                Some(format!("{head}{tail}"))
            })
            .collect()
    }

    /// Under the shared "Until end of turn, target creature you control has
    /// that base power and toughness, becomes that creature type, and gains
    /// that ability." header, each mode is its characteristic list alone:
    /// "1/3 Turtle with hexproof" (Wild Shape).
    fn describe_modal_animate_characteristics(
        choose_mode: &crate::effects::ChooseModeEffect,
    ) -> Option<Vec<String>> {
        describe_modal_shared_characteristics_body(choose_mode)?;
        choose_mode
            .modes
            .iter()
            .map(|mode| {
                let mut applies = Vec::new();
                if !collect_modal_continuous_effects(&mode.effects, &mut applies) {
                    return None;
                }
                let [animate, grant] = applies.as_slice() else {
                    return None;
                };
                let mut pt = None;
                let mut kinds = None;
                for modification in animate
                    .modification
                    .iter()
                    .chain(animate.additional_modifications.iter())
                {
                    match modification {
                        crate::continuous::Modification::SetPowerToughness {
                            power, toughness, ..
                        } => {
                            pt = Some(format!(
                                "{}/{}",
                                describe_value(power),
                                describe_value(toughness)
                            ));
                        }
                        crate::continuous::Modification::AddSubtypes(added) if !added.is_empty() => {
                            kinds = Some(
                                added
                                    .iter()
                                    .map(|subtype| subtype.to_string())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            );
                        }
                        _ => {}
                    }
                }
                let Some(crate::continuous::Modification::AddAbility(ability)) =
                    grant.modification.as_ref()
                else {
                    return None;
                };
                if !ability.is_keyword() || !grant.additional_modifications.is_empty() {
                    return None;
                }
                Some(format!(
                    "{} {} with {}",
                    pt?,
                    kinds?,
                    ability.display().to_ascii_lowercase()
                ))
            })
            .collect()
    }

    fn modal_common_return_effect(
        mode: &crate::effect::EffectMode,
    ) -> Option<&crate::effects::ReturnFromGraveyardToHandEffect> {
        unwrap_modal_common_suffix_effect(mode.effects.last()?)
            .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
    }

    fn describe_modal_common_suffix(
        choose_mode: &crate::effects::ChooseModeEffect,
    ) -> Option<String> {
        if choose_mode.common_suffix_effect_count != 1 || choose_mode.modes.is_empty() {
            return None;
        }

        let first = modal_common_return_effect(choose_mode.modes.first()?)?;
        if first.random || first.actor_surface.is_some() || !first.target.is_target() {
            return None;
        }
        let ChooseSpec::Object(first_filter) = first.target.base() else {
            return None;
        };
        if first_filter.zone != Some(crate::zone::Zone::Graveyard)
            || !first_filter.has_explicit_card_noun()
        {
            return None;
        }
        let graveyard_player = first.graveyard_player_surface.as_ref()?;
        let destination_player = first.destination_player_surface.as_ref()?;

        for mode in &choose_mode.modes {
            let returned = modal_common_return_effect(mode)?;
            let ChooseSpec::Object(filter) = returned.target.base() else {
                return None;
            };
            if returned.random
                || returned.actor_surface.is_some()
                || !returned.target.is_target()
                || filter.zone != Some(crate::zone::Zone::Graveyard)
                || !filter.has_explicit_card_noun()
                || returned.graveyard_player_surface.as_ref() != Some(graveyard_player)
                || returned.destination_player_surface.as_ref() != Some(destination_player)
            {
                return None;
            }
        }

        Some(format!(
            "Return those cards from {} graveyard to {} hand.",
            describe_possessive_player_filter(graveyard_player),
            describe_possessive_player_filter(destination_player),
        ))
    }

    if let Some(target_only) = effect.downcast_ref::<crate::effects::TargetOnlyEffect>() {
        // Re-binding the source's linked exiled card for later back-references
        // (Skyclave Apparition's "the exiled card's owner") is bookkeeping,
        // not a choice the text announces.
        if target_only.chooser.is_none()
            && !target_only.explicit_declaration
            && matches!(
                target_only.target.unhinted(),
                ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            )
        {
            return String::new();
        }
        // A lowering-only alias of an earlier target declaration ("choose
        // target nonland permanent ... Until your next turn, it can't ..." —
        // Linvala, Shield of Sea Gate) announces no new choice.
        if target_only.chooser.is_none()
            && let ChooseSpec::WithCountValue(inner, _, count) = target_only.target.unhinted()
            && is_one_plus_kick_count(count)
        {
            let first = describe_choose_spec(inner);
            let another = if matches!(inner.base(), ChooseSpec::AnyTarget) {
                "another target".to_string()
            } else {
                format!("another {}", strip_leading_article(&first))
            };
            return format!(
                "Choose {first}, then choose {another} for each time this spell was kicked"
            );
        }
        let describe_target = || {
            if target_only.explicit_declaration {
                crate::compiled_text::without_named_references(|| {
                    describe_choose_spec(&target_only.target)
                })
            } else {
                describe_choose_spec(&target_only.target)
            }
        };
        // "an opponent chooses target creature they control" (Arena): the
        // choosing player is the clause's subject, so their own permanents
        // read "they control".
        let chooser_controls_target = target_only.chooser.is_some()
            && matches!(
                target_only.target.base(),
                ChooseSpec::Object(filter)
                    if filter.controller == Some(PlayerFilter::IteratedPlayer)
            );
        let mut target = if chooser_controls_target {
            ironsmith_core::filter_model::with_clause_subject_player(
                &PlayerFilter::IteratedPlayer,
                describe_target,
            )
        } else {
            describe_target()
        };
        // "its controller chooses target creature one of their opponents
        // controls" (Necrotic Plague): the target's controller is an
        // opponent of the chooser.
        if let Some(chooser) = target_only.chooser.as_ref()
            && let ChooseSpec::Object(filter) = target_only.target.base()
            && filter.controller == Some(PlayerFilter::OpponentOf(Box::new(chooser.clone())))
        {
            let mut bare = filter.clone();
            bare.controller = None;
            let mut spec = target_only.target.clone();
            if let ChooseSpec::Target(inner) = &mut spec
                && let ChooseSpec::Object(inner_filter) = inner.as_mut()
            {
                *inner_filter = bare;
                target = format!(
                    "{} one of their opponents controls",
                    describe_choose_spec(&spec)
                );
            }
        }
        return target_only.chooser.as_ref().map_or_else(
            || format!("Choose {target}"),
            |chooser| {
                format!(
                    "{} chooses {target}",
                    capitalize_first(&describe_player_filter(chooser))
                )
            },
        );
    }
    if let Some(villainous) = effect.downcast_ref::<crate::effects::VillainousChoiceEffect>() {
        return describe_villainous_choice(villainous);
    }
    if let Some(compact) = describe_compact_protection_choice(effect) {
        return compact;
    }
    if let Some(compact) = describe_compact_keyword_change_choice(effect) {
        return compact;
    }
    if let Some(compact) = describe_compact_destroy_color_choice(effect) {
        return compact;
    }
    if let Some(compact) = describe_compact_prevent_damage_color_choice(effect) {
        return compact;
    }
    if let Some(compact) = describe_compact_return_to_hand_color_choice(effect) {
        return compact;
    }
    if let Some(compact) = describe_compact_keyword_choice(effect) {
        return compact;
    }
    if let Some(choose_mode) = effect.downcast_ref::<crate::effects::ChooseModeEffect>() {
        // Each mode is its own sentence: a trigger's pronoun damage subject
        // ("it deals") reads as the source's noun there.
        let _modal_bullet = ironsmith_core::filter_model::SourceDamageSubjectScope::for_new_sentence();
        if let Some(text) = describe_return_orientation(choose_mode) {
            return text;
        }
        if let Some(compact) = describe_ordered_type_sacrifices(choose_mode) {
            return compact;
        }
        // "pay {R}{R} or 2 life" (Emberwilde Djinn): a choice between
        // complete payments reads as one payment of either amount.
        if choose_mode.chooser.is_some()
            && choose_mode.modes.len() >= 2
            && let Some(amounts) = choose_mode
                .modes
                .iter()
                .map(|mode| {
                    let [effect] = mode.effects.as_slice() else {
                        return None;
                    };
                    let effect = unwrap_tag_wrapped_effect(effect);
                    if let Some(mana) = effect.downcast_ref::<crate::effects::PayManaEffect>() {
                        (mana.x_value.is_none() && mana.x_maximum.is_none())
                            .then(|| mana.cost.to_oracle())
                    } else {
                        effect
                            .downcast_ref::<crate::effects::PayLifeEffect>()
                            .map(|life| format!("{} life", describe_value(&life.amount)))
                    }
                })
                .collect::<Option<Vec<_>>>()
        {
            return format!("pay {}", join_with_or(&amounts));
        }
        // "put that many +1/+1 counters or charge counters on an artifact you
        // control" (Dismantle): a resolution-time choice between two
        // otherwise identical counter placements.
        if choose_mode.chooser.is_some()
            && let [first, second] = choose_mode.modes.as_slice()
            && let ([first_effect], [second_effect]) =
                (first.effects.as_slice(), second.effects.as_slice())
            && let Some(first_put) = unwrap_tag_wrapped_effect(first_effect)
                .downcast_ref::<crate::effects::PutCountersEffect>()
            && let Some(second_put) = unwrap_tag_wrapped_effect(second_effect)
                .downcast_ref::<crate::effects::PutCountersEffect>()
            && first_put.counter_type != second_put.counter_type
            && {
                let mut same = second_put.clone();
                same.counter_type = first_put.counter_type;
                &same == first_put
            }
        {
            // The authored mode surface keeps the back-reference ("that
            // many"); fall back to the effect rendering without one.
            let first_text = if first.source_text.trim().is_empty() {
                describe_effect(first_effect)
            } else {
                lowercase_first(first.source_text.trim())
            };
            let second_text = if second.source_text.trim().is_empty() {
                describe_effect(second_effect)
            } else {
                lowercase_first(second.source_text.trim())
            };
            let first_text = first_text.trim().trim_end_matches('.');
            let second_text = second_text.trim().trim_end_matches('.');
            let prefix_len = first_text
                .split_inclusive(' ')
                .zip(second_text.split_inclusive(' '))
                .take_while(|(left, right)| left == right)
                .map(|(left, _)| left.len())
                .sum::<usize>();
            let first_rest = &first_text[prefix_len..];
            let second_rest = &second_text[prefix_len..];
            if let (Some(first_at), Some(second_at)) =
                (first_rest.find(" counter"), second_rest.find(" counter"))
                && first_rest[first_at..] == second_rest[second_at..]
                && first_at > 0
                && second_at > 0
            {
                let noun = first_rest[first_at..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("counters");
                return format!(
                    "{}{} {noun} or {}{}",
                    &first_text[..prefix_len],
                    &first_rest[..first_at],
                    &second_rest[..second_at],
                    &second_rest[second_at..]
                );
            }
        }
        // A player's guess about a chosen card's mana value, whose wrong
        // answer lets you cast that card for free (The Seventh Doctor,
        // Master of Predicaments).
        if let Some(chooser) = &choose_mode.chooser
            && let [greater, not_greater] = choose_mode.modes.as_slice()
            && greater.source_text == "Greater"
            && not_greater.source_text == "Not greater"
            && let [guess] = greater.effects.as_slice()
            && let Some(conditional) = guess.downcast_ref::<crate::effects::ConditionalEffect>()
            && let crate::effect::Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThan,
                right,
            } = &conditional.condition
            && matches!(left.unhinted(), crate::effect::Value::ManaValueOf(_))
        {
            let fallback = if conditional.if_true.is_empty() {
                ""
            } else {
                ". If you don't cast a spell this way, investigate"
            };
            return format!(
                "{} guesses whether that card's mana value is greater than {}. If they guessed wrong, you may cast it without paying its mana cost{fallback}",
                capitalize_first(&describe_player_filter(chooser)),
                describe_value(right),
            );
        }
        // "choose "left" or "right." That creature can't be blocked this
        // combat except by creatures with flying and creatures in a pile with
        // the chosen label" (Raging River): each labeled mode bars the
        // non-flyers outside its pile from blocking the iterated attacker.
        if let [first, second] = choose_mode.modes.as_slice()
            && choose_mode.chooser == Some(PlayerFilter::You)
            && let (Some(first_label), Some(second_label)) = (
                first
                    .source_text
                    .strip_prefix('"')
                    .and_then(|text| text.strip_suffix('"')),
                second
                    .source_text
                    .strip_prefix('"')
                    .and_then(|text| text.strip_suffix('"')),
            )
            && [first, second].iter().all(|mode| {
                let [effect] = mode.effects.as_slice() else {
                    return false;
                };
                effect
                    .downcast_ref::<crate::effects::CantEffect>()
                    .is_some_and(|cant| {
                        cant.duration == crate::effect::Until::EndOfCombat
                            && matches!(
                                &cant.restriction,
                                crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker }
                                    if blockers.tagged_constraints.iter().any(|constraint| {
                                        constraint.relation
                                            == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                                    }) && attacker.tagged_constraints.iter().any(|constraint| {
                                        constraint.relation
                                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                                    })
                            )
                    })
            })
        {
            return format!(
                "choose \"{first_label}\" or \"{second_label}.\" That creature can't be blocked this combat except by creatures with flying and creatures in a pile with the chosen label"
            );
        }
        if let Some((_, compact)) = describe_permanent_keyword_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_timed_keyword_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_choose_card_type_reveal_partition(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_inline_token_creation_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_inline_destroy_all_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_inline_pt_modifier_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_endure_mode(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_tap_or_untap_mode(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_add_mana_choice_mode(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_put_counter_choice_mode(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_put_or_remove_counter_mode(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_inline_action_choice(choose_mode) {
            return compact;
        }
        if let Some(compact) = describe_single_word_alternative_modes(choose_mode) {
            return compact;
        }
        // The header is kept as its sentence stem plus whether a dash
        // introduces the bullets ("Choose one —"), so each rider below
        // decides from that fact instead of from the rendered header.
        // `selection` is the object of "choose"; the Spree reminder has none.
        let (selection, mut header_dash) = if choose_mode.spree {
            (
                choose_mode
                    .descriptive_mode_costs
                    .then(|| "one or more additional costs".to_string()),
                false,
            )
        } else {
            (
                Some(
                    describe_allowed_mode_counts_selection(&choose_mode.allowed_mode_counts)
                        .unwrap_or_else(|| {
                            describe_mode_choice_selection(
                                &choose_mode.choose_count,
                                Some(&choose_mode.min_choose_count),
                                Some(choose_mode.modes.len()),
                            )
                        }),
                ),
                true,
            )
        };
        let mut header = match (selection, &choose_mode.cast_chooser) {
            (None, _) => "Spree (Choose one or more additional costs.)".to_string(),
            (Some(selection), Some(chooser)) => {
                let chooser = match chooser {
                    PlayerFilter::Opponent => "An opponent".to_string(),
                    other => capitalize_first(&describe_player_filter(other)),
                };
                format!("{chooser} chooses {selection}")
            }
            (Some(selection), None) if choose_mode.optional_choice => {
                format!("You may choose {selection}")
            }
            (Some(selection), None) => format!("Choose {selection}"),
        };
        // The base P/T each tier names once its shared program is the header.
        let mut tier_pt_modes: Option<Vec<String>> = None;
        if choose_mode.tiered {
            header = if choose_mode.descriptive_mode_costs { "Choose one additional cost" } else { "Tiered (Choose one additional cost.)" }.to_string();
            header_dash = false;
            // "Until end of turn, target creature you control gains ... and
            // has the chosen base power and toughness. • Galian Beast — {0} —
            // 3/2." (Vincent's Limit Break): every tier runs the same program
            // and differs only in the base P/T its label names, so the shared
            // program is stated once above the tiers.
            let label_pt = |source_text: &str| -> Option<String> {
                let pt = source_text
                    .trim()
                    .trim_end_matches('.')
                    .rsplit(" — ")
                    .next()?
                    .trim()
                    .to_string();
                (pt.contains('/') && !pt.contains(' ')).then_some(pt)
            };
            let shared = choose_mode
                .modes
                .iter()
                .map(|mode| {
                    let pt = label_pt(&mode.source_text)?;
                    let rendered = describe_effect_list(&mode.effects);
                    let needle = format!("base power and toughness {pt}");
                    let rendered = rendered.trim().trim_end_matches('.');
                    rendered.contains(&needle).then(|| {
                        (rendered.replace(&needle, "the chosen base power and toughness"), pt.clone())
                    })
                })
                .collect::<Option<Vec<_>>>();
            if let Some(shared) = shared
                && let Some((first, _)) = shared.first()
                && shared.iter().all(|(text, _)| text == first)
            {
                tier_pt_modes = Some(shared.iter().map(|(_, pt)| pt.clone()).collect());
                header = format!("{header}\n{}.", capitalize_first(first));
            }
        }
        if let Some(range) = &choose_mode.conditional_mode_range
            && !choose_mode.spree
            && !choose_mode.tiered
        {
            let condition = match &range.required_optional_cost.kind {
                crate::cost::OptionalCostKind::Kicker => "this spell was kicked".to_string(),
                crate::cost::OptionalCostKind::Additional => {
                    "this spell's additional cost was paid".to_string()
                }
                _ => describe_condition(&crate::effect::Condition::ThisSpellPaidLabel(
                    range.required_optional_cost.clone(),
                )),
            };
            let selection = match (&range.min_modes, &range.max_modes) {
                // "choose both instead" fixes both modes; "you may choose
                // both instead" keeps the one-mode floor.
                (Value::Fixed(2), Value::Fixed(2)) if choose_mode.modes.len() == 2 => {
                    "both".to_string()
                }
                (Value::Fixed(1), Value::Fixed(2)) if choose_mode.modes.len() == 2 => {
                    "you may choose both".to_string()
                }
                (Value::Fixed(0), Value::Fixed(max))
                    if usize::try_from(*max).ok() == Some(choose_mode.modes.len()) =>
                {
                    "any number".to_string()
                }
                (Value::Fixed(1), Value::Fixed(max))
                    if usize::try_from(*max).ok() == Some(choose_mode.modes.len()) =>
                {
                    "one or more".to_string()
                }
                (Value::Fixed(1), Value::Fixed(2)) if choose_mode.modes.len() == 2 => {
                    "both".to_string()
                }
                (_, max) => describe_value(max),
            };
            let base = header
                .trim()
                .trim_end_matches('.')
                .to_string();
            let selection = format!("choose {selection}");
            header = format!("{base}. If {condition}, {selection} instead.");
            header_dash = false;
        }
        if choose_mode.random && header_dash {
            header.push_str(" at random");
        }
        let has_weighted_modes = choose_mode.mode_point_costs.iter().any(|cost| *cost != 1);
        if has_weighted_modes
            && let crate::effect::Value::Fixed(max) = &choose_mode.choose_count
                && choose_mode.min_choose_count == crate::effect::Value::Fixed(0) {
                    let max_word = number_word(*max).unwrap_or_else(|| max.to_string());
                    header = format!("Choose up to {max_word} {{P}} worth of modes");
                    header_dash = true;
                }
        if choose_mode.disallow_previously_chosen_modes {
            header = if choose_mode.disallow_previously_chosen_modes_this_turn {
                "Choose one that hasn't been chosen this turn".to_string()
            } else {
                "Choose one that hasn't been chosen".to_string()
            };
            header_dash = true;
        }
        let mut shared_x_header = false;
        if header_dash
            && let Some(basis) = describe_shared_spells_cast_modal_x_basis(choose_mode)
        {
            header = format!("{header}. X is {basis}.");
            header_dash = false;
            shared_x_header = true;
        }
        if !choose_mode.common_prefix_effects.is_empty() {
            let normalized_header = header
                .trim()
                .trim_end_matches('.')
                .to_string();
            let mut common = describe_effect_list(&choose_mode.common_prefix_effects)
                .trim()
                .trim_end_matches('.')
                .to_string();
            if ["This ", "That ", "Those ", "Target ", "You "]
                .iter()
                .any(|prefix| common.starts_with(prefix))
            {
                common = lowercase_first(&common);
            }
            // "choose one that hasn't been chosen and you lose 2 life —"
            // (Zuko, Conflicted): the shared action sits inside the header,
            // which still introduces the bullets with its dash.
            if header_dash && choose_mode.disallow_previously_chosen_modes {
                header = format!("{normalized_header} and {common}");
            } else {
                header = format!("{normalized_header} and {common}.");
                header_dash = false;
            }
        }
        if choose_mode.distinct_player_targets_per_mode && header_dash {
            header = format!("{header}. Each mode must target a different player.");
            header_dash = false;
        }
        if header_dash {
            header.push_str(" —");
        }
        if let Some(shared_body) = describe_modal_shared_characteristics_body(choose_mode) {
            let normalized_header = header
                .trim_end_matches('-')
                .trim_end_matches('—')
                .trim()
                .trim_end_matches('.')
                .to_string();
            header = format!("{normalized_header}. {shared_body}");
        }
        if let Some(common_suffix) = describe_modal_common_suffix(choose_mode) {
            let normalized_header = header
                .trim_end_matches('-')
                .trim_end_matches('—')
                .trim()
                .trim_end_matches('.')
                .to_string();
            header = format!("{normalized_header}. {common_suffix}");
        }
        if let Some(label) = choose_mode
            .presentation_label
            .as_ref()
            .and_then(crate::ability::PresentationLabel::display_prefix)
        {
            header = format!("{} — {header}", label.trim());
        }
        // A mode's source text is authored prose; an audit reads the effects.
        let use_mode_source_text = !ironsmith_core::semantic_audit::semantic_audit_active()
            && choose_mode.modes.iter().all(|mode| {
            let source = mode.source_text.trim();
            !source.is_empty()
        });
        let characteristic_modes = if ironsmith_core::semantic_audit::semantic_audit_active() {
            describe_modal_token_characteristics(choose_mode)
                .or_else(|| describe_modal_animate_characteristics(choose_mode))
        } else {
            None
        };
        let modes = choose_mode
            .modes
            .iter()
            .enumerate()
            .map(|(mode_idx, mode)| {
                // The header already carries the shared return ("Return
                // those cards from your graveyard to your hand."): a mode
                // that is only that return names its target.
                let mode_effects = match modal_common_return_effect(mode) {
                    Some(returned)
                        if mode.effects.len() == 1
                            && describe_modal_common_suffix(choose_mode).is_some() =>
                    {
                        describe_choose_spec_without_graveyard_zone(&returned.target)
                    }
                    _ => shared_x_header
                        .then(|| describe_mode_effects_with_shared_x(&mode.effects))
                        .flatten()
                        .unwrap_or_else(|| {
                            // "An opponent chooses one — ... that player
                            // controls": the cast chooser is the chosen player.
                            if choose_mode.cast_chooser.is_some() {
                                ironsmith_core::filter_model::with_chosen_player_as_that_player(|| {
                                    describe_effect_list(&mode.effects)
                                })
                            } else {
                                describe_effect_list(&mode.effects)
                            }
                        }),
                };
                let mode_effects = match tier_pt_modes.as_ref().and_then(|pts| pts.get(mode_idx)) {
                    Some(pt) => pt.clone(),
                    None => mode_effects,
                };
                // "An opponent chooses one — • You put ..." (Misfortune, Fatal
                // Lore): when another player picks the mode, a mode whose
                // first action is the controller's names that actor.
                let mode_effects = if choose_mode.cast_chooser.is_some()
                    && mode_leads_with_your_action(&mode.effects)
                    && !mode_effects.trim().is_empty()
                {
                {
                    // "• You put ... and gain 4 life" (Misfortune): the named
                    // actor is also the subject of the trailing life gain.
                    match mode_trailing_your_life_gain(&mode.effects) {
                        Some((lead, gain)) => {
                            let lead = with_chosen_player_as_that_player_if(
                                choose_mode.cast_chooser.is_some(),
                                || describe_effect(lead),
                            );
                            format!(
                                "You {} and gain {} life",
                                lowercase_first(lead.trim().trim_end_matches('.')),
                                describe_value(&gain.amount)
                            )
                        }
                        None => format!("You {}", lowercase_first(mode_effects.trim_start())),
                    }
                }
                } else {
                    mode_effects
                };
                let characteristic = characteristic_modes
                    .as_ref()
                    .and_then(|texts| texts.get(mode_idx));
                let description_raw = if let Some(characteristic) = characteristic {
                    characteristic.as_str()
                } else if use_mode_source_text {
                    mode.source_text.trim()
                } else {
                    mode_effects.trim()
                };
                let mode_label = if choose_mode.spree && !choose_mode.tiered {
                    choose_mode
                        .mode_additional_mana_costs
                        .get(mode_idx)
                        .map(|cost| format!("+ {} — ", cost.to_oracle()))
                } else if has_weighted_modes {
                    let cost = choose_mode
                        .mode_point_costs
                        .get(mode_idx)
                        .copied()
                        .unwrap_or(1)
                        .max(1);
                    Some(format!("{} — ", "{P}".repeat(cost as usize)))
                } else if !use_mode_source_text
                    && characteristic.is_none()
                    && let Some(flavor) = choose_mode
                        .mode_flavor_labels
                        .get(mode_idx)
                        .map(|label| label.trim())
                        .filter(|label| !label.is_empty())
                {
                    // "• Follow the 3rd Rule — Gain control ..." (Rules of
                    // Acquisition): the mode's typed flavor label.
                    Some(format!("{flavor} — "))
                } else {
                    None
                };
                let description = capitalize_first(&ensure_trailing_period(description_raw));
                if !description.trim().is_empty() {
                    format!("{}{}", mode_label.as_deref().unwrap_or(""), description)
                } else {
                    format!(
                        "{}{}",
                        mode_label.as_deref().unwrap_or(""),
                        ensure_trailing_period(mode_effects.trim())
                    )
                }
            })
            .collect::<Vec<_>>();
        let bullet_modes = if choose_mode.spree && !choose_mode.tiered {
            format!("{header}\n{}", modes.join("\n"))
        } else {
            format!("{header}\n• {}", modes.join("\n• "))
        };
        if choose_mode.disallow_previously_chosen_modes {
            return bullet_modes;
        }
        if choose_mode.allow_repeated_modes {
            let normalized_header = header
                .trim_end_matches('-')
                .trim_end_matches('—')
                .trim()
                .trim_end_matches('.')
                .to_string();
            let repeated_header =
                format!("{normalized_header}. You may choose the same mode more than once.");
            return if choose_mode.spree && !choose_mode.tiered {
                format!("{repeated_header}\n{}", modes.join(" • "))
            } else {
                format!("{repeated_header}\n• {}", modes.join("\n• "))
            };
        }
        return bullet_modes;
    }
    if let Some(copy)=effect.downcast_ref::<crate::effects::CopyFromDefinitionEffect>() {
        return format!("{} creates {} copies of the supplied card named {}",capitalize_first(&describe_player_filter(&copy.player)),describe_value(&copy.count),copy.definition.card.name);
    }
    if let Some(create)=effect.downcast_ref::<crate::effects::CreateCardsEffect>() {
        if let ironsmith_core::CardCreationSelection::Catalog(name)=&create.selection {
            // Arena conjure keeps its printed verb and destination wording.
            let cards=if matches!(create.count,ironsmith_core::Value::Fixed(1)){format!("a {name} card")}else{format!("{} {name} cards",describe_value(&create.count))};
            let destination=if create.zone==Zone::Library {format!("on {} of their library",if create.library_position==ironsmith_core::CardCreationLibraryPosition::Top{"top"}else{"the bottom"})}else if create.zone==Zone::Battlefield{"onto the battlefield".to_string()}else if create.zone==Zone::Exile{"into exile".to_string()}else{format!("into their {}",create.zone)};
            if matches!(create.player,ironsmith_core::PlayerFilter::You) {
                return format!("Conjure {cards} {}",destination.to_string());
            }
            return format!("{} conjures {cards} {destination}",capitalize_first(&describe_player_filter(&create.player)));
        }
        let selection=match &create.selection {
            ironsmith_core::CardCreationSelection::Named(name)=>format!("named {name}"),
            ironsmith_core::CardCreationSelection::ChosenName{..}=>"with the chosen name".to_string(),
            ironsmith_core::CardCreationSelection::RandomMatching{filter,independent}=>format!("matching {} chosen at random{}",filter.description(),if *independent{" independently for each card"}else{" once for the batch"}),
            ironsmith_core::CardCreationSelection::Duplicate(target)=>format!("duplicating {}",describe_choose_spec(target)),
            ironsmith_core::CardCreationSelection::Catalog(name)=>format!("named {name}"),
        };
        let destination=if create.zone==Zone::Library {format!("on {} of their library",if create.library_position==ironsmith_core::CardCreationLibraryPosition::Top{"top"}else{"the bottom"})}else{format!("in {}",create.zone)};
        return format!("{} creates {} real cards {selection} {destination}",capitalize_first(&describe_player_filter(&create.player)),describe_value(&create.count));
    }
    if let Some(create_token) = effect.downcast_ref::<crate::effects::CreateTokenEffect>() {
        if let Some(compact) = describe_token_definition_with_end_step_sacrifice(create_token) {
            return compact;
        }
        if let Some(compact) = describe_compact_create_token(create_token) {
            return compact;
        }
        let append_token_cleanup_sentences = |mut text: String, singular: bool| {
            let token_pronoun = if singular { "it" } else { "them" };
            if create_token.exile_at_end_of_combat {
                text.push_str(&format!(". Exile {token_pronoun} at end of combat"));
            }
            if create_token.sacrifice_at_end_of_combat {
                text.push_str(&format!(". Sacrifice {token_pronoun} at end of combat"));
            }
            if create_token.sacrifice_at_next_end_step {
                let timing =
                    describe_next_end_step_cleanup_timing(&create_token.next_end_step_player);
                text.push_str(&format!(
                    ". Sacrifice {token_pronoun} at the beginning of {timing}"
                ));
            }
            if create_token.exile_at_next_end_step {
                let timing =
                    describe_next_end_step_cleanup_timing(&create_token.next_end_step_player);
                text.push_str(&format!(
                    ". Exile {token_pronoun} at the beginning of {timing}"
                ));
            }
            text
        };
        let attack_target_suffix = || match &create_token.attack_target_mode {
            Some(crate::effects::CopyAttackTargetMode::Player(player)) => {
                format!(" {}", describe_player_filter(player))
            }
            Some(
                crate::effects::CopyAttackTargetMode::PlayerOrPlaneswalkerControlledBy(player),
            ) => format!(
                " {} or a planeswalker they control",
                describe_player_filter(player)
            ),
            None => String::new(),
        };
        let append_token_entry_flags = |mut text: String, singular: bool| {
            if create_token.enters_tapped && create_token.enters_attacking {
                if singular {
                    text.push_str(" that's tapped and attacking");
                } else {
                    text.push_str(" that are tapped and attacking");
                }
                text.push_str(&attack_target_suffix());
                return text;
            }
            if create_token.enters_attacking {
                text.push_str(", attacking");
                text.push_str(&attack_target_suffix());
            }
            if let Some(attacker) = &create_token.enters_blocking {
                text.push_str(if singular { " that's blocking " } else { " that are blocking " });
                text.push_str(&describe_choose_spec(attacker));
            }
            // CR 508.1d: "tokens that attack that opponent this turn if able".
            if let Some(player) = &create_token.must_attack_player_this_turn {
                text.push_str(if singular { " that attacks " } else { " that attack " });
                text.push_str(&describe_player_filter(player));
                text.push_str(" this turn if able");
            }
            text
        };
        // Bind a shared dynamic characteristic to X only in this action, which
        // emits its corresponding where-X clause below. Other blueprint users
        // must retain the full characteristic expressions.
        let shared_dynamic_pt = create_token.dynamic_power_toughness.as_ref()
            .filter(|(power, toughness)| power.unhinted() == toughness.unhinted()
                && !matches!(power.unhinted(), Value::X | Value::Fixed(_))
                && matches!(create_token.count.unhinted(), Value::Fixed(_)));
        // "create an X/1 red Phyrexian Horror creature token ..., where X is
        // the number of oil counters on this artifact" (Urabrask's Forge).
        let dynamic_power_fixed_toughness = create_token.dynamic_power_toughness.as_ref()
            .filter(|(power, toughness)| matches!(toughness.unhinted(), Value::Fixed(_))
                && !matches!(power.unhinted(), Value::X | Value::Fixed(_))
                && matches!(create_token.count.unhinted(), Value::Fixed(_)));
        let describe_created_token_blueprint = || {
            let mut presented = create_token.clone();
            if shared_dynamic_pt.is_some() {
                presented.dynamic_power_toughness = Some((Value::X, Value::X));
            } else if let Some((_, toughness)) = dynamic_power_fixed_toughness {
                presented.dynamic_power_toughness = Some((Value::X, toughness.clone()));
            }
            let blueprint = describe_create_token_blueprint_with_presentation(
                &presented,
                create_token.ability_presentation,
            );
            if create_token.enters_tapped && !create_token.enters_attacking {
                format!("tapped {blueprint}")
            } else {
                blueprint
            }
        };
        if value_is_iterated_object_count(&create_token.count) {
            let token_blueprint = describe_created_token_blueprint();
            let (token_main, token_ability) = split_token_ability_sentence(&token_blueprint);
            let mut text = describe_create_token_action(
                &format!("a {token_main}"),
                &create_token.controller,
                create_token.actor_surface_explicit,
            );
            text = append_token_entry_flags(text, true);
            text = append_token_ability_sentence(text, token_ability);
            return append_token_cleanup_sentences(text, true);
        }
        // "Create two 1/1 green Saproling creature tokens for each card ..."
        // (Fertile Imagination): a structural per-item multiplier.
        if let Some((multiplier, for_each_count)) =
            describe_for_each_multiplier_and_basis(&create_token.count)
            && multiplier > 1
            && !create_token.enters_attacking
        {
            let token_blueprint = describe_created_token_blueprint();
            let (token_main, token_ability) = split_token_ability_sentence(&token_blueprint);
            if token_ability.is_none()
                && let Some(singular) = token_main.strip_suffix(" token")
            {
                let count = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
                let text = describe_create_token_action(
                    &format!("{count} {singular} tokens for each {for_each_count}"),
                    &create_token.controller,
                    create_token.actor_surface_explicit,
                );
                return append_token_cleanup_sentences(text, false);
            }
        }
        if let Some(for_each_count) = describe_create_for_each_count(&create_token.count) {
            let token_blueprint = with_plural_token_ability_subject(describe_created_token_blueprint);
            let (token_main, token_ability) = split_token_ability_sentence(&token_blueprint);
            let mut text = if create_token.enters_tapped && create_token.enters_attacking {
                let action = describe_create_token_action(
                    &format!("a {token_main}"),
                    &create_token.controller,
                    create_token.actor_surface_explicit,
                );
                format!(
                    "{} for each {for_each_count}",
                    append_token_entry_flags(action, true)
                )
            } else {
                let action = describe_create_token_action(
                    &format!("a {token_main} for each {for_each_count}"),
                    &create_token.controller,
                    create_token.actor_surface_explicit,
                );
                append_token_entry_flags(action, true)
            };
            text = append_token_ability_sentence(text, token_ability);
            text = append_token_cleanup_sentences(text, false);
            return text;
        }
        // "creates X minus one 2/2 ... tokens": an X offset reads inline;
        // a "where X is X minus 1" continuation would restate X itself.
        let x_offset_inline = matches!(
            create_token.count.unhinted(),
            Value::Add(left, right)
                if matches!(left.as_ref(), Value::X)
                    && matches!(right.as_ref(), Value::Fixed(_))
        );
        let use_where_x =
            !x_offset_inline && should_render_token_count_with_where_x(&create_token.count);
        let singular_count = matches!(create_token.count, Value::Fixed(1)) && !use_where_x;
        let token_blueprint = describe_created_token_blueprint();
        let token_phrase = if singular_count {
            token_blueprint
        } else {
            pluralize_token_phrase(&token_blueprint)
        };
        let count_text = if use_where_x {
            "X".to_string()
        } else if x_offset_inline {
            describe_value(&create_token.count)
        } else if singular_count {
            "a".to_string()
        } else if matches!(
            create_token.count.unhinted(),
            Value::EffectMetric {
                metric: crate::effect::EffectMetric::OtherNumber,
                ..
            } | Value::PendingEffectMetric {
                metric: crate::effect::EffectMetric::OtherNumber,
                ..
            }
        ) {
            "a number of".to_string()
        } else {
            describe_effect_count_backref(&create_token.count)
                .unwrap_or_else(|| describe_object_count(&create_token.count))
        };
        let (token_main_raw, token_ability) = split_token_ability_sentence(&token_phrase);
        let mut token_main = token_main_raw.to_string();
        let dynamic_pt_where = if let Some((power, _)) =
            shared_dynamic_pt.or(dynamic_power_fixed_toughness)
        {
            // A where-X-hinted value renders as "X" itself; the clause needs
            // its basis ("where X is the amount of {E} paid this way", Pia
            // Nalaar), or a later cleanup drops the tautological tail.
            let rendered = describe_value(power);
            if matches!(rendered.as_str(), "X" | "that much" | "that many")
                && let Some(basis) = describe_explicit_where_x_surface(power)
            {
                Some(basis.to_string())
            } else {
                Some(rendered)
            }
        } else if singular_count {
            normalize_dynamic_equal_pt_token_phrase(&token_main).map(|(normalized, where_x)| {
                token_main = normalized;
                where_x
            })
        } else {
            None
        };
        let object_text = if value_has_surface_hint(
            &create_token.count,
            ValueSurfaceHint::EqualTo,
        ) {
            let equal_to_value = create_token
                .count
                .clone()
                .without_surface_hint(ValueSurfaceHint::EqualTo);
            format!(
                "a number of {token_main} equal to {}",
                describe_value(&equal_to_value)
            )
        } else if singular_count && created_token_leads_with_name(create_token) {
            token_main
        } else if singular_count {
            singular_token_phrase_with_article(&token_main)
        } else if matches!(
            create_token.count.unhinted(),
            Value::EffectMetric {
                metric: crate::effect::EffectMetric::OtherNumber,
                ..
            } | Value::PendingEffectMetric {
                metric: crate::effect::EffectMetric::OtherNumber,
                ..
            }
        ) {
            format!("{} {} equal to the other result", count_text, token_main)
        } else {
            format!("{} {}", count_text, token_main)
        };
        let mut text = describe_create_token_action(
            &object_text,
            &create_token.controller,
            create_token.actor_surface_explicit,
        );
        text = append_token_entry_flags(text, singular_count);
        if use_where_x {
            text = append_token_where_x_continuation(
                text,
                &describe_value(&create_token.count),
            );
        } else if let Some(where_x) = dynamic_pt_where {
            text = append_token_where_x_continuation(text, &where_x);
        }
        text = append_token_ability_sentence(text, token_ability);
        return append_token_cleanup_sentences(text, singular_count);
    }
    if let Some(create_copy) = effect.downcast_ref::<crate::effects::CreateTokenCopyEffect>() {
        if let Some(text) = describe_source_exiled_retyped_keyword_token_copy(create_copy) {
            return text;
        }
        if let Some(text) =
            describe_retyped_token_copy_with_granted_activated_ability(create_copy)
        {
            return text;
        }
        let target = match &create_copy.target {
            ChooseSpec::Tagged(tag) if tag.kind().is_result_of(crate::tag::TagRole::ExileCost) => {
                "the exiled card".to_string()
            }
            ChooseSpec::Object(filter) if is_source_exiled_cards_filter(filter) => {
                "the exiled card".to_string()
            }
            ChooseSpec::Object(filter) => describe_exiled_card_copy_target_filter(filter)
                .map(str::to_string)
                .unwrap_or_else(|| describe_choose_spec(&create_copy.target)),
            ChooseSpec::Tagged(tag)
                if tag.kind().is_helper_for(crate::tag::TagRole::Exiled)
                    && create_copy.set_base_power_toughness.is_some()
                    && create_copy.added_card_types.is_empty()
                    && create_copy.added_subtypes.is_empty() =>
            {
                "that card".to_string()
            }
            _ => describe_choose_spec(&create_copy.target),
        };
        let player_only_attack = matches!(
            create_copy.attack_target_mode,
            Some(crate::effects::CopyAttackTargetMode::Player(_))
        );
        let separate_entry = create_copy.entry_tapped_attacking_followup && create_copy.attack_target_mode.is_none();
        // "create a tapped token that's a copy of ... attacking that
        // opponent" (Mardu Siegebreaker) authors the player attack inline;
        // only a separate "The token enters tapped and attacking that
        // player" sentence carries the follow-up surface.
        let player_inline_attack =
            player_only_attack && !create_copy.entry_tapped_attacking_followup;
        let inline_tapped = create_copy.enters_tapped
            && (!player_only_attack || player_inline_attack)
            && !separate_entry;
        let inline_attacking =
            create_copy.enters_attacking && create_copy.attack_target_mode.is_none() && !separate_entry;
        let singular_copy = matches!(create_copy.count, Value::Fixed(1));
        // "except it enters with an additional +1/+1 counter on it"
        // (Littjara Mirrorlake): an entry counter authored as a copy
        // exception (CR 707.9) rather than a follow-up sentence.
        let copy_exception_entry_counters = singular_copy
            && !create_copy.entry_counters.is_empty()
            && create_copy.entry_counters.iter().all(|counter| {
                counter.condition.is_none()
                    && counter.object_filter.is_none()
                    && counter.amount.has_surface_hint(ValueSurfaceHint::AdditionalCards)
                    && matches!(counter.amount.unhinted(), Value::Fixed(n) if *n > 0)
            });
        let mut exception_clauses = Vec::new();
        // The exception clause that ends with a granted ability's quote, and
        // how that quote ends.
        let mut last_quote_exception: Option<(usize, SentenceEnding)> = None;
        if let Some((power, toughness)) = &create_copy.set_base_power_toughness_value {
            let possessive = if singular_copy { "its" } else { "their" };
            exception_clauses.push(format!(
                "{possessive} power is equal to {}, {possessive} toughness is equal to {}",
                describe_value(power),
                describe_value(toughness)
            ));
        }
        if create_copy.pt_adjustment.is_some() {
            if singular_copy {
                exception_clauses.push(
                    "its power and toughness are each half that permanent's power and toughness, rounded up"
                        .to_string(),
                );
            } else {
                exception_clauses.push(
                    "their power and toughness are each half that permanent's power and toughness, rounded up"
                        .to_string(),
                );
            }
        }
        let describe_copy_colors = |colors: crate::color::ColorSet| {
            if colors.is_empty() {
                return vec!["colorless".to_string()];
            }
            let mut words = Vec::new();
            if colors.contains(crate::color::Color::White) {
                words.push("white".to_string());
            }
            if colors.contains(crate::color::Color::Blue) {
                words.push("blue".to_string());
            }
            if colors.contains(crate::color::Color::Black) {
                words.push("black".to_string());
            }
            if colors.contains(crate::color::Color::Red) {
                words.push("red".to_string());
            }
            if colors.contains(crate::color::Color::Green) {
                words.push("green".to_string());
            }
            // "a 1/1 black and green Insect" (Grist): a color list is joined.
            if words.len() > 1 {
                return vec![join_with_and(&words)];
            }
            words
        };
        let mut base_power_toughness = create_copy.set_base_power_toughness;
        let has_added_types =
            !create_copy.added_card_types.is_empty() || !create_copy.added_subtypes.is_empty();
        let has_added_colors = !create_copy.added_colors.is_empty();
        // "except it's not legendary and it's a 4/4 Hero in addition to its
        // other types" (Ember Island Production): with the legendary removal
        // the base P/T qualifies the added-type identity below.
        let pt_in_added_identity = create_copy.removed_supertypes.contains(&Supertype::Legendary)
            && create_copy.set_card_types.is_none()
            && create_copy.set_subtypes.is_none();
        if has_added_types
            && create_copy.set_colors.is_none()
            && !has_added_colors
            && !pt_in_added_identity
            && let Some((power, toughness)) = base_power_toughness.take()
        {
            let subject = if singular_copy { "it's" } else { "they're" };
            exception_clauses.push(format!("{subject} {power}/{toughness}"));
        }
        if !create_copy.added_card_types.is_empty() || !create_copy.added_subtypes.is_empty() {
            let mut type_words = if has_added_colors {
                describe_copy_colors(create_copy.added_colors)
            } else {
                create_copy
                    .set_colors
                    .map(&describe_copy_colors)
                    .unwrap_or_default()
            };
            type_words.extend(
                create_copy
                    .added_subtypes
                    .iter()
                    .map(|subtype| subtype.to_string()),
            );
            type_words.extend(create_copy.added_card_types.iter().map(|card_type| {
                card_type.name().to_string()
            }));
            if !type_words.is_empty() {
                let descriptor = type_words.join(" ");
                let identity = if let Some((power, toughness)) = base_power_toughness
                    && has_added_colors
                {
                    base_power_toughness = None;
                    format!("a {power}/{toughness} {descriptor}")
                } else if let Some((power, toughness)) = base_power_toughness
                    && create_copy.set_colors.is_some()
                {
                    base_power_toughness = None;
                    format!("{power}/{toughness} {descriptor}")
                } else if let Some((power, toughness)) = base_power_toughness
                    && pt_in_added_identity
                    && create_copy.set_colors.is_none()
                {
                    base_power_toughness = None;
                    format!("a {power}/{toughness} {descriptor}")
                } else {
                    with_indefinite_article(&descriptor)
                };
                let subject = if singular_copy { "it's" } else { "they're" };
                let possessive = if singular_copy { "its" } else { "their" };
                // A token copy keeps its other types: "except it's a Spirit in
                // addition to its other types" (Séance).
                let retained_types = if has_added_colors {
                    "colors and types"
                } else {
                    "types"
                };
                exception_clauses.push(format!(
                    "{subject} {identity} in addition to {possessive} other {retained_types}"
                ));
            }
        }
        let mut supertypes_rendered = false;
        let mut name_rendered = false;
        if create_copy.set_colors.is_some()
            || create_copy.set_card_types.is_some()
            || create_copy.set_subtypes.is_some()
        {
            let mut words = if has_added_types {
                Vec::new()
            } else {
                create_copy
                    .set_colors
                    .map(&describe_copy_colors)
                    .unwrap_or_default()
            };
            // "except it's a legendary Alien named Prisoner Zero" (The
            // Eleventh Hour): added supertypes lead the set identity.
            if !words.is_empty() || create_copy.set_subtypes.is_some() || create_copy.set_card_types.is_some() {
                for supertype in &create_copy.added_supertypes {
                    words.push(supertype.name().to_ascii_lowercase());
                    supertypes_rendered = true;
                }
            }
            if let Some(subtypes) = &create_copy.set_subtypes {
                words.extend(subtypes.iter().map(|subtype| subtype.to_string()));
            }
            if let Some(card_types) = &create_copy.set_card_types {
                words.extend(
                    card_types
                        .iter()
                        .map(|card_type| card_type.name().to_string()),
                );
            }
            if !words.is_empty() {
                let has_noun = create_copy
                    .set_subtypes
                    .as_ref()
                    .is_some_and(|subtypes| !subtypes.is_empty())
                    || create_copy
                        .set_card_types
                        .as_ref()
                        .is_some_and(|card_types| !card_types.is_empty());
                let descriptor = words.join(" ");
                let identity = if let Some((power, toughness)) = base_power_toughness {
                    base_power_toughness = None;
                    if singular_copy && has_noun {
                        format!("a {power}/{toughness} {descriptor}")
                    } else {
                        format!("{power}/{toughness} {descriptor}")
                    }
                } else if has_noun {
                    with_indefinite_article(&descriptor)
                } else {
                    descriptor
                };
                let subject = if singular_copy { "it's" } else { "they're" };
                let mut clause = format!("{subject} {identity}");
                if let Some(name) = &create_copy.set_name {
                    clause.push_str(&format!(" named {name}"));
                    name_rendered = true;
                }
                if let Some(card_types) = &create_copy.set_card_types
                    && card_types.len() == 1
                    && create_copy.set_colors.is_none()
                    && create_copy.set_subtypes.is_none()
                    && create_copy.added_card_types.is_empty()
                    && create_copy.added_subtypes.is_empty()
                {
                    clause.push_str(" and it loses all other card types");
                }
                exception_clauses.push(clause);
            }
        }
        if let Some((power, toughness)) = base_power_toughness {
            let subject = if singular_copy { "it's" } else { "they're" };
            exception_clauses.push(format!("{subject} {power}/{toughness}"));
        }
        if !supertypes_rendered && !create_copy.added_supertypes.is_empty() {
            let subject = if singular_copy { "it's" } else { "they're" };
            let names = create_copy
                .added_supertypes
                .iter()
                .map(|supertype| supertype.name().to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            exception_clauses.push(format!("{subject} {names}"));
        }
        if !name_rendered && let Some(name) = &create_copy.set_name {
            let possessive = if singular_copy { "its" } else { "their" };
            exception_clauses.push(format!("{possessive} name is {name}"));
        }
        if create_copy
            .removed_supertypes.contains(&Supertype::Legendary)
        {
            exception_clauses.push(if singular_copy {
                "it isn't legendary".to_string()
            } else {
                "they aren't legendary".to_string()
            });
        }
        if let Some(loyalty) = create_copy.starting_loyalty {
            exception_clauses.push(if singular_copy {
                format!("its starting loyalty is {loyalty}")
            } else {
                format!("their starting loyalty is {loyalty}")
            });
        }
        if create_copy.has_haste && create_copy.haste_followup_reference_surface.is_none() {
            let mut clause = if singular_copy {
                "it has haste".to_string()
            } else {
                "they have haste".to_string()
            };
            if create_copy.loses_soulbond {
                clause.push_str(if singular_copy {
                    " and loses soulbond"
                } else {
                    " and lose soulbond"
                });
            }
            exception_clauses.push(clause);
        } else if create_copy.loses_soulbond {
            exception_clauses.push(if singular_copy {
                "it loses soulbond".to_string()
            } else {
                "they lose soulbond".to_string()
            });
        }
        if let Some(duration)=&create_copy.ability_loss_until {
            exception_clauses.push(format!("{} {} all abilities {}",if singular_copy {"it"}else{"they"},if singular_copy {"loses"}else{"lose"},describe_until(duration)));
        }
        for designation in &create_copy.removed_ability_designations {
            exception_clauses.push(format!("{} doesn't have custom keyword \"{}\"", if singular_copy { "it" } else { "each token" }, designation));
        }
        if let Some(ability_text) = &create_copy.sacrifice_at_next_end_step_ability_text {
            // The end-step sacrifice is a triggered ability: a whole sentence.
            let (quoted, quoted_ending) = quote_token_granted_ability(ability_text, TokenQuoteClosing::Period);
            // "except it has haste and "At the beginning ..."" shares the
            // preceding "it has"; standing alone, the grant names its own
            // subject: "except it has "At the beginning ..."".
            let subject = if singular_copy { "it has" } else { "they have" };
            let follows_has_clause = exception_clauses
                .last()
                .is_some_and(|last| last.starts_with(subject));
            exception_clauses.push(if follows_has_clause {
                quoted
            } else {
                format!("{subject} {quoted}")
            });
            last_quote_exception = Some((exception_clauses.len() - 1, quoted_ending));
        }
        if !create_copy.granted_static_abilities.is_empty() {
            let mut granted = Vec::new();
            let mut granted_last_ending = SentenceEnding::Open;
            for ability in &create_copy.granted_static_abilities {
                let transparent_carrier = ability.compiled_model().is_some_and(|model| {
                    matches!(&model.payload, ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)
                        if grant.filter == ObjectFilter::source() && grant.condition.is_none()
                            && grant.set_quantifier_surface.is_none())
                });
                // A carried activated or triggered ability is a whole
                // sentence; a static rule closes by its own kind.
                let surfaces = if transparent_carrier {
                    ability.source_granted_inline_abilities().into_iter()
                        .map(|nested| {
                            (describe_inline_ability_with_self_subject(nested, "this token"), TokenQuoteClosing::Period)
                        })
                        .collect::<Vec<_>>()
                } else { vec![(ability.display(), TokenQuoteClosing::for_static(ability))] };
                for (surface, closing) in surfaces {
                    let normalized = normalize_token_granted_static_ability_text(&surface);
                    let (ability_text, ending) = if is_keyword_style_line(&normalized) {
                        (normalized.to_ascii_lowercase(), SentenceEnding::Open)
                    } else {
                        quote_token_granted_ability(&normalized, closing)
                    };
                    if !granted.contains(&ability_text) {
                        granted.push(ability_text);
                        granted_last_ending = ending;
                    }
                }
            }
            let subject = if singular_copy { "it has" } else { "they have" };
            if let Some(last) = exception_clauses.last_mut()
                && *last == format!("{subject} haste")
            {
                last.push_str(&format!(" and {}", join_with_and(&granted)));
            } else {
                exception_clauses.push(format!("{subject} {}", join_with_and(&granted)));
            }
            last_quote_exception = Some((exception_clauses.len() - 1, granted_last_ending));
        }
        // "create a token that's a copy of Shredder tapped and attacking that
        // player, except it isn't legendary": the entry state follows the
        // copied object, before the copy exception.
        let attack_before_except = player_inline_attack
            && !exception_clauses.is_empty()
            && singular_copy
            && create_copy.enters_tapped
            && inline_tapped
            && !inline_attacking;
        let inline_tapped = inline_tapped && !attack_before_except;
        let token_state = match (inline_tapped, inline_attacking) {
            (true, true) => "tapped and attacking ",
            (true, false) => "tapped ",
            (false, true) => "attacking ",
            (false, false) => "",
        };
        let use_where_x = value_prefers_where_x(&create_copy.count);
        // "For each flip you won, create a token that's a copy of ..."
        let coin_basis = describe_coin_result_for_each_basis(&create_copy.count);
        let token_object = match create_copy.count {
            _ if coin_basis.is_some() => {
                format!("a {token_state}token that's a copy of {target}")
            }
            _ if use_where_x => format!("X {token_state}tokens that are copies of {target}"),
            Value::Fixed(1) => format!("a {token_state}token that's a copy of {target}"),
            Value::Fixed(_) => format!(
                "{} {token_state}tokens that are copies of {target}",
                describe_object_count(&create_copy.count)
            ),
            _ => format!(
                "{} {token_state}tokens that are copies of {target}",
                describe_value(&create_copy.count)
            ),
        };
        let copied_object_controller_is_actor = match (
            &create_copy.controller,
            create_copy.target.unhinted(),
        ) {
            (
                PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(controller_tag)),
                target,
            ) if choose_spec_references_exact_tag(target, controller_tag) => true,
            (
                PlayerFilter::ControllerOf(crate::target::ObjectRef::Target),
                ChooseSpec::Target(_),
            ) => true,
            (
                PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(controller_tag)),
                ChooseSpec::Iterated,
            ) => controller_tag.as_str() == "__it__",
            _ => false,
        };
        // "target opponent creates a token that's a copy of it" (Wedding
        // Ring, Echocasting Symposium): a targeted recipient is the actor.
        let target_player_actor = !copied_object_controller_is_actor
            && matches!(create_copy.controller, PlayerFilter::Target(_))
            && coin_basis.is_none();
        let mut text = if copied_object_controller_is_actor {
            let actor = if target == "it" || target.starts_with("that ") {
                "Its controller".to_string()
            } else {
                format!("{}'s controller", capitalize_first(&target))
            };
            format!("{actor} creates {token_object}")
        } else if target_player_actor {
            format!(
                "{} creates {token_object}",
                capitalize_first(&describe_player_filter(&create_copy.controller))
            )
        } else {
            format!("{} {token_object}", imperative_lead(create_copy, "create", "creates"))
        };
        if let Some(basis) = coin_basis {
            text = format!("For each {basis}, {}", lowercase_first(&text));
        }
        if !copied_object_controller_is_actor
            && !target_player_actor
            && !matches!(create_copy.controller, PlayerFilter::You)
        {
            text.push_str(&format!(
                " under {} control",
                describe_possessive_player_filter(&create_copy.controller)
            ));
        }
        if create_copy.enters_tapped && !inline_tapped && !player_only_attack && !separate_entry {
            text.push_str(", tapped");
        }
        if create_copy.enters_attacking && !inline_attacking && !separate_entry {
            match &create_copy.attack_target_mode {
                Some(crate::effects::CopyAttackTargetMode::Player(_)) => {}
                Some(
                    crate::effects::CopyAttackTargetMode::PlayerOrPlaneswalkerControlledBy(
                        player_filter,
                    ),
                ) => {
                    let player = describe_player_filter(player_filter);
                    text.push_str(&format!(
                        ", attacking {player} or a planeswalker they control"
                    ));
                }
                None => text.push_str(", attacking"),
            }
        }
        let append_copy_cleanup = |mut text: String| -> (String, bool) {
            let mut appended = false;
            if separate_entry {
                text.push_str(if singular_copy { ". The token enters tapped and attacking" } else { ". The tokens enter tapped and attacking" });
                appended = true;
            }
            // "The token enters with half that many +1/+1 counters on it,
            // rounded down" (CR 122.6 entry counters).
            let counters = if copy_exception_entry_counters {
                String::new()
            } else {
                super::super::describe_entry_counters_suffix(&create_copy.entry_counters)
            };
            if !counters.is_empty() {
                let subject = if singular_copy { "The token enters" } else { "The tokens enter" };
                text.push_str(&format!(". {subject}{counters}"));
                appended = true;
            }
            let default_created_object = || {
                if singular_copy && player_only_attack {
                    "it"
                } else if singular_copy {
                    "that token"
                } else {
                    "those tokens"
                }
                .to_string()
            };
            if create_copy.exile_at_end_of_combat {
                let created_object = create_copy
                    .exile_at_end_of_combat_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false).to_string())
                    .unwrap_or_else(&default_created_object);
                text.push_str(&format!(". Exile {created_object} at end of combat"));
                appended = true;
            }
            if create_copy.sacrifice_at_next_end_step
                && create_copy
                    .sacrifice_at_next_end_step_ability_text
                    .is_none()
            {
                let created_object = create_copy
                    .sacrifice_at_next_end_step_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false).to_string())
                    .unwrap_or_else(&default_created_object);
                let timing =
                    describe_next_end_step_cleanup_timing(&create_copy.next_end_step_player);
                text.push_str(&format!(
                    ". Sacrifice {created_object} at the beginning of {timing}"
                ));
                appended = true;
            }
            if create_copy.exile_at_next_end_step {
                let created_object = create_copy
                    .exile_at_next_end_step_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false).to_string())
                    .unwrap_or_else(default_created_object);
                let timing =
                    describe_next_end_step_cleanup_timing(&create_copy.next_end_step_player);
                text.push_str(&format!(
                    ". Exile {created_object} at the beginning of {timing}"
                ));
                appended = true;
            }
            (text, appended)
        };
        if attack_before_except {
            text.push_str(" tapped and attacking that player");
        }
        // "except it's a 0/2 Thopter artifact creature with flying in addition
        // to its other types" (Leonardo da Vinci, Kaya, Will of the Temur): a
        // base P/T, the added types, and one granted keyword are one
        // retyping noun phrase. Added subtypes alone stay their own clause
        // ("except it's 1/1, it's a Spirit in addition to its other types,
        // and it has flying", Soul Separator).
        if singular_copy
            && !create_copy.added_card_types.is_empty()
            && let Some(folded) = fold_token_copy_pt_types_keyword(&exception_clauses)
        {
            exception_clauses = vec![folded];
            last_quote_exception = None;
        }
        // CR 509.4: "a token that's a copy of that creature and that's
        // blocking that creature" (Mirror Match).
        if let Some(blocked) = create_copy.enters_blocking.as_ref() {
            let blocked_text = match describe_choose_spec(blocked).as_str() {
                "it" | "that object" | "that permanent" => "that creature".to_string(),
                other => other.to_string(),
            };
            text.push_str(&format!(" and that's blocking {blocked_text}"));
        }
        if copy_exception_entry_counters {
            let parts = create_copy
                .entry_counters
                .iter()
                .map(|counter| {
                    let name = counter.counter_type.description();
                    match counter.amount.unhinted() {
                        Value::Fixed(1) => format!("an additional {name} counter"),
                        Value::Fixed(n) => format!(
                            "{} additional {name} counters",
                            number_word(*n).unwrap_or_else(|| n.to_string())
                        ),
                        _ => unreachable!("guarded fixed entry counter"),
                    }
                })
                .collect::<Vec<_>>();
            exception_clauses.push(format!("it enters with {} on it", join_with_and(&parts)));
        }
        // The reading ends with the last exception's quoted ability, closed by
        // its own period, until anything follows it.
        let mut ending = SentenceEnding::Open;
        if !exception_clauses.is_empty() {
            text.push_str(", except ");
            text.push_str(&join_with_and(&exception_clauses));
            if let Some((index, quoted_ending)) = last_quote_exception
                && index + 1 == exception_clauses.len()
            {
                ending = quoted_ending;
            }
        }
        if use_where_x {
            text.push_str(&format!(", where X is {}", describe_value(&create_copy.count)));
            ending = SentenceEnding::Open;
        }
        if attack_before_except {
            // Already rendered ahead of the exception.
        } else if player_inline_attack {
            text.push_str(" attacking that player");
            ending = SentenceEnding::Open;
        } else if player_only_attack {
            let subject = if singular_copy {
                "The token enters"
            } else {
                "Those tokens enter"
            };
            let state = if create_copy.enters_tapped {
                "tapped and attacking that player"
            } else {
                "attacking that player"
            };
            text.push_str(&format!(". {subject} {state}"));
            ending = SentenceEnding::Open;
        }
        if create_copy.has_haste
            && let Some(surface) = create_copy.haste_followup_reference_surface
        {
            let subject = capitalize_first(token_copy_reference_text(surface, true));
            let verb = if surface.is_plural() { "gain" } else { "gains" };
            text.push_str(&format!(". {subject} {verb} haste"));
            ending = SentenceEnding::Open;
        }
        let (text, cleanup_appended) = append_copy_cleanup(text);
        if cleanup_appended {
            ending = SentenceEnding::Open;
        }
        TOKEN_COPY_READING_ENDING.with(|cell| cell.set(ending));
        return text;
    }
    if let Some(earthbend) = effect.downcast_ref::<crate::effects::EarthbendEffect>() {
        let (amount, where_x) = if value_prefers_where_x(&earthbend.counters) {
            (
                "X".to_string(),
                describe_where_x_basis(&earthbend.counters)
                    .map(|basis| format!(", where X is {basis}"))
                    .unwrap_or_default(),
            )
        } else {
            (describe_value(&earthbend.counters), String::new())
        };
        if earthbend.descriptive {
            return format!("{} becomes a 0/0 creature with haste that's still a land. Put {amount} +1/+1 counters on it{where_x}. When it dies or is exiled, return it to the battlefield tapped under your control", describe_choose_spec(&earthbend.target));
        }
        return format!("Earthbend {amount}{where_x}");
    }
    if let Some(explore) = effect.downcast_ref::<crate::effects::ExploreEffect>() {
        if explore.descriptive {
            let subject = if matches!(explore.target.base(), ChooseSpec::Source) { "this creature".to_owned() } else { describe_choose_spec(&explore.target) };
            return format!("Reveal the top card of your library. Put that card into your hand if it's a land. Otherwise, put a +1/+1 counter on {subject}, then put the card back or put it into your graveyard");
        }
        if let Some(surface) = explore.target.source_reference_surface() {
            return format!(
                "{} explores",
                capitalize_first(&describe_source_reference_surface_text(surface))
            );
        }
        if matches!(explore.target.base(), ChooseSpec::Source) {
            return "it explores".to_string();
        }
        let subject = capitalize_first(&describe_choose_spec(&explore.target));
        return format!("{subject} explores");
    }
    if let Some(behold) = effect.downcast_ref::<crate::effects::BeholdEffect>() {
        let subtype_name = behold.subtype.to_string();
        if behold.descriptive {
            return format!("Choose {} you control or reveal {} card from your hand", with_indefinite_article(&subtype_name), with_indefinite_article(&subtype_name));
        }
        if behold.count == 1 {
            return format!("Behold {}", with_indefinite_article(&subtype_name));
        }
        let count_text =
            small_number_word(behold.count).unwrap_or_else(|| behold.count.to_string());
        return format!("Behold {count_text} {subtype_name}s");
    }
    if let Some(open) = effect.downcast_ref::<crate::effects::OpenAttractionEffect>() {
        if open.reminder {
            return format!(
                "Open an Attraction. {STANDARD_REMINDER_OPEN_SENTINEL}Put the top card of your Attraction deck onto the battlefield.{STANDARD_REMINDER_CLOSE_SENTINEL}"
            );
        }
        return "Open an Attraction".to_string();
    }
    if let Some(roll) = effect.downcast_ref::<crate::effects::RollPlanarDieEffect>() {
        return if roll.player == crate::filter::PlayerFilter::You {
            "Roll the planar die".to_string()
        } else {
            format!("{} rolls the planar die", describe_player_filter(&roll.player))
        };
    }
    if let Some(roll) = effect.downcast_ref::<crate::effects::RollToVisitAttractionsEffect>() {
        return if roll.player == crate::filter::PlayerFilter::You {
            "Roll to visit your Attractions".to_string()
        } else {
            format!("{} rolls to visit their Attractions", describe_player_filter(&roll.player))
        };
    }
    if let Some(manifest) = effect.downcast_ref::<crate::effects::ManifestDreadEffect>() {
        return if manifest.player == crate::filter::PlayerFilter::You {
            "Manifest dread".to_string()
        } else {
            format!("{} manifests dread", capitalize_first(&describe_player_filter(&manifest.player)))
        };
    }
    // "look at the top two cards of your planar deck, put one on the bottom
    // of your planar deck and the other on top" (Susan Foreman).
    if let Some(reorder) = effect.downcast_ref::<crate::effects::ReorderTopPlanarDeckEffect>() {
        let deck = format!("{} planar deck", describe_possessive_player_filter(&reorder.player));
        let looker = if reorder.chooser == PlayerFilter::You {
            "Look at".to_string()
        } else {
            format!(
                "{} looks at",
                capitalize_first(&describe_player_filter(&reorder.chooser))
            )
        };
        return if reorder.count == 2 {
            format!(
                "{looker} the top two cards of {deck}, put one on the bottom of {deck} and the other on top"
            )
        } else {
            let count = number_word(reorder.count as i32).unwrap_or_else(|| reorder.count.to_string());
            format!("{looker} the top {count} cards of {deck} and put them back in any order")
        };
    }
    if let Some(manifest) = effect.downcast_ref::<crate::effects::ManifestObjectsEffect>() {
        if manifest.descriptive {
            let cast_permission = manifest.exile_cast_permission.as_ref().map(|permission| format!(
                " You may exile and cast it face up any time you have priority if it is {}{}. You still pay its costs.",
                permission.filter.description(), if permission.require_printed_mana_cost { " with a mana cost" } else { "" },
            )).unwrap_or_default();
            return format!("Put {} onto the battlefield face down{}{} as a 2/2 creature{}.{}{}", describe_choose_spec(&manifest.target), if manifest.tapped { " tapped" } else { "" }, if manifest.under_owner_control { " under its owner's control" } else { "" }, if manifest.cloak { " with ward {2}" } else { "" }, if manifest.no_turn_up_permission { "" } else { " Turn it face up any time for its mana cost if it's a creature card." }, cast_permission);
        }

        let action = if manifest.cloak { "cloak" } else { "manifest" };
        let target = describe_choose_spec(&manifest.target);
        let mut text = if manifest.controller == PlayerFilter::You {
            format!("{} {target}", capitalize_first(action))
        } else {
            format!("{} {action}s {target}", capitalize_first(&describe_player_filter(&manifest.controller)))
        };
        if manifest.tapped {
            text.push_str(" tapped");
        }
        if manifest.shuffle {
            text = format!("Shuffle {target}, then {}", lowercase_first(&text));
        }
        return text;
    }
    if let Some(manifest) = effect.downcast_ref::<crate::effects::ManifestTopCardOfLibraryEffect>()
    {
        if manifest.descriptive {
            return format!("Put the top card of your library onto the battlefield face down as a 2/2 creature{}. Turn it face up any time for its mana cost if it's a creature card.", if manifest.cloak { " with ward {2}" } else { "" });
        }

        let owner = match manifest.player {
            crate::filter::PlayerFilter::TargetPlayerOrControllerOfTarget => {
                "that player's".to_string()
            }
            _ => describe_possessive_player_filter(&manifest.player),
        };
        let action = if manifest.cloak { "Cloak" } else { "Manifest" };
        if let Some(controller) = &manifest.controller {
            let actor = match controller {
                PlayerFilter::TargetPlayerOrControllerOfTarget => "Its controller".to_string(),
                _ => capitalize_first(&describe_player_filter(controller)),
            };
            let owner = if controller == &manifest.player { "their" } else { &owner };
            return format!("{actor} {}s the top card of {owner} library", lowercase_first(action));
        }
        return format!("{action} the top card of {owner} library");
    }
    if effect
        .downcast_ref::<crate::effects::ManifestCardFromHandEffect>()
        .is_some()
    {
        return "Manifest a card from your hand".to_string();
    }
    if let Some(populate) = effect.downcast_ref::<crate::effects::PopulateEffect>() {
        let mut text = match &populate.count {
            Value::Fixed(1) => "Populate".to_string(),
            Value::Fixed(2) => "Populate twice".to_string(),
            count => format!("Populate {} times", describe_value(count)),
        };
        if populate.enters_tapped && populate.enters_attacking {
            text.push_str(". The token created this way enters tapped and attacking");
        }
        if populate.has_haste {
            text.push_str(". The token created this way gains haste");
        }
        if populate.sacrifice_at_next_end_step {
            let timing = describe_next_end_step_cleanup_timing(&populate.next_end_step_player);
            text.push_str(&format!(". Sacrifice it at the beginning of {timing}"));
        }
        if populate.exile_at_next_end_step {
            let timing = describe_next_end_step_cleanup_timing(&populate.next_end_step_player);
            text.push_str(&format!(". Exile it at the beginning of {timing}"));
        }
        if populate.exile_at_end_of_combat {
            text.push_str(". Exile it at end of combat");
        }
        if populate.sacrifice_at_end_of_combat {
            text.push_str(". Sacrifice it at end of combat");
        };
        return text;
    }
    if let Some(effect) = effect.downcast_ref::<crate::effects::CipherEffect>() {
        return if effect.descriptive {
            "You may exile this spell card encoded on a creature you control. Whenever that creature deals combat damage to a player, its controller may cast a copy of the encoded card without paying its mana cost".into()
        } else { "Cipher".into() };
    }
    if effect
        .downcast_ref::<crate::effects::CastEncodedCardCopyEffect>()
        .is_some()
    {
        return "its controller may cast a copy of the encoded card without paying its mana cost"
            .to_string();
    }
    if let Some(backup) = effect.downcast_ref::<crate::effects::BackupEffect>() {
        if backup.descriptive { return format!("Put {} +1/+1 counters on target creature. If that's another creature, it gains the following abilities until end of turn", backup.amount); }
        return format!("Backup {}", backup.amount);
    }
    if let Some(bolster) = effect.downcast_ref::<crate::effects::BolsterEffect>() {
        if let Some(value) = &bolster.amount_value {
            // A keyword action's number slot takes a numeral or X; any
            // computed amount is defined by a "where X is" clause.
            return match value.unhinted() {
                Value::Fixed(amount) => format!("Bolster {amount}"),
                Value::X => "Bolster X".to_string(),
                _ => {
                    let basis = describe_where_x_basis(value)
                        .unwrap_or_else(|| describe_value(value));
                    format!("Bolster X, where X is {basis}")
                }
            };
        }
        return format!("Bolster {}", bolster.amount);
    }
    if let Some(support) = effect.downcast_ref::<crate::effects::SupportEffect>() {
        return match support.value().unhinted() {
            Value::Fixed(amount) => format!("Support {amount}"),
            Value::X => "Support X".to_string(),
            _ => format!("Support X, where X is {}", describe_value(&support.value())),
        };
    }
    if let Some(adapt) = effect.downcast_ref::<crate::effects::AdaptEffect>() {
        return format!("Adapt {}", adapt.amount);
    }
    if let Some(exchange) = effect.downcast_ref::<crate::effects::AuraSwapEffect>() {
        return if exchange.descriptive { "You may exchange this permanent with an Aura card in your hand".to_string() } else { "Aura swap".to_string() };
    }
    if effect
        .downcast_ref::<crate::effects::CounterAbilityEffect>()
        .is_some()
    {
        return "Counter target activated or triggered ability".to_string();
    }
    if let Some(regenerate) = effect.downcast_ref::<crate::effects::RegenerateEffect>() {
        let mut target = describe_choose_spec(&regenerate.target);
        if regenerate.ordinary_destruction_replacement {
            return format!("The next time {target} would be destroyed this turn, instead tap it, remove it from combat, and remove all damage marked on it");
        }
        if regenerate.remove_damage_only {
            return format!(
                "The next time {target} would be destroyed this turn, remove all damage marked on it instead"
            );
        }
        if let Some(rest) = universal_set_members(&regenerate.target) {
            target = format!("each {rest}");
        }
        let base = if regenerate.duration == Until::EndOfTurn {
            format!("Regenerate {target}")
        } else {
            format!(
                "Regenerate {target} {}",
                describe_until(&regenerate.duration)
            )
        };
        let base = format!("{base}{}", choose_spec_dynamic_count_value_where_clause(&regenerate.target).unwrap_or_default());
        fn follow_up_inner(effect: &Effect) -> &Effect {
            effect
                .downcast_ref::<crate::effects::TaggedEffect>()
                .map(|tagged| tagged.effect.as_ref())
                .unwrap_or(effect)
        }
        if let [follow_up] = regenerate.follow_up_effects.as_slice()
            && let Some(gain_control) =
                follow_up_inner(follow_up).downcast_ref::<crate::effects::GainControlEffect>()
            && gain_control.duration == Until::Forever
            && matches!(&gain_control.target, ChooseSpec::Tagged(tag) if tag.as_str() == "__it__")
        {
            return format!("{base}. You gain control of that creature if it regenerates this way");
        }
        if let [follow_up] = regenerate.follow_up_effects.as_slice()
            && let Some(apply) = follow_up_inner(follow_up)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && apply.until == Until::Forever
            && apply.modification.is_none()
            && apply.additional_modifications.is_empty()
            && matches!(
                apply.runtime_modifications.as_slice(),
                [crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController]
            )
            && matches!(&apply.target_spec, Some(ChooseSpec::Tagged(tag)) if tag.as_str() == "__it__")
        {
            return format!("{base}. You gain control of that creature if it regenerates this way");
        }
        if !regenerate.follow_up_effects.is_empty() {
            // "Regenerate this creature. When it regenerates this way, put a
            // -1/-1 counter on it": a reflexive follow-up keyed to the
            // regeneration's success names that success as its trigger.
            if let [follow_up] = regenerate.follow_up_effects.as_slice()
                && let Some(reflexive) = structural_unwrap_render_wrappers(follow_up)
                    .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                && matches!(reflexive.predicate, EffectPredicate::Succeeded)
                && reflexive_source_power_gate_opening(reflexive).is_none()
            {
                let triggered =
                    lowercase_first(&describe_result_branch_effect_list(&reflexive.effects));
                let triggered = rebind_reflexive_matching_count_surface(reflexive, &triggered);
                return format!("{base}. When it regenerates this way, {triggered}");
            }
            return format!(
                "{base}. {} if it regenerates this way",
                describe_effect_list(&regenerate.follow_up_effects)
            );
        }
        return base;
    }
    if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>() {
        // "A creature dealt damage this way can't block this turn." (Ballista
        // Wielder, Huatli): the blockers are exactly the objects a prior damage
        // instruction tagged; the bare filter would read as every creature.
        if cant.start == crate::effect::RestrictionStart::Immediate
            && cant.duration == Until::EndOfTurn
            && cant.duration_surface == crate::effect::RestrictionDurationSurface::Default
            && let crate::effect::Restriction::Block(filter) = &cant.restriction
            && filter.prior_effect_action_surface() == Some(crate::effect::PriorEffectAction::DealtDamage)
            && !filter.tagged_constraints.is_empty()
            && filter.tagged_constraints.iter().all(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
        {
            let mut noun_filter = filter.clone();
            noun_filter.tagged_constraints.clear();
            noun_filter.set_prior_effect_action_surface(None);
            let plural = noun_filter.has_plural_object_noun_surface();
            noun_filter.set_plural_object_noun_surface(false);
            let description = noun_filter.description();
            let noun = strip_indefinite_article(&description).trim().to_string();
            if !noun.is_empty() {
                let subject = if plural {
                    crate::compiled_text::pluralize_noun_phrase(&noun)
                } else {
                    with_indefinite_article(&noun)
                };
                return format!(
                    "{} dealt damage this way can't block this turn",
                    capitalize_first(&subject)
                );
            }
        }
        if cant.start == crate::effect::RestrictionStart::Immediate
            && cant.duration == Until::EndOfTurn
            && cant.duration_surface == crate::effect::RestrictionDurationSurface::Default
            && let crate::effect::Restriction::Block(filter) = &cant.restriction
            && let Some(crate::filter::Comparison::LessThanOrEqualExpr(value)) = &filter.power
            && let Value::CountersOn(spec, _) = value.unhinted()
            && matches!(spec.unhinted(), ChooseSpec::All(counted)
                if counted == &ObjectFilter::creature().controlled_by(PlayerFilter::You))
        {
            let mut subject = filter.clone();
            subject.power = None;
            if subject == ObjectFilter::creature().controlled_by(PlayerFilter::Opponent) {
                return format!("Count {}. Creatures your opponents control with power less than or equal to that number can't block this turn", describe_value(value));
            }
        }
        // "Creatures without defender can't block this creature this turn."
        // (Sabertooth Alley Cat): the blockers were authored as the plural
        // subject of the prohibition rather than as an "except by" clause.
        if cant.start == crate::effect::RestrictionStart::Immediate
            && cant.duration == Until::EndOfTurn
            && cant.duration_surface == crate::effect::RestrictionDurationSurface::Default
            && let crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker } =
                &cant.restriction
            && blockers.has_plural_object_noun_surface()
            && !blockers.excluded_static_abilities.is_empty()
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { source_surface: None, ..ironsmith_core::filter_model::ObjectFilterFields::from(attacker.clone()) })) == ObjectFilter::source()
            && let Some(subject) = {
                let mut bare = blockers.clone();
                bare.set_plural_object_noun_surface(false);
                describe_plural_block_restriction_subject(&bare)
            }
        {
            let attacker_text = attacker
                .source_surface
                .as_ref()
                .map(|surface| surface.display_text().to_string())
                .unwrap_or_else(|| "this creature".to_string());
            return format!(
                "{subject} can't block {} this turn",
                lowercase_first(&attacker_text)
            );
        }
        if cant.start == crate::effect::RestrictionStart::Immediate
            && cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker } = &cant.restriction
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { source_surface: None, ..ironsmith_core::filter_model::ObjectFilterFields::from(attacker.clone()) })) == ObjectFilter::source()
            && let Some(allowed) = describe_except_by_characteristic_blockers(blockers)
                .or_else(|| describe_except_by_subtype_blockers(blockers))
        {
            let subject = attacker.source_surface.as_ref()
                .map(|surface| surface.display_text().to_string())
                .unwrap_or_else(|| "This creature".to_string());
            if cant.duration_surface == crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn {
                return format!("Until end of turn, {} can't be blocked except by {allowed}", lowercase_first(&subject));
            }
            return format!("{} can't be blocked this turn except by {allowed}", capitalize_first(&subject));
        }
        // "That creature doesn't untap during its controller's untap step for
        // as long as this Equipment remains on the battlefield" (Neko-Te):
        // the untap restriction only applies in its controller's untap step.
        if cant.start == crate::effect::RestrictionStart::Immediate
            && matches!(cant.duration, Until::ForAsLongAs(_))
            && let crate::effect::Restriction::Untap(filter) = &cant.restriction
            && filter_is_exactly_one_tagged_object(filter)
        {
            return format!(
                "That permanent doesn't untap during its controller's untap step {}",
                describe_until(&cant.duration)
            );
        }
        // "That creature attacks this turn if able" / "They block this turn
        // if able" / "Each of those creatures attacks that combat if able":
        // a resolving combat requirement over exactly the creatures a prior
        // instruction named. The back-reference is the subject, and the
        // requirement is scoped to the window, not "each combat".
        if let Some(rendered) = describe_referenced_creature_combat_rule(cant) {
            return rendered;
        }
        if cant.start == crate::effect::RestrictionStart::CreatedExtraTurn {
            return format!("During that turn, {}", lowercase_first(&describe_restriction(&cant.restriction)));
        }
        if cant.start == crate::effect::RestrictionStart::LastAddedCombatPhase {
            return describe_chosen_added_combat_restriction(cant).unwrap_or_else(|| {
                format!("{} during that combat phase", describe_restriction(&cant.restriction))
            });
        }
        // A one-shot player hexproof grant reads "gain" for its duration
        // ("You gain hexproof until your next turn", Blossoming Calm).
        if matches!(cant.duration, Until::EndOfTurn | Until::YourNextTurn | Until::YourNextTurnEnd)
            && cant.start == crate::effect::RestrictionStart::Immediate
            && let crate::effect::Restriction::PlayerHexproofFrom(player, sources) = &cant.restriction
            && sources == &ObjectFilter::default()
        {
            let subject = describe_player_filter(player);
            return format!(
                "{} {} hexproof {}",
                capitalize_first(&subject),
                player_verb(&subject, "gain", "gains"),
                describe_until(&cant.duration)
            );
        }
        if let crate::effect::RestrictionStart::NextTurn(player) = &cant.start {
            // "During target player's next turn, creatures that player
            // controls attack you if able" (Taunt): the requirement binds
            // every matching creature, so the subject reads plural.
            if let crate::effect::Restriction::MustAttackPlayer {
                attackers,
                player: attacked,
            } = &cant.restriction
                && attackers.tagged_constraints.is_empty()
                && !attackers.source
            {
                let subject = pluralize_relative_object_phrase(strip_indefinite_article(
                    &attackers.description(),
                ));
                return format!(
                    "During {} next turn, {subject} attack {} if able",
                    describe_possessive_player_filter(player),
                    describe_player_filter(attacked)
                );
            }
            // "that creature can't attack during its controller's next turn"
            // (Wall of Dust): the restricted object is the very object whose
            // controller's turn is scheduled; a combat restriction names a
            // creature.
            if let crate::effect::Restriction::Attack(filter)
            | crate::effect::Restriction::Block(filter)
            | crate::effect::Restriction::AttackOrBlock(filter) = &cant.restriction
                && let PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(owner_tag)) =
                    player
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.tag == *owner_tag
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && {
                    let mut bare = filter.clone();
                    bare.tagged_constraints.clear();
                    bare.zone = None;
                    bare == ObjectFilter::default()
                }
            {
                let verb = match &cant.restriction {
                    crate::effect::Restriction::Attack(_) => "attack",
                    crate::effect::Restriction::Block(_) => "block",
                    _ => "attack or block",
                };
                return format!("That creature can't {verb} during its controller's next turn");
            }
            return format!(
                "{} during {} next turn",
                describe_restriction(&cant.restriction),
                describe_possessive_player_filter(player)
            );
        }
        if cant.duration == Until::EndOfTurn
            && cant.duration_surface
                == crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
        {
            // A turn-long attack tax is printed "This turn, creatures can't
            // attack unless ..." (War Tax).
            let lead = if matches!(cant.restriction, crate::effect::Restriction::AttackTax(_)) {
                "This turn"
            } else {
                "Until end of turn"
            };
            return format!(
                "{lead}, {}",
                lowercase_first(&describe_restriction(&cant.restriction))
            );
        }
        if cant.duration == Until::EndOfTurn
            && cant.duration_surface
                == crate::effect::RestrictionDurationSurface::ThisTurnAndNextTurn
        {
            return format!(
                "This turn and next turn, {}",
                lowercase_first(&describe_restriction(&cant.restriction))
            );
        }
        if cant.duration == Until::YourNextTurn
            && cant.duration_surface
                == crate::effect::RestrictionDurationSurface::LeadingUntilYourNextTurn
        {
            return format!(
                "Until your next turn, {}",
                lowercase_first(&describe_restriction(&cant.restriction))
            );
        }
        if cant.duration == Until::Forever
            && matches!(
                cant.restriction,
                crate::effect::Restriction::GainLife(_)
                    | crate::effect::Restriction::NoMaximumHandSize(_)
                    | crate::effect::Restriction::ReduceMaximumHandSize(_, _)
            )
        {
            return format!(
                "{} for the rest of the game",
                describe_restriction(&cant.restriction)
            );
        }
        if cant.duration == Until::EndOfTurn
            && matches!(
                &cant.restriction,
                crate::effect::Restriction::GainLife(PlayerFilter::DamagedPlayer)
            )
        {
            return "If that player would gain life this turn, that player gains no life instead"
                .to_string();
        }
        // The damaged target player, or the damaged target planeswalker's
        // controller (Flames of the Blood Hand).
        if cant.duration == Until::EndOfTurn
            && matches!(
                &cant.restriction,
                crate::effect::Restriction::GainLife(PlayerFilter::TargetPlayerOrControllerOfTarget)
            )
        {
            return "If that player or that planeswalker's controller would gain life this turn, that player gains no life instead"
                .to_string();
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::MustBlockSpecificAttacker { blockers, attacker } =
                &cant.restriction
            && filter_is_exactly_one_tagged_object(blockers)
            && attacker.source
        {
            return "Target creature blocks this creature this turn if able".to_string();
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::MustBlockSpecificAttacker { blockers, attacker } =
                &cant.restriction
            && filter_is_bare_creature(blockers)
            && filter_is_exactly_one_tagged_object(attacker)
        {
            return "All creatures able to block target creature this turn do so".to_string();
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::MustBlockSpecificAttacker { blockers, attacker } =
                &cant.restriction
            && {
                // A blocker set narrowed to earlier-chosen objects is still
                // named by its bare noun.
                let mut untagged = blockers.clone();
                untagged.tagged_constraints.retain(|constraint| {
                    constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
                });
                filter_is_bare_creature(&untagged)
            }
            && attacker.source
        {
            // "That creature blocks this creature this turn if able"
            // (Crashing Boars): the blocker is one earlier-chosen creature.
            if blockers.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            }) {
                return "That creature blocks this creature this turn if able".to_string();
            }
            return "All creatures able to block this creature this turn do so".to_string();
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::MustBeBlocked(filter) = &cant.restriction
        {
            let description = filter.description();
            let subject = match description.as_str() {
                "permanent" | "creature" | "target permanent" | "target creature" => {
                    "It".to_string()
                }
                "a creature you control" | "creature you control" => {
                    "Each creature you control".to_string()
                }
                _ => capitalize_first(&description),
            };
            return format!("{subject} must be blocked this turn if able");
        }
        // "That creature must be blocked this combat if able" (Neyith of
        // the Dire Hunt): the restricted object is a prior effect's result.
        if cant.duration == Until::EndOfCombat
            && let crate::effect::Restriction::MustBeBlocked(filter) = &cant.restriction
            && filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
            && matches!(filter.description().as_str(), "permanent" | "creature")
        {
            return "That creature must be blocked this combat if able".to_string();
        }
        if let crate::effect::Restriction::BeTargetedPlayer(player) = &cant.restriction {
            return describe_player_gain_keyword(player, "shroud", &cant.duration);
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::Block(filter) = &cant.restriction
            && filter.power_toughness_relation.is_some()
            && filter.card_types.as_slice() == [CardType::Creature]
        {
            let subject = strip_indefinite_article(&filter.description()).to_string();
            return format!("Each {subject} can't block this turn");
        }
        if cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::Block(filter) = &cant.restriction
            && let Some(subject) = describe_plural_block_restriction_subject(filter)
        {
            return format!("{subject} can't block this turn");
        }
        // "attacks that player this combat if able" / "until the end of your
        // next turn, ... attacks that player each combat if able": the
        // duration reads inside the requirement, before "if able".
        if let crate::effect::Restriction::MustAttackPlayer { attackers, player } =
            &cant.restriction
        {
            {
                let stem = describe_must_attack_player_requirement(attackers, player);
                let stem = stem.as_str();
                match &cant.duration {
                    Until::EndOfCombat => return format!("{stem} this combat if able"),
                    Until::EndOfTurn => return format!("{stem} this turn if able"),
                    Until::YourNextTurn | Until::YourNextTurnEnd => {
                        return format!(
                            "{}, {} each combat if able",
                            capitalize_first(&describe_until(&cant.duration)),
                            lowercase_first(stem)
                        );
                    }
                    _ => {}
                }
            }
        }
        if cant.duration == Until::EndOfTurn {
            let restriction_text = describe_restriction(&cant.restriction);
            return format!("{restriction_text} this turn");
        }
        // An untap restriction scoped to the controller's next untap step is
        // the skip-step effect; oracle words it "{plural subject} don't untap
        // during your next untap step" (Bontu's Last Reckoning family).
        if cant.duration == Until::ControllersNextUntapStep
            && let crate::effect::Restriction::Untap(filter) = &cant.restriction
            && !filter.source
            && filter.tagged_constraints.is_empty()
            && filter.controller == Some(PlayerFilter::You)
        {
            let base = filter.description();
            let subject = capitalize_first(&pluralize_relative_object_phrase(&base));
            return format!("{subject} don't untap during your next untap step");
        }
        // A restriction that lasts for the current combat reads "this
        // combat" ("this creature can't be blocked this combat").
        if cant.duration == Until::EndOfCombat
            && cant.start == crate::effect::RestrictionStart::Immediate
            && cant.duration_surface == crate::effect::RestrictionDurationSurface::Default
        {
            return format!("{} this combat", describe_restriction(&cant.restriction));
        }
        return format!(
            "{} {}",
            describe_restriction(&cant.restriction),
            describe_until(&cant.duration)
        );
    }
    if let Some(surveil) = effect.downcast_ref::<crate::effects::SurveilEffect>() {
        if let Some(where_x) = describe_where_x_basis(&surveil.count) {
            if surveil.player == PlayerFilter::You {
                return format!("Surveil X, where X is {where_x}");
            }
            let player = describe_player_filter(&surveil.player);
            return format!(
                "{player} {} X, where X is {where_x}",
                player_verb(&player, "surveil", "surveils")
            );
        }
        if surveil.player == PlayerFilter::You {
            return format!("Surveil {}", describe_value(&surveil.count));
        }
        let player = describe_player_filter(&surveil.player);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "surveil", "surveils"),
            describe_value(&surveil.count)
        );
    }
    if let Some(fateseal) = effect.downcast_ref::<crate::effects::FatesealEffect>() {
        if fateseal.player == PlayerFilter::You {
            return format!("Fateseal {}", describe_value(&fateseal.count));
        }
        let player = describe_player_filter(&fateseal.player);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "fateseal", "fateseals"),
            describe_value(&fateseal.count)
        );
    }
    if let Some(scry) = effect.downcast_ref::<crate::effects::ScryEffect>() {
        if scry.count == Value::X {
            if scry.player == PlayerFilter::You {
                return "Scry X".to_string();
            }
            let player = describe_player_filter(&scry.player);
            return format!("{player} {} X", player_verb(&player, "scry", "scries"));
        }
        if let Some(where_x) = describe_where_x_basis(&scry.count) {
            if scry.player == PlayerFilter::You {
                return format!("Scry X, where X is {where_x}");
            }
            let player = describe_player_filter(&scry.player);
            return format!(
                "{player} {} X, where X is {where_x}",
                player_verb(&player, "scry", "scries")
            );
        }
        if scry.player == PlayerFilter::You {
            let amount = describe_value(&scry.count);
            // "scry a number of cards equal to the result" (Boing!).
            let names_roll_result = scry.count.has_surface_hint(ValueSurfaceHint::PriorEffectResult)
                || matches!(
                    scry.count.unhinted(),
                    Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query)
                        if query.action == Some(crate::effect::PriorEffectAction::Rolled)
                            && query.metric == crate::effect::EffectMetric::Count
                );
            if names_roll_result {
                return format!("Scry a number of cards equal to {amount}");
            }
            return format!("Scry {amount}");
        }
        let player = describe_player_filter(&scry.player);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "scry", "scries"),
            describe_value(&scry.count)
        );
    }
    if let Some(scry) = effect.downcast_ref::<crate::effects::EachPlayerScryEffect>() {
        if scry.player_filter == PlayerFilter::Any {
            return format!("Each player scries {}", describe_value(&scry.count));
        }
        if scry.player_filter == PlayerFilter::Opponent {
            return format!("Each opponent scries {}", describe_value(&scry.count));
        }
        let player = describe_player_filter(&scry.player_filter);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "scry", "scries"),
            describe_value(&scry.count)
        );
    }
    if let Some(discover) = effect.downcast_ref::<crate::effects::DiscoverEffect>() {
        if value_prefers_where_x(&discover.count)
            && let Some(where_x) = describe_where_x_basis(&discover.count)
        {
            if discover.player == PlayerFilter::You {
                return format!("Discover X, where X is {where_x}");
            }
            let player = describe_player_filter(&discover.player);
            return format!(
                "{player} {} X, where X is {where_x}",
                player_verb(&player, "discover", "discovers")
            );
        }
        if discover.player == PlayerFilter::You {
            return format!("Discover {}", describe_value(&discover.count));
        }
        let player = describe_player_filter(&discover.player);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "discover", "discovers"),
            describe_value(&discover.count)
        );
    }
    if let Some(consult) = effect.downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>() {
        let player = describe_player_filter(&consult.player);
        let library_owner = if player == "you" { "your" } else { "their" };
        if consult.mode == crate::effects::consult_helpers::LibraryConsultMode::Mill {
            // "Target opponent mills a card, then repeats this process until
            // a creature card or X cards have been put into their graveyard
            // this way, whichever comes first." (Helm of Obedience)
            let selection = ensure_indefinite_article(&describe_single_search_filter_in_zone(
                &consult.filter,
                Zone::Library,
            ));
            let stop_text = match consult.max_exposed.as_ref() {
                Some(max_exposed) => format!(
                    "{selection} or {} cards have been put into {library_owner} graveyard this way, whichever comes first",
                    describe_value(max_exposed)
                ),
                None => format!(
                    "{selection} has been put into {library_owner} graveyard this way"
                ),
            };
            let mill_verb = player_verb(&player, "mill", "mills");
            let repeat_verb = player_verb(&player, "repeat", "repeats");
            if player == "you" {
                return format!(
                    "{} a card, then {repeat_verb} this process until {stop_text}",
                    capitalize_first(mill_verb)
                );
            }
            return format!(
                "{player} {mill_verb} a card, then {repeat_verb} this process until {stop_text}"
            );
        }
        let (subject_verb, followup_verb) = match consult.mode {
            crate::effects::consult_helpers::LibraryConsultMode::Reveal => {
                (player_verb(&player, "reveal", "reveals"), "reveal")
            }
            crate::effects::consult_helpers::LibraryConsultMode::Exile
            | crate::effects::consult_helpers::LibraryConsultMode::Mill => {
                (player_verb(&player, "exile", "exiles"), "exile")
            }
        };
        let pronoun = if player == "you" { "you" } else { "they" };
        // Oracle elides the comparandum inside a consult stop condition
        // ("until you reveal a nonlegendary creature card with lesser mana
        // value, ..." — Kethek); the explicit "than it" only appears outside
        // consults.
        let selection = ironsmith_core::filter_model::with_implicit_comparand(|| {
            describe_single_search_filter_in_zone(&consult.filter, Zone::Library)
        });
        let stop_text = describe_consult_stop_text(
            &selection,
            &consult.stop_rule,
            consult.max_exposed.as_ref(),
        );
        if player == "you" {
            return format!(
                "{} cards from the top of your library until you {followup_verb} {stop_text}",
                capitalize_first(subject_verb)
            );
        }
        // "Each opponent exiles cards from the top of their library until
        // that player has exiled cards with total mana value 20 or greater."
        if followup_verb == "exile"
            && consult.max_exposed.is_none()
            && matches!(
                consult.stop_rule,
                crate::effects::ConsultTopOfLibraryStopRule::TotalManaValue(_)
            )
        {
            // "until they have exiled ..." (Dream Harvest) when the loop's
            // player is the clause subject.
            let stop_subject = if consult.player == PlayerFilter::IteratedPlayer
                && ironsmith_core::filter_model::iterated_player_reads_as_pronoun()
            {
                "they have"
            } else {
                "that player has"
            };
            return format!(
                "{player} {subject_verb} cards from the top of {library_owner} library until {stop_subject} exiled {stop_text}"
            );
        }
        return format!(
            "{player} {subject_verb} cards from the top of {library_owner} library until {pronoun} {followup_verb} {stop_text}"
        );
    }
    if let Some(remainder) =
        effect.downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()
    {
        // The remainder always follows a reveal from the same library, which
        // already introduced a targeted owner: refer back to that player.
        let library_owner = if matches!(remainder.player, PlayerFilter::Target(_)) {
            "that player's".to_string()
        } else {
            describe_possessive_player_filter(&remainder.player)
        };
        let remainder_text = match remainder.surface {
            ironsmith_core::LibraryRemainderSurface::RestOfCardsRevealedThisWay => {
                "Put the rest of the cards revealed this way"
            }
            ironsmith_core::LibraryRemainderSurface::CardsYouRevealedThisWay => {
                "Put the cards you revealed this way"
            }
            ironsmith_core::LibraryRemainderSurface::RevealedCardsNotPutOntoBattlefield => {
                "Put all cards revealed this way that weren't put onto the battlefield"
            }
            ironsmith_core::LibraryRemainderSurface::RestBare => "Put the rest",
            ironsmith_core::LibraryRemainderSurface::SentenceLeadingThenRest => {
                "Then put the rest"
            }
            ironsmith_core::LibraryRemainderSurface::Rest => {
                if remainder.keep_tagged.is_some()
                    && crate::cards::is_sentence_helper_tag(remainder.tag.as_str(), "revealed")
                {
                    "Put the rest of the revealed cards"
                } else if remainder.keep_tagged.is_some()
                    && crate::cards::is_sentence_helper_tag(remainder.tag.as_str(), "exiled")
                {
                    "Put the rest of the exiled cards"
                } else if remainder.keep_tagged.is_some()
                    && crate::cards::is_sentence_helper_tag(remainder.tag.as_str(), "looked")
                {
                    // "Put the rest on the bottom of your library in a random
                    // order" after a selection from the looked-at cards.
                    "Put the rest"
                } else if remainder.keep_tagged.is_some() {
                    "Put the remaining tagged cards"
                } else if crate::cards::is_sentence_helper_tag(remainder.tag.as_str(), "revealed") {
                    "Put the revealed cards"
                } else if crate::cards::is_sentence_helper_tag(remainder.tag.as_str(), "exiled") {
                    "Put the exiled cards"
                } else {
                    "Put the tagged remainder"
                }
            }
        };
        let order_text = match remainder.order {
            crate::effects::consult_helpers::LibraryBottomOrder::Random => {
                " in a random order".to_string()
            }
            crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses => {
                " in any order".to_string()
            }
        };
        return format!("{remainder_text} on the bottom of {library_owner} library{order_text}");
    }
    if let Some(exile_until_match) = effect.downcast_ref::<crate::effects::ExileUntilMatchEffect>()
    {
        let player = describe_player_filter(&exile_until_match.player);
        let player_verb = player_verb(&player, "exile", "exiles");
        let player_pronoun = if player == "you" { "you" } else { "they" };
        let library_owner = describe_possessive_player_filter(&exile_until_match.player);
        let selection =
            describe_search_selection_with_cards(&exile_until_match.filter.description());
        return format!(
            "{player} {player_verb} cards from the top of {library_owner} library until {player_pronoun} exile {selection}"
        );
    }
    if let Some(exile_until_match) =
        effect.downcast_ref::<crate::effects::ExileUntilMatchCastEffect>()
    {
        let player = describe_player_filter(&exile_until_match.player);
        let player_verb = player_verb(&player, "exile", "exiles");
        let player_pronoun = if player == "you" { "you" } else { "they" };
        let library_owner = describe_possessive_player_filter(&exile_until_match.player);
        let selection =
            describe_search_selection_with_cards(&exile_until_match.filter.description());
        let caster = describe_player_filter(&exile_until_match.caster);
        let free_cast_suffix = if exile_until_match.without_paying_mana_cost {
            " without paying its mana cost"
        } else {
            ""
        };
        return format!(
            "{player} {player_verb} cards from the top of {library_owner} library until {player_pronoun} exile {selection}. {caster} may cast that card{free_cast_suffix}. Then {player} puts the exiled cards that weren't cast this way on the bottom of {library_owner} library in a random order"
        );
    }
    if let Some(exile_until_match) =
        effect.downcast_ref::<crate::effects::ExileUntilMatchGrantPlayEffect>()
    {
        let player = describe_player_filter(&exile_until_match.player);
        let player_verb = player_verb(&player, "exile", "exiles");
        let player_pronoun = if player == "you" { "you" } else { "they" };
        let library_owner = describe_possessive_player_filter(&exile_until_match.player);
        let selection =
            describe_search_selection_with_cards(&exile_until_match.filter.description());
        let caster = describe_player_filter(&exile_until_match.caster);
        return format!(
            "{player} {player_verb} cards from the top of {library_owner} library until {player_pronoun} exile {selection}. {caster} may play that card until end of turn"
        );
    }
    if let Some(become_basic) =
        effect.downcast_ref::<crate::effects::BecomeBasicLandTypeChoiceEffect>()
    {
        let whole_set;
        let target_spec = match &become_basic.target {
            ChooseSpec::Object(filter) => {
                whole_set = ChooseSpec::All(filter.clone());
                &whole_set
            }
            other => other,
        };
        let target = describe_choose_spec(target_spec);
        let plural_subject = universal_set_members(target_spec).is_some();
        // "That land is an Island for as long as it has a flood counter on
        // it" (Quicksilver Fountain, Cyclopean Tomb, Aquitect's Will): a
        // counter-linked type on the land the counter was put on is stated as
        // that land's characteristic for the duration.
        let counter_linked = !plural_subject
            && matches!(become_basic.target, ChooseSpec::Tagged(_))
            && matches!(
                become_basic.duration,
                Until::ForAsLongAs(ironsmith_core::ContinuousDurationPredicate::ObjectHasCounter {
                    object: ironsmith_core::ContinuousDurationObject::AffectedObject,
                    ..
                })
            );
        let target = if counter_linked { "That land".to_string() } else { capitalize_first(&target) };
        if become_basic.preserve_other_types || !become_basic.allowed_subtypes.is_empty() {
            let land_type = if become_basic.allowed_subtypes.is_empty() {
                "the basic land type of your choice".to_string()
            } else {
                become_basic.allowed_subtypes.iter().map(|subtype| {
                    format!("{} {}", if *subtype == crate::types::Subtype::Island { "an" } else { "a" }, subtype)
                }).collect::<Vec<_>>().join(" or ")
            };
            let retention = if become_basic.preserve_other_types { " in addition to its other types" } else { "" };
            let duration = if become_basic.duration == Until::Forever { String::new() }
                else { format!(" {}", describe_until(&become_basic.duration)) };
            let verb = if counter_linked && become_basic.allowed_subtypes.len() == 1 {
                "is"
            } else if plural_subject {
                "become"
            } else {
                "becomes"
            };
            return format!("{target} {verb} {land_type}{retention}{duration}");
        }
        if let Some(subtype) = become_basic.fixed_subtype {
            let subtype_text = if plural_subject {
                pluralize_noun_phrase(&subtype.to_string())
            } else {
                let article = match subtype {
                    crate::types::Subtype::Island => "an",
                    _ => "a",
                };
                format!("{article} {subtype}")
            };
            // Static type-setting text for a whole class of lands is stated
            // as a characteristic ("All Mountains are Plains"), not as a
            // resolving transformation with an artificial "forever" suffix.
            if become_basic.duration == Until::Forever && plural_subject {
                return format!("{target} are {subtype_text}");
            }
            let verb = if counter_linked {
                "is"
            } else if plural_subject {
                "become"
            } else {
                "becomes"
            };
            if become_basic.duration == Until::Forever {
                return format!("{target} {verb} {subtype_text}");
            }
            if become_basic.duration == Until::EndOfTurn {
                return format!("{target} {verb} {subtype_text} until end of turn");
            }
            return format!(
                "{target} {verb} {subtype_text} {}",
                describe_until(&become_basic.duration),
            );
        }
        let each_subject = describe_each_object_subject(&become_basic.target);
        let is_each_subject = each_subject.is_some();
        let subject_text =
            each_subject.unwrap_or_else(|| describe_choose_spec(&become_basic.target));
        let verb = if is_each_subject {
            "becomes"
        } else if plural_subject {
            "become"
        } else {
            "becomes"
        };
        // "Target land becomes the basic land type of your choice until end
        // of turn" (Dream Thrush): a single target takes the choice inline.
        if !is_each_subject
            && !plural_subject
            && matches!(become_basic.target.unhinted(), ChooseSpec::Target(_))
            && become_basic.duration == Until::EndOfTurn
        {
            return format!(
                "{} {verb} the basic land type of your choice until end of turn",
                capitalize_first(&subject_text)
            );
        }
        if become_basic.duration == Until::EndOfTurn {
            return format!(
                "Choose a basic land type. {subject_text} {verb} that type until end of turn"
            );
        }
        return format!(
            "Choose a basic land type. {subject_text} {verb} that type {}",
            describe_until(&become_basic.duration)
        );
    }
    if let Some(investigate) = effect.downcast_ref::<crate::effects::InvestigateEffect>() {
        let player = describe_player_filter(&investigate.player);
        let lead = if player == "you" {
            imperative_lead(investigate, "investigate", "investigates")
        } else {
            clause_lead(
                investigate,
                ClauseActor::Player(investigate.player.clone()),
                &player,
                "investigate",
                "investigates",
            )
        };
        if investigate.count.has_surface_hint(ValueSurfaceHint::ForEach)
            && !investigate.count.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && !investigate.count.has_surface_hint(ValueSurfaceHint::EqualTo)
            && let Value::Count(filter) = investigate.count.unhinted()
        {
            let basis = describe_for_each_count_filter(filter);
            return format!("{lead} for each {basis}");
        }
        if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(&investigate.count) {
            let repetitions = match multiplier {
                1 => "once".to_string(),
                2 => "twice".to_string(),
                count => format!("{count} times"),
            };
            return format!("{lead} {repetitions} for each {basis}");
        }
        if let Some(count) = describe_effect_count_backref(&investigate.count) {
            return format!("{lead} {count} times");
        }
        if let Some(where_x) = describe_where_x_basis(&investigate.count) {
            return format!("{lead} X times, where X is {where_x}");
        }
        return match &investigate.count {
            Value::Fixed(1) => lead,
            Value::Fixed(2) => format!("{lead} twice"),
            Value::Fixed(amount) => format!("{lead} {amount} times"),
            Value::Count(filter) => {
                format!("{lead} for each {}", describe_for_each_count_filter(filter))
            }
            Value::CountScaled(filter, multiplier) if *multiplier == 1 => {
                format!("{lead} once for each {}", describe_for_each_count_filter(filter))
            }
            // Investigate is a repetition count, never a quantity: "investigate X times".
            _ => format!("{lead} {} times", describe_value(&investigate.count)),
        };
    }
    if let Some(incubate) = effect.downcast_ref::<crate::effects::IncubateEffect>() {
        if incubate.descriptive {
            return format!("Create {} Incubator token(s), each with {} +1/+1 counters on it and \"{{2}}: Transform this token.\" It transforms into a 0/0 Phyrexian artifact creature.", describe_value(&incubate.count), describe_value(&incubate.amount));
        }

        let player = describe_player_filter(&incubate.controller);
        let amount_uses_where = value_prefers_where_x(&incubate.amount);
        let count_uses_where = value_prefers_where_x(&incubate.count);
        let amount_text = if amount_uses_where {
            "X".to_string()
        } else {
            describe_value(&incubate.amount)
        };
        let mut tail = amount_text;
        match &incubate.count {
            Value::Fixed(1) => {}
            Value::Fixed(2) => tail.push_str(" twice"),
            Value::Fixed(count) => {
                // Repetition counts are spelled out ("Incubate 2 five times").
                let count_text = u32::try_from(*count)
                    .ok()
                    .and_then(small_number_word)
                    .unwrap_or_else(|| count.to_string());
                tail.push_str(&format!(" {count_text} times"));
            }
            _ if count_uses_where => tail.push_str(" X times"),
            other => {
                tail.push_str(&format!(" {} times", describe_value(other)));
            }
        }
        let where_clause = if amount_uses_where {
            describe_where_x_basis(&incubate.amount)
        } else if count_uses_where {
            describe_where_x_basis(&incubate.count)
        } else {
            None
        };
        if let Some(where_x) = where_clause {
            tail.push_str(&format!(", where X is {where_x}"));
        }
        if player == "you" {
            return format!("Incubate {tail}");
        }
        return format!(
            "{player} {} {tail}",
            player_verb(&player, "incubate", "incubates")
        );
    }
    if let Some(collect) = effect.downcast_ref::<crate::effects::CollectEvidenceEffect>() {
        let (amount, where_x) = if value_prefers_where_x(&collect.amount) {
            ("X".to_string(), describe_where_x_basis(&collect.amount)
                .map(|basis| format!(", where X is {basis}")).unwrap_or_default())
        } else if !matches!(collect.amount.unhinted(), Value::Fixed(_) | Value::X) {
            // "collect evidence X, where X is the total mana value of ..."
            (
                "X".to_string(),
                format!(", where X is {}", describe_value(&collect.amount)),
            )
        } else {
            (describe_value(&collect.amount), String::new())
        };
        if collect.ordinary_exile { return format!("Exile cards with total mana value {amount} or greater from your graveyard{where_x}"); }
        return format!("Collect evidence {amount}{where_x}");
    }
    if let Some(empower) = effect.downcast_ref::<crate::effects::EmpowerJaceEffect>() {
        let (amount, where_x) = if value_prefers_where_x(&empower.amount) {
            ("X".to_string(), describe_where_x_basis(&empower.amount)
                .map(|basis| format!(", where X is {basis}")).unwrap_or_default())
        } else {
            (describe_value(&empower.amount), String::new())
        };
        return format!("Empower Jace {amount}{where_x}");
    }
    if let Some(amass) = effect.downcast_ref::<crate::effects::AmassEffect>() {
        let (amount, where_x) = if value_prefers_where_x(&amass.amount) {
            (
                "X".to_string(),
                describe_where_x_basis(&amass.amount)
                    .map(|basis| format!(", where X is {basis}"))
                    .unwrap_or_default(),
            )
        } else {
            (describe_value(&amass.amount), String::new())
        };
        if amass.descriptive {
            let subtype = amass.subtype.unwrap_or(crate::types::Subtype::Zombie);
            return format!("Put {amount} +1/+1 counters on an Army creature you control{where_x}. It's also a {subtype}. If you don't control an Army creature, create a 0/0 black {subtype} Army creature token first");
        }
        if let Some(player) = amass.player.as_ref() {
            let subject = describe_player_filter(player);
            let subtype = amass
                .subtype
                .map(|subtype| format!(" {}", pluralize_word(&subtype.to_string())))
                .unwrap_or_default();
            return format!("{subject} amasses{subtype} {amount}{where_x}");
        }
        if let Some(subtype) = amass.subtype {
            let subtype_name = subtype.to_string();
            return format!("Amass {} {amount}{where_x}", pluralize_word(&subtype_name));
        }
        return format!("Amass {amount}{where_x}");
    }
    if let Some(poison) = effect.downcast_ref::<crate::effects::PoisonCountersEffect>() {
        let amount = match poison.count {
            Value::Fixed(1) => "a poison counter".to_string(),
            _ => format!("{} poison counters", describe_value(&poison.count)),
        };
        return format!("{} gets {}", describe_player_filter(&poison.player), amount);
    }
    if let Some(pay_any_energy) = effect.downcast_ref::<crate::effects::PayAnyEnergyEffect>() {
        let payer = describe_choose_spec(&pay_any_energy.player);
        let payment = describe_pay_any_energy_amount(pay_any_energy)
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} or more {{E}}", pay_any_energy.min_amount));
        if payer == "you" {
            return format!("Pay {payment}");
        }
        return format!("{payer} {} {payment}", player_verb(&payer, "pay", "pays"));
    }
    if let Some(pay_energy) = effect.downcast_ref::<crate::effects::PayEnergyEffect>() {
        let payer = describe_choose_spec(&pay_energy.player);
        let amount = describe_energy_payment_amount(&pay_energy.amount);
        if payer == "you" {
            return format!("Pay {amount}");
        }
        return format!("{payer} {} {amount}", player_verb(&payer, "pay", "pays"));
    }
    if let Some(pay_any_life) = effect.downcast_ref::<crate::effects::PayAnyLifeEffect>() {
        let payer = describe_choose_spec(&pay_any_life.player);
        let payment = match pay_any_life.min_amount {
            0 => "any amount of life".to_string(),
            1 => "one or more life".to_string(),
            amount => format!("{amount} or more life"),
        };
        let payment = if let Some(maximum) = &pay_any_life.maximum {
            // "Pay any amount of life. The amount you pay can't be more
            // than ..." (Nameless Race).
            if payer == "you" {
                format!(
                    "{payment}. The amount you pay can't be more than {}",
                    describe_value(maximum)
                )
            } else {
                format!("{payment}, up to {}", describe_value(maximum))
            }
        } else { payment };
        if payer == "you" {
            return format!("Pay {payment}");
        }
        return format!("{payer} {} {payment}", player_verb(&payer, "pay", "pays"));
    }
    if let Some(energy) = effect.downcast_ref::<crate::effects::EnergyCountersEffect>() {
        let player = describe_player_filter(&energy.player);
        let lead = clause_lead(
            energy,
            ClauseActor::Player(energy.player.clone()),
            &player,
            "get",
            "gets",
        );
        if let Some(count) = describe_effect_count_backref(&energy.count) {
            return format!("{lead} {count} {{E}}");
        }
        return match energy.count.unhinted() {
            Value::Fixed(amount) if *amount > 0 => format!(
                "{lead} {}",
                repeated_energy_symbols(*amount as usize)
            ),
            Value::X => format!("{lead} X {{E}}"),
            Value::Count(filter)
                if value_has_surface_hint(&energy.count, ValueSurfaceHint::ForEach) =>
            {
                format!(
                    "{lead} {{E}} for each {}",
                    describe_for_each_count_filter(filter)
                )
            }
            Value::Count(filter) => format!(
                "{lead} an amount of {{E}} equal to the number of {}",
                pluralize_noun_phrase(&describe_for_each_count_filter(filter))
            ),
            Value::CountScaled(filter, multiplier) if *multiplier > 0 => format!(
                "{lead} {} for each {}",
                repeated_energy_symbols(*multiplier as usize),
                describe_for_each_count_filter(filter)
            ),
            _ => format!(
                "{lead} an amount of {{E}} equal to {}",
                describe_value(&energy.count)
            ),
        };
    }
    if let Some(ticket) = effect.downcast_ref::<crate::effects::TicketCountersEffect>() {
        let player = describe_player_filter(&ticket.player);
        let verb = player_verb(&player, "get", "gets");
        return match &ticket.count {
            Value::Fixed(amount) if *amount > 0 => {
                format!("{player} {verb} {}", "{TK}".repeat(*amount as usize))
            }
            _ => format!(
                "{player} {verb} an amount of {{TK}} equal to {}",
                describe_value(&ticket.count)
            ),
        };
    }
    if let Some(connive) = effect.downcast_ref::<crate::effects::ConniveEffect>() {
        if connive.descriptive {
            return format!("The controller of {} draws {}, then discards that many cards. Put a +1/+1 counter on that permanent for each nonland card discarded this way", describe_choose_spec(&connive.target), describe_value(&connive.count));
        }
        // CR 702.51: the creatures tapped to pay convoke are published under
        // the engine's convoke tag; each of them connives on its own.
        if matches!(&connive.target, ChooseSpec::Tagged(tag) if tag.as_str() == "convoked_this_spell")
            && matches!(connive.count, Value::Fixed(1))
        {
            return "Each creature that convoked this spell connives".to_string();
        }
        let target = describe_choose_spec(&connive.target);
        // "up to one target creature you control connives": at most one
        // object, so it reads in the singular.
        let single = connive.target.count().max == Some(1);
        let subject = if single {
            target
        } else {
            format!("Each of {target}")
        };
        let verb = if single {
            "connives"
        } else {
            "connive"
        };
        return match &connive.count {
            Value::Fixed(1) => format!("{subject} {verb}"),
            count => format!(
                "{subject} {verb} X, where X is {}",
                describe_value(count)
            ),
        };
    }
    if let Some(detain) = effect.downcast_ref::<crate::effects::DetainEffect>() {
        return format!("Detain {}{}", describe_choose_spec(&detain.target), choose_spec_dynamic_count_value_where_clause(&detain.target).unwrap_or_default());
    }
    if let Some(goad) = effect.downcast_ref::<crate::effects::GoadEffect>() {
        if goad.spelled_out_requirement
            && goad.duration == crate::effect::Until::YourNextTurn
            && let ChooseSpec::All(filter) = &goad.target
        {
            let subject = crate::compiled_text::render_effects::costs_and_triggers::pluralize_noun_phrase(
                &strip_leading_article(&filter.description()),
            );
            return format!(
                "Until your next turn, {subject} attack each combat if able and attack a player other than you if able"
            );
        }
        let target = describe_goad_target(&goad.target);
        let rendered = match goad.duration {
            crate::effect::Until::Forever => format!(
                "{} is goaded for the rest of the game",
                capitalize_first(&target)
            ),
            // "As long as this enchantment remains on the battlefield, that
            // creature is also goaded" (Hot Pursuit): a source-bounded goad.
            crate::effect::Until::ForAsLongAs(
                ironsmith_core::ContinuousDurationPredicate::ObjectOnBattlefield(
                    ironsmith_core::ContinuousDurationObject::Source,
                ),
            ) => format!(
                "As long as this permanent remains on the battlefield, {target} is also goaded"
            ),
            // "If you do, it's goaded for as long as they control it" (Vislor
            // Turlough): the goad ends when its new controller loses it.
            crate::effect::Until::ForAsLongAs(
                ironsmith_core::ContinuousDurationPredicate::ObjectControlledBy { .. },
            ) => format!(
                "{} is goaded for as long as that player controls it",
                capitalize_first(&target)
            ),
            crate::effect::Until::YouStopControllingThis => format!(
                "{} is goaded for as long as you control this permanent",
                capitalize_first(&target)
            ),
            _ => format!("Goad {target}"),
        };
        return format!("{rendered}{}", choose_spec_dynamic_count_value_where_clause(&goad.target).unwrap_or_default());
    }
    if let Some(requirement) =
        effect.downcast_ref::<crate::effects::MustAttackPlayerThisTurnEffect>()
    {
        if requirement.controllers_next_combat {
            return format!(
                "{} attacks during its controller's next combat phase if able",
                capitalize_first(&describe_choose_spec(&requirement.target))
            );
        }
        return format!(
            "{} attacks {} this turn if able",
            capitalize_first(&describe_choose_spec(&requirement.target)),
            describe_choose_spec(&requirement.player)
        );
    }
    if let Some(suspect) = effect.downcast_ref::<crate::effects::SuspectEffect>() {
        // "suspect enchanted creature" (Convenient Target): the set of
        // objects this Aura is attached to is one creature.
        if let ChooseSpec::All(filter) = suspect.target.base()
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
        {
            let mut bare = filter.clone();
            bare.tagged_constraints.clear();
            bare.union_surface = Default::default();
            bare.zone = None;
            let mut creature = ObjectFilter::creature();
            creature.zone = None;
            if bare == creature || bare == ObjectFilter::default() {
                return format!("Suspect {} creature", constraint.tag.as_str());
            }
        }
        return format!("Suspect {}{}", describe_choose_spec(&suspect.target), choose_spec_dynamic_count_value_where_clause(&suspect.target).unwrap_or_default());
    }
    if let Some(permission) =
        effect.downcast_ref::<crate::effects::GrantTapUncontrolledLandsForManaEffect>()
    {
        let player = describe_player_filter(&permission.player);
        let pronoun = if player == "you" { "you" } else { "they" };
        return format!(
            "Until end of turn, {player} may tap lands {pronoun} don't control for mana"
        );
    }
    if let Some(roll) = effect.downcast_ref::<crate::effects::RollAndStoreDieResultsEffect>() {
        let word = |n: u32| match n {
            1 => "one".to_string(),
            2 => "two".to_string(),
            3 => "three".to_string(),
            4 => "four".to_string(),
            5 => "five".to_string(),
            6 => "six".to_string(),
            n => n.to_string(),
        };
        let player = describe_player_filter(&roll.player);
        let verb = if player == "you" { "roll" } else { "rolls" };
        let dice = if roll.count == 1 { "die" } else { "dice" };
        let prefix = if player == "you" { String::new() } else { format!("{player} ") };
        return format!(
            "{prefix}{verb} {} {}-sided {dice} and store those results on it",
            word(roll.count),
            word(roll.sides)
        );
    }
    if effect
        .downcast_ref::<crate::effects::DeclareBlockersByRandomPilesThisTurnEffect>()
        .is_some()
    {
        return "This turn, instead of declaring blockers, each defending player chooses any number of creatures they control and divides them into a number of piles equal to the number of attacking creatures for whom that player is the defending player. Creatures those players control that can block additional creatures may likewise be put into additional piles. Assign each pile to a different one of those attacking creatures at random. Each creature in a pile that can block the creature that pile is assigned to does so".to_string();
    }
    if let Some(reroll) = effect.downcast_ref::<crate::effects::RerollStoredDieResultsEffect>() {
        let player = describe_player_filter(&reroll.player);
        return format!(
            "{player} may reroll any number of this creature's stored results"
        );
    }
    if let Some(grant) =
        effect.downcast_ref::<crate::effects::GrantPayLifeManaAbilityUntilEndOfTurnEffect>()
    {
        let player = describe_player_filter(&grant.player);
        let does = if player == "you" { "do" } else { "does" };
        let pronoun = if player == "you" { "you" } else { "that player" };
        let mana = grant
            .mana
            .iter()
            .copied()
            .map(describe_mana_symbol)
            .collect::<Vec<_>>()
            .join("");
        return format!(
            "Until end of turn, any time {player} could activate a mana ability, {player} may pay {} life. If {pronoun} {does}, add {mana}",
            grant.life_cost
        );
    }
    if let Some(allowance) =
        effect.downcast_ref::<crate::effects::GrantLoyaltyActivationAllowanceEffect>()
    {
        let planeswalkers = match &allowance.scope {
            crate::effects::LoyaltyActivationScope::Objects(target) => describe_choose_spec(target),
            crate::effects::LoyaltyActivationScope::Source => "this permanent".to_string(),
            crate::effects::LoyaltyActivationScope::EachControlledPlaneswalkerNow => {
                "each planeswalker you control".to_string()
            }
            crate::effects::LoyaltyActivationScope::ControlledPlaneswalkers { subtype } => {
                match subtype {
                    Some(subtype) => format!("{subtype} planeswalkers you control"),
                    None => "planeswalkers you control".to_string(),
                }
            }
        };
        return match (&allowance.scope, allowance.allowance) {
            (
                crate::effects::LoyaltyActivationScope::EachControlledPlaneswalkerNow,
                crate::effects::LoyaltyActivationAllowance::ExtraActivation,
            ) => "For each planeswalker you control, you may activate one of its loyalty abilities once this turn as though none of its loyalty abilities have been activated this turn".to_string(),
            // "you may activate loyalty abilities of Kaito twice this turn"
            // names the source without an article.
            (
                crate::effects::LoyaltyActivationScope::Source,
                crate::effects::LoyaltyActivationAllowance::TwiceThisTurn,
            ) => format!(
                "You may activate loyalty abilities of {planeswalkers} twice this turn rather than only once"
            ),
            (_, crate::effects::LoyaltyActivationAllowance::ExtraActivation) => format!(
                "You may activate loyalty abilities of {planeswalkers} an additional time this turn"
            ),
            (_, crate::effects::LoyaltyActivationAllowance::TwiceThisTurn) => format!(
                "You may activate the loyalty abilities of {planeswalkers} twice this turn rather than only once"
            ),
            (_, crate::effects::LoyaltyActivationAllowance::InstantSpeed) => format!(
                "Until end of turn, you may activate loyalty abilities of {planeswalkers} on any player's turn any time you could cast an instant"
            ),
        };
    }
    if let Some(foretold) = effect.downcast_ref::<crate::effects::BecomeForetoldEffect>() {
        let becomes = if matches!(foretold.target.base(), ChooseSpec::Tagged(_)) {
            "it becomes foretold".to_string()
        } else {
            format!("{} becomes foretold", describe_choose_spec(&foretold.target))
        };
        if let Some(reduction) = foretold.foretell_cost_reduction {
            return format!(
                "{becomes}. Its foretell cost is its mana cost reduced by {{{reduction}}}"
            );
        }
        return becomes;
    }
    if let Some(plotted) = effect.downcast_ref::<crate::effects::BecomePlottedEffect>() {
        // Plotting always follows the exile that moved the card, so a tagged
        // card is the just-exiled one and oracle refers back with "it".
        if matches!(plotted.target.base(), ChooseSpec::Tagged(_)) {
            return "it becomes plotted".to_string();
        }
        return format!("{} becomes plotted", describe_choose_spec(&plotted.target));
    }
    // "For as long as this creature remains tapped, if a triggered ability of
    // that creature triggers, that ability triggers an additional time"
    // (Lwaxana Troi, Charming Guest).
    if let Some(multiplier) = effect.downcast_ref::<crate::effects::TriggerAdditionalTimeEffect>() {
        let subject = describe_goad_target(&multiplier.target);
        let times = match multiplier.copies {
            1 => "an additional time".to_string(),
            2 => "two additional times".to_string(),
            copies => format!("{copies} additional times"),
        };
        let rule = format!("if a triggered ability of {subject} triggers, that ability triggers {times}");
        return match &multiplier.duration {
            crate::effect::Until::Forever => capitalize_first(&rule),
            duration => format!("{}, {rule}", capitalize_first(describe_until(duration).trim())),
        };
    }
    if let Some(prepare) = effect.downcast_ref::<crate::effects::PrepareEffect>() {
        let state = if prepare.unprepare { "unprepared" } else { "prepared" };
        return format!("{} becomes {state}", describe_choose_spec(&prepare.target));
    }
    if let Some(clear) = effect.downcast_ref::<crate::effects::ClearGoadEffect>() {
        return match &clear.target {
            Some(ChooseSpec::All(filter)) => format!("Each {} is no longer goaded", strip_leading_article(&filter.description())),
            Some(target) => format!("{} is no longer goaded", describe_choose_spec(target)),
            None => "All creatures are no longer goaded".to_string(),
        };
    }
    if let Some(clear_suspected) = effect.downcast_ref::<crate::effects::ClearSuspectedEffect>() {
        return match &clear_suspected.target {
            Some(target) => format!("{} is no longer suspected", describe_choose_spec(target)),
            None => "All suspected creatures are no longer suspected".to_string(),
        };
    }
    if let Some(extra_turn) = effect.downcast_ref::<crate::effects::ExtraTurnAfterNextTurnEffect>()
    {
        let player = describe_player_filter(&extra_turn.player);
        return format!(
            "After that turn, {} {} an extra turn",
            player,
            player_verb(&player, "take", "takes")
        );
    }
    if let Some(extra_turn) = effect.downcast_ref::<crate::effects::ExtraTurnEffect>() {
        // Oracle words the controller's extra turn as an imperative.
        if matches!(extra_turn.player, PlayerFilter::You)
            && ironsmith_core::semantic_audit::semantic_audit_active()
        {
            return "take an extra turn after this one".to_string();
        }
        let player = describe_player_filter(&extra_turn.player);
        return format!(
            "{} {} an extra turn after this one",
            player,
            player_verb(&player, "take", "takes")
        );
    }
    if let Some(win_game) = effect.downcast_ref::<crate::effects::WinTheGameEffect>() {
        let player = describe_player_filter(&win_game.player);
        return format!(
            "{} {} the game",
            player,
            player_verb(&player, "win", "wins")
        );
    }
    if let Some(redirect) = effect.downcast_ref::<crate::effects::RedirectEnteringSourceEffect>() {
        let destination = match redirect.destination {
            crate::zone::Zone::Graveyard => "its owner's graveyard",
            crate::zone::Zone::Exile => "exile",
            crate::zone::Zone::Hand => "its owner's hand",
            crate::zone::Zone::Library => "its owner's library",
            _ => return format!("Put the entering object into {:?} instead of onto the battlefield", redirect.destination),
        };
        return format!("Put the entering object into {destination} instead of onto the battlefield");
    }
    if effect
        .downcast_ref::<crate::effects::DrawTheGameEffect>()
        .is_some()
    {
        return "The game is a draw".to_string();
    }
    if let Some(lose_game) = effect.downcast_ref::<crate::effects::LoseTheGameEffect>() {
        let player = describe_player_filter(&lose_game.player);
        return format!(
            "{} {} the game",
            player,
            player_verb(&player, "lose", "loses")
        );
    }
    if let Some(restart_game) = effect.downcast_ref::<crate::effects::RestartGameEffect>() {
        return describe_restart_game(restart_game);
    }
    if effect
        .downcast_ref::<crate::effects::ReverseTurnOrderEffect>()
        .is_some()
    {
        return "Reverse the game's turn order. (For example, if play had proceeded clockwise around the table, it now goes counterclockwise.)".to_string();
    }
    if let Some(subgame) = effect.downcast_ref::<crate::effects::PlaySubgameEffect>() {
        return describe_play_subgame(subgame);
    }
    if let Some(skip) = effect.downcast_ref::<crate::effects::SkipScheduledEffect>() {
        let player = describe_player_filter(&skip.player);
        if skip.kind == ironsmith_core::ScheduledSkipKind::UntapStepOfCreatedExtraTurn {
            return format!(
                "{} {} the untap step of that turn",
                player,
                player_verb(&player, "skip", "skips")
            );
        }
        let unit = match skip.kind {
            ironsmith_core::ScheduledSkipKind::UntapStepOfCreatedExtraTurn => "untap step",
            ironsmith_core::ScheduledSkipKind::UntapStep => "untap step",
            ironsmith_core::ScheduledSkipKind::CombatPhase => "combat phase",
            ironsmith_core::ScheduledSkipKind::Turn => "turn",
            ironsmith_core::ScheduledSkipKind::DrawStepThisTurn => {
                return format!("{} {} {} draw step this turn", player,
                    player_verb(&player, "skip", "skips"),
                    describe_possessive_player_filter(&skip.player));
            }
            ironsmith_core::ScheduledSkipKind::DrawStep => "draw step",
        };
        let quantity = if skip.count == 1 { String::new() } else { format!("{} ", small_number_word(skip.count).unwrap_or_else(|| skip.count.to_string())) };
        let plural = if skip.count == 1 { "" } else { "s" };
        return format!("{} {} {} next {}{}{}", player, player_verb(&player, "skip", "skips"), describe_possessive_player_filter(&skip.player), quantity, unit, plural);
    }
    if let Some(skip_draw) = effect.downcast_ref::<crate::effects::SkipDrawStepEffect>() {
        let player = describe_player_filter(&skip_draw.player);
        return format!(
            "{} {} {} next draw step",
            player,
            player_verb(&player, "skip", "skips"),
            describe_possessive_player_filter(&skip_draw.player),
        );
    }
    if let Some(end_turn) = effect.downcast_ref::<crate::effects::EndTurnEffect>() {
        if matches!(
            end_turn.player,
            PlayerFilter::You | PlayerFilter::EffectController
        ) {
            return "end the turn".to_string();
        }
        return format!("{} ends the turn", describe_player_filter(&end_turn.player));
    }
    if effect
        .downcast_ref::<crate::effects::EndCombatPhaseEffect>()
        .is_some()
    {
        return "end the combat phase".to_string();
    }
    if let Some(skip_turn) = effect.downcast_ref::<crate::effects::SkipTurnEffect>() {
        if skip_turn.player == PlayerFilter::IteratedPlayer {
            return "that player skips that turn instead".to_string();
        }
        return format!(
            "{} skips their next turn",
            describe_player_filter(&skip_turn.player)
        );
    }
    if let Some(skip_combat) = effect.downcast_ref::<crate::effects::SkipCombatPhasesEffect>() {
        return format!(
            "{} skips all combat phases of their next turn",
            describe_player_filter(&skip_combat.player)
        );
    }
    if let Some(skip_combat) =
        effect.downcast_ref::<crate::effects::SkipNextCombatPhaseThisTurnEffect>()
    {
        return format!(
            "{} skips their next combat phase this turn",
            describe_player_filter(&skip_combat.player)
        );
    }
    if let Some(skip_main) = effect.downcast_ref::<crate::effects::SkipMainPhasesThisTurnEffect>() {
        return format!(
            "{} skips each remaining main phase this turn",
            describe_player_filter(&skip_main.player)
        );
    }
    if let Some(skip_combat) =
        effect.downcast_ref::<crate::effects::SkipCombatPhasesThisTurnEffect>()
    {
        return format!(
            "{} skips each remaining combat phase this turn",
            describe_player_filter(&skip_combat.player)
        );
    }
    if let Some(additional_phases) = effect.downcast_ref::<crate::effects::AdditionalPhasesEffect>()
    {
        if additional_phases.phases == [crate::effects::AdditionalPhase::Combat] {
            return format!("After this {}phase, there is an additional combat phase", if additional_phases.after_main_phase { "main " } else { "" });
        }
        if additional_phases.phases
            == [
                crate::effects::AdditionalPhase::Combat,
                crate::effects::AdditionalPhase::Combat,
            ]
        {
            return "After this main phase, there are two additional combat phases".to_string();
        }
        if additional_phases.phases
            == [
                crate::effects::AdditionalPhase::Combat,
                crate::effects::AdditionalPhase::Main,
            ]
        {
            return "After this main phase, there is an additional combat phase followed by an additional main phase".to_string();
        }
        if additional_phases.phases == [crate::effects::AdditionalPhase::Beginning] {
            return "There is an additional beginning phase after this phase".to_string();
        }
    }
    if let Some(additional_steps) = effect.downcast_ref::<crate::effects::AdditionalStepsEffect>() {
        let step = match additional_steps.step {
            crate::effects::AdditionalStepKind::Untap => "untap",
            crate::effects::AdditionalStepKind::Upkeep => "upkeep",
            crate::effects::AdditionalStepKind::Draw => "draw",
            crate::effects::AdditionalStepKind::End => "end",
        };
        let anchor = match additional_steps.anchor {
            crate::effects::AdditionalStepAnchor::AfterThisStep => "after this step",
            crate::effects::AdditionalStepAnchor::AfterThisPhase => "after this phase",
        };
        let amount = match &additional_steps.count {
            crate::effect::Value::Fixed(1) => format!("an additional {step} step"),
            crate::effect::Value::Fixed(count) => format!("{count} additional {step} steps"),
            crate::effect::Value::EventValue(_) => format!("that many additional {step} steps"),
            other => format!("{} additional {step} steps", describe_value(other)),
        };
        return match &additional_steps.player {
            None => format!("There is {amount} {anchor}"),
            Some(player) => {
                let subject = describe_player_filter(player);
                let verb = if subject == "you" { "get" } else { "gets" };
                format!("{subject} {verb} {amount} {anchor}")
            }
        };
    }
    if let Some(monstrosity) = effect.downcast_ref::<crate::effects::MonstrosityEffect>() {
        if monstrosity.descriptive {
            return format!("If this creature isn't monstrous, put {} +1/+1 counters on it and it becomes monstrous", describe_value(&monstrosity.n));
        }
        if value_prefers_where_x(&monstrosity.n)
            && let Some(basis) = describe_where_x_basis(&monstrosity.n)
        {
            return format!("Monstrosity X, where X is {basis}");
        }
        return format!("Monstrosity {}", describe_value(&monstrosity.n));
    }

    fn finish_copy_spell_text(
        mut text: String,
        copy: &crate::effects::CopySpellEffect,
    ) -> String {
        let mut exceptions = Vec::new();
        if copy
            .removed_supertypes
            .contains(&crate::types::Supertype::Legendary)
        {
            exceptions.push("the copy isn't legendary".to_string());
        }
        if let Some(colors) = copy.set_colors {
            let color_names = crate::color::Color::ALL
                .iter()
                .copied()
                .filter(|color| colors.contains(*color))
                .map(|color| color.name().to_string())
                .collect::<Vec<_>>();
            let colors = if color_names.is_empty() {
                "colorless".to_string()
            } else {
                join_with_and(&color_names)
            };
            exceptions.push(format!("the copy is {colors}"));
        }
        if let Some(loyalty) = &copy.set_base_loyalty {
            exceptions.push(format!("the copy has starting loyalty {}", describe_value(loyalty)));
        }
        if copy.set_base_power_toughness.is_some()
            || !copy.added_card_types.is_empty()
            || !copy.added_subtypes.is_empty()
        {
            let mut words = Vec::new();
            if let Some((power, toughness)) = copy.set_base_power_toughness {
                words.push(format!("{power}/{toughness}"));
            }
            words.extend(
                copy.added_card_types
                    .iter()
                    .map(|card_type| card_type.name().to_string()),
            );
            words.extend(copy.added_subtypes.iter().map(ToString::to_string));
            let description = words.join(" ");
            let article = if description
                .chars()
                .next()
                .is_some_and(|first| matches!(first.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
            {
                "an"
            } else {
                "a"
            };
            let addition = if copy.set_base_power_toughness.is_some()
                || !copy.added_card_types.is_empty()
                || !copy.added_subtypes.is_empty()
            {
                " in addition to its other types"
            } else {
                ""
            };
            exceptions.push(format!("the copy is {article} {description}{addition}"));
        }
        if !exceptions.is_empty() {
            text.push_str(", except ");
            text.push_str(&join_with_and(&exceptions));
        }
        text
    }

    if let Some(copy_for_each) =
        effect.downcast_ref::<crate::effects::CopySpellForEachTargetEffect>()
    {
        return describe_copy_spell_for_each_target(copy_for_each);
    }
    if let Some(copy_spell) = effect.downcast_ref::<crate::effects::CopySpellEffect>() {
        if matches!(
            copy_spell.count.unhinted(),
            Value::CommanderCastCount(PlayerFilter::You)
        ) && (matches!(&copy_spell.target, ChooseSpec::Source)
            || matches!(&copy_spell.target, ChooseSpec::Tagged(tag)
                if tag.as_str() == "triggering" || tag.as_str() == "__it__"))
            && copy_spell.removed_supertypes.is_empty()
            && !copy_spell.has_characteristic_modifiers()
        {
            return "Copy it for each time you've cast your commander from the command zone this game"
                .to_string();
        }
        if let Value::DistinctCounterTypesAmong(filter) = copy_spell.count.unhinted()
            && matches!(
                &copy_spell.target,
                ChooseSpec::Tagged(tag) if tag.as_str() == "triggering"
            )
            && copy_spell.target_reference_pronoun
            && matches!(
                copy_spell.target_reference_kind,
                None | Some(StackObjectKind::Spell)
            )
            && copy_spell.count_surface.is_none()
            && copy_spell.copier == PlayerFilter::You
            && copy_spell.removed_supertypes.is_empty()
            && !copy_spell.has_characteristic_modifiers()
        {
            return format!(
                "Copy it for each kind of counter among {}",
                describe_count_filter_value_subject(filter)
            );
        }
        if copy_spell.count == Value::Fixed(1)
            && matches!(
                &copy_spell.target,
                ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::PRIOR_EXILED_CARD_TAG
            )
        {
            return finish_copy_spell_text("Copy the exiled card".to_string(), copy_spell);
        }
        // "copy it for each other instant and sorcery spell you've cast
        // before it this turn" (Thousand-Year Storm, Show of Confidence): a
        // cast-history count copies the spell once per counted spell.
        if let Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::SpellsCast { .. }) =
            copy_spell.count.unhinted()
            && (matches!(copy_spell.target, ChooseSpec::Source)
                || matches!(&copy_spell.target, ChooseSpec::Tagged(tag)
                    if matches!(tag.as_str(), "triggering" | "__it__")))
            && copy_spell.removed_supertypes.is_empty()
            && !copy_spell.has_characteristic_modifiers()
            && let Some(basis) = describe_turn_history_for_each_basis(
                &copy_spell.count.clone().with_surface_hint(ValueSurfaceHint::ForEach),
            )
        {
            return format!("Copy it for each {basis}");
        }
        if matches!(copy_spell.target, ChooseSpec::Source) {
            if matches!(
                copy_spell.count,
                Value::SpellsCastBeforeThisTurn(PlayerFilter::Any)
            ) {
                return "Copy this spell for each spell cast before it this turn".to_string();
            }
            if let Value::TurnHistoryCount(
                ironsmith_core::TurnHistoryCount::SpellsCast {
                    before_triggering_spell: true,
                    ..
                },
            ) = copy_spell.count.unhinted()
            {
                let for_each_count = copy_spell
                    .count
                    .clone()
                    .with_surface_hint(ValueSurfaceHint::ForEach);
                if let Some(basis) = describe_turn_history_for_each_basis(&for_each_count) {
                    return format!("Copy it for each {basis}");
                }
                let count = describe_value(&copy_spell.count);
                return format!("Copy it for each {count}");
            }
            if matches!(copy_spell.count, Value::Fixed(1)) {
                return finish_copy_spell_text("Copy this spell".to_string(), copy_spell);
            }
            if let Value::Count(filter) = &copy_spell.count {
                let mut each_filter = filter.description();
                if each_filter.ends_with('s') {
                    each_filter = each_filter.trim_end_matches('s').to_string();
                }
                return format!("Copy this spell for each {each_filter}");
            }
        }
        let mut target_text = describe_stack_object_copy_target(&copy_spell.target);
        if target_text == "it"
            && copy_spell.target_reference_kind == Some(StackObjectKind::Spell)
        {
            target_text = "that spell".to_string();
        }
        // "The controller of target instant or sorcery spell copies it"
        // (Meletis Charlatan): the copied spell's controller makes the copy.
        if matches!(copy_spell.count, Value::Fixed(1))
            && let ChooseSpec::Tagged(tag) = copy_spell.target.base()
            && matches!(
                &copy_spell.copier,
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(copier_tag))
                    if copier_tag == tag
            )
        {
            return finish_copy_spell_text("Its controller copies it".to_string(), copy_spell);
        }
        if matches!(copy_spell.count, Value::Fixed(1)) {
            if matches!(copy_spell.target, ChooseSpec::Iterated) {
                return finish_copy_spell_text("Copy that spell".to_string(), copy_spell);
            }
            // "Then copy it." (Wyll's Reversal): an authored pronoun names
            // the earlier-declared stack object as "it".
            if matches!(copy_spell.target, ChooseSpec::Tagged(_))
                && copy_spell.target_reference_pronoun
            {
                return finish_copy_spell_text("Copy it".to_string(), copy_spell);
            }
            if let ChooseSpec::Tagged(tag) = &copy_spell.target
                && matches!(
                    tag.as_str(),
                    "triggering" | "triggering_source" | "__it__"
                )
            {
                let reference = match (
                    copy_spell.target_reference_pronoun,
                    tag.as_str(),
                    copy_spell.target_reference_kind,
                ) {
                    (true, _, _) => "it",
                    (false, "__it__", _) => "it",
                    (false, _, Some(StackObjectKind::Spell)) => "that spell",
                    (
                        false,
                        _,
                        Some(
                            StackObjectKind::Ability
                                | StackObjectKind::ActivatedAbility
                                | StackObjectKind::TriggeredAbility,
                        ),
                    ) => "that ability",
                    (false, _, Some(StackObjectKind::SpellOrAbility)) => {
                        "that spell or ability"
                    }
                    (false, "triggering_source", None) => "that ability",
                    (false, _, None) => "that spell or ability",
                };
                return finish_copy_spell_text(format!("Copy {reference}"), copy_spell);
            }
            return finish_copy_spell_text(format!("Copy {target_text}"), copy_spell);
        }
        if matches!(
            copy_spell.count_surface,
            Some(
                ironsmith_core::effect::CopyCountSurface::OncePlusAdditionalPerOpponentWhoCopiedThisWay
            )
        ) {
            return format!(
                "Copy {target_text} once plus an additional time for each opponent who copied the spell this way"
            );
        }
        if matches!(copy_spell.count.unhinted(), Value::Fixed(2))
            && copy_spell.removed_supertypes.is_empty()
        {
            return finish_copy_spell_text(format!("Copy {target_text} twice"), copy_spell);
        }
        let count = describe_value(&copy_spell.count);
        return finish_copy_spell_text(format!(
            "Copy {target_text} {count} {}",
            if count == "1" { "time" } else { "times" }
        ), copy_spell);
    }
    if let Some(choose_new) = effect.downcast_ref::<crate::effects::ChooseNewTargetsEffect>() {
        let chooser_text = choose_new
            .chooser
            .as_ref()
            .map(describe_player_filter)
            .unwrap_or_else(|| "you".to_string());
        let target_text = if choose_new.single_target_surface {
            "a new target"
        } else {
            "new targets"
        };
        return format!(
            "{} {} {target_text} for the copy",
            chooser_text,
            if choose_new.may {
                "may choose"
            } else {
                "chooses"
            },
        );
    }
    if let Some(scale_x) = effect.downcast_ref::<crate::effects::ScaleXValueEffect>() {
        if let Some(value) = scale_x.set_to {
            return format!("have the value of X become {value}");
        }
        if scale_x.multiplier == 2 {
            return "Double the value of X".to_string();
        }
        return format!("Multiply the value of X by {}", scale_x.multiplier);
    }
    if let Some(retarget) = effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>() {
        let target_text = if retarget.copy_reference_plural {
            "the copies".to_string()
        } else {
            match retarget.target.base() {
            // The triggering stack object reads as "that spell" in a
            // retargeting clause ("You may choose new targets for that
            // spell." — Speedball).
                ChooseSpec::Tagged(tag) if tag.as_str() == "triggering" => {
                    "that spell".to_string()
                }
                _ => describe_choose_spec(&retarget.target),
            }
        };
        let mut base = match &retarget.mode {
            crate::effects::RetargetMode::All => {
                if retarget.random_targets
                    && matches!(retarget.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
                {
                    "Reselect its target at random".to_string()
                } else if retarget.random_targets {
                    format!("Reselect the targets of {target_text} at random")
                } else if retarget.require_change {
                    format!("Change the target of {target_text}")
                } else if retarget.new_target_restriction.is_none()
                    && !retarget.copy_reference_plural
                    && matches!(
                        &retarget.target,
                        ChooseSpec::Target(inner)
                            if matches!(inner.as_ref(), ChooseSpec::Object(filter)
                                if filter.subtypes.len() == 1 && {
                                    let mut bare_spell = filter.clone();
                                    bare_spell.subtypes.clear();
                                    bare_spell.has_mana_cost = false;
                                    bare_spell == ObjectFilter::spell()
                                })
                    )
                {
                    format!("Change any targets of {target_text}")
                } else if retarget.singular_new_target_surface {
                    format!("Choose a new target for {target_text}")
                } else {
                    format!("Choose new targets for {target_text}")
                }
            }
            crate::effects::RetargetMode::OneToFixed(spec) => {
                let fixed_text = describe_choose_spec(spec);
                format!("Change a target of {target_text} to {fixed_text}")
            }
            crate::effects::RetargetMode::One => format!("Change a target of {target_text}"),
            // "The copy targets that creature": every target becomes it.
            crate::effects::RetargetMode::AllToFixed(spec) => {
                let fixed_text = describe_choose_spec(spec);
                format!("{} targets {fixed_text}", capitalize_first(&target_text))
            }
        };

        if let Some(restriction) = &retarget.new_target_restriction {
            let restriction_text = match restriction {
                crate::effects::NewTargetRestriction::Player(filter) => {
                    let text = describe_player_filter(filter);
                    if text == "you" {
                        text
                    } else {
                        ensure_indefinite_article(&text)
                    }
                }
                crate::effects::NewTargetRestriction::Object(filter) => {
                    ensure_indefinite_article(&filter.description())
                }
                crate::effects::NewTargetRestriction::PlayerOrObject { player, object } => {
                    format!(
                        "{} or {}",
                        describe_player_filter(player),
                        ensure_indefinite_article(&object.description())
                    )
                }
            };
            base.push_str(". The new target must be ");
            base.push_str(&restriction_text);
        }
        return base;
    }
    if let Some(double_mana) = effect.downcast_ref::<crate::effects::DoubleManaPoolEffect>() {
        let subject = match &double_mana.player {
            PlayerFilter::You => "you have".to_string(),
            PlayerFilter::Target(base) if matches!(base.as_ref(), PlayerFilter::Any) => {
                "target player has".to_string()
            }
            PlayerFilter::Target(base) if matches!(base.as_ref(), PlayerFilter::Opponent) => {
                "target opponent has".to_string()
            }
            other => format!("{} has", describe_player_filter(other)),
        };
        return format!("Double the amount of each type of unspent mana {subject}");
    }
    if let Some(activate) =
        effect.downcast_ref::<crate::effects::ActivateManaAbilityOfEachLandEffect>()
    {
        return match &activate.player {
            PlayerFilter::You => "you activate a mana ability of each land you control".to_string(),
            other => format!(
                "{} activates a mana ability of each land they control",
                describe_player_filter(other)
            ),
        };
    }
    if let Some(empty_mana) = effect.downcast_ref::<crate::effects::EmptyManaPoolEffect>() {
        let subject = match &empty_mana.player {
            PlayerFilter::You => "you lose".to_string(),
            PlayerFilter::Target(base) if matches!(base.as_ref(), PlayerFilter::Any) => {
                "target player loses".to_string()
            }
            PlayerFilter::Target(base) if matches!(base.as_ref(), PlayerFilter::Opponent) => {
                "target opponent loses".to_string()
            }
            other => format!("{} loses", describe_player_filter(other)),
        };
        return format!("{subject} all unspent mana");
    }
    if let Some(stakes) = effect.downcast_ref::<crate::effects::CoinFlipLifeStakesEffect>() {
        let n = stakes.initial_stakes;
        let opponent = describe_choose_spec(&stakes.opponent);
        return format!(
            "Flip a coin. If you win the flip, you gain {n} life and {opponent} loses {n} life, and you decide whether to flip again. If you lose the flip, you lose {n} life and that opponent gains {n} life, and that player decides whether to flip again. Double the life stakes with each flip"
        );
    }
    if let Some(set_life) = effect.downcast_ref::<crate::effects::SetLifeTotalEffect>() {
        if let Value::Scaled(base, 2) = &set_life.amount
            && let Value::LifeTotal(player) = base.as_ref()
            && player == &set_life.player
        {
            return format!(
                "Double {} life total",
                describe_possessive_player_filter(&set_life.player)
            );
        }
        if let Value::Count(filter) = &set_life.amount
            && matches!(set_life.player, PlayerFilter::You)
        {
            return format!(
                "Count the number of {}. Your life total becomes that number",
                describe_count_filter_value_subject(filter)
            );
        }
        // Oracle sets a life total to a player's starting total with "becomes
        // equal to" (Exquisite Archangel, Long Rest).
        let amount = describe_value(&set_life.amount);
        let equal_to = if matches!(set_life.amount.unhinted(), Value::StartingLifeTotal(_)) {
            "equal to "
        } else {
            ""
        };
        return format!(
            "{} life total becomes {equal_to}{amount}",
            describe_possessive_player_filter(&set_life.player),
        );
    }
    if effect
        .downcast_ref::<crate::effects::NoteLifeTotalEffect>()
        .is_some()
    {
        return "Note your life total".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::RedistributeLifeTotalsEffect>()
        .is_some()
    {
        return "Redistribute any number of players' life totals".to_string();
    }
    if let Some(pay_mana) = effect.downcast_ref::<crate::effects::PayManaEffect>() {
        let player = describe_choose_spec(&pay_mana.player);
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "pay", "pays"),
            describe_pay_mana_cost(pay_mana)
        );
    }
    if let Some(add_any) = effect.downcast_ref::<crate::effects::AddManaOfAnyColorEffect>() {
        if add_any.available_colors_chosen_at_deck_construction {
            return format!(
                "{} {} mana of either of the circled colors{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_amount_for_add_effect(&add_any.amount),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if let Some(card_name) = add_any.available_colors_chosen_while_drafting_named.as_ref() {
            return format!(
                "{} {} mana of any color chosen as you drafted cards named {card_name}{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_amount_for_add_effect(&add_any.amount),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        // "Add three mana in any combination of its colors" (Omnath, Locus
        // of All): the colors are read from the referenced object.
        if let Some(filter) = add_any.available_colors_among.as_ref() {
            let mut untagged = filter.clone();
            untagged.tagged_constraints.clear();
            untagged.zone = None;
            let colors = if untagged == ObjectFilter::default()
                && !filter.tagged_constraints.is_empty()
            {
                "its colors".to_string()
            } else {
                format!("colors among {}", filter.description())
            };
            return format!(
                "{} {} mana in any combination of {colors}{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_amount_for_add_effect(&add_any.amount),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if !add_any.distinct_colors
            && add_any
                .available_colors
                .as_ref()
                .is_none_or(|colors| crate::color::Color::ALL.iter().all(|c| colors.contains(c)))
            && let Some(multiplier) = counters_removed_this_way_multiplier(&add_any.amount)
            && multiplier > 0
        {
            let amount = small_number_word(multiplier as u32)
                .unwrap_or_else(|| multiplier.to_string());
            return format!(
                "{} {amount} mana of any color for each counter removed this way{}", imperative_lead(add_any, "add", "adds"),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if !add_any.distinct_colors
            && let Some(colors) = add_any.available_colors.as_ref()
            && !colors.is_empty()
            && !crate::color::Color::ALL
                .iter()
                .all(|color| colors.contains(color))
            && !add_any.amount.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && let Value::PriorEffectMetric { query, .. }
                | Value::PendingPriorEffectMetric(query) = add_any.amount.unhinted()
            && query.metric == crate::effect::EffectMetric::Count
            && query.action.is_some()
        {
            let options = colors
                .iter()
                .copied()
                .map(crate::mana::ManaSymbol::from_color)
                .collect::<Vec<_>>();
            return format!(
                "{} {} for each {}{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_alternatives(&options),
                describe_prior_effect_metric_basis(query, false),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if !add_any.distinct_colors
            && let Some(colors) = add_any.available_colors.as_ref()
            && !colors.is_empty()
            && !crate::color::Color::ALL
                .iter()
                .all(|color| colors.contains(color))
            && let Some(for_each) = describe_turn_history_for_each_basis(&add_any.amount)
        {
            let options = colors
                .iter()
                .copied()
                .map(crate::mana::ManaSymbol::from_color)
                .collect::<Vec<_>>();
            return format!(
                "{} {} for each {for_each}{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_alternatives(&options),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if add_any.amount.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && !add_any.distinct_colors
            && add_any
                .available_colors
                .as_ref()
                .is_none_or(|colors| crate::color::Color::ALL.iter().all(|c| colors.contains(c)))
            && let Some(where_x) = describe_where_x_basis(&add_any.amount)
        {
            return format!(
                "{} X mana in any combination of colors{}, where X is {where_x}", imperative_lead(add_any, "add", "adds"),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if add_any.amount.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && !add_any.distinct_colors
            && let Some(colors) = &add_any.available_colors
            && let Some(where_x) = describe_where_x_basis(&add_any.amount)
        {
            let options = colors
                .iter()
                .copied()
                .map(crate::mana::ManaSymbol::from_color)
                .map(describe_mana_symbol)
                .collect::<Vec<_>>()
                .join(" and/or ");
            return format!(
                "{} X mana in any combination of {options}{}, where X is {where_x}", imperative_lead(add_any, "add", "adds"),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if !add_any.distinct_colors
            && add_any
                .available_colors
                .as_ref()
                .is_none_or(|colors| crate::color::Color::ALL.iter().all(|c| colors.contains(c)))
            && let Some(subject_form) =
                describe_other_player_adds_any_color(&add_any.player, &add_any.amount, false)
        {
            return subject_form;
        }
        if add_any.distinct_colors {
            return format!(
                "{} {} mana of different colors{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_amount_for_add_effect(&add_any.amount),
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        if let Some(colors) = &add_any.available_colors {
            let has_all_colors = crate::color::Color::ALL
                .iter()
                .all(|color| colors.contains(color));
            if has_all_colors && matches!(add_any.amount, Value::Fixed(1)) {
                return format!(
                    "{} one mana of any color{}", imperative_lead(add_any, "add", "adds"),
                    clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
                );
            }
            if matches!(add_any.amount, Value::Fixed(1)) {
                let options = colors
                    .iter()
                    .copied()
                    .map(crate::mana::ManaSymbol::from_color)
                    .collect::<Vec<_>>();
                return format!(
                    "{} {}{}", imperative_lead(add_any, "add", "adds"),
                    describe_mana_alternatives(&options),
                    clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
                );
            }
            if has_all_colors {
                return format!(
                    "{} {} mana in any combination of colors{}", imperative_lead(add_any, "add", "adds"),
                    describe_mana_amount_for_add_effect(&add_any.amount),
                    clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
                );
            }
            // Filter lands: "Add {U}{U}, {U}{R}, or {R}{R}" lists every
            // two-mana combination of two colors.
            if matches!(add_any.amount, Value::Fixed(2))
                && let [first, second] = colors.as_slice()
                && matches!(add_any.player, PlayerFilter::You)
            {
                let first = describe_mana_symbol(crate::mana::ManaSymbol::from_color(*first));
                let second = describe_mana_symbol(crate::mana::ManaSymbol::from_color(*second));
                return format!("{} {first}{first}, {first}{second}, or {second}{second}", imperative_lead(add_any, "add", "adds"));
            }
            let options = colors
                .iter()
                .copied()
                .map(crate::mana::ManaSymbol::from_color)
                .map(describe_mana_symbol)
                .collect::<Vec<_>>()
                .join(" and/or ");
            return format!(
                "{} {} mana in any combination of {}{}", imperative_lead(add_any, "add", "adds"),
                describe_mana_amount_for_add_effect(&add_any.amount),
                options,
                clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
            );
        }
        return format!(
            "{} {} mana of any color{}", imperative_lead(add_any, "add", "adds"),
            describe_mana_amount_for_add_effect(&add_any.amount),
            clause_tail(add_any, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_any.player))
        );
    }
    if let Some(add_one) = effect.downcast_ref::<crate::effects::AddManaOfAnyOneColorEffect>() {
        if let Value::Count(filter) = &add_one.amount {
            let mut count_subject = pluralize_noun_phrase(&filter.description());
            if filter.zone == Some(Zone::Battlefield) {
                count_subject.push_str(" on the battlefield");
            }
            return format!(
                "{} X mana of any one color{}, where X is the number of {}", imperative_lead(add_one, "add", "adds"),
                clause_tail(add_one, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_one.player)),
                count_subject
            );
        }
        // "add that much mana of any one color" (Photon, Mighty Marvel): the
        // triggering event's amount is the antecedent "that much".
        if matches!(
            add_one.amount.unhinted(),
            Value::EventValue(crate::effect::EventValueSpec::Amount)
        ) {
            return format!(
                "{} that much mana of any one color{}", imperative_lead(add_one, "add", "adds"),
                clause_tail(add_one, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_one.player))
            );
        }
        if !matches!(&add_one.amount, Value::Fixed(_) | Value::X) {
            return format!(
                "{} X mana of any one color{}, where X is {}", imperative_lead(add_one, "add", "adds"),
                clause_tail(add_one, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_one.player)),
                describe_value(&add_one.amount)
            );
        }
        if let Some(subject_form) =
            describe_other_player_adds_any_color(&add_one.player, &add_one.amount, true)
        {
            return subject_form;
        }
        return format!(
            "{} {} mana of any one color{}", imperative_lead(add_one, "add", "adds"),
            describe_mana_amount_for_add_effect(&add_one.amount),
            clause_tail(add_one, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_one.player))
        );
    }
    if let Some(add_chosen) =
        effect.downcast_ref::<crate::effects::mana::AddManaOfChosenColorEffect>()
    {
        let destination = clause_tail(add_chosen, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_chosen.player));
        let amount = describe_mana_amount_for_add_effect(&add_chosen.amount);
        if let Some(fixed) = add_chosen.fixed_option {
            let fixed_symbol = describe_mana_symbol(crate::mana::ManaSymbol::from_color(fixed));
            if matches!(add_chosen.amount, Value::Fixed(1)) {
                return format!(
                    "{} {} or one mana of the chosen color{}", imperative_lead(add_chosen, "add", "adds"),
                    fixed_symbol, destination
                );
            }
            return format!(
                "{} {} or {} mana of the chosen color{}", imperative_lead(add_chosen, "add", "adds"),
                fixed_symbol, amount, destination
            );
        }
        if matches!(add_chosen.amount, Value::Fixed(1)) {
            return format!("{} one mana of the chosen color{}", imperative_lead(add_chosen, "add", "adds"), destination);
        }
        if let Value::DistinctPowers(filter) = &add_chosen.amount {
            return format!(
                "{} one mana of the chosen color for each different power among {}{}", imperative_lead(add_chosen, "add", "adds"),
                pluralize_noun_phrase(&describe_for_each_count_filter(filter)),
                destination
            );
        }
        // "Target player adds three mana of the chosen color for each
        // artifact sacrificed this way." (Radiant Lotus)
        if let Value::Scaled(per_object, multiplier) = &add_chosen.amount
            && *multiplier > 0
            && let Value::Count(filter) = per_object.unhinted()
            && let [card_type] = filter.card_types.as_slice()
            && filter
                .tagged_constraints
                .iter()
                .any(|constraint| constraint.tag.kind().has_role(crate::tag::TagRole::SacrificeCost))
        {
            let per = number_word(*multiplier).unwrap_or_else(|| multiplier.to_string());
            let subject_verb = match &add_chosen.player {
                PlayerFilter::You => "Add".to_string(),
                other => format!("{} adds", capitalize_first(&describe_player_filter(other))),
            };
            return format!(
                "{subject_verb} {per} mana of the chosen color for each {} sacrificed this way",
                card_type.name()
            );
        }
        if !matches!(&add_chosen.amount, Value::Fixed(_) | Value::X) {
            return format!(
                "{} an amount of mana of the chosen color equal to {}{}", imperative_lead(add_chosen, "add", "adds"),
                describe_value(&add_chosen.amount),
                destination
            );
        }
        return format!("{} {} mana of the chosen color{}", imperative_lead(add_chosen, "add", "adds"), amount, destination);
    }
    if let Some(add_land_produced) =
        effect.downcast_ref::<crate::effects::AddManaOfLandProducedTypesEffect>()
    {
        let any_word = if add_land_produced.allow_colorless {
            "type"
        } else {
            "color"
        };
        let one_word = if add_land_produced.same_type {
            " one"
        } else {
            ""
        };
        if add_land_produced.mana_type_source
            == crate::effects::ManaTypeSource::TriggeringEventProduced
        {
            let subject = capitalize_first(&describe_player_filter(&add_land_produced.player));
            let verb = if matches!(add_land_produced.player, PlayerFilter::You) {
                "add"
            } else {
                "adds"
            };
            let lead = split_clause_verb(
                add_land_produced,
                || (ClauseActor::Player(add_land_produced.player.clone()), subject.clone()),
                "add",
                "adds",
            )
            .unwrap_or_else(|| format!("{subject} {verb}"));
            let producer_description = add_land_produced.land_filter.description();
            let producer = strip_leading_article(&producer_description);
            // A counted amount reads distributively: "one mana ... for each
            // other land you control with the same name as it".
            if let Value::Count(filter) = add_land_produced.amount.unhinted() {
                return format!(
                    "{lead} one mana of any{one_word} {any_word} that {producer} produced for each {}",
                    describe_for_each_filter(filter),
                );
            }
            return format!(
                "{lead} {} mana of any{} {any_word} that {producer} produced",
                describe_mana_amount_for_add_effect(&add_land_produced.amount),
                one_word,
            );
        }
        // "Sacrifice a land: Add one mana of any type the sacrificed land
        // could produce." (Squandered Resources): the cost-sacrificed land.
        let land_filter = &add_land_produced.land_filter;
        let producer = if land_filter.card_types.as_slice() == [CardType::Land]
            && let [constraint] = land_filter.tagged_constraints.as_slice()
            && constraint.tag.kind().has_role(crate::tag::TagRole::SacrificeCost)
        {
            "the sacrificed land".to_string()
        } else {
            format!("that {}", land_filter.description())
        };
        return format!(
            "{} {} mana of any{} {}{} {} could produce", imperative_lead(add_land_produced, "add", "adds"),
            describe_mana_amount_for_add_effect(&add_land_produced.amount),
            one_word,
            any_word,
            clause_tail(add_land_produced, ClauseTail::Destination, describe_add_mana_destination_suffix(&add_land_produced.player)),
            producer
        );
    }
    if let Some(add_colors_among) =
        effect.downcast_ref::<crate::effects::AddManaOfColorsAmongEffect>()
    {
        return format!(
            "For each color among {}, add one mana of that color{}",
            pluralize_noun_phrase(&describe_for_each_filter(&add_colors_among.filter)),
            describe_add_mana_destination_suffix(&add_colors_among.player)
        );
    }
    if let Some(add_lost) = effect.downcast_ref::<crate::effects::AddManaLostThisWayEffect>() {
        return format!(
            "Add the mana lost this way{}",
            describe_add_mana_destination_suffix(&add_lost.player)
        );
    }
    if let Some(add_equal_to_cost) =
        effect.downcast_ref::<crate::effects::AddManaEqualToManaCostEffect>()
    {
        let mut object = add_equal_to_cost.filter.clone();
        if object.zone == Some(Zone::Battlefield) {
            object.zone = None;
        }
        // "{T}, Mill a card: For each colored mana symbol in the milled
        // card's mana cost, ..." (Charmed Pendant): the cost-milled card.
        let description = if object == ObjectFilter::tagged(ironsmith_core::tag::COST_MILLED_TAG) {
            "the milled card".to_string()
        } else {
            object.description()
        };
        let possessive = if description.ends_with('s') {
            format!("{description}'")
        } else {
            format!("{description}'s")
        };
        if add_equal_to_cost.colored_symbols_only {
            return format!(
                "For each colored mana symbol in {possessive} mana cost, add one mana of that color{}",
                describe_add_mana_destination_suffix(&add_equal_to_cost.player)
            );
        }
        return format!(
            "Add mana equal to {possessive} mana cost{}",
            describe_add_mana_destination_suffix(&add_equal_to_cost.player)
        );
    }
    if let Some(add_any_color_among) =
        effect.downcast_ref::<crate::effects::AddOneManaOfAnyColorAmongEffect>()
    {
        if add_any_color_among.choose_color_of_object_surface {
            return format!(
                "Choose a color of {}. Add one mana of that color{}",
                add_any_color_among.filter.description(),
                describe_add_mana_destination_suffix(&add_any_color_among.player)
            );
        }
        if add_any_color_among.filter.is_source_only() {
            let source = add_any_color_among.filter.source_surface.as_ref()
                .map(crate::target::SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this permanent".to_string());
            return format!(
                "Add one mana of any of {source}'s colors{}",
                describe_add_mana_destination_suffix(&add_any_color_among.player)
            );
        }
        return format!(
            "Add one mana of any color among {}{}",
            pluralize_noun_phrase(&describe_for_each_filter(&add_any_color_among.filter)),
            describe_add_mana_destination_suffix(&add_any_color_among.player)
        );
    }
    if let Some(add_commander) =
        effect.downcast_ref::<crate::effects::AddManaFromCommanderColorIdentityEffect>()
    {
        let destination = describe_add_mana_destination_suffix(&add_commander.player);
        if matches!(add_commander.amount, Value::Fixed(1)) {
            return format!(
                "Add one mana of any color in your commander's color identity{}",
                destination
            );
        }
        return format!(
            "Add {} mana of any color in your commander's color identity{}",
            describe_mana_amount_for_add_effect(&add_commander.amount),
            destination
        );
    }
    if effect
        .downcast_ref::<crate::effects::mana::AddManaOfImprintedColorsEffect>()
        .is_some()
    {
        return "Add one mana of any of the exiled card's colors".to_string();
    }
    if let Some(prevent_damage) = effect.downcast_ref::<crate::effects::PreventDamageEffect>() {
        if prevent_damage.follow_up_effects.is_empty()
            && let Value::Add(left, right) = prevent_damage.amount.unhinted()
            && let Some((base, bonus)) = [(left.unhinted(), right.unhinted()), (right.unhinted(), left.unhinted())]
                .into_iter().find_map(|(base, bonus)| match (base, bonus) {
                    (Value::Fixed(base), Value::Scaled(flag, bonus))
                        if matches!(flag.unhinted(), Value::WasKicked) => Some((*base, *bonus)),
                    _ => None,
                })
            && let Some(kicked) = base.checked_add(bonus)
            && base >= 0 && kicked >= 0 && bonus != 0
        {
            let mut ordinary = prevent_damage.clone();
            ordinary.amount = Value::Fixed(base);
            if prevent_damage.divided {
                // "If this spell was kicked, prevent the next 6 damage this
                // way instead." (Pollen Remedy): the divided shield restates
                // only its amount.
                return format!(
                    "{}. If this spell was kicked, prevent the next {kicked} damage this way instead",
                    describe_effect(&Effect::new(ordinary))
                );
            }
            let mut alternate = prevent_damage.clone();
            alternate.amount = Value::Fixed(kicked);
            return format!("{}. If this spell was kicked, {} instead",
                describe_effect(&Effect::new(ordinary)),
                lowercase_first(&describe_effect(&Effect::new(alternate))));
        }
        // "... by Torrent of Lava": a tagged source names one existing object.
        let source_filter_stripped;
        let mut filter = &prevent_damage.damage_filter;
        let mut named_source_text = None;
        if let Some(from_source) = filter.from_source.as_ref()
            && let [reference] = from_source.tagged_constraints.as_slice()
            && {
                let mut rest = from_source.clone();
                rest.tagged_constraints.clear();
                rest == crate::target::ObjectFilter::default()
            }
        {
            named_source_text = Some(format!(
                " by {}",
                describe_choose_spec(&ChooseSpec::Tagged(reference.tag.clone()))
            ));
            source_filter_stripped = {
                let mut stripped = filter.clone();
                stripped.from_source = None;
                stripped
            };
            filter = &source_filter_stripped;
        }
        let is_default_filter = !filter.combat_only
            && !filter.noncombat_only
            && filter.from_source.is_none()
            && filter.from_specific_source.is_none()
            && filter
                .from_colors
                .as_ref()
                .is_none_or(|colors| colors.is_empty())
            && filter
                .from_card_types
                .as_ref()
                .is_none_or(|types| types.is_empty());
        let damage_text = if is_default_filter {
            "damage".to_string()
        } else {
            describe_damage_filter(filter)
        };
        let timing = if matches!(prevent_damage.duration, Until::EndOfTurn) {
            "this turn".to_string()
        } else {
            describe_until(&prevent_damage.duration)
        };
        if let Some(named_source_text) = named_source_text {
            if prevent_damage.protect_all {
                return format!("Prevent the next {} {} that would be dealt{} {}",
                    describe_value(&prevent_damage.amount), damage_text, named_source_text, timing);
            }
            return format!(
                "Prevent the next {} {} that would be dealt to {}{} {}",
                describe_value(&prevent_damage.amount),
                damage_text,
                describe_choose_spec(&prevent_damage.target),
                named_source_text,
                timing
            );
        }
        if prevent_damage.protect_all {
            if prevent_damage.damage_filter.from_source.as_ref() == Some(&ObjectFilter::source()) {
                let damage = if prevent_damage.damage_filter.combat_only { "combat damage" } else { "damage" };
                return format!("Prevent the next {} {} that would be dealt by {} {}",
                    describe_value(&prevent_damage.amount), damage,
                    describe_choose_spec(&ChooseSpec::Source), timing);
            }
            return format!("Prevent the next {} {} that would be dealt {}",
                describe_value(&prevent_damage.amount), damage_text, timing);
        }
        let source_text = if prevent_damage.source_of_your_choice {
            " by a source of your choice"
        } else {
            ""
        };
        let (amount_text, where_x_suffix) = if value_prefers_where_x(&prevent_damage.amount) {
            (
                "X".to_string(),
                describe_where_x_basis(&prevent_damage.amount)
                    .map(|basis| format!(", where X is {basis}"))
                    .unwrap_or_default(),
            )
        } else {
            (describe_value(&prevent_damage.amount), String::new())
        };
        if let Some(put) = prevention_put_counters_follow_up(&prevent_damage.follow_up_effects) {
            let protected = if prevent_damage.protect_you_and_permanents_you_control {
                "you and/or permanents you control".to_string()
            } else {
                describe_choose_spec(&prevent_damage.target)
            };
            return format!(
                "Prevent the next {} {} that would be dealt to {} {}{}{}. For each 1 damage prevented this way, put a {} counter on {}",
                amount_text,
                damage_text,
                protected,
                timing,
                source_text,
                where_x_suffix,
                describe_counter_type(put.counter_type),
                describe_prevention_follow_up_target(&prevent_damage.target)
            );
        }
        let protected = if prevent_damage.protect_you_and_permanents_you_control {
            "you and/or permanents you control".to_string()
        } else {
            describe_choose_spec(&prevent_damage.target)
        };
        if let Some(damage) = prevention_damage_any_target_follow_up(&prevent_damage.follow_up_effects) {
            let recipient = match damage.target {
                ChooseSpec::PlayerOrPlaneswalker(_) => "target player or planeswalker",
                _ => "any target",
            };
            return format!(
                "Prevent the next {} {} that would be dealt to {} {}{}{}. If damage is prevented this way, {} deals that much damage to {recipient}",
                amount_text,
                damage_text,
                protected,
                timing,
                source_text,
                where_x_suffix,
                crate::compiled_text::render_effects::self_deals_subject("this spell")
            );
        }
        let mut rendered = format!(
            "Prevent the next {} {} that would be dealt to {} {}{}{}",
            amount_text,
            damage_text,
            protected,
            timing,
            source_text,
            where_x_suffix
        );
        if prevent_damage.divided {
            rendered.push_str(", divided as you choose");
        }
        if prevention_gain_life_follow_up(&prevent_damage.follow_up_effects).is_some() {
            rendered.push_str(". You gain life equal to the damage prevented this way");
        }
        return rendered;
    }
    if let Some(prevent_all_target) =
        effect.downcast_ref::<crate::effects::PreventAllDamageToTargetEffect>()
    {
        let filter = &prevent_all_target.damage_filter;
        let is_default_filter = !filter.combat_only
            && !filter.noncombat_only
            && filter.from_source.is_none()
            && filter.from_specific_source.is_none()
            && filter
                .from_colors
                .as_ref()
                .is_none_or(|colors| colors.is_empty())
            && filter
                .from_card_types
                .as_ref()
                .is_none_or(|types| types.is_empty());
        let described_damage = if is_default_filter {
            "damage".to_string()
        } else {
            describe_damage_filter(filter).trim_start_matches("all ").to_string()
        };
        let (damage_text, mut source_tail) = match described_damage.split_once(" from ") {
            Some((damage, sources)) => (damage.to_string(), format!(" by {sources}")),
            None => (described_damage, String::new()),
        };
        if prevent_all_target.source_color_of_your_choice {
            if source_tail.is_empty() { source_tail.push_str(" by sources"); }
            source_tail.push_str(" of the color of your choice");
        }
        if prevent_all_target.source_of_your_choice && source_tail.is_empty() {
            source_tail.push_str(" by a source of your choice");
        }
        let timing = if matches!(prevent_all_target.duration, Until::EndOfTurn) {
            "this turn".to_string()
        } else {
            describe_until(&prevent_all_target.duration)
        };
        if filter.cause_targets_protected {
            let recipient = describe_choose_spec(&prevent_all_target.target);
            return format!(
                "If a spell or ability that targets {recipient} would cause a source to deal damage to {recipient} {timing}, prevent that damage"
            );
        }
        if source_tail.is_empty()
            && let Some(put) = prevention_put_counters_follow_up(&prevent_all_target.follow_up_effects)
        {
            if matches!(prevent_all_target.target.base(), ChooseSpec::Tagged(_)) {
                return format!(
                    "If {} would be dealt to {} {}, prevent that damage and put that many {} counters on {}",
                    damage_text,
                    describe_choose_spec(&prevent_all_target.target),
                    timing,
                    describe_counter_type(put.counter_type),
                    describe_prevention_follow_up_target(&prevent_all_target.target)
                );
            }
            return format!(
                "Prevent all {} that would be dealt to {} {}. For each 1 damage prevented this way, put a {} counter on {}",
                damage_text,
                describe_choose_spec(&prevent_all_target.target),
                timing,
                describe_counter_type(put.counter_type),
                describe_prevention_follow_up_target(&prevent_all_target.target)
            );
        }
        let mut rendered = format!(
            "Prevent all {} that would be dealt to {} {}{}",
            damage_text,
            describe_choose_spec(&prevent_all_target.target),
            timing,
            source_tail
        );
        if !prevent_all_target.follow_up_effects.is_empty() {
            rendered.push_str(&format!(
                ". For each 1 damage prevented this way, {}",
                lowercase_first(&describe_effect_list(&prevent_all_target.follow_up_effects))
            ));
        }
        return rendered;
    }
    if let Some(replace_next) =
        effect.downcast_ref::<crate::effects::ReplaceNextDamageToTargetEffect>()
    {
        let ChooseSpec::Object(target_filter) = replace_next.target.base() else {
            return "Unsupported effect".to_string();
        };
        let [tag_effect, replacement_effect] = replace_next.replacement_effects.as_slice() else {
            return "Unsupported effect".to_string();
        };
        let tag_damage_target = tag_effect
            .downcast_ref::<crate::effects::TagTriggeringDamageTargetEffect>();
        let destroy = unwrap_basic_tag_wrappers(replacement_effect)
            .downcast_ref::<crate::effects::DestroyEffect>();
        if let (Some(tag_damage_target), Some(destroy)) = (tag_damage_target, destroy)
            && matches!(destroy.spec.base(), ChooseSpec::Tagged(tag) if tag == &tag_damage_target.tag)
        {
            let target_text = describe_choose_spec(&replace_next.target);
            let reference = if target_filter.card_types.as_slice() == [CardType::Creature] {
                "that creature"
            } else {
                "that permanent"
            };
            return format!(
                "The next time damage would be dealt to {target_text} this turn, destroy {reference} instead"
            );
        }
        return "Unsupported effect".to_string();
    }
    if let Some(prevent_next_time) =
        effect.downcast_ref::<crate::effects::PreventNextTimeDamageEffect>()
    {
        let source_text = match &prevent_next_time.source {
            crate::effects::PreventNextTimeDamageSource::Choice => {
                "a source of your choice".to_string()
            }
            crate::effects::PreventNextTimeDamageSource::ChoiceMatching(filter) => {
                describe_prevention_damage_source(filter, true)
            }
            crate::effects::PreventNextTimeDamageSource::Target(spec) => {
                prevent_next_time_target_source_text(spec)
            }
            crate::effects::PreventNextTimeDamageSource::Filter(filter)
                if prevent_next_time_tagged_source_text(filter).is_some() =>
            {
                prevent_next_time_tagged_source_text(filter).unwrap()
            }
            crate::effects::PreventNextTimeDamageSource::Filter(filter) => {
                describe_prevention_damage_source(filter, false)
            }
        };
        let target_text = match &prevent_next_time.target {
            crate::effects::PreventNextTimeDamageTarget::AnyTarget => "any target".to_string(),
            crate::effects::PreventNextTimeDamageTarget::Omitted => String::new(),
            crate::effects::PreventNextTimeDamageTarget::You => "you".to_string(),
            crate::effects::PreventNextTimeDamageTarget::AnyPlayer => {
                "one or more players".to_string()
            }
            crate::effects::PreventNextTimeDamageTarget::YouAndPermanents(filter) => {
                format!(
                    "you and/or {}",
                    pluralize_noun_phrase(&describe_for_each_filter(filter))
                )
            }
            crate::effects::PreventNextTimeDamageTarget::Target(spec) => describe_choose_spec(spec),
        };
        let omits_any_target =
            matches!(
                prevent_next_time.target,
                crate::effects::PreventNextTimeDamageTarget::Omitted
            );
        let target_clause = if omits_any_target {
            String::new()
        } else {
            format!(" to {target_text}")
        };
        let damage_noun = if prevent_next_time.combat_only {
            "combat damage"
        } else {
            "damage"
        };
        let duration = if prevent_next_time.this_combat { "this combat" } else { "this turn" };
        let prevented_part = match &prevent_next_time.portion {
            ironsmith_core::NextTimeDamagePreventionPortion::All => "that damage".to_string(),
            ironsmith_core::NextTimeDamagePreventionPortion::HalfRoundedDown => {
                "half that damage, rounded down".to_string()
            }
            ironsmith_core::NextTimeDamagePreventionPortion::Exactly(amount) => {
                format!("{} of that damage", describe_value(amount))
            }
            ironsmith_core::NextTimeDamagePreventionPortion::AllBut(remaining) => {
                format!("all but {remaining} of that damage")
            }
            ironsmith_core::NextTimeDamagePreventionPortion::ReflectOnly => {
                return format!(
                    "The next time {source_text} would deal {damage_noun}{target_clause} {duration}, instead that source deals that much damage{target_clause} and {} deals that much damage to that source's controller",
                    crate::compiled_text::render_effects::self_deals_subject("this spell")
                );
            }
        };
        let mut rendered = format!(
            "The next time {source_text} would deal {damage_noun}{target_clause} {duration}, prevent {prevented_part}"
        );
        if prevent_next_time.reflect_damage_to_source_controller {
            let prevented_damage = match &prevent_next_time.reflect_source_filter {
                Some(filter) => format!("damage from {}", prevention_rider_source_text(filter)),
                None => "damage".to_string(),
            };
            rendered.push_str(&format!(
                ". If {prevented_damage} is prevented this way, {} deals that much damage to that source's controller",
                crate::compiled_text::render_effects::self_deals_subject("this spell")
            ));
            if let [follow_up] = prevent_next_time.follow_up_effects.as_slice()
                && let Some(draw) = follow_up.downcast_ref::<crate::effects::DrawCardsEffect>()
                && matches!(draw.player, crate::target::PlayerFilter::You)
                && matches!(
                    draw.count.unhinted(),
                    crate::effect::Value::EventValue(crate::effect::EventValueSpec::Amount)
                )
            {
                rendered.push_str(" and you draw that many cards");
            }
        }
        if prevention_gain_life_follow_up(&prevent_next_time.follow_up_effects).is_some() {
            rendered.push_str(". You gain life equal to the damage prevented this way");
        }
        // "If damage from a black source is prevented this way, you gain
        // that much life" (Shadowbane): a rider gated on the prevented
        // damage's source.
        if let [follow_up] = prevent_next_time.follow_up_effects.as_slice()
            && let Some(conditional) = follow_up.downcast_ref::<crate::effects::ConditionalEffect>()
            && let crate::ConditionExpr::TaggedObjectMatches(tag, filter) = &conditional.condition
            && tag.as_str() == "triggering"
            && conditional.if_false.is_empty()
            && prevention_gain_life_follow_up(&conditional.if_true).is_some()
        {
            let source_text = prevention_rider_source_text(filter);
            rendered.push_str(&format!(
                ". If damage from {source_text} is prevented this way, you gain that much life"
            ));
        }
        let mut follow_up_rendered = !prevent_next_time.follow_up_effects.is_empty()
            && (prevent_next_time.reflect_damage_to_source_controller
                || prevention_gain_life_follow_up(&prevent_next_time.follow_up_effects).is_some()
                || rendered.contains(" is prevented this way, you gain that much life"));
        if let Some(exile_top) =
            prevention_exile_prevented_top_follow_up(&prevent_next_time.follow_up_effects)
        {
            let owner = describe_possessive_player_filter(&exile_top.player);
            rendered.push_str(&format!(
                ". Exile cards from the top of {owner} library equal to the damage prevented this way"
            ));
            follow_up_rendered = true;
        }
        // Any other rider ("If damage is prevented this way, create that many
        // ... tokens", Ria Ivor) must not vanish from the rendered text.
        if !follow_up_rendered && !prevent_next_time.follow_up_effects.is_empty() {
            let rider = describe_effect_list(&prevent_next_time.follow_up_effects);
            let rider = rider.trim().trim_end_matches('.');
            if !rider.is_empty() {
                rendered.push_str(&format!(
                    ". If damage is prevented this way, {}",
                    lowercase_first(rider)
                ));
            }
        }
        return rendered;
    }
    if let Some(redirect_next) =
        effect.downcast_ref::<crate::effects::RedirectNextDamageToTargetEffect>()
    {
        let protected_text = redirect_next
            .protected_target
            .as_ref()
            .map(describe_choose_spec)
            .unwrap_or_else(|| "this creature".to_string());
        let destination_text = match redirect_next.destination {
            crate::effects::RedirectNextDamageDestination::Controller => "you".to_string(),
            crate::effects::RedirectNextDamageDestination::TargetObject => describe_choose_spec(
                redirect_next
                    .destination_target
                    .as_ref()
                    .expect("redirect-next damage destination target"),
            ),
        };
        if redirect_next.source_of_your_choice {
            let recipient = match &redirect_next.protect_you_and_permanents {
                Some(filter) => format!("you and/or {}", filter.description()),
                None => protected_text,
            };
            return format!(
                "The next {} damage that a source of your choice would deal to {} this turn is dealt to {} instead",
                describe_value(&redirect_next.amount),
                recipient,
                destination_text
            );
        }
        return format!(
            "The next {} damage that would be dealt to {} this turn is dealt to {} instead",
            describe_value(&redirect_next.amount),
            protected_text,
            destination_text
        );
    }
    if let Some(redirect_next_time) =
        effect.downcast_ref::<crate::effects::RedirectNextTimeDamageToSourceEffect>()
    {
        // A source on the stack is a spell; the source noun is not restated.
        let source_is_spell = match &redirect_next_time.source {
            crate::effects::RedirectNextTimeDamageSource::Choice => false,
            crate::effects::RedirectNextTimeDamageSource::Filter(filter) => {
                filter.zone == Some(Zone::Stack)
            }
            crate::effects::RedirectNextTimeDamageSource::Target(spec) => {
                matches!(spec.base(), ChooseSpec::Object(filter) if filter.zone == Some(Zone::Stack))
            }
        };
        let source_is_this_object = match &redirect_next_time.source {
            crate::effects::RedirectNextTimeDamageSource::Choice => false,
            crate::effects::RedirectNextTimeDamageSource::Filter(filter) => filter.source,
            crate::effects::RedirectNextTimeDamageSource::Target(spec) => {
                matches!(spec.base(), ChooseSpec::Source)
            }
        };
        let source_text = match &redirect_next_time.source {
            crate::effects::RedirectNextTimeDamageSource::Choice => {
                "a source of your choice".to_string()
            }
            crate::effects::RedirectNextTimeDamageSource::Filter(filter) => {
                let desc = filter.description();
                if desc.is_empty() {
                    "a source".to_string()
                } else if source_is_spell {
                    with_indefinite_article(&desc)
                } else {
                    with_indefinite_article(&format!("{desc} source"))
                }
            }
            crate::effects::RedirectNextTimeDamageSource::Target(spec) => {
                describe_choose_spec(spec)
            }
        };
        let damage = if redirect_next_time.combat_only { "combat damage" } else { "damage" };
        let recipient = redirect_next_time.target.as_ref()
            .map(|target| format!(" to {}", describe_choose_spec(target))).unwrap_or_default();
        let destination = match redirect_next_time.destination {
            crate::effects::RedirectNextTimeDamageDestination::SourceObject => "this creature".into(),
            crate::effects::RedirectNextTimeDamageDestination::DamageSource => "itself".into(),
            crate::effects::RedirectNextTimeDamageDestination::Controller => "you".into(),
            crate::effects::RedirectNextTimeDamageDestination::SourceController => "its controller".into(),
            crate::effects::RedirectNextTimeDamageDestination::TargetObject => describe_choose_spec(
                redirect_next_time.destination_target.as_ref().expect("redirect-next damage destination target")),
        };
        return if redirect_next_time.all_this_turn {
            // Preserve the existing all-by-source grammar surface. Its controller
            // is the event source's controller, never the ability's controller.
            let destination = if redirect_next_time.destination == crate::effects::RedirectNextTimeDamageDestination::SourceController {
                if source_is_spell { "that spell's controller".to_string() }
                else { "that source's controller".to_string() }
            } else { destination };
            format!("All {damage} that would be dealt{recipient} this turn by {source_text} is dealt to {destination} instead")
        } else if matches!(&redirect_next_time.source,
            crate::effects::RedirectNextTimeDamageSource::Filter(filter) if *filter == ObjectFilter::default())
        {
            // Any source at all: the authored subject is the damage itself.
            format!("The next time {damage} would be dealt{recipient} this turn, that damage is dealt to {destination} instead")
        } else if source_is_spell
            && redirect_next_time.destination == crate::effects::RedirectNextTimeDamageDestination::SourceController
        {
            format!("The next time {source_text} would deal {damage}{recipient} this turn, that spell deals that damage to {destination} instead")
        } else if source_is_this_object {
            // The source names itself: "it deals that damage to target creature
            // instead" (Soltari Guerrillas).
            format!("The next time {source_text} would deal {damage}{recipient} this turn, it deals that damage to {destination} instead")
        } else if matches!(
            redirect_next_time.destination,
            crate::effects::RedirectNextTimeDamageDestination::Controller
                | crate::effects::RedirectNextTimeDamageDestination::DamageSource
        ) {
            let anaphor = "that source";
            format!("The next time {source_text} would deal {damage}{recipient} this turn, {anaphor} deals that damage to {destination} instead")
        } else {
            format!("The next time {source_text} would deal {damage}{recipient} this turn, that damage is dealt to {destination} instead")
        };
    }
    if let Some(redirect_all) =
        effect.downcast_ref::<crate::effects::RedirectAllDamageThisTurnToTargetEffect>()
    {
        // The scoped redirection reads from its typed recipient, source,
        // combat-only flag, destination and bounded duration.
        if let Some(scope) = &redirect_all.scope {
            if !ironsmith_core::semantic_audit::semantic_audit_active() {
                return scope.display.clone();
            }
            return describe_timed_damage_redirection_scope(scope, &redirect_all.target);
        }
        let target_set = if redirect_all.player_filter == crate::target::PlayerFilter::You
            && redirect_all.object_filter == crate::target::ObjectFilter::permanent().you_control()
        {
            "you and permanents you control".to_string()
        } else {
            let player = describe_player_filter(&redirect_all.player_filter);
            let object = redirect_all.object_filter.description();
            format!("{player} and {object}")
        };
        let destination = describe_choose_spec(&redirect_all.target);
        return format!(
            "All damage that would be dealt this turn to {target_set} is dealt to {destination} instead"
        );
    }
    if let Some(assign_none) = effect.downcast_ref::<crate::effects::AssignNoCombatDamageEffect>() {
        let source = match assign_none.source.base() {
            ChooseSpec::Source => "this creature".to_string(),
            _ => describe_choose_spec(&assign_none.source),
        };
        let timing = match assign_none.until {
            Until::EndOfTurn => "this turn".to_string(),
            Until::EndOfCombat => "this combat".to_string(),
            _ => describe_until(&assign_none.until),
        };
        return format!("{source} assigns no combat damage {timing}");
    }
    if let Some(prevent_from) =
        effect.downcast_ref::<crate::effects::PreventAllCombatDamageFromEffect>()
    {
        if let Some(rendered) = describe_target_creature_and_blockers_combat_prevention(
            &prevent_from.source,
            &prevent_from.until,
        ) {
            return rendered.to_string();
        }
        if let Some(rendered) = describe_implicit_source_combat_damage_prevention(
            &prevent_from.source,
            &prevent_from.until,
        ) {
            return rendered;
        }
        let timing = match prevent_from.until {
            Until::EndOfTurn => "this turn".to_string(),
            _ => describe_until(&prevent_from.until),
        };
        return format!(
            "Prevent all combat damage that would be dealt by {} {}",
            describe_choose_spec(&prevent_from.source),
            timing
        );
    }
    if let Some(prevent_combat) =
        effect.downcast_ref::<crate::effects::PreventAllCombatDamageEffect>()
    {
        let timing = match prevent_combat.until {
            Until::EndOfTurn => "this turn".to_string(),
            _ => describe_until(&prevent_combat.until),
        };
        return match &prevent_combat.target {
            crate::effects::CombatDamagePreventionTarget::All => {
                format!("Prevent all combat damage that would be dealt {timing}")
            }
            crate::effects::CombatDamagePreventionTarget::Players => {
                format!("Prevent all combat damage that would be dealt to players {timing}")
            }
            crate::effects::CombatDamagePreventionTarget::You => {
                format!("Prevent all combat damage that would be dealt to you {timing}")
            }
            crate::effects::CombatDamagePreventionTarget::From(source)
                if prevent_combat.source_would_deal_surface =>
            {
                format!(
                    "Prevent all combat damage {} would deal {timing}",
                    describe_choose_spec(source)
                )
            }
            crate::effects::CombatDamagePreventionTarget::From(source) => {
                describe_target_creature_and_blockers_combat_prevention(
                    source,
                    &prevent_combat.until,
                )
                .or_else(|| {
                    describe_target_creature_and_blocked_attackers_combat_prevention(
                        source,
                        &prevent_combat.until,
                    )
                })
                .map(str::to_string)
                .or_else(|| {
                    describe_implicit_source_combat_damage_prevention(
                        source,
                        &prevent_combat.until,
                    )
                })
                .unwrap_or_else(|| {
                    format!(
                        "Prevent all combat damage that would be dealt by {} {}",
                        describe_choose_spec(source),
                        timing
                    )
                })
            }
            crate::effects::CombatDamagePreventionTarget::ToAndFrom(object) => format!(
                "Prevent all combat damage that would be dealt to and dealt by {} {timing}",
                describe_choose_spec(object)
            ),
        };
    }
    if let Some(prevent_all) = effect.downcast_ref::<crate::effects::PreventAllDamageEffect>() {
        let finish = |mut rendered: String| {
            if prevention_gain_life_follow_up(&prevent_all.follow_up_effects).is_some() {
                rendered.push_str(". You gain life equal to the damage prevented this way");
            } else if let Some(split) =
                describe_prevented_source_type_split_follow_up(&prevent_all.follow_up_effects)
            {
                rendered.push_str(". ");
                rendered.push_str(&split);
            } else if !prevent_all.follow_up_effects.is_empty() {
                // The follow-up is the additional part of the prevention
                // effect, run as the damage is prevented (CR 615.5), not a
                // triggered ability.
                rendered.push_str(&format!(
                    ". If damage is prevented this way, {}",
                    lowercase_first(&describe_effect_list(&prevent_all.follow_up_effects))
                ));
            }
            rendered
        };
        if prevent_all.source_target.is_none() && !prevent_all.follow_up_effects.is_empty() {
            let mut base = prevent_all.clone();
            base.follow_up_effects.clear();
            return finish(describe_effect(&Effect::new(base)));
        }
        if prevent_all.source_would_deal_surface
            && !prevent_all.protect_source
            && !prevent_all.protect_source_target
            && let Some(rendered) = describe_prevent_all_damage_source_would_deal(prevent_all)
        {
            return finish(rendered);
        }
        if let Some(source_target) = &prevent_all.source_target {
            let timing = if matches!(prevent_all.until, Until::EndOfTurn) {
                "this turn".to_owned()
            } else {
                describe_until(&prevent_all.until)
            };
            let damage = if prevent_all.damage_filter.combat_only {
                "combat damage"
            } else {
                "damage"
            };
            if prevent_all.protect_source_target {
                return finish(format!(
                    "Prevent all {damage} that would be dealt to and dealt by {} {timing}",
                    describe_choose_spec(source_target)
                ));
            }
            if !prevent_all.protect_source
                && matches!(prevent_all.target, crate::prevention::PreventionTarget::All)
            {
                if matches!(prevent_all.until, Until::EndOfTurn) {
                    return finish(format!(
                        "Prevent all {damage} that would be dealt this turn by {}",
                        describe_choose_spec(source_target)
                    ));
                }
                return finish(format!(
                    "Prevent all {damage} that would be dealt by {} {timing}",
                    describe_choose_spec(source_target)
                ));
            }
            let protected = if prevent_all.protect_source {
                "this creature".to_string()
            } else {
                describe_prevention_target(&prevent_all.target)
            };
            return finish(format!(
                "Prevent all {damage} that would be dealt to {protected} by {} {timing}",
                describe_choose_spec(source_target)
            ));
        }
        if let Some(excluded_source_target) = &prevent_all.excluded_source_target
            && prevent_all.damage_filter.combat_only
            && matches!(prevent_all.until, Until::EndOfTurn)
            && matches!(prevent_all.target, crate::prevention::PreventionTarget::All)
            && let Some(source_filter) = &prevent_all.damage_filter.from_source
        {
            let sources = pluralize_noun_phrase(
                strip_leading_article(&source_filter.description()).trim(),
            );
            return format!(
                "Prevent all combat damage that would be dealt by {sources} other than {} this turn",
                describe_choose_spec(excluded_source_target)
            );
        }
        if prevent_all.source_of_your_choice && matches!(prevent_all.until, Until::EndOfTurn) {
            let protected = describe_prevention_target(&prevent_all.target);
            if prevent_all.damage_filter == crate::prevention::DamageFilter::all() {
                let source_choice = if prevent_all.source_choice_shares_activation_mana_color {
                    "a source of your choice that shares a color with the mana spent on this activation cost"
                } else {
                    "a source of your choice"
                };
                if matches!(prevent_all.target, crate::prevention::PreventionTarget::All) {
                    return format!("Prevent all damage {source_choice} would deal this turn");
                }
                return format!(
                    "Prevent all damage that would be dealt to {protected} this turn by {source_choice}"
                );
            }
            // "Prevent all combat damage a creature of your choice would deal
            // this turn": the source filter only limits the choice.
            if let Some(source_filter) = &prevent_all.damage_filter.from_source
                && !prevent_all.source_choice_shares_activation_mana_color
                && matches!(prevent_all.target, crate::prevention::PreventionTarget::All)
                && prevent_all.damage_filter.from_colors.is_none()
                && prevent_all.damage_filter.from_card_types.is_none()
                && prevent_all.damage_filter.from_specific_source.is_none()
                && prevent_all.damage_filter.excluded_specific_source.is_none()
                && !prevent_all.damage_filter.noncombat_only
            {
                let damage = if prevent_all.damage_filter.combat_only {
                    "combat damage"
                } else {
                    "damage"
                };
                // An untyped zone-unrestricted source with a relative
                // qualifier ("a source of your choice that shares a color
                // with the exiled card", Mourner's Shield) keeps the
                // qualifier after the choice marker.
                if source_filter.zone.is_none() {
                    let chosen = describe_prevention_damage_source(source_filter, true);
                    if chosen.starts_with("a source of your choice ") {
                        return format!(
                            "Prevent all {damage} that would be dealt this turn by {chosen}"
                        );
                    }
                }
                let noun = strip_leading_article(&source_filter.description())
                    .trim()
                    .trim()
                    .to_string();
                return format!(
                    "Prevent all {damage} {} of your choice would deal this turn",
                    with_indefinite_article(&noun)
                );
            }
        }
        let simple_damage_filter = prevent_all.damage_filter.from_source.is_none()
            && prevent_all.damage_filter.from_colors.is_none()
            && prevent_all.damage_filter.from_card_types.is_none()
            && prevent_all.damage_filter.from_specific_source.is_none()
            && prevent_all.damage_filter.excluded_specific_source.is_none()
            && !prevent_all.damage_filter.noncombat_only;
        let damage_type = describe_damage_filter(&prevent_all.damage_filter);
        // The damage's one source restriction ("from <phrase> sources"), by
        // the kind of damage it restricts.
        let sole_source_phrase = damage_filter_sole_source_phrase(&prevent_all.damage_filter);
        let all_damage_source_phrase = sole_source_phrase.as_deref().filter(|_| {
            !prevent_all.damage_filter.combat_only && !prevent_all.damage_filter.noncombat_only
        });
        let combat_damage_source_phrase = sole_source_phrase
            .as_deref()
            .filter(|_| prevent_all.damage_filter.combat_only);
        // A source described by the subtype it isn't ("non-Human") is an
        // adjective and keeps its "sources" noun.
        let source_excludes_subtype = prevent_all
            .damage_filter
            .from_source
            .as_ref()
            .is_some_and(|source| !source.excluded_subtypes.is_empty());
        let protected = describe_prevention_target(&prevent_all.target);
        if simple_damage_filter && matches!(prevent_all.until, Until::EndOfTurn) {
            if prevent_all.damage_filter.combat_only {
                if matches!(prevent_all.target, crate::prevention::PreventionTarget::All) {
                    return "Prevent all combat damage that would be dealt this turn".to_string();
                }
                return format!(
                    "Prevent all combat damage that would be dealt to {} this turn",
                    protected
                );
            }
            if matches!(prevent_all.target, crate::prevention::PreventionTarget::All) {
                return "Prevent all damage this turn".to_string();
            }
            return format!(
                "Prevent all damage that would be dealt to {} this turn",
                protected
            );
        }
        if matches!(prevent_all.until, Until::EndOfTurn) {
            if matches!(prevent_all.target, crate::prevention::PreventionTarget::All) {
                if prevent_all.damage_filter.combat_only
                    && let Some(source_filter) = &prevent_all.damage_filter.from_source
                    && let Some(source_text) =
                        describe_colored_card_type_damage_sources(source_filter)
                {
                    return format!("Prevent all combat damage {source_text} would deal this turn");
                }
                if prevent_all.damage_filter.combat_only
                    && let Some(source_filter) = &prevent_all.damage_filter.from_source
                    && let Some(source_text) = describe_tagged_it_damage_source(source_filter)
                {
                    return format!(
                        "Prevent all combat damage that would be dealt by {source_text} this turn"
                    );
                }
                if let Some(source_phrase) = all_damage_source_phrase {
                    // "by red or artifact sources": the color and type are
                    // alternative adjectives on the shared source noun.
                    let color_or_type_union = prevent_all
                        .damage_filter
                        .from_source
                        .as_ref()
                        .is_some_and(|source| {
                            ironsmith_core::filter_model::describe_color_or_card_type_union(source)
                                .is_some()
                        });
                    if source_excludes_subtype || color_or_type_union {
                        return format!(
                            "Prevent all damage that would be dealt this turn by {source_phrase} sources"
                        );
                    }
                    // "by creatures" (Chant of Vitu-Ghazi): a type-noun source
                    // names every matching object, so it reads plural.
                    let source_phrase = if source_phrase.rsplit(' ').next().is_some_and(|noun| {
                        matches!(
                            noun,
                            "creature" | "artifact" | "enchantment" | "planeswalker" | "permanent"
                        )
                    }) {
                        pluralize_noun_phrase(source_phrase)
                    } else {
                        source_phrase.to_string()
                    };
                    return format!(
                        "Prevent all damage that would be dealt this turn by {source_phrase}"
                    );
                }
                // "by creatures other than Werewolves and Wolves" (Moonmist):
                // creature sources excluding only a subtype list.
                if prevent_all.damage_filter.combat_only
                    && let Some(source_filter) = &prevent_all.damage_filter.from_source
                    // A single excluded subtype reads "non-Elf creatures".
                    && source_filter.excluded_subtypes.len() >= 2
                    && {
                        let mut rest = source_filter.clone();
                        rest.excluded_subtypes.clear();
                        rest.zone = None;
                        rest.union_surface = Default::default();
                        let mut creature = ObjectFilter::default();
                        creature.card_types = vec![CardType::Creature];
                        rest == creature
                    }
                {
                    let excepted = source_filter
                        .excluded_subtypes
                        .iter()
                        .map(|subtype| pluralize_noun_phrase(&subtype.to_string()))
                        .collect::<Vec<_>>();
                    let excepted = match excepted.as_slice() {
                        [only] => only.clone(),
                        [init @ .., last] if init.len() == 1 => format!("{} and {last}", init[0]),
                        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
                        [] => String::new(),
                    };
                    return format!(
                        "Prevent all combat damage that would be dealt this turn by creatures other than {excepted}"
                    );
                }
                // "except combat damage that would be dealt by enchanted
                // creatures and enchantment creatures" (Inspire Awe): the
                // source set is every creature outside the excepted sets.
                if prevent_all.damage_filter.combat_only
                    && let Some(source_filter) = &prevent_all.damage_filter.from_source
                    && (source_filter.without_attached_object.is_some()
                        || !source_filter.excluded_card_types.is_empty())
                {
                    let mut remainder = source_filter.clone();
                    let enchanted = remainder.without_attached_object.take().map(|attached| {
                        *attached
                            == ObjectFilter::default().with_subtype(crate::types::Subtype::Aura)
                    });
                    let excluded = std::mem::take(&mut remainder.excluded_card_types);
                    if enchanted != Some(false) && remainder == ObjectFilter::creature() {
                        let mut excepted = Vec::new();
                        if enchanted == Some(true) {
                            excepted.push("enchanted creatures".to_string());
                        }
                        for card_type in excluded {
                            excepted.push(format!(
                                "{} creatures",
                                card_type.to_string().to_ascii_lowercase()
                            ));
                        }
                        return format!(
                            "Prevent all combat damage that would be dealt this turn except combat damage that would be dealt by {}",
                            excepted.join(" and ")
                        );
                    }
                }
                if let Some(source_phrase) = combat_damage_source_phrase {
                    if source_excludes_subtype {
                        return format!(
                            "Prevent all combat damage that would be dealt this turn by {source_phrase} sources"
                        );
                    }
                    return format!(
                        "Prevent all combat damage that would be dealt this turn by {source_phrase}"
                    );
                }
                return format!("Prevent {damage_type} that would be dealt this turn");
            }
            if let Some(source_phrase) = all_damage_source_phrase {
                // A purely adjectival source filter ("colorless", "red")
                // keeps its "sources" noun.
                let adjectival = prevent_all
                    .damage_filter
                    .from_source
                    .as_ref()
                    .is_some_and(|filter| filter.card_types.is_empty() && filter.subtypes.is_empty());
                let source_phrase = if adjectival {
                    // A controller-only source set ("sources your opponents
                    // control", "sources you don't control") has no type
                    // noun; the filter's default "permanent" noun is not
                    // part of the authored phrase.
                    match source_phrase.strip_prefix("a permanent ")
                    {
                        Some(controller) if controller.contains("control") => {
                            format!("sources {controller}")
                        }
                        _ => format!("{source_phrase} sources"),
                    }
                } else {
                    pluralize_noun_phrase(source_phrase)
                };
                return format!(
                    "Prevent all damage that would be dealt to {protected} this turn by {source_phrase}"
                );
            }
            return format!(
                "Prevent {damage_type} that would be dealt to {} this turn",
                protected
            );
        }
        if matches!(prevent_all.target, crate::prevention::PreventionTarget::All) {
            return format!(
                "Prevent {} {}",
                damage_type,
                describe_until(&prevent_all.until)
            );
        }
        return format!(
            "Prevent {} to {} {}",
            damage_type,
            protected,
            describe_until(&prevent_all.until)
        );
    }
    if let Some(ring_tempts) = effect.downcast_ref::<crate::effects::RingTemptsYouEffect>() {
        if ring_tempts.player == crate::target::PlayerFilter::You {
            return "The Ring tempts you".to_string();
        }
        return format!(
            "The Ring tempts {}",
            describe_player_filter(&ring_tempts.player)
        );
    }
    if let Some(venture) = effect.downcast_ref::<crate::effects::VentureIntoDungeonEffect>() {
        if venture.descriptive { return "If you don't own a dungeon in the command zone, choose a dungeon from outside the game, put it into the command zone, and put your marker on its first room. Otherwise, move your marker to an adjacent room following an arrow. If your marker is in the final room, first remove that dungeon from the game and complete it, then start a new dungeon".to_string(); }
        if venture.player == crate::target::PlayerFilter::You {
            return "Venture into the dungeon".to_string();
        }
        return format!(
            "{} ventures into the dungeon",
            describe_player_filter(&venture.player)
        );
    }
    if let Some(become_monarch) = effect.downcast_ref::<crate::effects::BecomeMonarchEffect>() {
        if become_monarch.player == crate::target::PlayerFilter::You {
            return "You become the monarch".to_string();
        }
        return format!(
            "{} becomes the monarch",
            describe_player_filter(&become_monarch.player)
        );
    }
    if let Some(initiative) = effect.downcast_ref::<crate::effects::TakeInitiativeEffect>() {
        if initiative.player == crate::target::PlayerFilter::You {
            return "You take the initiative".to_string();
        }
        return format!(
            "{} takes the initiative",
            describe_player_filter(&initiative.player)
        );
    }
    if let Some(schedule) = effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>() {
        if let Some(name) = &schedule.persistent_player_rule {
            let (condition, event) = match schedule.intervening_if.as_ref() {
                Some(crate::effect::Condition::TriggerEventOnly(condition)) => (describe_condition(condition), "event "),
                Some(condition) => (describe_condition(condition), ""),
                None => ("you are a player".to_string(), ""),
            };
            return format!("Register a persistent rule named \"{name}\" for {} with {event}condition \"{condition}\" and ability \"{}, {}\"", describe_player_filter(&schedule.controller), schedule.trigger.display().trim_end_matches('.'), lowercase_first(&describe_resolution_program(&schedule.effects)));
        }

        // A linked exile return installs one delayed watcher per card actually
        // exiled during this resolution. The provenance flag distinguishes the
        // source's duration return from an unrelated exile-to-battlefield move.
        let linked_exile_tag = ironsmith_core::SOURCE_EXILED_THIS_RESOLUTION_TAG;
        let linked_return_filter = ObjectFilter::default()
            .controlled_by(PlayerFilter::You)
            .match_tagged(
                linked_exile_tag,
                ironsmith_core::TaggedOpbjectRelation::IsTaggedObject,
            );
        let linked_return_trigger = crate::triggers::ZoneChangeTrigger::new()
            .from(Zone::Exile)
            .to(Zone::Battlefield)
            .filter(linked_return_filter)
            .duration_return_from_source();
        if schedule.one_shot
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::Forever
            && !schedule.start_next_turn
            && !schedule.until_end_of_turn
            && !schedule.until_end_of_combat
            // Lowering marks authored delayed followups with this presentation
            // flag even when their duration is Forever. The linked return
            // provenance and the actual duration fields above carry semantics.
            && schedule.watch_ability_source
            && !schedule.watch_all_object_targets
            && !schedule.either_of_watched_objects
            && schedule.while_any_tagged_object_in_zone.is_none()
            && schedule.target_objects.is_empty()
            && schedule.ability_source.is_none()
            && schedule.target_tag.as_ref().is_some_and(|tag| tag.as_str() == linked_exile_tag)
            && schedule.target_filter.is_none()
            && schedule.controller == PlayerFilter::You
            && schedule.prepayment.is_none()
            && !schedule.event_value_from_prior_prevention
            && schedule.duration_player.is_none()
            && schedule.trigger.downcast_ref::<crate::triggers::ZoneChangeTrigger>()
                == Some(&linked_return_trigger)
        {
            let body = lowercase_first(&describe_resolution_program(&schedule.effects));
            return format!("When an exiled card enters under your control this way, {body}");
        }
        // A targeted object's later death is checked using its last-known
        // battlefield controller. The captured tag names "it"; it does not
        // mean the object was dealt damage or controlled by us at registration.
        let controlled_death_trigger = crate::triggers::ZoneChangeTrigger::this_dies()
            .filter(ObjectFilter::default().controlled_by(PlayerFilter::You));
        if schedule.one_shot
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::EndOfTurn
            && schedule.until_end_of_turn
            && !schedule.start_next_turn
            && !schedule.until_end_of_combat
            && !schedule.leading_duration_surface
            && !schedule.watch_ability_source
            && !schedule.watch_all_object_targets
            && !schedule.either_of_watched_objects
            && schedule.while_any_tagged_object_in_zone.is_none()
            && schedule.target_objects.is_empty()
            && schedule.ability_source.is_none()
            && schedule.target_tag.is_some()
            && schedule.target_filter.is_none()
            && schedule.controller == PlayerFilter::You
            && schedule.prepayment.is_none()
            && !schedule.event_value_from_prior_prevention
            && schedule.duration_player.is_none()
            && schedule.trigger.downcast_ref::<crate::triggers::ZoneChangeTrigger>()
                == Some(&controlled_death_trigger)
        {
            let body = lowercase_first(&describe_resolution_program(&schedule.effects));
            return format!("When it dies under your control this turn, {body}");
        }
        if schedule.one_shot && !schedule.start_next_turn
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::Forever
            && !schedule.until_end_of_turn && !schedule.until_end_of_combat
            && !schedule.watch_ability_source && !schedule.watch_all_object_targets
            && schedule.while_any_tagged_object_in_zone.is_none()
            && schedule.target_objects.is_empty() && schedule.target_tag.is_none()
            && schedule.target_filter.is_none() && schedule.prepayment.is_none()
            && schedule.controller == PlayerFilter::You
            && schedule.trigger.downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>().is_some_and(|trigger| trigger.player == PlayerFilter::Any)
            && let [segment] = schedule.effects.segments.as_slice()
            && segment.self_replacements.is_empty()
            && let [effect] = segment.default_effects.as_slice()
            && let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>()
            && exile.spec.source_reference_surface().is_some()
        {
            return format!("{} at the beginning of the next end step", describe_effect(effect));
        }
        // "That player puts this card from its owner's graveyard onto the
        // battlefield under their control at the beginning of the next end
        // step" (Endless Whispers): the source card returns from its owner's
        // graveyard under the declared player's control. The declared player
        // is the actor, and the timing trails the action, as printed.
        if schedule.one_shot && !schedule.start_next_turn
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::Forever
            && !schedule.until_end_of_turn && !schedule.until_end_of_combat
            && !schedule.watch_ability_source && !schedule.watch_all_object_targets
            && schedule.while_any_tagged_object_in_zone.is_none()
            && schedule.target_objects.is_empty() && schedule.target_tag.is_none()
            && schedule.target_filter.is_none() && schedule.prepayment.is_none()
            && schedule.controller == PlayerFilter::You
            && schedule.trigger.downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>().is_some_and(|trigger| trigger.player == PlayerFilter::Any)
            && let [segment] = schedule.effects.segments.as_slice()
            && segment.self_replacements.is_empty()
            && let [effect] = segment.default_effects.as_slice()
            && let Some(put) = effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
            && !put.tapped
            && put.enters_with_counters.is_empty()
            && matches!(put.controller, PlayerFilter::AliasedTarget(_))
            && let ChooseSpec::Object(filter) = put.target.base()
            && filter.source
            && filter.zone == Some(Zone::Graveyard)
            && let Some(surface) = put.target.source_reference_surface()
        {
            return format!(
                "That player puts {} from its owner's graveyard onto the battlefield under their control at the beginning of the next end step",
                surface.display_text()
            );
        }

        if !schedule.one_shot && schedule.until_end_of_turn && !schedule.start_next_turn
            && schedule.target_tag.is_some()
            && let Some(qualified) = schedule.trigger.downcast_ref::<crate::triggers::ConditionQualifiedTrigger>()
            && matches!(qualified.condition, Condition::PlayerIsMonarch { player: PlayerFilter::Defending })
            && let Some(attack) = qualified.trigger.downcast_ref::<crate::triggers::AttacksTrigger>()
            && attack.filter.attacking_player_only
            && attack.filter.attacking_player_or_planeswalker_controlled_by == Some(PlayerFilter::Any)
        {
            let mut noun = attack.filter.clone();
            noun.zone = None;
            noun.tagged_constraints.clear();
            noun.source = false;
            noun.source_surface = None;
            noun.attacking_player_only = false;
            noun.attacking_player_or_planeswalker_controlled_by = None;
            let noun = describe_for_each_count_filter(&noun);
            return format!("Whenever that {} attacks the monarch this turn, {}", strip_indefinite_article(&noun), lowercase_first(&describe_resolution_program(&schedule.effects)));
        }
        if schedule.one_shot && schedule.duration == ironsmith_core::DelayedTriggerDuration::Forever
            && !schedule.start_next_turn && !schedule.until_end_of_turn && !schedule.until_end_of_combat
            && schedule.target_tag.is_some() && schedule.prepayment.is_none()
            && let Some(filter) = schedule.target_filter.as_ref()
            && let Some(death) = schedule.trigger.downcast_ref::<crate::triggers::ZoneChangeTrigger>()
            && death.from == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
            && death.to == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
        {
            let mut noun = filter.clone();
            noun.zone = None;
            noun.tagged_constraints.clear();
            let noun = describe_for_each_count_filter(&noun);
            let body = describe_resolution_program(&schedule.effects);
            // "When that creature dies, ..." (The Deck of Many Things, Xira):
            // the delayed trigger leads, as printed.
            return format!(
                "When that {} dies, {}",
                strip_indefinite_article(&noun),
                lowercase_first(body.trim_end_matches('.'))
            );
        }
        if let Some(text) = describe_delayed_targeted_source_damage(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_unplayed_source_exiled_card_to_graveyard(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_exile_referenced_controller_graveyard(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_single_tagged_exile(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_trailing_if_next_end_step(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_draw_step_life_loss_unless_payment(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_upkeep_additional_poison_unless_payment(schedule) {
            return text;
        }
        if let Some(text) =
            describe_delayed_source_return_under_target_player_control_at_next_upkeep(schedule)
        {
            return text;
        }
        if let Some(text) = describe_delayed_owned_object_return_at_next_upkeep(schedule) {
            return text;
        }
        if let Some(text) = describe_delayed_dynamic_token_creation_at_next_upkeep(schedule) {
            return text;
        }
        if let Some(text) = describe_collection_scoped_each_upkeep_return(schedule) {
            return text;
        }
        if let Some(text) = describe_play_card_this_way_delayed_trigger(schedule) {
            return text;
        }
        if let Some(text) = describe_next_spell_each_other_opponent_copy_loop(schedule) {
            return text;
        }
        if let Some(text) = describe_next_spell_delayed_trigger(schedule, false) {
            return text;
        }
        if let Some(text) = describe_delayed_each_player_discard_hand_return_exiled(schedule) {
            return text;
        }
        // "When damage is prevented this way, New Way Forward deals that much
        // damage to that source's controller and you draw that many cards":
        // a one-shot ability linked to the preceding next-time shield.
        if schedule.one_shot
            && let Some(prevented) =
                schedule.trigger.downcast_ref::<crate::triggers::DamagePreventedThisWayTrigger>()
            && prevented.source_filter.is_none()
        {
            let body = schedule
                .effects
                .segments
                .iter()
                .flat_map(|segment| segment.default_effects.iter())
                .filter(|effect| {
                    effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>().is_none()
                })
                .map(|effect| {
                    // The prevented damage's source is the triggering object.
                    let previous_noun = crate::compiled_text::normalize_common::TRIGGERING_STACK_OBJECT_NOUN
                        .with(|noun| noun.replace(Some("source")));
                    let text = describe_effect(effect).trim().trim_end_matches('.').to_string();
                    crate::compiled_text::normalize_common::TRIGGERING_STACK_OBJECT_NOUN
                        .with(|noun| noun.set(previous_noun));
                    // The draw joins the damage clause with its own subject
                    // ("... and you draw that many cards").
                    match effect.downcast_ref::<crate::effects::DrawCardsEffect>() {
                        Some(draw)
                            if draw.player == PlayerFilter::You
                                && !value_prefers_where_x(&draw.count) =>
                        {
                            format!("you draw {}", describe_card_count(&draw.count))
                        }
                        _ => text,
                    }
                })
                .collect::<Vec<_>>();
            if !body.is_empty() {
                return format!("When damage is prevented this way, {}", body.join(" and "));
            }
        }
        // "When you lose control of that Equipment, unattach it" (Ogre
        // Geargrabber): a control watcher bound to the tagged object watches
        // that object, not this ability's source.
        let (trigger_display, trigger_reading) = if let Some(tag) = &schedule.target_tag
            && let Some(control) =
                schedule.trigger.downcast_ref::<crate::triggers::ControlChangedTrigger>()
            && control.filter.source
        {
            let mut watched = control.clone();
            watched.filter.source = false;
            watched.filter.tagged_constraints.push(crate::filter::TaggedObjectConstraint {
                tag: tag.clone(),
                relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            });
            (crate::triggers::Trigger::new(watched).display(), None)
        } else {
            // "Whenever that creature is dealt damage by an attacking
            // creature this turn" (Glyph of Life): a watcher bound to a
            // declared target observes that object as its own source. A plain
            // "whenever this source deals damage" watcher keeps its dedicated
            // subject rendering below (Spiritualize, Niko Aris).
            let plain_source_damage_watcher = schedule
                .trigger
                .downcast_ref::<crate::triggers::DealsDamageTrigger>()
                .is_some_and(|damage| {
                    !damage.combat_only
                        && !damage.noncombat_only
                        && damage.damaged_player.is_none()
                        && damage.during_turn.is_none()
                });
            let watched_noun = (schedule.target_tag.is_some() && !plain_source_damage_watcher)
                .then(|| {
                    if schedule.target_filter.as_ref().is_some_and(|filter| {
                        filter.card_types.contains(&crate::types::CardType::Creature)
                    }) {
                        "creature"
                    } else {
                        "permanent"
                    }
                });
            ironsmith_core::filter_model::with_watched_source_object(watched_noun, || {
                (schedule.trigger.display(), schedule.trigger.clause_reading())
            })
        };
        // A watched source dealing combat damage to one recipient: "<source>
        // deals combat damage to <recipient>", in typed parts.
        let combat_damage_to_recipient = trigger_reading.as_ref().filter(|reading| {
            reading.event == crate::triggers::TriggerEventKind::DealsCombatDamage
                && !reading.subject_plural
                && reading.object.is_some()
        });
        // Whether the trigger's own wording or a timing phrase chosen below
        // already names the turn.
        let mut names_this_turn = schedule.trigger.display_names_this_turn();
        // The turn window appended to the trigger text below, if any.
        let mut this_turn_suffix = "";
        let mut trigger_text = trigger_display.trim().trim_end_matches('.').to_string();
        // The word the trigger text opens with; a timing phrase chosen below
        // brings its own.
        let mut trigger_lead = schedule.trigger.display_lead();
        // "Whenever that creature deals combat damage to a player or
        // planeswalker this turn" (Hunter's Insight): a delayed watcher bound
        // to an earlier target declaration never announces a target of its
        // own, so its event subject is the declared object.
        // Only a compound watcher names the declared object twice; a single
        // mention stays "target ..." so the declaration folds into it
        // (Spiritualize: "whenever target creature deals damage").
        if trigger_text.contains(" or target ")
        {
            for (from, to) in [
                ("Whenever target ", "Whenever that "),
                ("When target ", "When that "),
                (" or target ", " or that "),
            ] {
                trigger_text = trigger_text.replace(from, to);
            }
        }
        if schedule.one_shot
            && let Some(tag) = &schedule.target_tag
            && let Some(zone_change) = schedule.trigger.downcast_ref::<crate::triggers::ZoneChangeTrigger>()
            && *zone_change == crate::triggers::ZoneChangeTrigger::new()
                .to(Zone::Graveyard)
                .filter(ObjectFilter::tagged(tag.clone()))
                .this()
        {
            // The earlier target declaration already identifies this object;
            // the delayed watcher does not choose a new target when it fires.
            trigger_text = "When it's put into a graveyard".to_string();
            trigger_lead = Some(crate::triggers::TriggerLead::When);
        }
        if schedule.one_shot
            && schedule.until_end_of_turn
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfCombatTrigger>()
                .is_some_and(|combat| combat.player == crate::target::PlayerFilter::Any)
        {
            // A one-shot beginning-of-combat trigger that expires at end of
            // turn is exactly "the next combat phase this turn".
            trigger_text = "At the beginning of the next combat phase this turn".to_string();
            trigger_lead = Some(crate::triggers::TriggerLead::At);
            names_this_turn = true;
        }
        // "At the beginning of the next combat, return those cards"
        // (Legion's Initiative): a one-shot any-player beginning-of-combat
        // watcher without an end-of-turn expiry fires at the next combat only.
        if schedule.one_shot
            && !schedule.until_end_of_turn
            && !schedule.start_next_turn
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfCombatTrigger>()
                .is_some_and(|combat| combat.player == crate::target::PlayerFilter::Any)
        {
            trigger_text = "At the beginning of the next combat".to_string();
            trigger_lead = Some(crate::triggers::TriggerLead::At);
        }
        // "At the beginning of the next main phase this turn" (Vivien's
        // Stampede): a one-shot main-phase watcher that expires at end of
        // turn fires at the next main phase only.
        // A one-shot main-phase watcher fires at the next main phase only:
        // its timing names that occurrence from the watching player.
        let next_main_phase_timing =
            |trigger: &crate::triggers::BeginningOfMainPhaseTrigger| match &trigger.player {
                crate::target::PlayerFilter::Any => {
                    "At the beginning of the next main phase".to_string()
                }
                player => format!(
                    "At the beginning of {} next main phase",
                    describe_possessive_player_filter(player)
                ),
            };
        if schedule.one_shot
            && schedule.until_end_of_turn
            && !schedule.start_next_turn
            && let Some(trigger) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
                .filter(|trigger| {
                    trigger.player == crate::target::PlayerFilter::Any
                        && trigger.phase_type == crate::triggers::phase_step::MainPhaseType::Either
                })
        {
            trigger_text = next_main_phase_timing(trigger);
            trigger_lead = Some(crate::triggers::TriggerLead::At);
        }
        // "at the beginning of your next main phase this turn" (Pygmy
        // Hippo): the same one-shot watcher scoped to your own main phases.
        if schedule.one_shot
            && schedule.until_end_of_turn
            && !schedule.start_next_turn
            && let Some(trigger) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
                .filter(|trigger| {
                    trigger.player == crate::target::PlayerFilter::You
                        && trigger.phase_type == crate::triggers::phase_step::MainPhaseType::Either
                        && trigger.main_phase_surface
                            != ironsmith_core::trigger_model::MainPhaseSurface::EachOfMainPhases
                })
        {
            trigger_text = next_main_phase_timing(trigger);
            trigger_lead = Some(crate::triggers::TriggerLead::At);
        }
        if schedule.until_end_of_turn
            && !schedule.until_end_of_combat
            && !schedule.leading_duration_surface
        {
            if !names_this_turn {
                trigger_text.push_str(" this turn");
                this_turn_suffix = " this turn";
            }
        }
        trigger_text = cleanup_decompiled_text(&trigger_text);
        let trigger_lower = trigger_text.to_ascii_lowercase();
        // The step a phase/step watcher waits for, read from the trigger.
        let upkeep_watcher = schedule
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>();
        let end_step_watcher = schedule
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>();
        let your_upkeep_watcher =
            upkeep_watcher.is_some_and(|upkeep| upkeep.player == PlayerFilter::You);
        let your_end_step_watcher =
            end_step_watcher.is_some_and(|end_step| end_step.player == PlayerFilter::You);
        if schedule.one_shot
            && schedule.start_next_turn
            && your_upkeep_watcher
            && let Some(payment) = describe_unless_pays_lose_game_payment(&schedule.effects)
        {
            return format!(
                "At the beginning of your next upkeep, pay {payment}. If you don't, you lose the game"
            );
        }
        // A delayed trigger's body opens the controller's instructions: "At
        // the beginning of your next end step, sacrifice a land".
        let delayed_leaf = leading_controller_clause_leaf(&schedule.effects);
        let mut watched_draws = Vec::new();
        // A duration-led watcher keeps the imperative ("Until your next
        // turn, whenever any of those creatures deals combat damage to a
        // player, draw a card", Kang Dynasty).
        if schedule.target_tag.is_some() && !schedule.one_shot && !schedule.leading_duration_surface {
            your_draw_clauses(schedule.effects.flattened_default_effects(), &mut watched_draws);
        }
        let mut delayed_text = lowercase_first(&with_restated_controller_clauses(watched_draws, || {
            with_implied_controller_clause(delayed_leaf, || describe_effect_list(&schedule.effects))
        }));
        delayed_text = delayed_text
            .trim_start_matches(|character: char| character.is_whitespace() || character == '.')
            .to_string();
        if let Some(prepayment) = &schedule.prepayment {
            let payment = describe_total_cost_payment(&prepayment.cost);
            let payer = match &prepayment.player {
                crate::target::PlayerFilter::You => "you pay".to_string(),
                crate::target::PlayerFilter::DamagedPlayer
                | crate::target::PlayerFilter::IteratedPlayer => "they pay".to_string(),
                _ => format!(
                    "{} pays",
                    describe_player_filter(&prepayment.player)
                ),
            };
            delayed_text = format!(
                "{delayed_text} unless {payer} {payment} before that step"
            );
        }
        {
            // When the delayed effects are target declarations followed by a
            // tagged-target subject/verb pair ("choose target creature you
            // control" + "that creature deals damage equal to its power to
            // ..."), the oracle reads them as one sentence with the subject
            // inlined. The declarations are re-stated by the joint sentence,
            // so they carry no extra text.
            let flat = schedule.effects.flattened_default_effects();
            if flat.len() >= 2
                && flat[..flat.len() - 2].iter().all(|declaration| {
                    declaration
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_some()
                })
                && let Some(joint) =
                    describe_joint_subject_pair(&flat[flat.len() - 2], &flat[flat.len() - 1])
            {
                delayed_text = lowercase_first(&joint);
            }
        }
        if schedule.target_tag.is_some()
            && schedule.target_filter.is_none()
            && !schedule.one_shot
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::EndOfTurn
            && let Some(dies) = schedule
                .trigger
                .downcast_ref::<crate::triggers::ZoneChangeTrigger>()
            && matches!(
                dies.from,
                crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
            )
            && matches!(
                dies.to,
                crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
            )
            && !dies.this_object
            && dies.object_filter.dealt_damage_by_source_this_turn
                == Some(ironsmith_core::DamagedBySource::ThisCreature)
        {
            let mut victim = dies.object_filter.clone();
            victim.dealt_damage_by_source_this_turn = None;
            victim.zone = None;
            let victim = with_indefinite_article(strip_leading_article(
                &describe_for_each_filter(&victim),
            ));
            return format!(
                "Whenever {victim} dealt damage by that creature dies this turn, {delayed_text}"
            );
        }
        if schedule.one_shot
            && let Some(untap) = schedule
                .trigger
                .downcast_ref::<crate::triggers::AsPermanentsUntapTrigger>()
        {
            let timing = if untap.player == crate::target::PlayerFilter::You {
                "During your next untap step, as you untap your permanents".to_string()
            } else {
                format!(
                    "During {} next untap step, as they untap their permanents",
                    crate::triggers::describe_player_filter_possessive(&untap.player)
                )
            };
            return format!("{timing}, {delayed_text}");
        }
        // "whenever a player taps an Island for mana, that player adds an
        // additional {U}": a tap-for-mana trigger's mana is on top of what the
        // tapped permanent produced.
        if schedule
            .trigger
            .downcast_ref::<crate::triggers::TapForManaTrigger>()
            .is_some()
            && let [add] = schedule.effects.flattened_default_effects()
            && let Some(add) = add.downcast_ref::<crate::effects::AddManaEffect>()
        {
            // The imperative "you tap ..., add {R}" (Molten Tide) has the
            // same additive meaning as the third-person "adds".
            delayed_text = if let Some(rest) = delayed_text.strip_prefix("add ") {
                format!("add an additional {rest}")
            } else if !matches!(add.player, PlayerFilter::You | PlayerFilter::ChosenPlayer) {
                let player = describe_player_filter(&add.player);
                format!(
                    "{player} {} an additional {}",
                    player_verb(&player, "add", "adds"),
                    if add.mana.is_empty() { "{0}".to_string() } else { describe_add_mana_symbols(add) }
                )
            } else {
                delayed_text
            };
        }
        // "For as long as that Attraction is on the battlefield, whenever you
        // visit it, ...": the watcher lives while the chosen Attraction stays
        // on the battlefield and listens only to visits of that Attraction.
        if schedule.leading_duration_surface
            && matches!(
                &schedule.while_any_tagged_object_in_zone,
                Some((_, Zone::Battlefield))
            )
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::KeywordActionTrigger>()
                .is_some_and(|visit| {
                    visit.action == ironsmith_core::KeywordActionKind::VisitAttraction
                        && visit.player == PlayerFilter::You
                })
        {
            return format!(
                "For as long as that Attraction is on the battlefield, whenever you visit it, {delayed_text}"
            );
        }
        if schedule.leading_duration_surface
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::EndOfTurn
            && !schedule.start_next_turn
        {
            return format!(
                "Until end of turn, {}, {delayed_text}",
                lowercase_first(&trigger_text)
            );
        }
        if schedule.duration == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurnEnd {
            // "until the end of defending player's next turn" (Nuka-Nuke
            // Launcher): the duration is bounded by another player's turns.
            let turn_owner = match schedule.duration_player.as_ref() {
                Some(player) if *player != PlayerFilter::You => {
                    describe_possessive_player_filter(player)
                }
                _ => "your".to_string(),
            };
            return format!("Until the end of {turn_owner} next turn, {}, {delayed_text}",
                lowercase_first(&trigger_text));
        }
        if schedule.duration == ironsmith_core::DelayedTriggerDuration::WhileSourceTapped {
            return format!(
                "For as long as this creature remains tapped, {}, {delayed_text}",
                lowercase_first(&trigger_text)
            );
        }
        if schedule.duration
            == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurn
        {
            let watched_set_surface = schedule
                .target_tag
                .as_ref()
                .and(schedule.target_filter.as_ref())
                .and_then(|filter| filter.source_surface.as_ref())
                .map(crate::target::SourceReferenceSurface::display_text);
            let scoped_trigger = if let Some(surface) = watched_set_surface
                && let Some(damage) = combat_damage_to_recipient
            {
                let recipient = cleanup_decompiled_text(&damage.predicate_text_after_verb());
                format!("Whenever {surface} deals combat damage to {recipient}{this_turn_suffix}")
            } else if schedule.either_of_watched_objects
                && (schedule.target_tag.is_some() || schedule.watch_all_object_targets)
                && schedule
                    .trigger
                    .downcast_ref::<crate::triggers::DealsDamageTrigger>()
                    .is_some_and(|damage| damage.combat_only)
            {
                let noun = schedule
                    .target_filter
                    .as_ref()
                    .map(|filter| {
                        if filter.card_types.contains(&CardType::Creature) {
                            "creatures"
                        } else if filter.card_types.contains(&CardType::Artifact) {
                            "artifacts"
                        } else if filter.card_types.contains(&CardType::Enchantment) {
                            "enchantments"
                        } else if filter.card_types.contains(&CardType::Land) {
                            "lands"
                        } else {
                            "permanents"
                        }
                    })
                    .unwrap_or("permanents");
                format!("Whenever either of those {noun} deals combat damage")
            } else {
                trigger_text.clone()
            };
            return format!(
                "Until your next turn, {}, {delayed_text}",
                lowercase_first(&scoped_trigger)
            );
        }
        if schedule.one_shot
            && !schedule.start_next_turn
            && !schedule.until_end_of_turn
            && let Some(trigger) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
                .filter(|trigger| {
                    trigger.phase_type == crate::triggers::phase_step::MainPhaseType::Either
                })
        {
            return format!("{}, {delayed_text}", next_main_phase_timing(trigger));
        }
        // A one-shot first-main-phase watcher fires at the watching
        // player's next first main phase only (Plasm Capture).
        if schedule.one_shot
            && !schedule.start_next_turn
            && !schedule.until_end_of_turn
            && let Some(trigger) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
                .filter(|trigger| {
                    trigger.phase_type
                        == crate::triggers::phase_step::MainPhaseType::Precombat
                })
        {
            let player = match &trigger.player {
                crate::target::PlayerFilter::Any => "each player's".to_string(),
                crate::target::PlayerFilter::Opponent => "each opponent's".to_string(),
                player => describe_possessive_player_filter(player),
            };
            return format!("At the beginning of {player} next first main phase, {delayed_text}");
        }
        if schedule.one_shot
            && !schedule.start_next_turn
            && !schedule.until_end_of_turn
            && !schedule.until_end_of_combat
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfCleanupStepTrigger>()
                .is_some_and(|cleanup| cleanup.next)
        {
            return format!(
                "{} {}",
                capitalize_first(&delayed_text),
                lowercase_first(&trigger_text)
            );
        }
        if schedule.target_tag.is_some()
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::IsDealtDamageTrigger>()
                .is_some_and(|dealt| {
                    matches!(dealt.target.base(), ChooseSpec::Source)
                        && !dealt.excess_only
                        && !dealt.combat_only
                        && !dealt.noncombat_only
                        && dealt.minimum.is_none()
                })
        {
            return format!("Whenever that creature is dealt damage this turn, {delayed_text}");
        }
        // "Up to one target creature you control can't be blocked this turn.
        // Whenever that creature deals damage this turn, return it to its
        // owner's hand." (Niko Aris): the delayed watcher's "source" is the
        // object the earlier target declaration bound, not this ability's
        // source.
        if schedule.target_tag.as_ref().is_some_and(|tag| {
            // A synthetic inline declaration ("whenever target creature
            // deals damage this turn", Paladin of Prahv) keeps its subject.
            !tag.kind().is_helper_for(crate::tag::TagRole::Targeted)
        }) && schedule.until_end_of_turn
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::DealsDamageTrigger>()
                .is_some_and(|damage| {
                    // "Whenever this source deals damage": the bare source,
                    // any damage, any recipient.
                    damage.filter == ObjectFilter::source()
                        && damage.source_surface
                            == ironsmith_core::trigger_model::DamageSourceSurface::Filter
                        && !damage.combat_only
                        && !damage.noncombat_only
                        && damage.damaged_player.is_none()
                        && damage.during_turn.is_none()
                })
        {
            let subject = schedule
                .target_filter
                .as_ref()
                .filter(|filter| {
                    !filter.card_types.is_empty()
                        && !filter.card_types.contains(&CardType::Creature)
                })
                .map_or("that creature", |_| "that permanent");
            return format!("Whenever {subject} deals damage this turn, {delayed_text}");
        }
        if schedule.target_tag.is_some()
            && let Some(damage) = combat_damage_to_recipient
        {
            let recipient = format!(
                "{}{this_turn_suffix}",
                cleanup_decompiled_text(&damage.predicate_text_after_verb())
            );
            // Combat damage to any one player, as opposed to a named player
            // or an object.
            let any_player_recipient = schedule
                .trigger
                .downcast_ref::<crate::triggers::DealsCombatDamageToPlayerTrigger>()
                .is_some_and(|damage| damage.player == PlayerFilter::Any)
                || schedule
                    .trigger
                    .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
                    .is_some_and(|damage| damage.player == PlayerFilter::Any);
            let subject = if schedule.target_tag.as_ref().is_some_and(|tag| {
                tag.as_str() == ironsmith_core::ATTACKING_GROUP_TAG
            }) {
                "either of those creatures".to_string()
            } else if schedule
                .target_tag
                .as_ref()
                .is_some_and(|tag| tag.kind().binds_target())
                && !any_player_recipient
                && let Some(filter) = &schedule.target_filter
            {
                // A synthetic inline target declaration keeps its authored
                // subject ("Whenever target creature deals combat damage to
                // a non-Wall creature..."). A player-recipient watch instead
                // back-references a target declared by an earlier effect
                // ("Whenever that creature deals combat damage to a player").
                let mut base = filter.clone();
                base.tagged_constraints.retain(|constraint| {
                    !(constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && schedule.target_tag.as_ref().is_some_and(|tag| {
                            constraint.tag.as_str() == tag.as_str()
                                || constraint.tag.as_str() == "__it__"
                        }))
                });
                format!("target {}", strip_leading_article(&base.description()))
            } else {
                schedule
                    .target_filter
                    .as_ref()
                    .map(|filter| {
                        if filter.card_types.contains(&CardType::Creature) {
                            "that creature"
                        } else {
                            "that permanent"
                        }
                    })
                    .unwrap_or("that creature")
                    .to_string()
            };
            let duration = if schedule.until_end_of_combat {
                " this combat"
            } else {
                ""
            };
            return format!(
                "Whenever {subject} deals combat damage to {recipient}{duration}, {delayed_text}"
            );
        }
        if schedule.target_tag.is_some()
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::combat::ThisAttacksAndIsntBlockedTrigger>()
                .is_some()
        {
            let subject = schedule
                .target_filter
                .as_ref()
                .map(|filter| {
                    let mut base = filter.clone();
                    base.tagged_constraints.retain(|constraint| {
                        !(constraint.relation
                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            && schedule.target_tag.as_ref().is_some_and(|tag| {
                                constraint.tag.as_str() == tag.as_str()
                                    || constraint.tag.as_str() == "__it__"
                            }))
                    });
                    let desc = base.description();
                    format!("target {}", strip_leading_article(&desc))
                })
                .unwrap_or_else(|| "target creature".to_string());
            return format!("This turn, when {subject} attacks and isn't blocked, {delayed_text}");
        }
        if schedule.one_shot
            && !schedule.start_next_turn
            && let Some(declare) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfDeclareAttackersStepTrigger>()
        {
            let whose = if declare.player == crate::target::PlayerFilter::You {
                "your".to_string()
            } else {
                crate::triggers::describe_player_filter_possessive(&declare.player)
            };
            // "Return it to the battlefield under its owner's control tapped
            // and attacking at the beginning of that player's next declare
            // attackers step. It can't be blocked that combat." (Noctis,
            // Heir Apparent): the timing belongs to the return sentence, and
            // the follow-up names the returned object.
            if let Some((first, rest)) = delayed_text.trim_end_matches('.').split_once(". ")
                && first.contains("to the battlefield")
            {
                let whose = if whose == "that object's owner's" && first.contains("owner's control")
                {
                    "that player's".to_string()
                } else {
                    whose
                };
                let rest = rest
                    .strip_prefix("Permanent can't ")
                    .map(|tail| format!("It can't {tail}"))
                    .unwrap_or_else(|| capitalize_first(rest));
                // The follow-up's end-of-combat duration starts inside the
                // delayed step, so it lasts for that later combat.
                let rest = match rest.strip_suffix(" this combat") {
                    Some(head) => format!("{head} that combat"),
                    None => rest,
                };
                return format!(
                    "{} at the beginning of {whose} next declare attackers step. {rest}",
                    capitalize_first(first)
                );
            }
            return format!(
                "{} at the beginning of {whose} next declare attackers step",
                capitalize_first(&delayed_text)
            );
        }
        if schedule.one_shot && schedule.start_next_turn {
            if let Some(declare) = schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfDeclareAttackersStepTrigger>()
            {
                let whose = if declare.player == crate::target::PlayerFilter::You {
                    "your".to_string()
                } else {
                    crate::triggers::describe_player_filter_possessive(&declare.player)
                };
                return format!(
                    "{} at the beginning of the declare attackers step on {whose} next turn",
                    capitalize_first(&delayed_text)
                );
            }
            // The end step of a player an earlier instruction singled out:
            // the watcher's player is a back-reference, never a named or
            // quantified player.
            if end_step_watcher.is_some_and(|end_step| match &end_step.player {
                PlayerFilter::TaggedPlayer(tag) => tag.as_str() != "enchanted",
                PlayerFilter::DamagedPlayer
                | PlayerFilter::EffectController
                | PlayerFilter::Specific(_)
                | PlayerFilter::MostLifeTied
                | PlayerFilter::LowestLifeTied
                | PlayerFilter::MostCardsInHand
                | PlayerFilter::CardsInHandAtLeastMoreThanYou { .. }
                | PlayerFilter::HasMoreLifeThanYou { .. }
                | PlayerFilter::OpponentWithMoreControlledObjectsThan { .. }
                | PlayerFilter::ControlsMost { .. }
                | PlayerFilter::ControlsFewestTied { .. }
                | PlayerFilter::OwnsMatchingObject { .. }
                | PlayerFilter::ControlsMatchingObject { .. }
                | PlayerFilter::WithMatchingAttachments { .. }
                | PlayerFilter::MostLifeTiedAmong { .. }
                | PlayerFilter::QuantityGreaterThanPlayer { .. }
                | PlayerFilter::OpponentOf(_)
                | PlayerFilter::PlayerToLeftOf(_)
                | PlayerFilter::MaxSpeed { .. }
                | PlayerFilter::CastCardTypeThisTurn(_)
                | PlayerFilter::TurnHistory(_)
                | PlayerFilter::AttackedBySourceThisTurn
                | PlayerFilter::WasDealtDamageBySourceThisGame { .. }
                | PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. }
                | PlayerFilter::LostLifeThisTurn { .. }
                | PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. }
                | PlayerFilter::ChosenPlayer
                | PlayerFilter::IteratedPlayer
                | PlayerFilter::Target(_)
                | PlayerFilter::AliasedTarget(_)
                | PlayerFilter::Excluding { .. }
                | PlayerFilter::AliasedOwnerOf(_)
                | PlayerFilter::AliasedControllerOf(_) => true,
                _ => false,
            }) {
                return format!(
                    "At the beginning of the end step of that player's next turn, {delayed_text}"
                );
            }
            // Armed from the next turn on: unlike "your next end step", this
            // never fires at this turn's end step (Kav Landseeker).
            if your_end_step_watcher {
                return format!(
                    "At the beginning of the end step on your next turn, {delayed_text}"
                );
            }
            if your_upkeep_watcher {
                return format!("At the beginning of your next upkeep, {delayed_text}");
            }
            if upkeep_watcher.is_some() {
                return describe_next_turn_upkeep_delayed_instruction(schedule, &delayed_text);
            }
            return format!("At the beginning of the next end step, {delayed_text}");
        }
        if schedule.one_shot
            && (schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>()
                .is_some_and(|end_step| {
                    end_step.player == crate::target::PlayerFilter::Any
                        && end_step.surface == ironsmith_core::trigger_model::EndStepSurface::Each
                })
            )
        {
            // A short delayed cleanup that refers back to an object, or a
            // single typed destroy instruction, reads action-first in Oracle:
            // "Sacrifice it at ..." / "Destroy all permanents at ...".
            // Independent compound payloads keep timing-first wording.
            let delayed_lower = delayed_text.to_ascii_lowercase();
            let single_clause = !delayed_lower.contains(". ");
            let back_references = delayed_lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
                .any(|word| word == "it" || word == "them")
                || delayed_lower.contains("that creature")
                || delayed_lower.contains("those creatures");
            let delayed_effects = schedule.effects.flattened_default_effects();
            let is_single_destroy_instruction = matches!(
                delayed_effects,
                [effect]
                    if structural_unwrap_render_wrappers(effect)
                        .downcast_ref::<crate::effects::DestroyEffect>()
                        .is_some()
            );
            let is_single_phase_out_instruction = matches!(
                delayed_effects,
                [effect]
                    if structural_unwrap_render_wrappers(effect)
                        .downcast_ref::<crate::effects::PhaseOutEffect>()
                        .is_some()
            );
            // "return it ... at the beginning of the next end step. That
            // creature is a black Zombie ...": the timing closes the return
            // sentence and the returned permanent's characteristics follow.
            if let [returned, characteristics] = delayed_effects
                && let Some(returned_tag) = wrapped_effect_tag(returned)
                && structural_unwrap_render_wrappers(returned)
                    .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
                    .is_some_and(|move_to_zone| move_to_zone.zone == Zone::Battlefield)
                && structural_unwrap_render_wrappers(characteristics)
                    .downcast_ref::<crate::effects::ApplyContinuousEffect>()
                    .and_then(|apply| apply.target_spec.as_ref())
                    .is_some_and(|spec| matches!(spec.base(), ChooseSpec::Tagged(tag) if tag == returned_tag))
                && let Some((return_text, rest)) = delayed_text.split_once(". ")
                && back_references
            {
                return format!(
                    "{} at the beginning of the next end step. {}",
                    capitalize_first(return_text),
                    capitalize_first(rest)
                );
            }
            // A trailing ", except for ..." exception closes the affected set;
            // the timing then leads instead of following the exception.
            if ((single_clause && back_references)
                || is_single_destroy_instruction
                || is_single_phase_out_instruction)
                && !delayed_lower.contains(". ignore this effect ")
            {
                return format!(
                    "{} at the beginning of the next end step",
                    capitalize_first(&delayed_text)
                );
            }
            return format!("At the beginning of the next end step, {delayed_text}");
        }
        if schedule.one_shot
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::EndOfCombatTrigger>()
                .is_some()
        {
            // When a delayed sacrifice is followed by a result branch, the
            // permanent's controller is the actor of both the sacrifice and
            // the "If the player does" antecedent. Rendering the schedule as
            // an imperative otherwise changes that actor to the ability's
            // controller ("sacrifice ... If you do").
            for noun in ["creature", "permanent"] {
                for result_surface in ["If it happened", "If you do"] {
                    let prefix = format!(
                        "sacrifice that {noun}. {result_surface}, that player "
                    );
                    if let Some(follow_up) = delayed_text.strip_prefix(&prefix) {
                        let follow_up = normalize_you_verb_phrase(follow_up);
                        return format!(
                            "that {noun}'s controller sacrifices it at end of combat. If the player does, they {follow_up}"
                        );
                    }
                }
            }
            // A registration that expires at end of turn is "this turn's
            // next end of combat" (Gaze of the Gorgon), never a later turn's.
            if schedule.until_end_of_turn {
                return format!("At this turn's next end of combat, {delayed_text}");
            }
            // Short back-referencing cleanups read as a suffix in oracle:
            // "destroy that creature at end of combat".  Longer payloads keep
            // the explicit "At this turn's next end of combat, ..." prefix.
            let delayed_lower = delayed_text.to_ascii_lowercase();
            let single_clause = !delayed_lower.contains(". ")
                && !delayed_lower.contains(" and ")
                && !delayed_lower.contains(", then");
            let back_references = delayed_lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
                .any(|word| word == "it")
                || delayed_lower.contains("that creature")
                // "Sacrifice those tokens at end of combat" (Shredder,
                // Phantom Steed): the created tokens' delayed cleanup.
                || matches!(
                    delayed_lower.as_str(),
                    "sacrifice those permanents"
                        | "sacrifice those tokens"
                        | "sacrifice that token"
                        | "sacrifice them"
                )
                || delayed_lower.contains("this creature");
            if single_clause && back_references {
                return format!("{delayed_text} at end of combat");
            }
            return format!("At this turn's next end of combat, {delayed_text}");
        }
        if schedule.one_shot && your_end_step_watcher {
            // A single instruction on a back-referenced card or permanent
            // reads action-first: "Sacrifice it at the beginning of your next
            // end step", "put that card onto the battlefield under your
            // control at the beginning of your next end step". Demonstrative
            // object nouns and compound or conditional payloads keep the
            // timing first ("At the beginning of your next end step, exile
            // that creature").
            let delayed_lower = delayed_text.to_ascii_lowercase();
            let single_clause = !delayed_lower.contains(" unless ");
            let card_back_reference = delayed_lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
                .any(|word| word == "it")
                || delayed_lower.contains("that card");
            if single_clause && card_back_reference {
                return format!(
                    "{} at the beginning of your next end step",
                    capitalize_first(&delayed_text)
                );
            }
            return format!("At the beginning of your next end step, {delayed_text}");
        }
        if schedule.one_shot
            && (schedule.target_tag.is_some() || schedule.watch_all_object_targets)
            && match schedule.trigger.event_kind() {
                Some(crate::triggers::TriggerEventKind::Dies) => true,
                // "When this creature is put into a graveyard" (Saffi
                // Eriksdotter): the watched card is named as a creature.
                Some(crate::triggers::TriggerEventKind::PutIntoGraveyard) => schedule
                    .trigger
                    .downcast_ref::<crate::triggers::ZoneChangeTrigger>()
                    .is_some_and(|zone_change| {
                        zone_change.object_filter.card_types.as_slice() == [CardType::Creature]
                    }),
                _ => false,
            }
        {
            if let Some(filter) = &schedule.target_filter
                && filter.demonstrative_antecedent_surface().is_some()
            {
                let mut base = filter.clone();
                base.zone = None;
                base.set_demonstrative_antecedent_surface(None);
                base.tagged_constraints.retain(|constraint| {
                    !(constraint.relation
                        == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && schedule.target_tag.as_ref().is_some_and(|tag| {
                            constraint.tag.as_str() == tag.as_str()
                                || constraint.tag.as_str() == "__it__"
                        }))
                });
                let subject = if base.controller.as_ref() == Some(&PlayerFilter::NotYou) {
                    let mut uncontrolled = base.clone();
                    uncontrolled.controller = None;
                    let described = describe_for_each_filter(&uncontrolled);
                    format!("{} you don't control", strip_leading_article(&described))
                } else {
                    let described = describe_for_each_filter(&base);
                    strip_leading_article(&described).to_string()
                };
                return format!("When the {subject} dies this turn, {delayed_text}");
            }
            if schedule
                .target_tag
                .as_ref()
                .is_some_and(|tag| tag.kind().binds_target())
                && let Some(filter) = &schedule.target_filter
            {
                let mut base = filter.clone();
                base.zone = None;
                // The destination graveyard is a trigger condition, not a
                // targeting restriction on the permanent chosen now.
                base.owner = None;
                base.tagged_constraints.retain(|constraint| {
                    !(constraint.relation
                        == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && schedule.target_tag.as_ref().is_some_and(|tag| {
                            constraint.tag.as_str() == tag.as_str()
                                || constraint.tag.as_str() == "__it__"
                        }))
                });
                // "When another target creature dies this turn" (Adarkar
                // Valkyrie): "other" leads the target phrase.
                let another = std::mem::take(&mut base.other);
                let subject = format!(
                    "{}target {}",
                    if another { "another " } else { "" },
                    strip_leading_article(&describe_for_each_filter(&base))
                );
                let event = if filter.owner == Some(crate::target::PlayerFilter::You) {
                    "is put into your graveyard"
                } else {
                    "dies"
                };
                return format!("When {subject} {event} this turn, {delayed_text}");
            }
            if let Some(filter) = &schedule.target_filter
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str() == ironsmith_core::FOUGHT_THIS_WAY_TAG
                })
            {
                // "Whenever a creature that fought this way dies this turn"
                // (T'Pring, Never Parted).
                let mut base = filter.clone();
                base.zone = None;
                base.tagged_constraints.retain(|constraint| {
                    constraint.tag.as_str() != ironsmith_core::FOUGHT_THIS_WAY_TAG
                });
                let subject = with_indefinite_article(&describe_for_each_filter(&base));
                return format!(
                    "Whenever {subject} that fought this way dies this turn, {delayed_text}"
                );
            }
            if let Some(filter) = &schedule.target_filter {
                // Only a permanent dies, so its battlefield zone is implicit.
                let mut base = filter.clone();
                if base.zone == Some(Zone::Battlefield) {
                    base.zone = None;
                }
                let subject = with_indefinite_article(&describe_for_each_filter(&base));
                return format!(
                    "When {subject} dealt damage this way dies this turn, {delayed_text}"
                );
            }
            return format!("When that creature dies this turn, {delayed_text}");
        }
        if schedule.target_tag.is_some()
            && schedule.trigger.event_kind()
                == Some(crate::triggers::TriggerEventKind::LeavesBattlefield)
        {
            let subject = schedule
                .target_filter
                .as_ref()
                .map(|filter| {
                    let mut base = filter.clone();
                    base.tagged_constraints.retain(|constraint| {
                        !(constraint.relation
                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            && schedule.target_tag.as_ref().is_some_and(|tag| {
                                constraint.tag.as_str() == tag.as_str()
                                    || constraint.tag.as_str() == "__it__"
                            }))
                    });
                    let desc = base.description();
                    format!("that {}", strip_leading_article(&desc))
                })
                .unwrap_or_else(|| "that permanent".to_string());
            let duration = if schedule.until_end_of_turn {
                " this turn"
            } else {
                ""
            };
            return format!("When {subject} leaves the battlefield{duration}, {delayed_text}");
        }
        // A one-shot this-turn watch on your next attack fires once: "When
        // you next attack this turn, ..." (All-Out Assault).
        if schedule.one_shot
            && schedule.until_end_of_turn
            && !schedule.start_next_turn
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::AttacksTrigger>()
                .is_some_and(|attacks| {
                    // "Whenever you attack": one or more creatures you
                    // control, with no further restriction.
                    let mut attackers = attacks.filter.clone();
                    attackers.zone = None;
                    let mut plain = ObjectFilter::creature().controlled_by(PlayerFilter::You);
                    plain.zone = None;
                    attacks.one_or_more
                        && attacks.min_total_attackers == 1
                        && attacks.max_total_attackers.is_none()
                        && attacks.aggregate_constraint.is_none()
                        && !attacks.per_attacking_player
                        && attackers == plain
                })
        {
            return format!("When you next attack this turn, {delayed_text}");
        }
        if matches!(
            trigger_lead,
            Some(crate::triggers::TriggerLead::When | crate::triggers::TriggerLead::Whenever)
        ) {
            // A this-turn delayed watch prints its window on the trigger
            // ("Whenever a nontoken creature ... enters this turn, ...").
            let duration = if schedule.until_end_of_turn
                && !schedule.start_next_turn
                && !names_this_turn
                && this_turn_suffix.is_empty()
            {
                " this turn"
            } else {
                ""
            };
            return format!("{trigger_text}{duration}, {delayed_text}");
        }
        // A recurring (non-one-shot) delayed upkeep trigger with no expiry
        // fires at each of your upkeeps for the rest of the game (Cyclopean
        // Tomb).
        if !schedule.one_shot
            && schedule.duration == ironsmith_core::DelayedTriggerDuration::Forever
            && !schedule.until_end_of_turn
            && !schedule.until_end_of_combat
            && schedule
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
                .is_some_and(|upkeep| upkeep.player == PlayerFilter::You)
            && trigger_lower == "at the beginning of your upkeep"
        {
            return format!(
                "At the beginning of each of your upkeeps for the rest of the game, {delayed_text}"
            );
        }
        if trigger_lead == Some(crate::triggers::TriggerLead::At) {
            return format!("{trigger_text}, {delayed_text}");
        }
        return format!("At {}, {delayed_text}", lowercase_first(&trigger_text));
    }
    if let Some(exile_instead) =
        effect.downcast_ref::<crate::effects::ExileInsteadOfGraveyardEffect>()
    {
        let graveyard_owner = describe_possessive_player_filter(&exile_instead.player);
        return format!(
            "If a card would be put into {graveyard_owner} graveyard from anywhere this turn, exile that card instead"
        );
    }
    if let Some(local) = effect.downcast_ref::<crate::effects::LocalRewriteEffect>() {
        let base = describe_effect(&local.effect);
        let followups = local
            .zone_replacements
            .iter()
            .map(|register| {
                if let Some(followup) = describe_countered_spell_exile_replacement_followup(
                    &local.effect,
                    register,
                ) {
                    return followup;
                }
                if let Some(followup) =
                    describe_tagged_die_exile_replacement_followup(&local.effect, register)
                {
                    return followup;
                }
                let referent = "it".to_string();
                if register.from_zone == Some(Zone::Stack)
                    && register.to_zone == Some(Zone::Graveyard)
                {
                    return format!(
                        "If {referent} is countered this way, it goes to {:?} instead of graveyard",
                        register.replacement_zone
                    )
                    .to_ascii_lowercase();
                }

                let from = register
                    .from_zone
                    .map(|zone| format!(" from {zone:?}"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let to = register
                    .to_zone
                    .map(|zone| format!(" into {zone:?}"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let replacement = format!("{:?}", register.replacement_zone).to_ascii_lowercase();
                if register.optional {
                    format!(
                        "If {referent} would go{from}{to}, you may put it into {replacement} instead"
                    )
                } else {
                    format!("If {referent} would go{from}{to}, it goes to {replacement} instead")
                }
            })
            .collect::<Vec<_>>();
        if followups.is_empty() {
            return base;
        }
        return format!("{base}. {}", followups.join(". "));
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterZoneReplacementEffect>() {
        // Resolving-spell destination replacements (Goliath Daydreamer, Lilah).
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && matches!(register.mode, crate::effects::ReplacementApplyMode::OneShot)
            && !register.optional
            && matches!(register.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
        {
            let with_counters = match register.counters.as_slice() {
                [] => String::new(),
                [(counter, 1)] => format!(" with a {} counter on it", counter.description()),
                [(counter, count)] => format!(
                    " with {} {} counters on it",
                    small_number_word(*count).unwrap_or_else(|| count.to_string()),
                    counter.description()
                ),
                _ => String::new(),
            };
            match register.linked_exile_follow_up {
                Some(ironsmith_core::LinkedExileFollowUp::BecomePlotted) => {
                    return format!(
                        "Exile that spell{with_counters} instead of putting it into your graveyard as it resolves. If you do, it becomes plotted"
                    );
                }
                Some(ironsmith_core::LinkedExileFollowUp::GainSuspendIfMissing) => {
                    return format!(
                        "Exile that card{with_counters} instead of putting it into your graveyard as it resolves. Then if the exiled card doesn't have suspend, it gains suspend"
                    );
                }
                None if register.counters.len() <= 1 => {
                    return format!(
                        "Exile that card{with_counters} instead of putting it into your graveyard as it resolves"
                    );
                }
                _ => {}
            }
        }
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && matches!(register.mode, crate::effects::ReplacementApplyMode::OneShot)
            && !register.optional
            && register.counters.is_empty()
            && matches!(register.target.base(), ChooseSpec::Tagged(_))
            && register.linked_exile_follow_up
                == Some(ironsmith_core::LinkedExileFollowUp::ReturnToHandAtNextEndStep)
        {
            return "Exile that card instead of putting it into your graveyard as it resolves. If you do, return it to your hand at the beginning of the next end step"
                .to_string();
        }
        if register.from_zone == Some(Zone::Battlefield)
            && register.to_zone.is_none()
            && register.replacement_zone == Zone::Exile
            && matches!(
                register.mode,
                crate::effects::ReplacementApplyMode::Resolution
            )
            && !register.optional
            && register.counters.is_empty()
        {
            let target = describe_choose_spec(&register.target);
            return format!(
                "If {target} would leave the battlefield, exile it instead of putting it anywhere else"
            );
        }
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && matches!(
                register.mode,
                crate::effects::ReplacementApplyMode::OneShot
                    | crate::effects::ReplacementApplyMode::UntilEndOfTurn
            )
            && !register.optional
            && register.counters.is_empty()
            && matches!(register.target.base(), ChooseSpec::Tagged(_))
        {
            return "If that spell would be put into a graveyard, exile it instead".to_string();
        }
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Library
            && !register.optional
            && register.counters.is_empty()
            && matches!(register.target.base(), ChooseSpec::Tagged(_))
            && let Some(placement) = register.library_placement
        {
            let position = match placement {
                ironsmith_core::ZoneReplacementLibraryPlacement::Top => "on top of",
                ironsmith_core::ZoneReplacementLibraryPlacement::Bottom => "on the bottom of",
                ironsmith_core::ZoneReplacementLibraryPlacement::TopOrBottom => {
                    "on the top or bottom of"
                }
            };
            return format!(
                "If that spell would be put into a graveyard, put it {position} its owner's library instead"
            );
        }
        let mut target = describe_choose_spec(&register.target);
        // Only creatures and planeswalkers die (CR 700.4); a bare pronoun
        // for the object that would die reads "that creature" in Oracle
        // ("If that creature would die this turn, exile it instead").
        if target == "it"
            && register.from_zone == Some(Zone::Battlefield)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && !register.optional
        {
            target = "that creature".to_string();
        }
        if target == "that creature"
            && register.from_zone == Some(Zone::Battlefield)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && !register.optional
            && register.counters.is_empty()
            && matches!(
                register.mode,
                crate::effects::ReplacementApplyMode::OneShot
                    | crate::effects::ReplacementApplyMode::UntilEndOfTurn
            )
        {
            return "If that creature would die this turn, exile it instead".to_string();
        }
        let from = register
            .from_zone
            .map(|zone| format!(" from {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let to = register
            .to_zone
            .map(|zone| format!(" into {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::OneShot
            | crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            crate::effects::ReplacementApplyMode::Resolution => "",
        };
        let replacement = format!("{:?}", register.replacement_zone).to_ascii_lowercase();
        if register.optional {
            return format!(
                "If {target} would go{from}{to}{duration}, you may put it into {replacement} instead"
            );
        }
        return format!(
            "If {target} would go{from}{to}{duration}, it goes to {replacement} instead"
        );
    }
    if let Some(register)=effect.downcast_ref::<crate::effects::RegisterEventReplacementEffect>() {
        return ironsmith_core::semantic_audit::retained("RegisterEventReplacementEffect",&register.display,register);
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterDrawReplacementEffect>() {
        // An audit reads the player, replaced event, duration and substitute
        // program below, never the authored sentence.
        if let Some(display) = ironsmith_core::semantic_audit::authored(register.display.as_deref()) {
            return display.to_string();
        }
        let player = if let Some(target) = &register.player_target {
            describe_choose_spec(target)
        } else if register.player == PlayerFilter::IteratedPlayer {
            "they".to_string()
        } else {
            describe_player_filter(&register.player)
        };
        // Stunning Reversal replaces the next game loss, not a draw.
        let event = if register.lose_game { "lose the game" } else { "draw a card" };
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::OneShot
            | crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            crate::effects::ReplacementApplyMode::Resolution => "",
        };
        if !register.lose_game
            && let Some(replacement) = describe_draw_replacement_exile_top_play(
                &register.player,
                &register.replacement_effects,
            )
        {
            return format!(
                "The next time {player} would {event}{duration}, instead {replacement}"
            );
        }
        let replacement = lowercase_first(&describe_effect_list(&register.replacement_effects));
        // A window-bounded replacement applies to every matching draw in the
        // window, not only the next one (Plagiarize).
        let window = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => Some("Until end of turn"),
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => Some("Until your next turn"),
            _ => None,
        };
        if let Some(window) = window
            && !register.lose_game
        {
            // Another player's draw replaced by your single draw is the
            // redirect shape: the drawer skips that draw and you draw.
            let redirect = register.player_target.is_some()
                && match register.replacement_effects.as_slice() {
                    [only] => only
                        .downcast_ref::<crate::effects::DrawCardsEffect>()
                        .is_some_and(|draw| {
                            matches!(draw.player, PlayerFilter::You)
                                && matches!(draw.count.unhinted(), crate::effect::Value::Fixed(1))
                        }),
                    _ => false,
                };
            if redirect {
                return format!(
                    "{window}, if {player} would {event}, instead that player skips that draw and you draw a card"
                );
            }
            return format!("{window}, if {player} would {event}, instead {replacement}");
        }
        return format!(
            "The next time {player} would {event}{duration}, instead {replacement}"
        );
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterManaSpendPermissionEffect>() {
        // An audit reads the typed permission and its duration.
        if !ironsmith_core::semantic_audit::semantic_audit_active() {
            return register.display.clone();
        }
        // "For one spell this turn, you may spend mana as though it were mana
        // of any type to pay that spell's mana cost" (North Star): the
        // single-use scope names its own window.
        if matches!(register.permission.scope, ironsmith_core::ManaSpendScope::OneSpellCast) {
            let permission = crate::compiled_text::audit_readings::mana_spend_permission_for_scope(
                &register.permission,
                " to pay that spell's mana cost",
            );
            return format!("For one spell this turn, {}", lowercase_first(&permission));
        }
        let permission =
            crate::compiled_text::audit_readings::mana_spend_permission(&register.permission);
        return match register.until {
            Until::Forever => permission,
            ref until => format!(
                "{}, {}",
                capitalize_first(&describe_until(until)),
                lowercase_first(&permission)
            ),
        };
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterManaRewriteEffect>() {
        // An audit reads the typed rewrite and its duration; a targeted
        // rewrite has no structural reader and reports its fields.
        let rewrite = crate::compiled_text::audit_readings::mana_output_rewrite(&register.rule);
        // A targeted rewrite's tapped source is its target: "If target Plains
        // is tapped for mana, it produces colorless mana instead of white
        // mana" (Quarum Trench Gnomes).
        let targeted = register.target.as_ref().and_then(|target| {
            if register.rule.controller.is_some() || !register.rule.tapped_for_mana {
                return None;
            }
            let (_, rest) = rewrite.split_once(" is tapped for mana, it produces ")?;
            Some(format!(
                "If {} is tapped for mana, it produces {rest}",
                describe_choose_spec(target)
            ))
        });
        // A targeted rewrite reads its typed target ("target Plains", Quarum
        // Trench Gnomes) in compiled text too.
        if targeted.is_none()
            && (!ironsmith_core::semantic_audit::semantic_audit_active() || register.target.is_some())
        {
            return ironsmith_core::semantic_audit::retained(
                "RegisterManaRewriteEffect",
                &register.display,
                register,
            );
        }
        let rewrite = targeted.unwrap_or(rewrite);
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::OneShot
            | crate::effects::ReplacementApplyMode::UntilEndOfTurn => "Until end of turn, ",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => "Until your next turn, ",
            crate::effects::ReplacementApplyMode::Resolution => "",
        };
        return if duration.is_empty() {
            rewrite
        } else {
            format!("{duration}{}", lowercase_first(&rewrite))
        };
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterManaReplacementEffect>() {
        let source = register.source_filter.description();
        let mana = register
            .replacement_mana
            .iter()
            .copied()
            .map(describe_mana_symbol)
            .collect::<Vec<_>>()
            .join("");
        let prefix = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => "Until end of turn, if ",
            crate::effects::ReplacementApplyMode::OneShot => "The next time ",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => "Until your next turn, if ",
            crate::effects::ReplacementApplyMode::Resolution => "If ",
        };
        if matches!(register.source_filter.controller, Some(PlayerFilter::You)) {
            return format!(
                "{prefix}you tap {source} for mana, it produces {mana} instead of any other type"
            );
        }
        return format!(
            "{prefix}{source} is tapped for mana, it produces {mana} instead of any other type"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterDamageCounterReplacementEffect>()
    {
        let duration = match register.expiry {
            crate::effects::RegisteredReplacementExpiry::EndOfTurn => "this turn",
            crate::effects::RegisteredReplacementExpiry::YourNextTurn => "until your next turn",
            crate::effects::RegisteredReplacementExpiry::YourNextUpkeep => {
                "until your next upkeep"
            }
        };
        let counter = with_indefinite_article(&format!(
            "{} counter",
            register.counter_type.description()
        ));
        return format!(
            // The deciding player elects the whole replacement ("target
            // opponent may choose that for each 1 damage ...", Soul Echo).
            "choose that for each 1 damage that would be dealt to {} {duration}, you remove {counter} from {} instead",
            describe_player_filter(&register.player),
            describe_choose_spec(&register.object)
        );
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterDamageMultiplierEffect>() {
        let mut base = register.source_filter.clone();
        base.controller = None;
        // "the next time that creature would deal combat damage" (Impulsive
        // Maneuvers): a source fixed to a referenced object.
        let tagged_reference = matches!(
            register.source_filter.tagged_constraints.as_slice(),
            [constraint] if constraint.relation
                == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && {
            let mut bare = base.clone();
            bare.tagged_constraints.clear();
            bare.set_demonstrative_antecedent_surface(None);
            if bare.card_types.as_slice() == [CardType::Creature] {
                bare.card_types.clear();
            }
            bare == ObjectFilter::default()
        };
        let source = if tagged_reference {
            match register.source_filter.demonstrative_antecedent_surface() {
                Some(ironsmith_core::DemonstrativeAntecedentSurface::Creature) => {
                    "that creature".to_string()
                }
                // "Choose target creature. Until your next turn, if that
                // creature would deal ..." (Jeska): the reference keeps the
                // referenced object's creature type.
                _ if register.source_filter.card_types.as_slice() == [CardType::Creature] => {
                    "that creature".to_string()
                }
                Some(ironsmith_core::DemonstrativeAntecedentSurface::Permanent) => {
                    "that permanent".to_string()
                }
                _ => "that source".to_string(),
            }
        } else if base == ObjectFilter::default() {
            match &register.source_filter.controller {
                None => "a source".to_string(),
                Some(PlayerFilter::You) => "a source you control".to_string(),
                Some(PlayerFilter::Opponent) => "a source an opponent controls".to_string(),
                Some(player) => format!("a source controlled by {}", describe_player_filter(player)),
            }
        } else {
            // An unzoned, untyped filter ("a red source you control") also
            // matches spells; the generic description says "permanent".
            let desc = register.source_filter.description();
            if register.source_filter.zone.is_none()
                && register.source_filter.card_types.is_empty()
                && register.source_filter.subtypes.is_empty()
            {
            }
            with_indefinite_article(strip_leading_article(&desc))
        };
        let recipient = match (&register.target_player_filter, &register.target_object_filter) {
            (Some(PlayerFilter::Any), Some(object)) if *object == ObjectFilter::permanent() => "a permanent or player".to_string(),
            (Some(player), None) => describe_player_filter(player),
            (None, Some(object)) => with_indefinite_article(strip_leading_article(&object.description())),
            (Some(player), Some(object)) => format!("{} or {}", object.description(), describe_player_filter(player)),
            (None, None) => "no recipients".to_string(),
        };
        // Any player and any object: every damage recipient, so the
        // instruction names none ("would deal combat damage this turn").
        let any_recipient = matches!(
            (&register.target_player_filter, &register.target_object_filter),
            (Some(PlayerFilter::Any), Some(object)) if *object == ObjectFilter::default()
        );
        let damage = if register.combat_only { "combat damage" } else if register.noncombat_only { "noncombat damage" } else { "damage" };
        let multiplier = match register.factor { 2 => "double".to_string(), 3 => "triple".to_string(), n => format!("{n} times") };
        // A one-shot replacement expires at cleanup if unused.
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn
            | crate::effects::ReplacementApplyMode::OneShot => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            _ => "",
        };
        let prefix = if matches!(register.mode, crate::effects::ReplacementApplyMode::OneShot) { "The next time" } else { "If" };
        let threshold = register
            .minimum
            .map(|minimum| format!("{minimum} or more "))
            .unwrap_or_default();
        let repeated = match (&register.target_player_filter, &register.target_object_filter) {
            (Some(_), Some(_)) => "that permanent or player",
            (Some(_), None) => "that player",
            _ => "that permanent",
        };
        match register.amount_override {
            Some(ironsmith_core::AmountModifierSpec::SetTo(amount)) => {
                return format!("{prefix} {source} would deal {threshold}{damage} to {recipient}{duration}, it deals {amount} {damage} to {repeated} instead");
            }
            Some(ironsmith_core::AmountModifierSpec::Half { round_up }) => {
                let rounding = if round_up { "up" } else { "down" };
                return format!("{prefix} {source} would deal {threshold}{damage} to {recipient}{duration}, it deals half that damage, rounded {rounding}, to {repeated} instead");
            }
            Some(ironsmith_core::AmountModifierSpec::Add(amount)) => {
                return format!("{prefix} {source} would deal {threshold}{damage} to {recipient}{duration}, it deals that much damage plus {amount} instead");
            }
            Some(ironsmith_core::AmountModifierSpec::Subtract(amount)) => {
                return format!("{prefix} {source} would deal {threshold}{damage} to {recipient}{duration}, it deals that much damage minus {amount} to {repeated} instead");
            }
            Some(ironsmith_core::AmountModifierSpec::Multiply(_))
            | Some(ironsmith_core::AmountModifierSpec::AllButOne)
            | None => {}
        }
        if any_recipient && register.amount_override.is_none() {
            return format!("{prefix} {source} would deal {threshold}{damage}{duration}, it deals {multiplier} that damage instead");
        }
        // "Until your next turn, if that creature would deal combat damage
        // to one of your opponents, it deals triple that damage to that
        // player instead." (Jeska): a lasting shield leads with its
        // duration, as the sibling damage replacements do.
        if matches!(register.mode, crate::effects::ReplacementApplyMode::UntilYourNextTurn)
            && register.amount_override.is_none()
        {
            let recipient = match (&register.target_player_filter, &register.target_object_filter) {
                (Some(PlayerFilter::Opponent), None) => "one of your opponents".to_string(),
                _ => recipient,
            };
            return format!("Until your next turn, if {source} would deal {threshold}{damage} to {recipient}, it deals {multiplier} that damage to {repeated} instead");
        }
        return format!("{prefix} {source} would deal {threshold}{damage} to {recipient}{duration}, it deals {multiplier} that damage instead");
    }
    if let Some(register) = effect.downcast_ref::<crate::effects::RegisterDamageAdditionEffect>() {
        let mut base = register.source_filter.clone();
        base.controller = None;
        let source = if base == ObjectFilter::default() {
            match &register.source_filter.controller {
                None => "a source".to_string(),
                Some(PlayerFilter::You) => "a source you control".to_string(),
                Some(PlayerFilter::Opponent) => "a source an opponent controls".to_string(),
                Some(player) => format!("a source controlled by {}", describe_player_filter(player)),
            }
        } else {
            // An untyped damage source is any source ("a red source you
            // control"), not only a permanent.
            let desc = register.source_filter.description_with_default_noun("source");
            with_indefinite_article(strip_leading_article(&desc))
        };
        let recipient = match (&register.target_player_filter, &register.target_object_filter) {
            (Some(PlayerFilter::Any), Some(object)) if *object == ObjectFilter::permanent() => "a permanent or player".to_string(),
            (Some(player), None) => describe_player_filter(player),
            (None, Some(object)) => with_indefinite_article(strip_leading_article(&object.description())),
            (Some(player), Some(object)) => format!("{} or {}", object.description(), describe_player_filter(player)),
            (None, None) => "no recipients".to_string(),
        };
        let damage = if register.noncombat_only { "noncombat damage" } else { "damage" };
        let bonus = describe_value(&register.delta);
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            _ => "",
        };
        let prefix = if matches!(register.mode, crate::effects::ReplacementApplyMode::OneShot) { "The next time" } else { "If" };
        return format!("{prefix} {source} would deal {damage} to {recipient}{duration}, it deals that much damage plus {bonus} instead");
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterTokenCreationMultiplierEffect>()
    {
        let prefix = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => "Until end of turn, if ",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => "Until your next turn, if ",
            crate::effects::ReplacementApplyMode::OneShot => "The next time ",
            crate::effects::ReplacementApplyMode::Resolution => "If ",
        };
        let controller = match &register.controller {
            PlayerFilter::You => "your control".to_string(),
            player => format!("the control of {}", describe_player_filter(player)),
        };
        let many = match register.factor {
            2 => "twice".to_string(),
            3 => "three times".to_string(),
            other => format!("{other} times"),
        };
        return format!(
            "{prefix}one or more tokens would be created under {controller}, {many} that many of those tokens are created instead"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterCounterPlacementReplacementEffect>()
    {
        let counters = register
            .counter_type
            .map(|counter_type| format!("{} counters", describe_counter_type(counter_type)))
            .unwrap_or_else(|| "counters".to_string());
        let mut subject_filter = register.filter.clone();
        subject_filter.zone = None;
        let subject = subject_filter.describe();
        let subject = if subject.indefinite_article() == Some("a") {
            subject.into_text()
        } else {
            format!("a {}", subject.text())
        };
        let bonus = match register.additional {
            1 => "one".to_string(),
            2 => "two".to_string(),
            3 => "three".to_string(),
            other => other.to_string(),
        };
        let prefix = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => "Until end of turn, if ",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => "Until your next turn, if ",
            crate::effects::ReplacementApplyMode::OneShot => "The next time ",
            crate::effects::ReplacementApplyMode::Resolution => "If ",
        };
        if register.actor.is_none() {
            let added = if register.counter_type.is_none() {
                "of each of those kinds of counters".to_string()
            } else { counters.clone() };
            return format!(
                "{prefix}one or more {counters} would be put on {subject}, that many plus {bonus} {added} are put on that permanent instead"
            );
        }
        let actor = describe_player_filter(register.actor.as_ref().unwrap());
        return format!(
            "{prefix}{actor} would put one or more {counters} on {subject}, put that many plus {bonus} {counters} on it instead"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterEnterUnderControlReplacementEffect>()
    {
        let mut filter = register.filter.clone();
        filter.zone = None;
        let controller = filter.controller.take();
        let subject = filter.description();
        let subject = format!("a {subject}");
        let control = controller.map(|player| {
            format!(" under {} control", describe_possessive_player_filter(&player))
        }).unwrap_or_default();
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            _ => "",
        };
        let prefix = if matches!(register.mode, crate::effects::ReplacementApplyMode::OneShot) {
            "The next time"
        } else { "If" };
        // "Each token that would be created under an opponent's control this
        // turn is created under your control instead." (Crafty Cutpurse)
        if prefix == "If" && filter.token && subject == "a token" {
            return format!(
                "Each token that would be created{control}{duration} is created under your control instead"
            );
        }
        // A control-redirecting replacement keeps the zone in Oracle wording
        // ("would enter the battlefield under an opponent's control").
        let zone = if control.is_empty() { "" } else { " the battlefield" };
        return format!("{prefix} {subject} would enter{zone}{control}{duration}, it enters under your control instead");
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterEnterTappedReplacementEffect>()
    {
        let mut subject_filter = register.filter.clone();
        subject_filter.zone = None;
        let subject = if subject_filter.has_all_permanent_card_types() {
            "Permanents".to_string()
        } else {
            capitalize_first(&pluralize_noun_phrase(&subject_filter.description()))
        };
        return match register.mode {
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => {
                format!("{subject} enter tapped this turn")
            }
            crate::effects::ReplacementApplyMode::OneShot => {
                let singular = with_indefinite_article(strip_leading_article(
                    &subject_filter.description(),
                ));
                format!(
                    "The next time {singular} would enter, it enters tapped instead"
                )
            }
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => {
                format!("Until your next turn, {} enter tapped", lowercase_first(&subject))
            }
            crate::effects::ReplacementApplyMode::Resolution => {
                format!("{subject} enter tapped")
            }
        };
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterEnterWithCountersReplacementEffect>()
    {
        let mut filter = register.filter.clone();
        filter.zone = None;
        let description = filter.description();
        let subject = strip_leading_article(&description);
        let counter = describe_counter_type(register.counter_type);
        let amount = if register.count.unhinted() == &Value::Fixed(1) {
            format!("an additional {counter} counter")
        } else {
            format!("{} additional {counter} counters", describe_value(&register.count))
        };
        if let Some(objects) = &register.objects {
            let subject = register.object_reference_type.map(|kind| format!("that {}", kind.to_string().to_ascii_lowercase()))
                .unwrap_or_else(|| describe_choose_spec(objects));
            // A computed count reads as X with its definition ("that creature
            // enters with X additional +1/+1 counters on it, where X is its
            // mana value minus 4", Runadi).
            if register
                .count
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
            {
                return format!(
                    "{} enters with X additional {counter} counters on it, where X is {}",
                    capitalize_first(&subject),
                    describe_value(&register.count)
                );
            }
            return format!("{} enters with {amount} on it", capitalize_first(&subject));
        }
        let prefix = match register.mode {
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => "Until your next turn, ",
            crate::effects::ReplacementApplyMode::UntilEndOfTurn => "Until end of turn, ",
            crate::effects::ReplacementApplyMode::Resolution => "",
            crate::effects::ReplacementApplyMode::OneShot => {
                return format!("The next time a {subject} would enter, it enters with {amount} on it");
            }
        };
        return format!("{prefix}each {subject} enters with {amount} on it");
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterNextBatchEnterWithCountersEffect>()
    {
        let mut subject_filter = register.filter.clone();
        subject_filter.zone = None;
        let subject = pluralize_noun_phrase(strip_leading_article(
            &subject_filter.description(),
        ));
        let count = match register.count.unhinted() {
            Value::Fixed(count) => number_word(*count).unwrap_or_else(|| count.to_string()),
            count => describe_value(count),
        };
        let counter = describe_counter_type(register.counter_type);
        let counter_noun = if register.count.unhinted() == &Value::Fixed(1) {
            "counter"
        } else {
            "counters"
        };
        return format!(
            "The next time one or more {subject} enter this turn, each enters with {count} additional {counter} {counter_noun} on it"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterNextBatchEnterAsCopyEffect>()
    {
        let mut subject_filter = register.filter.clone();
        subject_filter.zone = None;
        let subject = pluralize_noun_phrase(strip_leading_article(
            &subject_filter.description(),
        ));
        let source = describe_choose_spec(&register.copy_source);
        return format!(
            "The next time one or more {subject} enter this turn, they enter as copies of {source}"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()
    {
        if register.from_zone.is_none()
            && register.to_zone == Some(Zone::Battlefield)
            && register.replacement_zone == Zone::Exile
            && register.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
            && register.cause_filter.is_none()
            && !register.require_cause_source_match
            && !register.link_exiled_to_source
            && !register.cast_this_way_surface
        {
            let mut uncast = ObjectFilter::creature();
            uncast.zone = None;
            uncast.nontoken = register.filter.nontoken;
            uncast.not_cast = true;
            if register.filter == uncast {
                let creature = if register.filter.nontoken {
                    "a nontoken creature"
                } else {
                    "a creature"
                };
                return format!(
                    "Until end of turn, if {creature} would enter and it wasn't cast, exile it instead"
                );
            }
        }
        // "Until end of turn, if one or more creatures would enter from exile
        // or after being cast from exile, their owners shuffle them into their
        // libraries instead." (Don't Blink): an exile-zone creature filter
        // names both entry from exile and a spell's exile cast origin.
        if register.from_zone.is_none()
            && register.to_zone == Some(Zone::Battlefield)
            && register.replacement_zone == Zone::Library
            && register.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
            && register.cause_filter.is_none()
            && !register.require_cause_source_match
            && !register.link_exiled_to_source
            && !register.cast_this_way_surface
            && register.filter.zone == Some(Zone::Exile)
            && register.filter.card_types == [crate::types::CardType::Creature]
        {
            let mut rest = register.filter.clone();
            rest.zone = None;
            rest.card_types.clear();
            if rest == ObjectFilter::default() {
                return "Until end of turn, if one or more creatures would enter from exile or after being cast from exile, their owners shuffle them into their libraries instead".to_string();
            }
        }
        if register.filter == ObjectFilter::creature()
            && register.from_zone == Some(Zone::Battlefield)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && register.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
            && register.cause_filter.is_none()
            && !register.require_cause_source_match
        {
            return "If a creature would die this turn, exile it instead".to_string();
        }
        if register.filter == ObjectFilter::permanent().controlled_by(PlayerFilter::You)
            && register.from_zone == Some(Zone::Battlefield)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && register.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
            && register.cause_filter.is_none()
            && !register.require_cause_source_match
        {
            return "If a permanent you control would be put into a graveyard from the battlefield this turn, exile it instead".to_string();
        }
        // "from your hand": the spell filter's cast-origin zone.
        let cast_from_hand = {
            let mut filter = ObjectFilter::instant_or_sorcery().cast_by_you();
            filter.zone = Some(Zone::Hand);
            filter
        };
        if (register.filter == ObjectFilter::instant_or_sorcery().cast_by_you()
            || register.filter == cast_from_hand)
            && register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Hand
            && matches!(
                register.mode,
                crate::effects::ReplacementApplyMode::OneShot
                    | crate::effects::ReplacementApplyMode::UntilEndOfTurn
            )
        {
            // A replacement limited to the spell's own resolution move
            // (cause source must be the spell) does not apply to a countered
            // spell: "as it resolves" (Soulfire Grand Master).
            let resolves = if register.require_cause_source_match {
                " as it resolves"
            } else {
                ""
            };
            return format!("The next time you cast an instant or sorcery spell from your hand this turn, put that card into your hand instead of into your graveyard{resolves}");
        }
        // "exile it instead of putting it into a graveyard as it resolves"
        // (Rod of Absorption, River Song's Diary): the triggering spell's
        // resolution destination, linked to this source.
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && register.mode == crate::effects::ReplacementApplyMode::OneShot
            && !register.cast_this_way_surface
            && register.filter.zone == Some(Zone::Stack)
            && register
                .filter
                .tagged_constraints
                .iter()
                .any(|constraint| constraint.tag.as_str() == "triggering")
        {
            return "Exile it instead of putting it into a graveyard as it resolves".to_string();
        }
        // Exact cast-result tags (or a tagged collection of spells cast by an
        // immediate instruction) survive registration as frozen snapshots.
        // Name that same spell/set rather than describing a new generic spell
        // and implying an unrelated "next time" replacement.
        if register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
            && register.cause_filter.is_none()
            && !register.require_cause_source_match
            && !register.link_exiled_to_source
            && matches!(register.filter.tagged_constraints.as_slice(), [constraint]
                if constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
        {
            if register.cast_from_your_graveyard_surface
                && register.mode == crate::effects::ReplacementApplyMode::OneShot
            {
                let mut bare = register.filter.clone();
                bare.tagged_constraints.clear();
                if bare == ObjectFilter::spell().owned_by(PlayerFilter::You) {
                    return "If a spell cast from your graveyard this way would be put into your graveyard, exile it instead".to_string();
                }
            }
            if register.those_spells_surface
                && register.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
            {
                let mut bare = register.filter.clone();
                bare.tagged_constraints.clear();
                if bare == ObjectFilter::default().in_zone(Zone::Stack).owned_by(PlayerFilter::You) {
                    return "If those spells would be put into your graveyard, exile them instead".to_string();
                }
            }
            if !register.cast_this_way_surface
                && !register.cast_from_your_graveyard_surface
                && !register.those_spells_surface
                && register.mode == crate::effects::ReplacementApplyMode::OneShot
            {
                let mut bare = register.filter.clone();
                bare.tagged_constraints.clear();
                if bare == ObjectFilter::spell() {
                    return "If that spell would be put into a graveyard, exile it instead".to_string();
                }
                if bare == ObjectFilter::spell().owned_by(PlayerFilter::You) {
                    return "If that spell would be put into your graveyard, exile it instead".to_string();
                }
            }
        }
        // "If a spell cast this way would be put into your graveyard, exile it
        // instead" (Radiant Scrollwielder): the replacement watches only the
        // spell the preceding permission allowed.
        if register.cast_this_way_surface
            && register.from_zone == Some(Zone::Stack)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
        {
            let graveyard = if register.filter.owner == Some(PlayerFilter::You) {
                "your graveyard"
            } else {
                "a graveyard"
            };
            return format!("If a spell cast this way would be put into {graveyard}, exile it instead");
        }

        let target = register.filter.description();
        let from = register
            .from_zone
            .map(|zone| format!(" from {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let to = register
            .to_zone
            .map(|zone| format!(" into {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let duration = match register.mode {
            crate::effects::ReplacementApplyMode::OneShot
            | crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
            crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            crate::effects::ReplacementApplyMode::Resolution => "",
        };
        let replacement = format!("{:?}", register.replacement_zone).to_ascii_lowercase();
        let prefix = if register.mode == crate::effects::ReplacementApplyMode::OneShot {
            "The next time"
        } else {
            "If"
        };
        return format!(
            "{prefix} {target} would go{from}{to}{duration}, it goes to {replacement} instead"
        );
    }
    if let Some(register) =
        effect.downcast_ref::<crate::effects::RegisterDamagedBySourceZoneReplacementEffect>()
    {
        if matches!(register.filter.zone, None | Some(Zone::Battlefield))
            && register.from_zone == Some(Zone::Battlefield)
            && register.to_zone == Some(Zone::Graveyard)
            && register.replacement_zone == Zone::Exile
        {
            let subject = with_indefinite_article(strip_leading_article(
                &register.filter.description(),
            ));
            let duration = match register.mode {
                crate::effects::ReplacementApplyMode::OneShot
                | crate::effects::ReplacementApplyMode::UntilEndOfTurn => " this turn",
                crate::effects::ReplacementApplyMode::UntilYourNextTurn => " until your next turn",
            crate::effects::ReplacementApplyMode::Resolution => "",
            };
            return format!(
                "If {subject} dealt damage this way would die{duration}, exile it instead"
            );
        }

        let target = register.filter.description();
        let from = register
            .from_zone
            .map(|zone| format!(" from {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let to = register
            .to_zone
            .map(|zone| format!(" into {zone:?}"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let replacement = format!("{:?}", register.replacement_zone).to_ascii_lowercase();
        return format!(
            "If {target} dealt damage this way would go{from}{to} this turn, it goes to {replacement} instead"
        );
    }
    if let Some(additional_land_plays) =
        effect.downcast_ref::<crate::effects::AdditionalLandPlaysEffect>()
    {
        let player = describe_player_filter(&additional_land_plays.player);
        let up_to = additional_land_plays
            .count
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::UpTo);
        let bare_count = additional_land_plays.count.unhinted();
        let count = match bare_count {
            Value::Fixed(n) if up_to && *n > 1 => {
                number_word(*n).unwrap_or_else(|| n.to_string())
            }
            _ => describe_value(bare_count),
        };
        let land_text = if matches!(bare_count, Value::Fixed(1)) {
            "an additional land".to_string()
        } else if up_to {
            format!("up to {count} additional lands")
        } else {
            format!("{count} additional lands")
        };
        return match additional_land_plays.duration {
            Until::EndOfTurn => format!("{player} may play {land_text} this turn"),
            _ => format!(
                "{player} may play {land_text} {}",
                describe_until(&additional_land_plays.duration)
            ),
        };
    }
    if let Some(control_player) = effect.downcast_ref::<crate::effects::ControlPlayerEffect>() {
        if control_player.duration
            == ironsmith_core::PlayerControlDuration::UntilSourceFinishesResolving
        {
            return format!(
                "You control {} until this spell finishes resolving",
                describe_player_filter(&control_player.player)
            );
        }
        let during = if control_player.start == ironsmith_core::PlayerControlStart::NextCombatPhase {
            "combat phase"
        } else {
            "turn"
        };
        if let Some(controller) = &control_player.controller {
            let controlled = describe_player_filter(&control_player.player);
            return format!(
                "{} controls {controlled} during {controlled}'s next {during}",
                capitalize_first(&describe_player_filter(controller))
            );
        }
        return format!(
            "Control {} during their next {during}",
            describe_player_filter(&control_player.player)
        );
    }
    if let Some(control_combat) =
        effect.downcast_ref::<crate::effects::ControlCombatChoicesThisTurnEffect>()
    {
        let scope = if control_combat.this_combat {
            "this combat"
        } else {
            "this turn"
        };
        return match (control_combat.attackers, control_combat.blockers) {
            (true, false) => format!("You choose which creatures attack {scope}"),
            (false, true) => {
                format!("You choose which creatures block {scope} and how those creatures block")
            }
            (true, true) => format!("You choose which creatures attack and block {scope}"),
            (false, false) => format!("You choose combat {scope}"),
        };
    }
    if let Some((count, color_filter)) = effect.0.exile_from_hand_cost_info() {
        return capitalize_first(&describe_exile_from_hand_as_cost_phrase(
            count,
            color_filter,
        ));
    }
    if let Some(imprint) = effect.downcast_ref::<crate::effects::cards::ImprintFromHandEffect>() {
        return describe_imprint_from_hand_phrase(imprint);
    }
    if let Some(for_each_ctrl) =
        effect.downcast_ref::<crate::effects::ForEachControllerOfTaggedEffect>()
    {
        // A per-object action repeated for each of the controller's objects
        // from an earlier action ("for each land destroyed this way, ... that
        // land's controller unless that player pays ...").
        if let [repeat] = for_each_ctrl.effects.as_slice()
            && let Some(repeat) = repeat.downcast_ref::<crate::effects::RepeatEffectsEffect>()
            && matches!(repeat.count, crate::effect::Value::TaggedCount)
        {
            let verb = for_each_ctrl
                .tag
                .as_str()
                .trim_start_matches('_')
                .split('_')
                .next()
                .filter(|verb| verb.ends_with("ed"))
                .unwrap_or("affected");
            let body = with_iterated_player_names("that permanent's controller", "they", || {
                describe_effect_list(&repeat.effects)
            });
            let body = lowercase_first(body.trim().trim_end_matches('.'));
            return format!("For each permanent {verb} this way, {body}");
        }
        return format!(
            "For each controller of tagged '{}' objects, {}",
            for_each_ctrl.tag.as_str(),
            describe_effect_list(&for_each_ctrl.effects)
        );
    }
    if let Some(for_each_tagged_player) =
        effect.downcast_ref::<crate::effects::ForEachTaggedPlayerEffect>()
    {
        if crate::cards::is_sentence_helper_tag(for_each_tagged_player.tag.as_str(), "damaged")
            && let [emblem_effect] = for_each_tagged_player.effects.as_slice()
            && let Some(emblem) = emblem_effect.downcast_ref::<crate::effects::CreateEmblemEffect>()
            && let [ability] = emblem.emblem.abilities.as_slice()
        {
            let text = ensure_trailing_period(&capitalize_first(&describe_inline_ability_with_self_subject(ability, "this emblem")));
            return format!("Each player dealt damage this way gets an emblem with \"{text}\"");
        }
        if for_each_tagged_player.tag.as_str() == "voted_with_you" {
            // The voters are the subject of the body's opening clause.
            let body = match describe_effect_list_clause(
                &for_each_tagged_player.effects,
                PredicateVerb::Stated,
                |actor| clause_actor_is(actor, &PlayerFilter::IteratedPlayer),
            ) {
                Ok(clause) => clause.predicate,
                Err(whole) => whole,
            };
            let predicate = body.trim().trim_end_matches('.');
            return format!(
                "Each opponent who voted for a choice you voted for {}",
                lowercase_first(predicate)
            );
        }
        if for_each_tagged_player.tag.as_str() == "voted_against_you" {
            // The voters are the subject of the body's opening clause.
            let body = match describe_effect_list_clause(
                &for_each_tagged_player.effects,
                PredicateVerb::Stated,
                |actor| clause_actor_is(actor, &PlayerFilter::IteratedPlayer),
            ) {
                Ok(clause) => clause.predicate,
                Err(whole) => whole,
            };
            let predicate = body.trim().trim_end_matches('.');
            return format!(
                "Each opponent who voted for a choice you didn't vote for {}",
                lowercase_first(predicate)
            );
        }
        // "For each flip you lose, this creature deals 3 damage to that
        // player." (Mutalith Vortex Beast): the tagged set is the opponents
        // whose per-opponent coin flip was lost.
        if crate::cards::is_sentence_helper_tag(
            for_each_tagged_player.tag.as_str(),
            "coin_opponents_lost",
        ) {
            return format!(
                "For each flip you lose, {}",
                lowercase_first(&describe_effect_list(&for_each_tagged_player.effects))
            );
        }
        // "Players dealt damage this way can't cast noncreature spells this
        // turn." (Aurelia's Fury): name the remembered player set by the
        // action that produced it instead of exposing the internal tag.
        if let Some(action) = this_way_action_from_tag(&for_each_tagged_player.tag) {
            return format!(
                "For each player {action} this way, {}",
                lowercase_first(&describe_effect_list(&for_each_tagged_player.effects))
            );
        }
        // "exile the top card of each of those opponents' libraries"
        // (Breeches, Brazen Plunderer): the players a grouped damage
        // trigger's batch damaged.
        if for_each_tagged_player.tag.as_str() == ironsmith_core::tag::DAMAGE_BATCH_PLAYERS_TAG {
            if let [effect] = for_each_tagged_player.effects.as_slice()
                && let Some(exile) = effect.downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
                && exile.player == PlayerFilter::IteratedPlayer
            {
                let cards = match exile.count.unhinted() {
                    Value::Fixed(1) => "card".to_string(),
                    count => format!("{} cards", describe_value(count)),
                };
                let face_down = if exile.face_down { " face down" } else { "" };
                let noun = super::single_effects_early::damage_batch_player_noun();
                return format!(
                    "exile the top {cards} of each of those {noun}s' libraries{face_down}"
                );
            }
            return format!(
                "For each of those {}s, {}",
                super::single_effects_early::damage_batch_player_noun(),
                lowercase_first(&describe_effect_list(&for_each_tagged_player.effects))
            );
        }
        return format!(
            "For each tagged '{}' player, {}",
            for_each_tagged_player.tag.as_str(),
            describe_effect_list(&for_each_tagged_player.effects)
        );
    }
    if let Some(_apply_replacement) =
        effect.downcast_ref::<crate::effects::ApplyReplacementEffect>()
    {
        return "Apply a replacement effect".to_string();
    }
    if let Some(become_color) = effect.downcast_ref::<crate::effects::BecomeColorChoiceEffect>() {
        if become_color.color_from.is_some() {
            let duration = match &become_color.duration {
                Until::Forever => String::new(),
                _ => format!(" {}", describe_until(&become_color.duration)),
            };
            return format!(
                "{} becomes that color{duration}",
                describe_choose_spec(&become_color.target)
            );
        }
        let choice = if become_color.allow_multiple {
            "color or colors"
        } else {
            "color"
        };
        let duration = match &become_color.duration {
            Until::Forever => String::new(),
            _ => format!(" {}", describe_until(&become_color.duration)),
        };
        return format!(
            "{} becomes the {choice} of {} choice{duration}",
            describe_choose_spec(&become_color.target),
            describe_possessive_player_filter(&become_color.chooser),
        );
    }
    if let Some(become_type) =
        effect.downcast_ref::<crate::effects::BecomeCreatureTypeChoiceEffect>()
    {
        let choice_text = if become_type.excluded_subtypes.is_empty() {
            "Choose a creature type".to_string()
        } else {
            let excluded = become_type
                .excluded_subtypes
                .iter()
                .map(|subtype| subtype.to_string())
                .collect::<Vec<_>>();
            format!(
                "Choose a creature type other than {}",
                join_with_or(&excluded)
            )
        };
        // "Enchanted creature becomes ..." (Mistform Mask): the attachment
        // host is one object, not a quantified group.
        let attached_host = match become_type.target.unhinted() {
            ChooseSpec::Object(filter) => matches!(
                filter.tagged_constraints.as_slice(),
                [constraint]
                    if constraint.relation
                        == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
            ),
            _ => false,
        };
        let subject_text = if attached_host {
            None
        } else {
            describe_each_object_subject(&become_type.target)
        }
        .unwrap_or_else(|| capitalize_first(&describe_choose_spec(&become_type.target)));
        if become_type.use_source_chosen_type {
            let addition=if become_type.in_addition_to_other_types { " in addition to its other types" } else { "" };
            let domain = if become_type.use_source_chosen_card_type { "card" } else { "creature" };
            return format!("{subject_text} becomes the chosen {domain} type{addition} {}",describe_until(&become_type.duration));
        }
        // "Choose a creature type. Each creature you control becomes that
        // type until end of turn" (Mistform Wakecaster): a quantified group
        // shares one announced choice.
        if become_type.excluded_subtypes.is_empty()
            && !attached_host
            && !become_type.in_addition_to_other_types
            && become_type.chooser == PlayerFilter::You
            && describe_each_object_subject(&become_type.target).is_some()
        {
            return format!(
                "{choice_text}. {subject_text} becomes that type {}",
                describe_until(&become_type.duration)
            );
        }
        if become_type.excluded_subtypes.is_empty() {
            let in_addition = if become_type.in_addition_to_other_types {
                " in addition to its other types"
            } else {
                ""
            };
            return format!(
                "{subject_text} becomes the creature type of {} choice{in_addition} {}",
                describe_possessive_player_filter(&become_type.chooser),
                describe_until(&become_type.duration)
            );
        }
        return format!(
            "{choice_text}. {subject_text} becomes that type {}",
            describe_until(&become_type.duration)
        );
    }
    if effect
        .downcast_ref::<crate::effects::BecomeSaddledUntilEotEffect>()
        .is_some()
    {
        return "This permanent becomes saddled until end of turn".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::CascadeEffect>()
        .is_some()
    {
        return "Cascade".to_string();
    }
    if let Some(cast_source) = effect.downcast_ref::<crate::effects::CastSourceEffect>() {
        let mut parts = Vec::new();
        let from_zone = match cast_source.required_zone {
            Some(crate::zone::Zone::Graveyard) => Some("your graveyard"),
            Some(crate::zone::Zone::Hand) => Some("your hand"),
            Some(crate::zone::Zone::Library) => Some("your library"),
            Some(crate::zone::Zone::Exile) => Some("exile"),
            _ if cast_source.require_exile => Some("exile"),
            _ => None,
        };
        if let Some(from_zone) = from_zone {
            parts.push(format!("Cast this card from {from_zone}"));
        } else {
            parts.push("Cast this card".to_string());
        }
        if cast_source.without_paying_mana_cost {
            parts.push("without paying its mana cost".to_string());
        }
        return parts.join(" ");
    }
    if let Some(clash) = effect.downcast_ref::<crate::effects::ClashEffect>() {
        if clash.descriptive {
            let opponent = match clash.opponent_mode { crate::effects::ClashOpponentMode::AnyOpponent => "an opponent", crate::effects::ClashOpponentMode::TargetOpponent => "target opponent", crate::effects::ClashOpponentMode::DefendingPlayer => "defending player" };
            return format!("You and {opponent} each reveal the top card of your library, then each puts that card on their choice of the top or bottom. A player wins if their card had a greater mana value");
        }
        return match &clash.opponent_mode {
            crate::effects::ClashOpponentMode::AnyOpponent => "Clash with an opponent".to_string(),
            crate::effects::ClashOpponentMode::TargetOpponent => {
                "Clash with target opponent".to_string()
            }
            crate::effects::ClashOpponentMode::DefendingPlayer => {
                "Clash with defending player".to_string()
            }
        };
    }
    if let Some(clear_damage) = effect.downcast_ref::<crate::effects::ClearDamageEffect>() {
        return format!(
            "Remove all damage from {}",
            describe_choose_spec(&clear_damage.target)
        );
    }
    if let Some(heal) = effect.downcast_ref::<crate::effects::HealDamageEffect>() {
        let target = describe_choose_spec(&heal.target);
        return match &heal.amount {
            Some(amount) => format!(
                "Heal {} damage already dealt to {target}",
                describe_value(amount)
            ),
            None => format!("All damage already dealt to {target} is healed"),
        };
    }
    if let Some(create_emblem) = effect.downcast_ref::<crate::effects::CreateEmblemEffect>() {
        let emblem_text = create_emblem.emblem.text.trim();
        if !emblem_text.is_empty() {
            let emblem_text = capitalize_first(&ensure_trailing_period(emblem_text));
            return format!("You get an emblem with \"{emblem_text}\"");
        }
        return format!("Create an emblem named {}", create_emblem.emblem.name);
    }
    if effect
        .downcast_ref::<crate::effects::ConspireCostEffect>()
        .is_some()
    {
        return "Tap two untapped creatures you control that each share a color with this spell"
            .to_string();
    }
    if let Some(crew) = effect.downcast_ref::<crate::effects::CrewCostEffect>() {
        return format!(
            "Tap any number of untapped creatures you control with total power {} or more",
            crew.required_power
        );
    }
    if let Some(enter_attacking) = effect.downcast_ref::<crate::effects::EnterAttackingEffect>() {
        return format!(
            "Put {} onto the battlefield tapped and attacking",
            describe_choose_spec(&enter_attacking.target)
        );
    }
    if effect
        .downcast_ref::<crate::effects::EvolveEffect>()
        .is_some()
    {
        return "Evolve".to_string();
    }
    if let Some(amplify) = effect.downcast_ref::<crate::effects::AmplifyEffect>() {
        if amplify.descriptive { return format!("Reveal any number of cards from your hand that share a creature type with this creature. It enters with {} +1/+1 counters on it for each card revealed this way.", amplify.amount); }
        return format!("Amplify {}", amplify.amount);
    }
    if let Some(devour) = effect.downcast_ref::<crate::effects::DevourEffect>() {
        return devour.keyword_text();
    }
    if let Some(rule) = effect.downcast_ref::<crate::effects::CastFaceDownUsingActivationManaEffect>() {
        let player = describe_player_filter(&rule.player);
        let (pronoun, spent) = if player == "you" { ("you", "you spent") } else { ("they", "they spent") };
        let mut card = rule.filter.description();
        if !card.split_whitespace().any(|word| word == "card" || word == "cards") { card.push_str(" card"); }
        let mut text = format!("{player} may choose {} in {} hand whose mana cost could be paid by some amount of, or all of, the mana {spent} on this activation. If {pronoun} do, {pronoun} may cast that card face down as a 2/2 creature spell without paying its mana cost",
            with_indefinite_article(&card), describe_possessive_player_filter(&rule.player));
        if rule.turn_face_up_before_action {
            text.push_str(". If the creature that spell becomes as it resolves has not been turned face up and would assign or deal damage, be dealt damage, or become tapped, instead it's turned face up and assigns or deals damage, is dealt damage, or becomes tapped");
        }
        return text;
    }
    if let Some(rule) = effect.downcast_ref::<crate::effects::RegisterExtraDieReplacementEffect>() {
        let additional = small_number_word(rule.additional).unwrap_or_else(|| rule.additional.to_string());
        let chooser = describe_player_filter(&rule.chooser);
        let choose = player_verb(&chooser, "choose", "chooses");
        return format!("The next time {} would roll one or more dice this turn, instead they roll that many dice plus {additional} and {chooser} {choose} {additional} of those rolls to ignore",
            describe_choose_spec(&rule.player));
    }
    if effect.downcast_ref::<crate::effects::NoteActivationManaPaymentEffect>().is_some() {
        return "Note the type and amount of mana spent to pay this activation cost".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::NoteActivationManaTypeEffect>()
        .is_some()
    {
        return "Note the type of mana spent to pay this activation cost".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::NoteTriggeringCreatureTypeEffect>()
        .is_some()
    {
        // The noting object names itself as its renderer installed it
        // ("this token" for Volo's Journal).
        return format!(
            "Note one of its creature types that hasn't been noted for {}",
            ironsmith_core::filter_model::source_self_reference("this artifact")
        );
    }
    if let Some(note) = effect.downcast_ref::<crate::effects::NoteCountersEffect>() {
        return format!(
            "Note the number and kind of counters that were on {}",
            describe_choose_spec(&note.object)
        );
    }
    if let Some(end_offer) =
        effect.downcast_ref::<crate::effects::GrantEndThisEffectPaymentEffect>()
    {
        return format!("You may pay {} to end this effect", end_offer.cost.to_oracle());
    }
    if let Some(add) = effect.downcast_ref::<crate::effects::AddManaOfNotedTypeEffect>() {
        if add.use_noted_amount { return "Add this source's last noted type and amount of mana".to_string(); }
        return format!(
            "Add {} mana of this source's last noted type",
            describe_value(&add.amount)
        );
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseNumberAtRandomEffect>() {
        let numbers: Vec<String> = choose.choices.iter().map(u32::to_string).collect();
        return format!("Choose {} at random", join_with_or(&numbers));
    }
    if let Some(next_adapt) = effect.downcast_ref::<crate::effects::NextAdaptIgnoresCountersEffect>() {
        return format!(
            "The next time {} adapts this turn, it adapts as though it had no +1/+1 counters on it",
            describe_choose_spec(&next_adapt.target)
        );
    }
    if effect
        .downcast_ref::<crate::effects::composition::ResolvesDespiteIllegalTargetsEffect>()
        .is_some()
    {
        return "This ability still resolves if its target becomes illegal".to_string();
    }
    if let Some(exchange_life) = effect.downcast_ref::<crate::effects::ExchangeLifeTotalsEffect>() {
        if let (PlayerFilter::Target(first), PlayerFilter::Target(second)) =
            (&exchange_life.player1, &exchange_life.player2)
            && matches!(first.as_ref(), PlayerFilter::Any)
            && matches!(second.as_ref(), PlayerFilter::Any)
        {
            return "Two target players exchange life totals".to_string();
        }
        // "exchange life totals with that player" (Psychic Transfer).
        if exchange_life.player1 == PlayerFilter::You {
            return format!(
                "Exchange life totals with {}",
                describe_player_filter(&exchange_life.player2)
            );
        }
        return format!(
            "Exchange life totals of {} and {}",
            describe_player_filter(&exchange_life.player1),
            describe_player_filter(&exchange_life.player2)
        );
    }
    if let Some(exchange_values) = effect.downcast_ref::<crate::effects::ExchangeValuesEffect>() {
        let describe_operand = |operand: &crate::effects::ExchangeValueOperand| match operand {
            crate::effects::ExchangeValueOperand::LifeTotal(player) => {
                format!("{} life total", describe_possessive_player_filter(player))
            }
            crate::effects::ExchangeValueOperand::Power(target)
                if *target == crate::target::ChooseSpec::Source =>
            {
                "this creature's power".to_string()
            }
            crate::effects::ExchangeValueOperand::Toughness(target)
                if *target == crate::target::ChooseSpec::Source =>
            {
                "this creature's toughness".to_string()
            }
            crate::effects::ExchangeValueOperand::Power(target) => {
                format!("the power of {}", describe_choose_spec(target))
            }
            crate::effects::ExchangeValueOperand::Toughness(target) => {
                format!("the toughness of {}", describe_choose_spec(target))
            }
        };
        let connective = if matches!(
            (&exchange_values.left, &exchange_values.right),
            (
                crate::effects::ExchangeValueOperand::LifeTotal(_),
                crate::effects::ExchangeValueOperand::Power(_)
                    | crate::effects::ExchangeValueOperand::Toughness(_)
            ) | (
                crate::effects::ExchangeValueOperand::Power(_)
                    | crate::effects::ExchangeValueOperand::Toughness(_),
                crate::effects::ExchangeValueOperand::LifeTotal(_)
            )
        ) {
            " with "
        } else {
            " and "
        };
        let duration = if exchange_values.duration == Until::Forever {
            String::new()
        } else {
            format!(" {}", describe_until(&exchange_values.duration))
        };
        return format!(
            "Exchange {}{}{}{}",
            describe_operand(&exchange_values.left),
            connective,
            describe_operand(&exchange_values.right),
            duration
        );
    }
    if let Some(exile_top) = effect.downcast_ref::<crate::effects::ExileTopOfLibraryEffect>() {
        return describe_exile_top_clause(exile_top, false)
            .map(|(clause, _)| clause)
            .unwrap_or_else(|| {
                describe_exile_top_of_library(&exile_top.player, &exile_top.count, false)
            });
    }
    if let Some(experience) = effect.downcast_ref::<crate::effects::ExperienceCountersEffect>() {
        let player = describe_player_filter(&experience.player);
        let amount = if let Some((multiplier, basis)) =
            describe_for_each_multiplier_and_basis(&experience.count)
        {
            let counters = if multiplier == 1 {
                "an experience counter".to_string()
            } else {
                let multiplier =
                    number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
                format!("{multiplier} experience counters")
            };
            format!("{counters} for each {basis}")
        } else {
            match experience.count {
                Value::Fixed(1) => "an experience counter".to_string(),
                _ => format!("{} experience counters", describe_value(&experience.count)),
            }
        };
        return format!("{player} {} {amount}", player_verb(&player, "get", "gets"));
    }
    if let Some(player_counters) = effect.downcast_ref::<crate::effects::PlayerCountersEffect>() {
        let player = describe_player_filter(&player_counters.player);
        let kind = describe_counter_type(player_counters.counter_type);
        let amount = if let Some((multiplier, basis)) =
            describe_for_each_multiplier_and_basis(&player_counters.count)
        {
            let counters = if multiplier == 1 {
                format!("{} counter", with_indefinite_article(&kind))
            } else {
                let multiplier =
                    number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
                format!("{multiplier} {kind} counters")
            };
            format!("{counters} for each {basis}")
        } else {
            match &player_counters.count {
                // "that player gets twice that many rad counters"
                Value::Scaled(inner, 2) if matches!(inner.unhinted(), Value::EventValue(_)) => {
                    let base = describe_value(inner);
                    let base = if base == "that much" { "that many".to_string() } else { base };
                    format!("twice {base} {kind} counters")
                }
                Value::Fixed(1) => format!("{} counter", with_indefinite_article(&kind)),
                Value::Fixed(_) | Value::X | Value::EventValue(_) => format!(
                    "{} {kind} counters",
                    describe_value(&player_counters.count)
                ),
                _ => {
                    // "you get half X rad counters, rounded up"
                    match unit_fraction_of_value(&player_counters.count)
                        .filter(|(denominator, _, rounded_up)| *denominator == 2 && *rounded_up)
                        .map(|(_, basis, _)| describe_value(basis))
                        .filter(|base| !base.contains(' '))
                    {
                        Some(base) => format!("half {base} {kind} counters, rounded up"),
                        None => format!(
                            "a number of {kind} counters equal to {}",
                            describe_value(&player_counters.count)
                        ),
                    }
                }
            }
        };
        return format!("{player} {} {amount}", player_verb(&player, "get", "gets"));
    }
    if let Some(for_each_counter_kind) =
        effect.downcast_ref::<crate::effects::ForEachCounterKindPutOrRemoveEffect>()
    {
        if let (Some(source), Some(alternative)) = (&for_each_counter_kind.counter_source, for_each_counter_kind.alternative_put_counter) {
            let source = universal_set_members(source)
                .unwrap_or_else(|| describe_choose_spec(source));
            return format!("For each kind of counter on {source}, you {}put your choice of a {} counter or a counter of that kind on {}",
                if for_each_counter_kind.optional_action { "may " } else { "" }, alternative.description(), describe_choose_spec(&for_each_counter_kind.target));
        }
        if for_each_counter_kind.fixed_counter_type == Some(crate::object::CounterType::Time)
            && for_each_counter_kind.optional_action
            && is_time_travel_object_set(&for_each_counter_kind.target)
        {
            return "Time travel".to_string();
        }
        if for_each_counter_kind.put_only
            && for_each_counter_kind.choose_target_per_kind
            && let Some(counter_source) = &for_each_counter_kind.counter_source
        {
            let source = describe_choose_spec(counter_source);
            let target = if matches!(for_each_counter_kind.target.base(), ChooseSpec::Tagged(_)) {
                "either of those tokens".to_string()
            } else {
                format!("one of {}", describe_choose_spec(&for_each_counter_kind.target))
            };
            return format!(
                "For each kind of counter among {source}, put a counter of that kind on {target}"
            );
        }
        let target = describe_choose_spec(&for_each_counter_kind.target);
        if for_each_counter_kind.all_kinds
            && for_each_counter_kind.put_only
            && for_each_counter_kind.counter_source.is_none()
        {
            let recipient = if matches!(
                for_each_counter_kind.target.base(),
                ChooseSpec::ObjectOrPlayer(..)
            ) {
                "that permanent or player"
            } else {
                "it"
            };
            return format!(
                "For each kind of counter on {target}, give {recipient} another counter of that kind"
            );
        }
        if for_each_counter_kind.all_kinds {
            return format!(
                "For each kind of counter on {target}, put another counter of that kind on it or remove one from it"
            );
        }
        if is_target_permanent_or_suspended_card(&for_each_counter_kind.target) {
            return "Choose a counter on target permanent or suspended card. Remove that counter from that permanent or card or put another of those counters on it".to_string();
        }
        return format!(
            "Choose a counter on {target}. Remove that counter from it or put another of those counters on it"
        );
    }
    if let Some(chosen_from) =
        effect.downcast_ref::<crate::effects::PutCounterOfKindChosenFromEffect>()
    {
        let source = chosen_from.kind_source.describe();
        let source = if source.indefinite_article() == Some("a") {
            source.without_article()
        } else {
            source.text()
        }
        .to_string();
        let recipients = if chosen_from.exclude_kind_object
            && let ChooseSpec::All(filter) = &chosen_from.recipients
        {
            let mut filter = filter.clone();
            filter.other = false;
            format!("each other {}", filter.description())
        } else {
            describe_choose_spec(&chosen_from.recipients)
        };
        let absent = if chosen_from.only_if_absent {
            " if it doesn't have a counter of that kind on it"
        } else {
            ""
        };
        return format!(
            "Choose a counter on a {source}. Put a counter of that kind on {recipients}{absent}"
        );
    }
    if let Some(random_kind) = effect.downcast_ref::<crate::effects::PutCounterOfRandomKindEffect>()
    {
        let recipient = describe_choose_spec(&random_kind.recipient);
        let names = random_kind
            .kinds
            .iter()
            .map(|kind| kind.description().into_owned())
            .collect::<Vec<_>>();
        let list = match names.as_slice() {
            [] => String::new(),
            [only] => only.clone(),
            [first, second] => format!("{first} and {second}"),
            [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        };
        let absent = if random_kind.only_absent_kinds {
            format!(" that {recipient} doesn't have on it")
        } else {
            String::new()
        };
        let choose = if random_kind.player_choice {
            random_kind.chooser.as_ref().map(|player| {
                if matches!(player, PlayerFilter::You) { "You choose".to_string() }
                else { format!("{} chooses", capitalize_first(&describe_player_filter(player))) }
            }).unwrap_or_else(|| "Choose".into())
        } else { "Choose".into() };
        return format!(
            "{choose} a kind of counter{random}{absent} from among {list}. Put a counter of that kind on {recipient}",
            random = if random_kind.player_choice { "" } else { " at random" }
        );
    }
    if let Some(chosen_kind) = effect.downcast_ref::<crate::effects::PutCounterOfChosenKindEffect>()
    {
        if matches!(chosen_kind.target.base(), ChooseSpec::ObjectOrPlayer(..)) {
            return format!("Choose a counter on {}. Give that permanent or player another counter of that kind", describe_choose_spec(&chosen_kind.target));
        }
        if matches!(&chosen_kind.target, ChooseSpec::Target(_)) {
            let target = describe_choose_spec(&chosen_kind.target);
            return format!("Choose a counter on {target}. Put an additional counter of that kind on that permanent");
        }
        let target = describe_choose_spec(&chosen_kind.target);
        return format!(
            "Choose a counter on {target}. Put an additional counter of that kind on it"
        );
    }
    if let Some(grant) = effect.downcast_ref::<crate::effects::GrantEffect>() {
        if grant.duration == crate::grant::GrantDuration::Forever
            && matches!(&grant.target, ChooseSpec::Tagged(_))
            && let crate::grant::Grantable::Ability(ability) = &grant.grantable
            && let Some(cost_increase) = ability.cost_increase_mana_cost()
            && cost_increase.filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
        {
            let subject = match cost_increase.filter.cast_by {
                None => Some("A spell cast this way"),
                Some(crate::filter::PlayerFilter::Opponent) => {
                    Some("A spell cast by an opponent this way")
                }
                Some(crate::filter::PlayerFilter::You) => {
                    Some("A spell cast by you this way")
                }
                Some(crate::filter::PlayerFilter::IteratedPlayer) => {
                    Some("A spell cast by that player this way")
                }
                _ => None,
            };
            if let Some(subject) = subject {
                return format!(
                    "{subject} costs {} more to cast",
                    cost_increase.increase.to_oracle()
                );
            }
        }
        let duration = match grant.duration {
            crate::grant::GrantDuration::UntilEndOfTurn => " until end of turn",
            crate::grant::GrantDuration::UntilYourNextTurn => " until your next turn",
            crate::grant::GrantDuration::UntilYourNextTurnEnd => " until the end of your next turn",
            crate::grant::GrantDuration::Forever => "",
        };
        if grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && matches!(grant.target.base(), ChooseSpec::Source)
            && let crate::grant::Grantable::Ability(ability) = &grant.grantable
            && let Some(model) = ability.compiled_model()
            && let ironsmith_core::StaticAbilityPayload::TargetingAsThoughNoAbility(spec) =
                &model.payload
        {
            // An audit reads the typed spec, never its authored sentence.
            let rule = if ironsmith_core::semantic_audit::semantic_audit_active() {
                crate::compiled_text::audit_readings::targeting_as_though_no_ability(spec)
            } else {
                spec.display.clone()
            };
            return format!("Until end of turn, {}", lowercase_first(&rule));
        }
        if let crate::grant::Grantable::DerivedAlternativeCast(
            crate::grant::DerivedAlternativeCast::FlashbackFromCardManaCost { additional_costs },
        ) = &grant.grantable
        {
            let cost_text = if additional_costs.is_empty() {
                "its mana cost".to_string()
            } else {
                format!(
                    "its mana cost plus {}",
                    describe_additional_costs(additional_costs)
                )
            };
            return format!(
                "{} gains flashback{}. The flashback cost is equal to {cost_text}",
                describe_choose_spec(&grant.target),
                duration
            );
        }
        // "... gains escape until end of turn. The escape cost is equal to
        // its mana cost plus exile two other cards from your graveyard."
        // (Desdemona, Freedom's Edge; Confession Dial)
        if let crate::grant::Grantable::DerivedAlternativeCast(
            crate::grant::DerivedAlternativeCast::EscapeFromCardManaCost { exile_count },
        ) = &grant.grantable
        {
            let count =
                small_number_word(*exile_count).unwrap_or_else(|| exile_count.to_string());
            let cards = if *exile_count == 1 { "card" } else { "cards" };
            return format!(
                "{} gains escape{}. The escape cost is equal to its mana cost plus exile {count} other {cards} from your graveyard",
                describe_choose_spec(&grant.target),
                duration
            );
        }
        if let crate::grant::Grantable::AlternativeCast(
            method @ AlternativeCastingMethod::Composed {
                condition: None,
                prototype_power_toughness: None, uses_land_play: false, instructions,
                ..
            },
        ) = &grant.grantable
            && instructions == &ironsmith_core::alternative_cast_model::ZoneCastInstructions::default()
            && method.non_mana_costs().is_empty()
            && let Some(cost) = method.mana_cost()
        {
            return format!(
                "{} has an alternative casting cost of {}{}",
                describe_choose_spec(&grant.target),
                cost.to_oracle(),
                duration
            );
        }
        // "... gains harmonize until end of turn. Its harmonize cost is equal
        // to its mana cost." (Songcrafter Mage)
        if let crate::grant::Grantable::AlternativeCast(AlternativeCastingMethod::Harmonize {
            total_cost,
        }) = &grant.grantable
            && total_cost.as_all().is_some_and(|costs| costs.len() == 1)
            && let Some(dynamic) = total_cost.dynamic_mana_cost()
            && dynamic.source_mana_cost
            && dynamic.mana_cost_of.is_none()
            && dynamic.x_value.is_none()
            && dynamic.additional_generic.is_none()
            && dynamic.multiplier.is_none()
        {
            return format!(
                "{} gains harmonize{duration}. Its harmonize cost is equal to its mana cost",
                describe_choose_spec(&grant.target)
            );
        }
        // The granted ability's self-references name its recipient: the
        // card itself when it grants itself the ability ("this Vehicle gains
        // \"Whenever this Vehicle deals combat damage ...\"").
        let granted_self = match (
            grant.target.base(),
            crate::compiled_text::card_self_subject(),
        ) {
            (ChooseSpec::Source, Some(subject)) => {
                ironsmith_core::filter_model::SourceSelfReferenceScope::install(subject)
            }
            _ => ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name(),
        };
        let granted_text = match &grant.grantable {
            // An inline keyword grant reads "gains flashback {2}{R}{G}"; only a
            // nonmana cost takes the dash ("flashback—Sacrifice a creature").
            crate::grant::Grantable::AlternativeCast(method @ AlternativeCastingMethod::Flashback { .. }) => {
                let separator = if method.non_mana_costs().is_empty() { " " } else { "—" };
                lowercase_first(
                    &describe_flashback_method_line(method, separator)
                        .unwrap_or_else(|| describe_alternative_cast_line(method, 0)),
                )
            }
            crate::grant::Grantable::Ability(ability) => ability
                .granted_inline_ability()
                .map(describe_inline_ability)
                .unwrap_or_else(|| lowercase_first(&ability.display())),
            _ => grant.grantable.display(),
        };
        drop(granted_self);
        return format!(
            "{} gains {}{}",
            describe_choose_spec(&grant.target),
            granted_text,
            duration
        );
    }
    if let Some(grant) = effect.downcast_ref::<crate::effects::GrantBySpecEffect>() {
        if grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.spec.zone == Zone::Graveyard
            && grant.spec.beneficiary == crate::filter::PlayerFilter::You
            && grant.player == crate::filter::PlayerFilter::You
            && grant.spec.usage_limit.is_none()
            && grant.spec.cast_this_way_grants.is_empty()
            && grant.spec.permanent_this_way_grants.is_empty()
            && grant.spec.cast_this_way_filter.is_none()
            && grant.spec.source_exiled_surface.is_none()
            && let crate::grant::Grantable::AlternativeCast(method) = &grant.spec.grantable
        {
            let mut expected_filter = crate::filter::ObjectFilter::creature()
                .owned_by(crate::filter::PlayerFilter::You);
            expected_filter.zone = None;
            if grant.spec.filter == expected_filter {
                let ability = describe_alternative_cast_line(method, 0);
                return format!(
                    "Until end of turn, each creature card in your graveyard gains \"{ability}.\""
                );
            }
        }
        if matches!(grant.spec.grantable, crate::grant::Grantable::PlayFrom)
            && grant.spec.zone == Zone::Exile
            && !grant.spec.filter.tagged_constraints.is_empty()
            && matches!(
                grant.player,
                crate::filter::PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(_))
            )
        {
            return "That card's owner may play it for as long as it remains exiled".to_string();
        }
        if grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && matches!(grant.spec.zone, Zone::Hand | Zone::Stack)
            && matches!(
                &grant.spec.grantable,
                crate::grant::Grantable::Ability(ability) if ability.has_flash()
            )
        {
            let permission = grant
                .spec
                .clone()
                .with_beneficiary(grant.player.clone())
                .display();
            if let Some((subject, timing)) = permission.split_once(" as though") {
                return format!("{subject} this turn as though{timing}");
            }
        }
        let duration = match grant.duration {
            crate::grant::GrantDuration::UntilEndOfTurn => " until end of turn",
            crate::grant::GrantDuration::UntilYourNextTurn => " until your next turn",
            crate::grant::GrantDuration::UntilYourNextTurnEnd => " until the end of your next turn",
            crate::grant::GrantDuration::Forever => "",
        };
        if let crate::grant::Grantable::AlternativeCast(crate::alternative_cast::AlternativeCastingMethod::FromZone { total_cost, .. }) = &grant.spec.grantable {
            let mut permission = grant.spec.clone().with_beneficiary(grant.player.clone());
            permission.grantable = crate::grant::Grantable::PlayFrom;
            let payment = describe_casting_price_payment(total_cost);
            let look = if permission.may_look_at_top && permission.zone == Zone::Library {
                format!("You may look at the top card of your library{duration}. ")
            } else { String::new() };
            let mut permission_text = permission.display();
            if permission.top_card_only && permission.zone == Zone::Library {
                permission_text.push_str(" from the top of your library");
            }
            return format!("{look}{permission_text}{duration}. If you cast a spell this way, {payment} rather than pay its mana cost");
        }
        // "you may cast a creature spell from that player's graveyard this
        // turn, and you may spend mana as though it were mana of any color
        // to cast that spell" (Whispersteel Dagger): a single cast from the
        // graveyard of the card's owner, who is not the beneficiary.
        if matches!(grant.spec.grantable, crate::grant::Grantable::PlayFrom)
            && grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.spec.zone == Zone::Graveyard
            && grant.spec.max_plays == Some(1)
            && grant.player == crate::filter::PlayerFilter::You
            && grant.spec.beneficiary == crate::filter::PlayerFilter::You
            && grant.spec.usage_limit.is_none()
            && grant.spec.additional_zones.is_empty()
            && grant.spec.cast_this_way_grants.is_empty()
            && grant.spec.permanent_this_way_grants.is_empty()
            && grant.spec.cast_this_way_filter.is_none()
            && !grant.spec.instant_timing
            && grant.spec.filter.excluded_card_types.as_slice() == [CardType::Land]
            && let Some(owner) = grant.spec.filter.owner.as_ref()
            && *owner != crate::filter::PlayerFilter::You
        {
            let mana = match grant.spec.cast_mana_spend_mode {
                ironsmith_core::value_model::ManaSpendMode::Normal => Some(""),
                ironsmith_core::value_model::ManaSpendMode::AnyColor => Some(
                    ", and you may spend mana as though it were mana of any color to cast that spell",
                ),
                ironsmith_core::value_model::ManaSpendMode::AnyType => {
                    Some(", and mana of any type can be spent to cast that spell")
                }
                _ => None,
            };
            if let Some(mana) = mana {
                let mut spells = grant.spec.filter.clone();
                spells.owner = None;
                spells.zone = None;
                spells.excluded_card_types.clear();
                let spell =
                    describe_cast_spell_filter(&spells, CastSpellFilterContext::Standalone);
                return format!(
                    "You may cast {} from {} graveyard this turn{mana}",
                    with_indefinite_article(strip_leading_article(&spell)),
                    describe_possessive_player_filter(owner)
                );
            }
        }
        // "You may play lands and cast spells from that player's hand this
        // turn" (Sen Triplets); "... from other players' graveyards this turn
        // as though those cards were in your graveyard" (Shaman's Trance): a
        // land arm and a nonland arm over another player's cards.
        if matches!(grant.spec.grantable, crate::grant::Grantable::PlayFrom)
            && grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.player == crate::filter::PlayerFilter::You
            && grant.spec.beneficiary == crate::filter::PlayerFilter::You
            && grant.spec.usage_limit.is_none()
            && grant.spec.max_plays.is_none()
            && grant.spec.additional_zones.is_empty()
            && grant.spec.cast_this_way_grants.is_empty()
            && grant.spec.permanent_this_way_grants.is_empty()
            && grant.spec.cast_this_way_filter.is_none()
            && !grant.spec.instant_timing
            && !grant.spec.land_play_companion
            && !grant.spec.top_card_only
            && matches!(
                grant.spec.cast_mana_spend_mode,
                ironsmith_core::value_model::ManaSpendMode::Normal
            )
            && let [land_arm, spell_arm] = grant.spec.filter.any_of.as_slice()
            && land_arm.card_types.as_slice() == [CardType::Land]
            && spell_arm.excluded_card_types.as_slice() == [CardType::Land]
            && let Some(owner) = grant.spec.filter.owner.as_ref()
        {
            let mut bare_land = land_arm.clone();
            bare_land.card_types.clear();
            bare_land.zone = None;
            let mut bare_spell = spell_arm.clone();
            bare_spell.excluded_card_types.clear();
            bare_spell.zone = None;
            let mut outer = grant.spec.filter.clone();
            outer.any_of.clear();
            outer.owner = None;
            outer.zone = None;
            let origin = match (grant.spec.zone, owner) {
                (Zone::Hand, crate::filter::PlayerFilter::Target(_)) => Some("that player's hand"),
                (Zone::Graveyard, crate::filter::PlayerFilter::NotYou) => {
                    Some("other players' graveyards")
                }
                _ => None,
            };
            let as_though = if grant.spec.zone == Zone::Graveyard {
                " as though those cards were in your graveyard"
            } else {
                ""
            };
            if let Some(origin) = origin
                && bare_land == crate::filter::ObjectFilter::default()
                && bare_spell == crate::filter::ObjectFilter::default()
                && outer == crate::filter::ObjectFilter::default()
            {
                return format!(
                    "You may play lands and cast spells from {origin} this turn{as_though}"
                );
            }
        }
        let permission = grant.spec.clone().with_beneficiary(grant.player.clone()).display();
        // "Until end of turn, you may look at the top card of your library
        // any time, and you may play lands and cast spells from the top of
        // your library" (The Belligerent): the look permission is part of
        // the same one-turn top-of-library grant.
        if matches!(grant.spec.grantable, crate::grant::Grantable::PlayFrom)
            && grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.spec.may_look_at_top
            && grant.spec.top_card_only
            && grant.spec.zone == Zone::Library
            && grant.player == crate::filter::PlayerFilter::You
            && grant.spec.cast_this_way_grants.is_empty()
            && !permission.contains("look at")
            && let Some(rest) = permission.strip_prefix("You may ")
        {
            return format!(
                "Until end of turn, you may look at the top card of your library any time, and you may {rest}"
            );
        }
        // A one-turn play permission reads "You may play ... this turn".
        if matches!(grant.spec.grantable, crate::grant::Grantable::PlayFrom)
            && grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.spec.cast_this_way_grants.is_empty()
            && permission.contains(" may ")
        {
            return format!("{permission} this turn");
        }
        // A single-use one-turn permission keeps its turn bound with the
        // permission and its rider after it: "You may cast a creature spell
        // from your graveyard this turn. If you do, it enters with ..."
        if grant.duration == crate::grant::GrantDuration::UntilEndOfTurn
            && grant.spec.max_plays == Some(1)
            && !grant.spec.cast_this_way_grants.is_empty()
        {
            let mut bare = grant.spec.clone().with_beneficiary(grant.player.clone());
            bare.cast_this_way_grants.clear();
            bare.permanent_this_way_grants.clear();
            let bare = bare.display();
            if let Some(rider) = permission.strip_prefix(bare.as_str()) {
                return format!("{bare} this turn{rider}");
            }
        }
        if !grant.spec.cast_this_way_grants.is_empty() && !duration.is_empty() {
            return format!("{}, {}", capitalize_first(duration.trim()), lowercase_first(&permission));
        }
        return format!("{permission}{duration}");
    }
    if let Some(grant_play_tagged) = effect.downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
    {
        // "For each card exiled this way, the player who exiled it may play
        // it for as long as it remains exiled." (Vulcan Mind-Meld)
        if grant_play_tagged.beneficiary_is_each_exiler {
            let verb = if grant_play_tagged.allow_land { "play" } else { "cast" };
            let duration = match grant_play_tagged.duration {
                crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn => " this turn",
                _ => " for as long as it remains exiled",
            };
            let mana = match grant_play_tagged.mana_spend_mode {
                ironsmith_core::value_model::ManaSpendMode::Normal => String::new(),
                ironsmith_core::value_model::ManaSpendMode::AnyType => {
                    ". Mana of any type can be spent to cast spells this way".to_string()
                }
                ironsmith_core::value_model::ManaSpendMode::AnyColor => {
                    ". Mana can be spent as though it were mana of any color to cast spells this way".to_string()
                }
                ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor => {
                    ". Colorless mana can be spent as though it were mana of any color to cast spells this way".to_string()
                }
            };
            return format!(
                "For each card exiled this way, the player who exiled it may {verb} it{duration}{mana}"
            );
        }
        // "You may play target snow permanent card from your graveyard this
        // turn. If you do, it enters tapped." (Kaldring, the Rimestaff)
        if grant_play_tagged.permanents_enter_tapped {
            let mut grant = grant_play_tagged.clone();
            grant.permanents_enter_tapped = false;
            let permission = describe_effect(&Effect::new(grant));
            return format!("{}. If you do, it enters tapped", permission.trim_end_matches('.'));
        }
        if let Some(filter) = &grant_play_tagged.control_duration {
            let mut grant = grant_play_tagged.clone();
            grant.control_duration = None;
            let permission = describe_effect(&Effect::new(grant));
            let condition = describe_condition(&crate::effect::Condition::PlayerControls {
                player: grant_play_tagged.player.clone(), filter: filter.clone(),
            });
            return format!("{} for as long as {condition}", permission.trim_end_matches('.'));
        }
        // "You may play those cards for as long as they remain exiled if you
        // control a Wizard." (Flameshape): the permission's control gate.
        if let Some(filter) = &grant_play_tagged.while_player_controls {
            let mut grant = grant_play_tagged.clone();
            grant.while_player_controls = None;
            let permission = describe_effect(&Effect::new(grant));
            let condition = describe_condition(&crate::effect::Condition::PlayerControls {
                player: grant_play_tagged.player.clone(),
                filter: filter.clone(),
            });
            return format!("{} if {condition}", permission.trim_end_matches('.'));
        }
        if grant_play_tagged.spell_cost_reduction_per_opponent == 1 {
            let mut grant = grant_play_tagged.clone();
            grant.spell_cost_reduction_per_opponent = 0;
            return format!(
                "{}. That spell has undaunted",
                describe_effect(&Effect::new(grant))
            );
        }
        let source_presence_free_price = grant_play_tagged.duration == crate::effects::GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield
            && grant_play_tagged.alternative_cost.as_ref().is_some_and(|price| price.as_all().is_some_and(|costs| costs.is_empty()));
        // An empty alternative price is a free cast: "you may play those
        // cards ... without paying their mana costs" (Ignite the Future).
        if let Some(price) = &grant_play_tagged.alternative_cost
            && !source_presence_free_price
            && price.as_all().is_some_and(|costs| costs.is_empty())
        {
            let mut grant = grant_play_tagged.clone();
            grant.alternative_cost = None;
            let permission = describe_effect(&Effect::new(grant));
            let permission = permission.trim().trim_end_matches('.');
            let plural = permission.contains("those cards");
            let costs = if plural { "their mana costs" } else { "its mana cost" };
            return format!("{permission} without paying {costs}");
        }
        // "For as long as you control Hama, you may cast the exiled card
        // during your turn by waterbending {X} rather than paying its mana
        // cost, where X is its mana value." The turn restriction and the
        // mana-value binding of X are typed fields of the grant; render them
        // with the price instead of dropping them.
        if let Some(price) = &grant_play_tagged.alternative_cost
            && !source_presence_free_price
            && (grant_play_tagged.during_your_turns
                || grant_play_tagged.alternative_cost_x_is_mana_value)
            && let Some(mana) = price.mana_cost()
            && mana.has_waterbend_obligation()
            && price.as_all().is_some_and(|costs| costs.len() == 1)
        {
            let mut grant = grant_play_tagged.clone();
            grant.alternative_cost = None;
            grant.during_your_turns = false;
            grant.alternative_cost_x_is_mana_value = false;
            let surface = lowercase_first(&mana.payment_surface());
            let payment = surface
                .strip_prefix("waterbend ")
                .map(|tail| format!("waterbending {tail}"))
                .unwrap_or_else(|| format!("paying {surface}"));
            let during = if grant_play_tagged.during_your_turns { " during your turn" } else { "" };
            let x_clause = if grant_play_tagged.alternative_cost_x_is_mana_value {
                ", where X is its mana value"
            } else {
                ""
            };
            let leading_control_source = grant_play_tagged.duration
                == crate::effects::GrantPlayTaggedDuration::ForAsLongAsYouControlSource
                && grant_play_tagged
                    .surface
                    .as_ref()
                    .is_some_and(|surface| surface.leading_duration)
                && !grant_play_tagged.cast_pool_is_plural
                && !grant_play_tagged.allow_land;
            if leading_control_source {
                let source = grant_play_tagged
                    .surface
                    .as_ref()
                    .and_then(|surface| surface.control_source.as_ref())
                    .map(ironsmith_core::SourceReferenceSurface::display_text)
                    .unwrap_or_else(|| "this source".to_string());
                return format!(
                    "For as long as you control {source}, {} may cast that card{during} by {payment} rather than paying its mana cost{x_clause}",
                    describe_player_filter(&grant_play_tagged.player),
                );
            }
            let permission = describe_effect(&Effect::new(grant));
            return format!(
                "{}{during}. If you cast a spell this way, {} rather than pay its mana cost{x_clause}",
                permission.trim_end_matches('.'),
                payment,
            );
        }
        if let Some(price) = &grant_play_tagged.alternative_cost && !source_presence_free_price {
            let mut grant = grant_play_tagged.clone(); grant.alternative_cost = None;
            let payment = describe_casting_price_instruction(price);
            return format!("{}. If you cast a spell this way, {payment} rather than pay its mana cost",
                describe_effect(&Effect::new(grant)));
        }
        if let Some(filter) = &grant_play_tagged.spell_filter {
            let mut permission = grant_play_tagged.clone();
            permission.spell_filter = None;
            // "You may cast it from your graveyard as an Adventure until the
            // end of your next turn" (Hildibrand, Mosswood Dreadknight): the
            // Adventure-subtype spell restriction is the adventurer-face cast.
            let mut adventure_only = crate::target::ObjectFilter::default();
            adventure_only.subtypes = vec![crate::types::Subtype::Adventure];
            if filter.subtypes.as_slice() == [crate::types::Subtype::Adventure]
                && *filter == adventure_only
            {
                // A zone-only resolution filter names where the card is cast
                // from ("from your graveyard").
                let zone_only = permission.filter.as_ref().and_then(|filter| {
                    let zone = filter.zone?;
                    let mut bare = filter.clone();
                    bare.zone = None;
                    (bare == crate::target::ObjectFilter::default()).then_some(zone)
                });
                let zone_word = match zone_only {
                    Some(crate::zone::Zone::Graveyard) => Some("graveyard"),
                    Some(crate::zone::Zone::Hand) => Some("hand"),
                    Some(crate::zone::Zone::Library) => Some("library"),
                    _ => None,
                };
                let from_zone = match zone_word {
                    Some(word) => {
                        permission.filter = None;
                        format!(" from your {word}")
                    }
                    None => String::new(),
                };
                let base = describe_effect(&Effect::new(permission));
                let base = base.trim_end_matches('.');
                return if let Some((head, tail)) = base.split_once(" until ") {
                    format!("{head}{from_zone} as an Adventure until {tail}")
                } else {
                    format!("{base}{from_zone} as an Adventure")
                };
            }
            // "you may play cards you own exiled this way until the end of
            // your next turn" (Wheel of Potential): an ownership-only face
            // restriction on a land-or-spell play permission names the
            // permitted cards rather than gating on "if it's a spell".
            let mut owner_only = crate::target::ObjectFilter::default();
            owner_only.owner = filter.owner.clone();
            if grant_play_tagged.allow_land
                && let Some(owner) = filter.owner.as_ref()
                && *filter == owner_only
            {
                let base = describe_effect(&Effect::new(permission.clone()));
                let owner = describe_player_filter(owner);
                let own = player_verb(&owner, "own", "owns");
                for phrase in [" play that card", " play those cards", " play them", " play it"] {
                    if let Some((head, tail)) = base.split_once(phrase) {
                        return format!("{head} play cards {owner} {own} exiled this way{tail}");
                    }
                }
            }
            let spell = describe_cast_spell_filter(filter, CastSpellFilterContext::EnclosingPermission);
            return format!("{} if it's {}", describe_effect(&Effect::new(permission)), with_indefinite_article(&spell));
        }
        if let Some(reduction) = &grant_play_tagged.spell_cost_reduction {
            let mut permission = grant_play_tagged.clone();
            permission.spell_cost_reduction = None;
            let actor = if permission.player == PlayerFilter::You {
                "you cast".to_string()
            } else {
                format!("{} casts", describe_player_filter(&permission.player))
            };
            return format!(
                "{}. Spells {actor} this way cost {} less to cast",
                describe_effect(&Effect::new(permission)),
                reduction.to_oracle(),
            );
        }

        if let Some(condition) = &grant_play_tagged.during_turns_attacked_with {
            let verb = if grant_play_tagged.allow_land { "play" } else { "cast" };
            let attackers = if condition.filter.source {
                "this creature".to_string()
            } else if condition.minimum > 1 {
                format!(
                    "{} or more {}",
                    ironsmith_core::cardinal_word(condition.minimum)
                        .unwrap_or_else(|| condition.minimum.to_string()),
                    pluralize_noun_phrase(&describe_for_each_filter(&condition.filter))
                )
            } else {
                with_indefinite_article(&describe_for_each_filter(&condition.filter))
            };
            let mana_suffix = grant_play_tagged
                .mana_spend_cast_suffix("that spell")
                .unwrap_or_default();
            let object = if grant_play_tagged.cast_pool_is_plural {
                "those cards"
            } else {
                "that card"
            };
            return format!(
                "During any turn you attacked with {attackers}, {} may {verb} {object}{mana_suffix}",
                describe_player_filter(&grant_play_tagged.player),
            );
        }
        if grant_play_tagged.during_turns_cast_another_spell {
            // The card's own quoted permission (the exiled card's owner is
            // the permission's player), gated on cast history this turn.
            let verb = if grant_play_tagged.allow_land { "play" } else { "cast" };
            return format!(
                "For as long as it remains exiled, it has \"You may {verb} this card from exile as long as you've cast another spell this turn.\""
            );
        }
        if let Some(rendered) =
            describe_temporary_tagged_permission_surface(grant_play_tagged, false)
        {
            return rendered;
        }
        if let Some(counter_type) = grant_play_tagged.during_turns_counter_put_on_source {
            let verb = if grant_play_tagged.allow_land { "play" } else { "cast" };
            return format!(
                "During any turn you put {} on this permanent, {} may {verb} that card",
                with_indefinite_article(&format!("{} counter", counter_type.description())),
                describe_player_filter(&grant_play_tagged.player),
            );
        }
        let timing = match grant_play_tagged.duration {
            crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn => "this turn".to_string(),
            crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnStart => "until your next turn".to_string(),
            crate::effects::GrantPlayTaggedDuration::DuringYourNextTurn => "during your next turn".to_string(),
            crate::effects::GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn => {
                "until end of combat on your next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd => {
                "until the end of your next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextTurnEnd => {
                "until the end of their next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextTurnStart => {
                "until their next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::DuringPlayerNextTurn => {
                "during their next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilEndOfCombatOnPlayerNextTurn => {
                "until end of combat on their next turn".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilYourNextEndStep => {
                "until your next end step".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextEndStep => {
                "until their next end step".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::UntilSourceExilesAnother => {
                "until this source exiles another card".to_string()
            }
            crate::effects::GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled => { "after the current turn has ended and for as long as it remains exiled".into() }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled => {
                if grant_play_tagged.cast_pool_is_plural {
                    "for as long as they remain exiled".to_string()
                } else {
                    "for as long as it remains exiled".to_string()
                }
            }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield => {
                let source = grant_play_tagged.surface.as_ref().and_then(|surface| surface.battlefield_source.as_ref())
                    .map(ironsmith_core::SourceReferenceSurface::display_text).unwrap_or_else(crate::compiled_text::source_bound_this_src);
                format!("for as long as {source} remains on the battlefield")
            }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsYouControlSource => {
                let source = grant_play_tagged
                    .surface
                    .as_ref()
                    .and_then(|surface| surface.control_source.as_ref())
                    .map(ironsmith_core::SourceReferenceSurface::display_text)
                    .unwrap_or_else(|| crate::compiled_text::source_bound_reference("this source"));
                format!("for as long as you control {source}")
            }
        };
        let verb = if grant_play_tagged.allow_land {
            "play"
        } else {
            "cast"
        };
        let helper_tag = grant_play_tagged.tag.as_str() == "__it__"
            || matches!(
                grant_play_tagged.tag.as_str(),
                "exiled" | "revealed" | "looked" | "chosen" | "searched"
            )
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "exiled")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "revealed")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "looked")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "chosen")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "chosen_exiled")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "searched");
        let helper_exiled =
            crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "exiled");
        let helper_consult_match = crate::cards::is_sentence_helper_tag(
            grant_play_tagged.tag.as_str(),
            "consult_match",
        );
        // Authored object references are independent of the compiler's tag
        // spelling (for example a searched face-down card or a triggering Aura).
        let authored_card_reference = grant_play_tagged.surface.as_ref()
            .and_then(|surface| surface.object.as_ref())
            .is_some_and(|object| matches!(object,
                ironsmith_core::GrantPlayTaggedObjectSurface::It
                | ironsmith_core::GrantPlayTaggedObjectSurface::ThatCard
                | ironsmith_core::GrantPlayTaggedObjectSurface::ThatCardFromExile
                | ironsmith_core::GrantPlayTaggedObjectSurface::ThatSpell
            ));
        let helper_tag = helper_tag || helper_consult_match || authored_card_reference;
        let authored_chosen_cards = grant_play_tagged.surface.as_ref().is_some_and(|surface| {
            surface.object == Some(ironsmith_core::GrantPlayTaggedObjectSurface::TheChosenCards)
        });
        let object_text = if authored_chosen_cards {
            "the chosen cards".to_string()
        } else if grant_play_tagged.cast_pool_is_plural && helper_tag {
            if grant_play_tagged.allow_land {
                // "You may play lands and cast spells from among the exiled
                // cards" (Elder Brain): the authored definite description.
                match grant_play_tagged
                    .surface
                    .as_ref()
                    .and_then(|surface| surface.object.as_ref())
                {
                    Some(
                        ironsmith_core::GrantPlayTaggedObjectSurface::LandsAndSpellsFromAmongTheExiledCards,
                    ) => "lands and cast spells from among the exiled cards".to_string(),
                    // "You may play up to two of those cards until the end of
                    // your next turn" (March of Reckless Joy): a capped pool.
                    _ => match grant_play_tagged.max_plays {
                        Some(max_plays) if max_plays >= 2 => format!(
                            "up to {} of those cards",
                            small_number_word(max_plays).unwrap_or_else(|| max_plays.to_string())
                        ),
                        // "you may play one of those cards" (Flameskull): a
                        // single play shared by the plural pool.
                        Some(1) => "one of those cards".to_string(),
                        _ => "those cards".to_string(),
                    },
                }
            } else {
                match grant_play_tagged
                    .surface
                    .as_ref()
                    .and_then(|surface| surface.object.as_ref())
                {
                    Some(
                        ironsmith_core::GrantPlayTaggedObjectSurface::SpellsFromAmongThoseExiledCards,
                    ) => "spells from among those exiled cards".to_string(),
                    _ => "spells from among those cards".to_string(),
                }
            }
        } else if crate::cards::is_sentence_helper_tag(
            grant_play_tagged.tag.as_str(),
            "pile_program_exiled_by_player",
        ) {
            // Per-player exile pool ("players may play cards they exiled
            // this way", Memory Vessel): each iteration tags only that
            // player's own exiled cards.
            "the cards they exiled this way".to_string()
        } else if grant_play_tagged.allow_land && helper_exiled {
            if grant_play_tagged.max_plays == Some(1)
                && grant_play_tagged.duration
                    == crate::effects::GrantPlayTaggedDuration::ForAsLongAsYouControlSource
            {
                // "you may play one of the exiled cards" (Kotose).
                "one of those cards".to_string()
            } else if grant_play_tagged.cast_pool_is_plural
                && let Some(max_plays) = grant_play_tagged.max_plays
                && max_plays >= 2
            {
                // "You may play up to two of those cards until the end of
                // your next turn" (March of Reckless Joy): a capped pool.
                format!(
                    "up to {} of those cards",
                    small_number_word(max_plays).unwrap_or_else(|| max_plays.to_string())
                )
            } else if grant_play_tagged.cast_pool_is_plural
                && grant_play_tagged.max_plays == Some(1)
            {
                "one of those cards".to_string()
            } else {
                use ironsmith_core::GrantPlayTaggedObjectSurface as Surface;
                let object = grant_play_tagged
                    .surface
                    .as_ref()
                    .and_then(|surface| surface.object.as_ref());
                match (grant_play_tagged.max_plays, object) {
                    (None, Some(Surface::Them)) => "them",
                    (None, Some(Surface::ThoseCards)) => "those cards",
                    _ if grant_play_tagged.cast_pool_is_plural => "those cards",
                    _ => "that card",
                }
                .to_string()
            }
        } else if grant_play_tagged.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            && grant_play_tagged.max_plays == Some(1)
            && !grant_play_tagged.cast_pool_is_plural
            && !authored_card_reference
        {
            // "you may play a card exiled with Raphael" (Raphael, Most
            // Attitude): one play from this source's linked exile pile.
            "a card exiled with this permanent".to_string()
        } else if grant_play_tagged.tag.kind().is_internal_of(crate::tag::TagRole::Source)
            || grant_play_tagged.tag.as_str() == "__it__"
            || matches!(
                grant_play_tagged.tag.as_str(),
                "exiled" | "revealed" | "looked" | "chosen" | "searched"
            )
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "exiled")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "revealed")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "looked")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "chosen")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "chosen_exiled")
            || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "searched")
            || helper_consult_match
            || authored_card_reference
        {
            "that card".to_string()
        } else if grant_play_tagged.tag.as_str() == "triggering" {
            // "you may play those cards" over the cards a "one or more cards"
            // zone-change trigger moved (The Madcap Jester).
            if grant_play_tagged.cast_pool_is_plural
                || grant_play_tagged.surface.as_ref().is_some_and(|surface| {
                    surface.object == Some(ironsmith_core::GrantPlayTaggedObjectSurface::ThoseCards)
                })
            {
                "those cards".to_string()
            } else {
                "that card".to_string()
            }
        } else {
            format!("tagged '{}' cards", grant_play_tagged.tag.as_str())
        };
        // A characteristic filter over a plural tagged pool narrows which of
        // those cards may be played: "you may play lands from among those
        // cards" (The Omenkeel), "you may cast creature spells from among
        // those cards".
        let object_text = match grant_play_tagged.filter.as_ref() {
            Some(filter) if grant_play_tagged.cast_pool_is_plural && helper_tag => {
                let land_only = crate::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    card_types: vec![crate::types::CardType::Land],
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(crate::target::ObjectFilter::default())
                });
                if grant_play_tagged.allow_land && *filter == land_only {
                    "lands from among those cards".to_string()
                } else if !grant_play_tagged.allow_land && *filter != crate::target::ObjectFilter::default() {
                    object_text
                } else {
                    object_text
                }
            }
            _ => object_text,
        };
        if grant_play_tagged.mana_spend_mode
            != ironsmith_core::value_model::ManaSpendMode::Normal
        {
            if helper_tag
                && !grant_play_tagged.allow_land
                && grant_play_tagged.duration
                    == crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
            {
                if !grant_play_tagged.cast_pool_is_plural {
                    let mana_clause = grant_play_tagged
                        .mana_spend_cast_clause("that spell")
                        .expect("flexible mana grant has a cast clause");
                    return format!(
                        "{} may cast that card this turn, and {mana_clause}",
                        describe_player_filter(&grant_play_tagged.player),
                    );
                }
                let mana_clause = grant_play_tagged
                    .mana_spend_cast_clause("them")
                    .expect("flexible mana grant has a cast clause");
                return format!(
                    "{} may cast spells from among those cards this turn, and {mana_clause}",
                    describe_player_filter(&grant_play_tagged.player),
                );
            }
            if helper_tag
                && !grant_play_tagged.allow_land
                && grant_play_tagged.duration
                    == crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd
            {
                let mana_clause = grant_play_tagged
                    .mana_spend_cast_clause("that spell")
                    .expect("flexible mana grant has a cast clause");
                return format!(
                    "Until the end of your next turn, {} may cast that card and {mana_clause}",
                    describe_player_filter(&grant_play_tagged.player),
                );
            }
            let pronoun = if object_text == "that card" {
                "that spell"
            } else {
                "them"
            };
            let mana_suffix = grant_play_tagged
                .mana_spend_cast_suffix(pronoun)
                .expect("flexible mana grant has a cast clause");
            return format!(
                "{} may {verb} {object_text} {timing}{mana_suffix}",
                describe_player_filter(&grant_play_tagged.player),
            );
        }
        if helper_tag
            && !grant_play_tagged.allow_land
            && grant_play_tagged.duration == crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
            && matches!(grant_play_tagged.player, PlayerFilter::You)
        {
            if (helper_exiled || helper_consult_match)
                && !grant_play_tagged.cast_pool_is_plural
            {
                return "you may cast that card this turn".to_string();
            }
            let cards_text = if grant_play_tagged.tag.as_str() == "exiled"
                || crate::cards::is_sentence_helper_tag(grant_play_tagged.tag.as_str(), "exiled")
            {
                "those exiled cards"
            } else {
                "those cards"
            };
            return format!("Until end of turn, you may cast spells from among {cards_text}");
        }
        let free_price = if source_presence_free_price { " without paying its mana cost" } else { "" };
        let mut rendered = format!(
            "{} may {verb} {object_text}{free_price} {timing}",
            describe_player_filter(&grant_play_tagged.player),
        );
        if let Some(cost) = &grant_play_tagged.spell_cost_increase {
            rendered.push_str(&format!(
                ". Each spell cast this way costs {} more to cast",
                cost.to_oracle()
            ));
        }
        if grant_play_tagged.lands_enter_tapped {
            rendered.push_str(". Each land played this way enters tapped");
        }
        return rendered;
    }
    if let Some(grant_tagged_spell_life) =
        effect.downcast_ref::<crate::effects::GrantTaggedSpellLifeCostByManaValueEffect>()
    {
        return format!(
            "{} may cast {} from exile this turn by paying life equal to their mana value",
            describe_player_filter(&grant_tagged_spell_life.player),
            "those spells"
        );
    }
    if let Some(grant_tagged_spell_free_cast) =
        effect.downcast_ref::<crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
    {
        let helper_tag = grant_tagged_spell_free_cast.tag.as_str() == "__it__"
            || matches!(
                grant_tagged_spell_free_cast.tag.as_str(),
                "exiled" | "revealed" | "looked" | "chosen" | "searched"
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "exiled",
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "revealed",
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "looked",
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "chosen",
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "searched",
            )
            || crate::cards::is_sentence_helper_tag(
                grant_tagged_spell_free_cast.tag.as_str(),
                "consult_match",
            );
        let helper_exiled = crate::cards::is_sentence_helper_tag(
            grant_tagged_spell_free_cast.tag.as_str(),
            "exiled",
        ) || grant_tagged_spell_free_cast.tag.as_str() == "exiled";
        let object_text = if helper_exiled {
            "those exiled cards"
        } else if helper_tag {
            "that card"
        } else {
            "those spells"
        };
        let cost_text = if helper_exiled {
            "their mana costs"
        } else if helper_tag {
            "its mana cost"
        } else {
            "their mana costs"
        };
        let zone_text = match grant_tagged_spell_free_cast.zone {
            Some(crate::zone::Zone::Exile) if crate::compiled_text::free_cast_zone_is_implied() => "",
            Some(crate::zone::Zone::Exile) => " from exile",
            Some(crate::zone::Zone::Library) => " from a library",
            Some(crate::zone::Zone::Graveyard) => " from a graveyard",
            Some(crate::zone::Zone::Hand) => " from hand",
            Some(crate::zone::Zone::Battlefield) => " from the battlefield",
            Some(crate::zone::Zone::Stack) => " from the stack",
            Some(crate::zone::Zone::Command) => " from the command zone",
            Some(crate::zone::Zone::Ante) => " from ante",
            Some(crate::zone::Zone::OutsideGame) => " from outside the game",
            None => "",
        };
        let bound_source = crate::compiled_text::source_bound_reference("this source");
        let you_control_source = format!("for as long as you control {bound_source}");
        let source_on_battlefield = format!("for as long as {bound_source} remains on the battlefield");
        let timing_text = match grant_tagged_spell_free_cast.duration {
            crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn => "this turn",
            crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnStart => "until your next turn",
            crate::effects::GrantPlayTaggedDuration::DuringYourNextTurn => "during your next turn",
            crate::effects::GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn => {
                "until end of combat on your next turn"
            }
            crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd => {
                "until the end of your next turn"
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextTurnEnd => {
                "until the end of their next turn"
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextTurnStart => {
                "until their next turn"
            }
            crate::effects::GrantPlayTaggedDuration::DuringPlayerNextTurn => {
                "during their next turn"
            }
            crate::effects::GrantPlayTaggedDuration::UntilEndOfCombatOnPlayerNextTurn => {
                "until end of combat on their next turn"
            }
            crate::effects::GrantPlayTaggedDuration::UntilYourNextEndStep => {
                "until your next end step"
            }
            crate::effects::GrantPlayTaggedDuration::UntilPlayerNextEndStep => {
                "until their next end step"
            }
            crate::effects::GrantPlayTaggedDuration::UntilSourceExilesAnother => {
                "until this source exiles another card"
            }
            crate::effects::GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled => { "after the current turn has ended and for as long as it remains exiled".into() }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled => {
                "for as long as it remains exiled"
            }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsYouControlSource => {
                you_control_source.as_str()
            }
            crate::effects::GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield => {
                source_on_battlefield.as_str()
            }
        };
        return format!(
            "{} may cast {object_text}{zone_text} {timing_text} without paying {cost_text}",
            describe_player_filter(&grant_tagged_spell_free_cast.player),
        );
    }
    if let Some(may_cast_matching) =
        effect.downcast_ref::<crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>()
    {
        let player = describe_player_filter(&may_cast_matching.player);
        fn alternative_cast_kind_text(kind: crate::filter::AlternativeCastKind) -> &'static str {
            match kind {
                crate::filter::AlternativeCastKind::Blitz => "blitz",
                crate::filter::AlternativeCastKind::Dash => "dash",
                crate::filter::AlternativeCastKind::Flashback => "flashback",
                crate::filter::AlternativeCastKind::JumpStart => "jump-start",
                crate::filter::AlternativeCastKind::Escape => "escape",
                crate::filter::AlternativeCastKind::Madness => "madness",
                crate::filter::AlternativeCastKind::Miracle => "miracle",
                crate::filter::AlternativeCastKind::Suspend => "suspend",
                crate::filter::AlternativeCastKind::Foretell => "foretell",
            }
        }

        if may_cast_matching.zone == Zone::Hand
            && may_cast_matching.zone_owner != may_cast_matching.player
            && may_cast_matching.filter
                == crate::target::ObjectFilter::nonland().in_zone(Zone::Hand)
            && matches!(
                may_cast_matching.payment,
                ironsmith_core::MayCastMatchingSpellPayment::WithoutPayingManaCost
            )
        {
            return format!(
                "{player} may cast a spell from among those cards without paying its mana cost"
            );
        }
        // "You may cast a spell from your hand without paying its mana cost
        // if it has the same name as a spell that was cast this turn."
        // (Twinning Glass): the same-name relation is authored as a trailing
        // condition on the cast spell.
        if may_cast_matching.zone == Zone::Hand
            && may_cast_matching.zone_owner == may_cast_matching.player
            && may_cast_matching.player == crate::target::PlayerFilter::You
            && matches!(
                may_cast_matching.payment,
                ironsmith_core::MayCastMatchingSpellPayment::WithoutPayingManaCost
            )
            && let [constraint] = may_cast_matching.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            && constraint.tag.as_str() == ironsmith_core::SPELLS_CAST_THIS_TURN_TAG
            && {
                let mut rest = may_cast_matching.filter.clone();
                rest.tagged_constraints.clear();
                rest.owner = None;
                rest.zone = None;
                rest.excluded_card_types.retain(|card_type| *card_type != CardType::Land);
                rest.union_surface = Default::default();
                rest == crate::target::ObjectFilter::default()
            }
        {
            return format!(
                "{player} may cast a spell from your hand without paying its mana cost if it has the same name as a spell that was cast this turn"
            );
        }

        // "your commander" is definite; any other spell description takes
        // an indefinite article.
        let own_commander = may_cast_matching.filter
            == crate::target::ObjectFilter::default()
                .commander()
                .owned_by(crate::target::PlayerFilter::You);
        let mut spell_text = if own_commander {
            "your commander".to_string()
        } else {
            describe_cast_spell_filter(
                &may_cast_matching.filter,
                CastSpellFilterContext::EnclosingPermission,
            )
        };
        if spell_text == "spell" {
            spell_text = "a spell".to_string();
        } else if !own_commander {
            spell_text = with_indefinite_article(&spell_text);
        }
        let where_x_suffix = apply_mana_value_where_x_surface(&mut spell_text, &may_cast_matching.filter);
        let zone_text = match may_cast_matching.zone {
            Zone::Hand => {
                let owner = if may_cast_matching.zone_owner == may_cast_matching.player {
                    &may_cast_matching.player
                } else {
                    &may_cast_matching.zone_owner
                };
                format!("from {} hand", describe_possessive_player_filter(owner))
            }
            Zone::Graveyard => {
                if may_cast_matching.filter.owner == Some(crate::filter::PlayerFilter::You) {
                    "from your graveyard".to_string()
                } else {
                    "from a graveyard".to_string()
                }
            }
            Zone::Library => "from a library".to_string(),
            Zone::Exile => "from exile".to_string(),
            Zone::Battlefield => "from the battlefield".to_string(),
            Zone::Stack => "from the stack".to_string(),
            Zone::Command => "from the command zone".to_string(),
            Zone::Ante => "from ante".to_string(),
            Zone::OutsideGame => "from outside the game".to_string(),
        };
        match may_cast_matching.payment {
            ironsmith_core::MayCastMatchingSpellPayment::WithoutPayingManaCost => {
                return format!(
                    "{player} may cast {spell_text} {zone_text} without paying its mana cost{where_x_suffix}"
                );
            }
            ironsmith_core::MayCastMatchingSpellPayment::AlternativeCost(kind) => {
                return format!(
                    "{player} may cast {spell_text} {zone_text}. If you do, pay its {} cost rather than its mana cost",
                    alternative_cast_kind_text(kind)
                );
            }
        }
    }
    if let Some(grant_next_spell_cost_reduction) =
        effect.downcast_ref::<crate::effects::GrantNextSpellCostReductionEffect>()
    {
        let player_text = describe_player_filter(&grant_next_spell_cost_reduction.player);
        // The caster is spelled by the "<player> cast" clause; a mid-phrase
        // "cast by you" (before "of the chosen type") would repeat it.
        let spell_text = if grant_next_spell_cost_reduction.filter.cast_by.as_ref()
            == Some(&grant_next_spell_cost_reduction.player)
            && (grant_next_spell_cost_reduction.filter.chosen_card_type
                || grant_next_spell_cost_reduction.filter.chosen_creature_type)
        {
            let mut filter = grant_next_spell_cost_reduction.filter.clone();
            filter.cast_by = None;
            describe_cast_limit_spell_filter(&filter)
        } else {
            describe_cast_limit_spell_filter(&grant_next_spell_cost_reduction.filter)
        };
        let direction = if grant_next_spell_cost_reduction.increases_cost {
            "more"
        } else {
            "less"
        };
        let player_suffix = format!(" cast by {player_text}");
        let cast_by_text = grant_next_spell_cost_reduction
            .filter
            .cast_by
            .as_ref()
            .map(describe_player_filter);
        let cast_by_suffix = cast_by_text.as_ref().map(|text| format!(" cast by {text}"));
        let spell_text = spell_text
            .strip_suffix(player_suffix.as_str())
            .or_else(|| {
                cast_by_suffix
                    .as_ref()
                    .and_then(|suffix| spell_text.strip_suffix(suffix.as_str()))
            })
            .unwrap_or(spell_text.as_str());
        if grant_next_spell_cost_reduction.applies_to_all_matching_this_turn {
            let duration_text = match grant_next_spell_cost_reduction.duration {
                Until::EndOfTurn => "this turn".to_string(),
                _ => describe_until(&grant_next_spell_cost_reduction.duration),
            };
            let (reduction, where_suffix) = grant_next_spell_cost_reduction
                .generic_reduction
                .as_ref()
                .map(|value| match value {
                    Value::Fixed(amount) => (format!("{{{amount}}}"), String::new()),
                    Value::X => ("{X}".to_string(), String::new()),
                    _ => (
                        "{X}".to_string(),
                        format!(", where X is {}", describe_value(value)),
                    ),
                })
                .unwrap_or_else(|| {
                    (
                        grant_next_spell_cost_reduction.reduction.to_oracle(),
                        String::new(),
                    )
                });
            let plural_spell_text = if grant_next_spell_cost_reduction.filter.zone
                == Some(Zone::Exile)
                && grant_next_spell_cost_reduction
                    .filter
                    .cast_by
                    .as_ref()
                    .is_some_and(|cast_by| cast_by == &grant_next_spell_cost_reduction.player)
                && grant_next_spell_cost_reduction.filter.card_types.is_empty()
            {
                format!("spells {player_text} cast from exile")
            } else {
                pluralize_cast_spell_description(spell_text)
            };
            // The exile-cast-by-self surface ("spells you cast from exile") already names
            // the caster, so don't re-append it (which produced "... you casts cost ...").
            let cast_by_already_in_plural = grant_next_spell_cost_reduction.filter.zone
                == Some(Zone::Exile)
                && grant_next_spell_cost_reduction
                    .filter
                    .cast_by
                    .as_ref()
                    .is_some_and(|cast_by| cast_by == &grant_next_spell_cost_reduction.player)
                && grant_next_spell_cost_reduction.filter.card_types.is_empty();
            if let Some(cast_by) = grant_next_spell_cost_reduction.filter.cast_by.as_ref()
                && !cast_by_already_in_plural
            {
                let caster_text = if matches!(cast_by, PlayerFilter::Target(_)) {
                    "that player".to_string()
                } else {
                    describe_player_filter(cast_by)
                };
                let plural_spell_text =
                    if !grant_next_spell_cost_reduction.filter.card_types.is_empty() {
                        let card_type_words = grant_next_spell_cost_reduction
                            .filter
                            .card_types
                            .iter()
                            .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                            .collect::<Vec<_>>();
                        format!("{} spells", join_with_and(&card_type_words))
                    } else {
                        plural_spell_text
                    };
                return format!(
                    "{} {} {} cost {} {} to cast {}{}",
                    plural_spell_text,
                    caster_text,
                    player_verb(&caster_text, "cast", "casts"),
                    reduction,
                    direction,
                    duration_text,
                    where_suffix,
                );
            }
            if grant_next_spell_cost_reduction.filter.cast_by.is_none()
                && grant_next_spell_cost_reduction.filter.zone.is_none()
            {
                return format!(
                    "{} cost {} {} to cast {}{}",
                    plural_spell_text, reduction, direction, duration_text, where_suffix,
                );
            }
            return format!(
                "{} {} cost {} {} to cast{}",
                plural_spell_text, duration_text, reduction, direction, where_suffix,
            );
        }
        let duration_text = if grant_next_spell_cost_reduction.starts_during_next_turn {
            if player_text == "you" { "during your next turn".to_string() }
            else { format!("during {player_text}'s next turn") }
        } else { match grant_next_spell_cost_reduction.duration {
            Until::EndOfTurn => "this turn".to_string(),
            _ => describe_until(&grant_next_spell_cost_reduction.duration),
        }};
        if grant_next_spell_cost_reduction.pay_life_equal_to_mana_value {
            return format!(
                "Rather than pay the mana cost of the next {spell_text} {player_text} cast {duration_text}, {player_text} may pay life equal to that spell's mana value",
            );
        }
        if grant_next_spell_cost_reduction.without_paying_mana_cost {
            return format!(
                "The next {spell_text} {player_text} cast {duration_text} can be cast without paying its mana cost",
            );
        }
        let (reduction, where_suffix) = grant_next_spell_cost_reduction
            .generic_reduction
            .as_ref()
            .map(|value| {
                let resolution_suffix = if value.has_surface_hint(
                    ironsmith_core::ValueSurfaceHint::AsThisAbilityResolves,
                ) {
                    " as this ability resolves"
                } else {
                    ""
                };
                (
                    "{X}".to_string(),
                    format!(
                        ", where X is {}{resolution_suffix}",
                        describe_value(value)
                    ),
                )
            })
            .unwrap_or_else(|| {
                (
                    grant_next_spell_cost_reduction.reduction.to_oracle(),
                    String::new(),
                )
            });
        return format!(
            "The next {} {} cast {} costs {} {} to cast{}",
            spell_text,
            player_text,
            duration_text,
            reduction,
            direction,
            where_suffix,
        );
    }
    if let Some(grant_next_spell_ability) =
        effect.downcast_ref::<crate::effects::GrantNextSpellAbilityEffect>()
    {
        let player_text = describe_player_filter(&grant_next_spell_ability.player);
        let mut spell_text = describe_cast_limit_spell_filter(&grant_next_spell_ability.filter);
        if grant_next_spell_ability.filter.zone == Some(Zone::Hand)
            && grant_next_spell_ability
                .filter
                .cast_by
                .as_ref()
                .is_some_and(|cast_by| cast_by == &grant_next_spell_ability.player)
            && grant_next_spell_ability.filter.card_types.len() == 2
            && grant_next_spell_ability
                .filter
                .card_types
                .contains(&CardType::Instant)
            && grant_next_spell_ability
                .filter
                .card_types
                .contains(&CardType::Sorcery)
        {
            spell_text = "an instant or sorcery spell from your hand".to_string();
        }
        let player_suffix = format!(" cast by {player_text}");
        let spell_text = spell_text
            .strip_suffix(player_suffix.as_str())
            .unwrap_or(spell_text.as_str());
        if matches!(grant_next_spell_ability.mode, ironsmith_core::NextSpellGrantMode::CastTiming | ironsmith_core::NextSpellGrantMode::PlayTiming) {
            let play = grant_next_spell_ability.mode == ironsmith_core::NextSpellGrantMode::PlayTiming;
            let verb = if play { "play" } else { "cast" };
            let participle = if play { "played" } else { "cast" };
            // "The next creature card you play this turn" (Scout's Warning):
            // a played object is a card, not a spell.
            let subject = if play {
                let mut card = grant_next_spell_ability.filter.clone();
                card.cast_by = None;
                card.set_explicit_card_noun(true);
                strip_leading_article(&card.description()).to_string()
            } else {
                spell_text.to_string()
            };
            return format!("The next {subject} {player_text} {verb} this turn can be {participle} as though it had flash");
        }
        let granted_text = describe_inline_ability(&grant_next_spell_ability.ability);
        if grant_next_spell_ability.mode == ironsmith_core::NextSpellGrantMode::EntryFollowup {
            // The carried trigger is an external program envelope, never an
            // ability placed on the future creature itself.
            let printed = granted_text.trim_matches('"');
            let body = printed.split_once(',').map(|(_, body)| body.trim()).unwrap_or(printed);
            return format!("When the next {} {} cast this turn enters, {}", spell_text.to_string(), player_text, body);
        }
        if grant_next_spell_ability.repeat_for_turn {return format!("Whenever {player_text} cast {spell_text} this turn, it gains {granted_text} as it is cast");}
        if spell_text.contains("from your hand") && player_text == "you" {
            return format!(
                "When you next cast {} this turn, it gains {}",
                spell_text,
                lowercase_first(&granted_text),
            );
        }
        // "The next creature spell you cast this turn can't be countered"
        // (Insist): the granted rule reads as the spell's own predicate.
        if let crate::ability::AbilityKind::Static(static_ability) =
            &grant_next_spell_ability.ability.kind
            && static_ability.id() == crate::static_abilities::StaticAbilityId::CantBeCountered
        {
            return format!("The next {spell_text} {player_text} cast this turn can't be countered");
        }
        return format!(
            "The next {} {} cast this turn has {}",
            spell_text,
            player_text,
            lowercase_first(&granted_text),
        );
    }
    if effect
        .downcast_ref::<crate::effects::MeleeEffect>()
        .is_some()
    {
        return "This creature gets +1/+1 until end of turn for each opponent you attacked this combat".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::player::MayCastForMiracleCostEffect>()
        .is_some()
    {
        return "You may cast it for its miracle cost".to_string();
    }
    if let Some(move_counters) = effect.downcast_ref::<crate::effects::MoveCountersEffect>()
        && move_counters.count == ironsmith_core::effect::CounterMoveAmount::AnyNumberOfAnyKind
    {
        let from = match &move_counters.from {
            ChooseSpec::All(_) => format!("from among {}", describe_choose_spec(&move_counters.from)),
            _ => format!("from {}", describe_choose_spec(&move_counters.from)),
        };
        return format!(
            "Move any number of counters {from} onto {}",
            describe_move_counters_destination(&move_counters.to)
        );
    }
    if let Some(move_counters) = effect.downcast_ref::<crate::effects::MoveCountersEffect>() {
        return format!(
            "Move {} from {} onto {}",
            match &move_counters.count {
                ironsmith_core::effect::CounterMoveAmount::Exact(count) => describe_put_counter_phrase(count, move_counters.counter_type),
                ironsmith_core::effect::CounterMoveAmount::AnyNumber => format!("any number of {} counters", move_counters.counter_type.description()),
                ironsmith_core::effect::CounterMoveAmount::All => format!("all {} counters", move_counters.counter_type.description()),
                ironsmith_core::effect::CounterMoveAmount::AnyNumberOfAnyKind => "any number of counters".to_string(),
                ironsmith_core::effect::CounterMoveAmount::OneOrMoreOfAnyKind => "one or more counters".to_string(),
                ironsmith_core::effect::CounterMoveAmount::OneOfEachKindAbsentFromRecipient => format!(
                    "a counter of each kind not on {}",
                    describe_move_counters_destination(&move_counters.to)
                ),
            },
            describe_choose_spec(&move_counters.from),
            describe_move_counters_destination(&move_counters.to)
        );
    }
    if let Some(move_counter) = effect.downcast_ref::<crate::effects::MoveOneCounterEffect>() {
        let mut to_text = describe_choose_spec(&move_counter.to);
        // "onto a second target creature": the destination is a target
        // other than the one the counter leaves.
        if move_counter.to.is_target()
            && move_counter.to.count().is_single()
            && let ChooseSpec::Object(filter) = move_counter.to.base()
        {
            let phrase = filter.describe();
            if phrase.exclusion() == Some(ironsmith_core::filter_model::FilterExclusionWord::Another)
                && let Some(rest) = phrase.without_exclusion()
            {
                to_text = if phrase.is_target() {
                    format!("a second {rest}")
                } else {
                    format!("a second target {rest}")
                };
            }
        }
        return format!(
            "Move a counter from {} onto {}",
            describe_choose_spec(&move_counter.from),
            to_text
        );
    }
    if effect
        .downcast_ref::<crate::effects::NinjutsuCostEffect>()
        .is_some()
    {
        return "Return an unblocked attacker you control to its owner's hand".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::SneakCostEffect>()
        .is_some()
    {
        return "Return an unblocked attacker you control to its owner's hand".to_string();
    }
    if effect
        .downcast_ref::<crate::effects::NinjutsuEffect>()
        .is_some()
    {
        return "Put this card onto the battlefield tapped and attacking".to_string();
    }
    if let Some(blocked)=effect.downcast_ref::<crate::effects::BecomeBlockedEffect>() {
        let subject=describe_choose_spec(&blocked.target);
        let verb=if blocked.target.is_single() {"becomes"}else{"become"};
        return format!("{} {verb} blocked",capitalize_first(&subject));
    }
    if let Some(remove_from_combat) =
        effect.downcast_ref::<crate::effects::RemoveFromCombatEffect>()
    {
        return format!(
            "Remove {} from combat",
            describe_choose_spec(&remove_from_combat.spec)
        );
    }
    if let Some(renown) = effect.downcast_ref::<crate::effects::RenownEffect>() {
        return format!(
            "If this creature isn't renowned, put {} +1/+1 counter{} on it and it becomes renowned",
            renown.amount,
            if renown.amount == 1 { "" } else { "s" }
        );
    }
    if let Some(return_from_graveyard_or_exile) =
        effect.downcast_ref::<crate::effects::ReturnFromGraveyardOrExileToBattlefieldEffect>()
    {
        return format!(
            "Return this card from your graveyard or from exile to the battlefield{}",
            if return_from_graveyard_or_exile.tapped {
                " tapped"
            } else {
                ""
            }
        );
    }
    if let Some(sac_source_when_tagged_leaves) =
        effect.downcast_ref::<crate::effects::SacrificeSourceWhenTaggedLeavesEffect>()
    {
        return format!(
            "When tagged '{}' object leaves the battlefield, sacrifice this source",
            sac_source_when_tagged_leaves.tag.as_str()
        );
    }
    if let Some(saddle) = effect.downcast_ref::<crate::effects::SaddleCostEffect>() {
        return format!(
            "Tap any number of untapped creatures you control other than this permanent with total power {} or more",
            saddle.required_power
        );
    }
    if let Some(schedule_tagged_leaves) =
        effect.downcast_ref::<crate::effects::ScheduleEffectsWhenTaggedLeavesEffect>()
    {
        return format!(
            "When tagged '{}' object leaves the battlefield, {}",
            schedule_tagged_leaves.tag.as_str(),
            describe_effect_list(&schedule_tagged_leaves.effects)
        );
    }
    if let Some(remove)=effect.downcast_ref::<crate::effects::RemoveOptionalTextFragmentEffect>() {
        return format!("Remove one bracketed text fragment from {}",describe_choose_spec(&remove.target));
    }
    if let Some(link)=effect.downcast_ref::<crate::effects::LinkPermanentsEffect>() {
        return format!("Link {} to {} by the {} relation for as long as both remain {} on the battlefield under your control",describe_choose_spec(&link.source),describe_choose_spec(&link.target),link.relation,if link.require_creatures {"creatures"}else{"permanents"});
    }
    if effect
        .downcast_ref::<crate::effects::SoulbondPairEffect>()
        .is_some()
    {
        return "Pair this creature with another unpaired creature you control".to_string();
    }
    if let Some(level) = effect.downcast_ref::<crate::effects::SetClassLevelEffect>() {
        return format!("This Class becomes level {}", level.level);
    }
    fn describe_player_option_choice(choice: &crate::effects::ChoosePlayerOptionEffect) -> String {
        let options = match choice.options.as_slice() {
            [] => String::new(),
            [only] => only.clone(),
            [first, second] => format!("{first} or {second}"),
            [init @ .., last] => format!("{}, or {last}", init.join(", ")),
        };
        let options = match choice.number {
            Some(range) => match (range.min, range.max) {
                (0, None) => "a number".to_string(),
                (min, None) => format!("a number {min} or greater"),
                (min, Some(max)) => format!("a number between {min} and {max}"),
            },
            None => options,
        };
        let options = if choice.exclude_source_history {
            format!("{options} that hasn't been chosen")
        } else {
            options
        };
        let verb_prefix = if choice.secret { "secretly " } else { "" };
        if choice.guess {
            let reveal = if choice.reveals_chosen_number_after_guess {
                ", then you reveal the number you chose"
            } else {
                ""
            };
            return if choice.choose_one_participant {
                format!("An opponent guesses which number you chose{reveal}")
            } else {
                format!("Each opponent guesses which number you chose{reveal}")
            };
        }
        if matches!(choice.participants, PlayerFilter::You) {
            return format!("{}hoose {options}", if choice.secret { "Secretly c" } else { "C" });
        }
        let (subject, noun) = match &choice.participants {
            PlayerFilter::Any => ("Each player", "player"),
            PlayerFilter::Opponent => ("Each opponent", "opponent"),
            PlayerFilter::NotYou => ("Each other player", "other player"),
            _ => ("Each player", "player"),
        };
        match choice.chooser {
            crate::effects::PlayerOptionChooser::Participant => {
                format!("{subject} {verb_prefix}chooses {options}")
            }
            crate::effects::PlayerOptionChooser::Controller => {
                format!("For each {noun}, {verb_prefix}choose {options}")
            }
        }
    }
    if let Some(choice) = effect.downcast_ref::<crate::effects::ChoosePlayerOptionEffect>() {
        return describe_player_option_choice(choice);
    }
    if effect
        .downcast_ref::<crate::effects::ControlVotesThisTurnEffect>()
        .is_some()
    {
        return "You choose how each player votes this turn".to_string();
    }
    if let Some(day_night) = effect.downcast_ref::<crate::effects::SetDayNightEffect>() {
        return match day_night.designation {
            crate::effects::DayNightDesignation::Day => "It becomes day".to_string(),
            crate::effects::DayNightDesignation::Night => "It becomes night".to_string(),
        };
    }
    if let Some(reanimation) = effect.downcast_ref::<crate::effects::UnearthEffect>() {
        return if reanimation.descriptive {
            "Return this card from your graveyard to the battlefield. It gains haste. Exile it at the beginning of the next end step or if it would leave the battlefield".to_string()
        } else { "Unearth".to_string() };
    }
    if let Some(may_move) = effect.downcast_ref::<crate::effects::MayMoveToZoneEffect>() {
        let destination = match may_move.zone {
            crate::zone::Zone::Hand => "into your hand",
            crate::zone::Zone::Exile => "into exile",
            crate::zone::Zone::Graveyard => "into its owner's graveyard",
            crate::zone::Zone::Library => "into its owner's library",
            crate::zone::Zone::Battlefield => "onto the battlefield",
            crate::zone::Zone::Command => "into the command zone",
            crate::zone::Zone::Ante => "into ante",
            crate::zone::Zone::Stack => "onto the stack",
            crate::zone::Zone::OutsideGame => "outside the game",
        };
        return format!(
            "{} may put {} {}",
            describe_player_filter(&may_move.decider),
            describe_choose_spec(&may_move.target),
            destination
        );
    }
    if let Some(vote) = effect.downcast_ref::<crate::effects::VoteEffect>() {
        if !vote.payloads.is_empty() {
            // Project the ordered payload program onto the option-local /
            // trailing-effect shape the authored vote renderers read
            // ("Council's dilemma — ...", "Will of the council — ..."). The
            // projection only feeds rendering; the payload order is kept by
            // the definition itself.
            let mut legacy = vote.clone();
            legacy.payloads.clear();
            let mut trailing = Vec::new();
            let mut projected = true;
            for payload in &vote.payloads {
                match payload {
                    ironsmith_core::VotePayload::Effects(effects) => {
                        trailing.extend(effects.iter().cloned());
                    }
                    ironsmith_core::VotePayload::ForEachVote { option, effects } => {
                        let crate::effects::VoteChoice::NamedOptions(options) = &mut legacy.choice
                        else {
                            projected = false;
                            break;
                        };
                        let Some(slot) = options
                            .iter_mut()
                            .find(|candidate| candidate.name.eq_ignore_ascii_case(option))
                        else {
                            projected = false;
                            break;
                        };
                        slot.effects_per_vote.extend(effects.iter().cloned());
                    }
                }
            }
            // "each player votes for blue, black, red, or green. This creature
            // gains protection from each color with the most votes or tied
            // for most votes" (Council Guardian): one most-or-tied gate per
            // color option, each granting protection from exactly that color
            // to the same subject.
            if projected
                && let crate::effects::VoteChoice::NamedOptions(options) = &vote.choice
                && options.len() >= 2
                && trailing.len() == options.len()
            {
                let mut shared_subject: Option<String> = None;
                let mut collapsed = true;
                for (option, effect) in options.iter().zip(trailing.iter()) {
                    let name = option.name.to_ascii_lowercase();
                    let is_color = matches!(
                        name.as_str(),
                        "white" | "blue" | "black" | "red" | "green"
                    );
                    let subject = effect
                        .downcast_ref::<crate::effects::ConditionalEffect>()
                        .filter(|conditional| {
                            is_color
                                && conditional.if_false.is_empty()
                                && conditional.if_true.len() == 1
                                && matches!(
                                    &conditional.condition,
                                    Condition::VoteOptionGetsMoreVotesOrTied(voted)
                                        if voted.eq_ignore_ascii_case(&option.name)
                                )
                        })
                        .and_then(|conditional| {
                            let body = describe_effect_list(&conditional.if_true);
                            body.trim()
                                .trim_end_matches('.')
                                .strip_suffix(&format!(" gains protection from {name}"))
                                .map(str::to_string)
                        });
                    match (subject, &shared_subject) {
                        (Some(subject), None) => shared_subject = Some(subject),
                        (Some(subject), Some(shared)) if &subject == shared => {}
                        _ => {
                            collapsed = false;
                            break;
                        }
                    }
                }
                if collapsed && let Some(subject) = shared_subject {
                    let mut initiation = legacy.clone();
                    if let crate::effects::VoteChoice::NamedOptions(options) =
                        &mut initiation.choice
                    {
                        for option in options {
                            option.effects_per_vote.clear();
                        }
                    }
                    let opening = describe_effect(&Effect::new(initiation));
                    let opening = opening.trim().trim_end_matches('.');
                    if !opening.is_empty() {
                        return format!(
                            "{opening}. {} gains protection from each color with the most votes or tied for most votes",
                            capitalize_first(&subject)
                        );
                    }
                }
            }
            if projected {
                let mut legacy_effects = vec![Effect::new(legacy)];
                legacy_effects.extend(trailing);
                let rendered = describe_effect_list(&legacy_effects);
                if !rendered.trim().is_empty() {
                    // Council's dilemma: an open vote, starting with you,
                    // whose every option scales its own outcome per vote.
                    // The option-local renderers announce that ability word;
                    // keep it when the outcomes are vote-count programs.
                    let per_vote_options = match &vote.choice {
                        crate::effects::VoteChoice::NamedOptions(options) => {
                            options.len() >= 2
                                && options.iter().all(|option| {
                                    vote.payloads.iter().any(|payload| match payload {
                                        ironsmith_core::VotePayload::ForEachVote {
                                            option: name,
                                            ..
                                        } => name.eq_ignore_ascii_case(&option.name),
                                        ironsmith_core::VotePayload::Effects(effects) => {
                                            format!("{effects:?}").contains(&format!(
                                                "VoteCount({:?})",
                                                option.name
                                            ))
                                        }
                                    })
                                })
                        }
                        _ => false,
                    };
                    if per_vote_options
                        && vote.starting_with_controller
                        && !vote.secret
                        && vote.controller_extra_votes == 0
                        && rendered.starts_with("Starting with you, ")
                    {
                        return format!("Council's dilemma — {rendered}");
                    }
                    return rendered;
                }
            }
            let mut initiation = vote.clone();
            initiation.payloads.clear();
            if let crate::effects::VoteChoice::NamedOptions(options) = &mut initiation.choice {
                for option in options {
                    option.effects_per_vote.clear();
                }
            }
            let mut clauses = vec![describe_effect(&Effect::new(initiation))];
            for payload in &vote.payloads {
                let clause = match payload {
                    ironsmith_core::VotePayload::Effects(effects) => describe_effect_list(effects),
                    ironsmith_core::VotePayload::ForEachVote { option, effects } => format!(
                        "For each {} vote, {}",
                        option.to_ascii_lowercase(),
                        lowercase_first(describe_effect_list(effects).trim().trim_end_matches('.')),
                    ),
                };
                if !clause.trim().is_empty() {
                    clauses.push(clause);
                }
            }
            return clauses.into_iter().map(|clause| {
                clause.trim().trim_end_matches('.').to_string()
            }).collect::<Vec<_>>().join(". ");
        }
        if let Some(compact) = describe_named_vote_per_vote_effects(vote) {
            return compact;
        }
        let choices = match &vote.choice {
            crate::effects::VoteChoice::NamedOptions(options) => join_with_or(
                &options
                    .iter()
                    .map(|option| option.name.to_ascii_lowercase())
                    .collect::<Vec<_>>(),
            ),
            crate::effects::VoteChoice::Objects { filter, count } => match (count.min, count.max) {
                (1, Some(1)) => filter.description(),
                (0, Some(1)) => {
                    format!("up to one {}", strip_leading_article(&filter.description()))
                }
                _ => format!(
                    "{} {}",
                    describe_choice_count(count),
                    pluralize_noun_phrase(strip_leading_article(&filter.description()))
                ),
            },
            crate::effects::VoteChoice::Players {
                filter,
                exclude_voter,
            } => {
                let filter_already_excludes_voter = matches!(
                    filter,
                    PlayerFilter::Excluding { base, excluded }
                        if **base == PlayerFilter::Any
                            && **excluded == PlayerFilter::IteratedPlayer
                );
                if *exclude_voter
                    && (*filter == PlayerFilter::Any || filter_already_excludes_voter)
                {
                    "another player".to_string()
                } else {
                    // "each player secretly votes for a player" (Círdan).
                    let noun = strip_leading_article(&describe_player_filter(filter)).to_string();
                    if noun == "player" || noun == "opponent" {
                        with_indefinite_article(&noun)
                    } else {
                        noun
                    }
                }
            }
        };
        let mut suffix = String::new();
        if vote.controller_extra_votes > 0 {
            suffix.push_str(&format!(
                "; you vote an additional {} time{}",
                vote.controller_extra_votes,
                if vote.controller_extra_votes == 1 {
                    ""
                } else {
                    "s"
                }
            ));
        }
        if vote.controller_optional_extra_votes > 0 {
            suffix.push_str(&format!(
                "; you may vote an additional {} time{}",
                vote.controller_optional_extra_votes,
                if vote.controller_optional_extra_votes == 1 {
                    ""
                } else {
                    "s"
                }
            ));
        }
        if vote.secret {
            if matches!(vote.choice, crate::effects::VoteChoice::Players { .. }) {
                return format!(
                    "Secret council — Each player secretly votes for {}, then those votes are revealed{}",
                    choices, suffix
                );
            }
            return format!(
                "Each player secretly votes for {}, then those votes are revealed{}",
                choices, suffix
            );
        }
        let starting = if vote.starting_with_controller {
            "Starting with you, "
        } else {
            ""
        };
        return format!("{starting}each player votes for {}{}", choices, suffix);
    }
    if let Some(repeat) = effect.downcast_ref::<crate::effects::RepeatEffectsEffect>() {
        if let Value::Fixed(count) = repeat.count
            && count > 1
            && let [only] = repeat.effects.as_slice()
            && let Some(open) = only.downcast_ref::<crate::effects::OpenAttractionEffect>()
            && !open.reminder
        {
            let count = number_word(count).unwrap_or_else(|| count.to_string());
            return format!("Open {count} Attractions");
        }
        // "put up to two name stickers on it" (_____ _____ Rocketship): a
        // fixed run of optional placements of one sticker kind on the same
        // referenced object.
        if let Value::Fixed(count) = repeat.count.unhinted()
            && *count > 1
            && let [only] = repeat.effects.as_slice()
            && let Some(may) = only.downcast_ref::<crate::effects::MayEffect>()
            && may.decider.is_none()
            && let [sticker_effect] = may.effects.as_slice()
            && let Some(put_sticker) =
                sticker_effect.downcast_ref::<crate::effects::PutStickerEffect>()
            && matches!(put_sticker.target, ChooseSpec::Tagged(_) | ChooseSpec::Source)
            && put_sticker.max_ticket_cost.is_none()
            && !put_sticker.without_paying_ticket_cost
        {
            let stickers = match put_sticker.action {
                crate::events::KeywordActionKind::NameSticker => "name stickers",
                crate::events::KeywordActionKind::ArtSticker => "art stickers",
                crate::events::KeywordActionKind::AbilitySticker => "ability stickers",
                _ => "stickers",
            };
            let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            return format!(
                "Put up to {count} {stickers} on {}",
                describe_choose_spec(&put_sticker.target)
            );
        }
        // "distribute up to two art stickers among one or two nonland
        // permanents you own" (Roxi): a fixed run of optional single-object
        // sticker placements, each free to pick an already stickered object.
        if let Value::Fixed(count) = repeat.count.unhinted()
            && *count > 1
            && let [only] = repeat.effects.as_slice()
            && let Some(may) = only.downcast_ref::<crate::effects::MayEffect>()
            && may.decider.is_none()
            && let [choose_effect, sticker_effect] = may.effects.as_slice()
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(put_sticker) =
                sticker_effect.downcast_ref::<crate::effects::PutStickerEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.count == crate::effect::ChoiceCount::exactly(1)
            && !choose.is_search
            && matches!(&put_sticker.target, ChooseSpec::Tagged(tag) if tag == &choose.tag)
            && put_sticker.max_ticket_cost.is_none()
            && !put_sticker.without_paying_ticket_cost
        {
            let stickers = match put_sticker.action {
                crate::events::KeywordActionKind::NameSticker => "name stickers",
                crate::events::KeywordActionKind::ArtSticker => "art stickers",
                crate::events::KeywordActionKind::AbilitySticker => "ability stickers",
                _ => "stickers",
            };
            let selection = describe_choose_selection(choose);
            let objects = pluralize_noun_phrase(strip_indefinite_article(&selection));
            let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            return format!("Distribute up to {count} {stickers} among one or {count} {objects}");
        }
        // "Manifest the top two cards of your library" (Ethereal Ambush,
        // CR 701.40c): a fixed run of single-card manifests from the same
        // library is one counted manifest.
        if let Value::Fixed(count) = repeat.count.unhinted()
            && *count > 1
            && let [only] = repeat.effects.as_slice()
            && let Some(manifest) = unwrap_tag_wrapped_effect(only)
                .downcast_ref::<crate::effects::ManifestTopCardOfLibraryEffect>()
            && !manifest.descriptive
            && manifest.player == PlayerFilter::You
        {
            let verb = if manifest.cloak { "Cloak" } else { "Manifest" };
            let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            return format!("{verb} the top {count} cards of your library");
        }
        // "Take two extra turns after this one": a fixed count of extra turns
        // is one counted noun, not a repeated sentence.
        let visible = repeat
            .effects
            .iter()
            .filter(|effect| {
                effect
                    .downcast_ref::<crate::effects::TargetOnlyEffect>()
                    .is_none_or(|target| target.explicit_declaration)
            })
            .collect::<Vec<_>>();
        if let [only] = visible.as_slice()
            && let Some(extra_turn) = only.downcast_ref::<crate::effects::ExtraTurnEffect>()
            && let Value::Fixed(count) = repeat.count.unhinted()
            && *count > 1
        {
            let player = describe_player_filter(&extra_turn.player);
            let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            return format!(
                "{player} {} {count} extra turns after this one",
                player_verb(&player, "take", "takes")
            );
        }
        // "Target opponent skips their next X turns, where X is the number
        // of coins that came up heads" (Ral Zarek): a repeated skip is one
        // counted run of skipped turns.
        if let [only] = visible.as_slice()
            && let Some(skip) = only.downcast_ref::<crate::effects::SkipTurnEffect>()
            && skip.player != PlayerFilter::IteratedPlayer
            && !matches!(repeat.count.unhinted(), Value::Fixed(_))
        {
            let player = describe_player_filter(&skip.player);
            let amount = describe_coin_result_for_each_basis(&repeat.count)
                .map(|basis| format!("the number of {}", pluralize_noun_phrase(&basis)))
                .unwrap_or_else(|| describe_value(&repeat.count));
            return format!(
                "{player} {} their next X turns, where X is {amount}",
                player_verb(&player, "skip", "skips")
            );
        }
        let repeated = describe_effect_list(&repeat.effects);
        let repeated = repeated.trim();
        if repeated.is_empty() {
            return String::new();
        }
        let repeated = lowercase_first(repeated.trim_end_matches('.'));
        if let Value::VoteCount(option) = &repeat.count {
            return format!(
                "For each {} vote, {}",
                option.to_ascii_lowercase(),
                repeated
            );
        }
        if let Value::PlayerVoteCount(filter) = &repeat.count {
            let player = match filter {
                PlayerFilter::IteratedPlayer => "that player".to_string(),
                PlayerFilter::You => "you".to_string(),
                _ => strip_leading_article(&describe_player_filter(filter)).to_string(),
            };
            return format!("For each vote {player} received, {repeated}");
        }
        if repeat
            .count
            .has_surface_hint(ValueSurfaceHint::CountersRemovedThisWay)
            && let Value::DividedRoundedDown(value, divisor) = repeat.count.unhinted()
            && matches!(value.as_ref(), Value::X)
            && *divisor > 0
        {
            let group = small_number_word(*divisor as u32).unwrap_or_else(|| divisor.to_string());
            return format!("For each {group} counters removed this way, {repeated}");
        }
        let affected_card_basis = if repeat
            .count
            .has_surface_hint(ValueSurfaceHint::CardsDiscardedThisWay)
        {
            describe_create_for_each_count(&repeat.count)
                .or_else(|| Some("card discarded this way".to_string()))
        } else if repeat
            .count
            .has_surface_hint(ValueSurfaceHint::CardsRevealedThisWay)
        {
            describe_create_for_each_count(&repeat.count)
                .or_else(|| Some("card revealed this way".to_string()))
        } else {
            None
        };
        if let Some(basis) = affected_card_basis {
            if repeat
                .count
                .has_surface_hint(ValueSurfaceHint::CardsRevealedThisWay)
                && repeat.count.has_surface_hint(ValueSurfaceHint::ForEach)
            {
                return format!("For each {basis}, {repeated}");
            }
            return format!("{repeated} for each {basis}");
        }
        let mana_symbol_group = if repeat.count.has_surface_hint(ValueSurfaceHint::ForEach) {
            match repeat.count.unhinted() {
                Value::ManaSymbolSpentToCastThisSpell { symbol, reference } => {
                    Some((symbol, reference, 1usize))
                }
                Value::DividedRoundedDown(value, divisor) if *divisor > 0 => {
                    match value.as_ref() {
                        Value::ManaSymbolSpentToCastThisSpell { symbol, reference } => {
                            Some((symbol, reference, *divisor as usize))
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some((symbol, reference, group_size)) = mana_symbol_group {
            let group = describe_mana_symbol(*symbol).repeat(group_size);
            return format!(
                "For each {group} spent to cast {}, {repeated}",
                reference.text()
            );
        }
        if repeat.count.has_surface_hint(ValueSurfaceHint::ForEach)
            && let Some((multiplier, basis)) =
                crate::compiled_text::describe_counter_for_each_basis(&repeat.count)
        {
            if multiplier == 1 {
                return format!("For each {basis}, {repeated}");
            }
            return format!("For each {basis}, {repeated} {multiplier} times");
        }
        if let Some(basis) = describe_turn_history_for_each_basis(&repeat.count) {
            return format!("For each {basis}, {repeated}");
        }
        if let Some(basis) = describe_coin_result_for_each_basis(&repeat.count) {
            return format!("For each {basis}, {repeated}");
        }
        if repeat.count.has_surface_hint(ValueSurfaceHint::ForEach)
            && let Some(basis) = describe_create_for_each_count(&repeat.count)
        {
            // A trailing "for each" after an "unless" clause would attach to
            // the unless payment ("... unless you discard a card for each 1
            // life you lost"); the repetition leads instead (Oath of Lim-Dûl).
            if repeated_process_has_unless_clause(&repeat.effects) {
                let repeated = repeated.to_string();
                return format!("For each {basis}, {repeated}");
            }
            return format!("{repeated} for each {basis}");
        }
        if repeat
            .count
            .has_surface_hint(ValueSurfaceHint::RepeatThisProcessOnce)
        {
            if let Some(repeated) = describe_repeated_choose_copy_with_cleanup(repeat) {
                return format!("{repeated}. Repeat this process once");
            }
            let repeated = repeated.to_string();
            return format!(
                "{}. Repeat this process once",
                capitalize_first(repeated.trim_end_matches('.'))
            );
        }
        if let Value::Add(initial, additional) = repeat.count.unhinted()
            && matches!(initial.as_ref(), Value::Fixed(1))
            && matches!(additional.as_ref(), Value::Fixed(0..) | Value::X)
        {
            // The compiler's finite process owner includes the initial pass.
            // Appending "1 plus X times" to the last rendered instruction
            // would attach repetition to that tail rather than the complete
            // multi-instruction process. Retain its explicit body boundary.
            let count = match additional.as_ref() {
                Value::Fixed(count) => small_number_word(*count as u32)
                    .unwrap_or_else(|| count.to_string()),
                Value::X => "X".to_string(),
                _ => unreachable!(),
            };
            let repeated = repeated.to_string();
            return format!("{}. Repeat this process {count} more times",
                capitalize_first(repeated.trim_end_matches('.')));
        }
        // "For each delay counter removed this way, you lose 1 life unless
        // you pay {1}{W}." (Delaying Shield): one pass per removed counter.
        if counters_removed_this_way_multiplier(&repeat.count) == Some(1)
            && let Some(basis) = describe_value(&repeat.count)
                .strip_prefix("the number of ")
                .and_then(|rest| rest.strip_suffix(" counters removed this way"))
                .map(|counter| format!("{counter} counter removed this way"))
        {
            return format!("For each {basis}, {repeated}");
        }
        // "Copy that card three times. You may cast the copies without
        // paying their mana costs." (Mnemonic Deluge): the repetition counts
        // copies, so it attaches to the copy instruction. A bound count reads
        // "Copy that card X times, where X is ..." (Infinite Diversity).
        if let Some(cast_tail) = {
                let body = repeated.trim_end_matches('.');
                body.strip_prefix("copy that card. You may cast the copy")
            }
            && matches!(cast_tail, "" | " without paying its mana cost")
            && let Some(times) = match repeat.count.unhinted() {
                Value::Fixed(2) => Some("twice".to_string()),
                Value::Fixed(count) if *count > 2 => Some(format!(
                    "{} times",
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string())
                )),
                Value::Fixed(_) => None,
                _ => Some(format!("X times, where X is {}", describe_value(&repeat.count))),
            }
        {
            let cost = if cast_tail.is_empty() {
                ""
            } else {
                " without paying their mana costs"
            };
            return format!("Copy that card {times}. You may cast the copies{cost}");
        }
        // A repeated multi-clause process (Torment of Hailfire's "loses 3
        // life unless ...") cannot carry a trailing "X times" unambiguously.
        if !matches!(repeat.count.unhinted(), Value::Fixed(_))
            && repeated_process_has_unless_clause(&repeat.effects)
        {
            return format!(
                "Repeat the following process {} times. {}",
                describe_value(&repeat.count),
                capitalize_first(&repeated)
            );
        }
        // "You may cast up to three spells from among face-up cards your
        // opponents own from exile without paying their mana costs" (Ashiok):
        // a fixed number of independent free casts from one exile pool.
        if let Value::Fixed(count) = repeat.count.unhinted()
            && *count >= 2
            && let [only] = repeat.effects.as_slice()
            && let Some(may_cast) = only
                .downcast_ref::<crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>()
            && may_cast.zone == Zone::Exile
            && may_cast.payment
                == ironsmith_core::MayCastMatchingSpellPayment::WithoutPayingManaCost
        {
            let mut core = may_cast.filter.clone();
            let owner = core.owner.take();
            let face_up = core.face_down == Some(false);
            core.face_down = None;
            let owner_text = match owner {
                None => Some(""),
                Some(PlayerFilter::Opponent) => Some(" your opponents own"),
                Some(PlayerFilter::You) => Some(" you own"),
                Some(_) => None,
            };
            if core == crate::target::ObjectFilter::nonland().in_zone(Zone::Exile)
                && let Some(owner_text) = owner_text
            {
                let face = if face_up { "face-up " } else { "" };
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} may cast up to {count_text} spells from among {face}cards{owner_text} from exile without paying their mana costs",
                    describe_player_filter(&may_cast.player)
                );
            }
        }
        return match repeat.count.unhinted() {
            Value::Fixed(1) => repeated,
            Value::Fixed(2) => format!("{repeated} twice"),
            _ => format!("{repeated} {} times", describe_value(&repeat.count)),
        };
    }
    if let Some(grant) = effect.downcast_ref::<crate::effects::GrantActivationCostAlternativeEffect>() {
        return format!("While {} has the {} status, you may pay {} rather than pay the activation cost of each of its {}activated abilities {} each turn", describe_choose_spec(&grant.target), grant.status, grant.replacement_cost.to_oracle(), if grant.nonloyalty_only { "nonloyalty " } else { "" }, if grant.max_uses_per_ability_each_turn == 1 { "once".into() } else { format!("{} times", grant.max_uses_per_ability_each_turn) });
    }
    if let Some(record) = effect.downcast_ref::<ironsmith_core::RecordSourceCollectionEffect>() {
        let source=record.source_tag.as_ref().map_or_else(||"this card".to_string(),|tag|format!("the object tagged \"{}\"",tag.as_str()));
        let zone=|zone|match zone{ironsmith_core::Zone::Battlefield=>"on the battlefield".to_string(),ironsmith_core::Zone::Stack=>"on the stack".to_string(),ironsmith_core::Zone::Exile=>"in exile".to_string(),ironsmith_core::Zone::Command=>"in the command zone".to_string(),other=>format!("in the {:?}",other).to_ascii_lowercase()};
        let owner=record.source_zone.map(|owner|format!("that source remains {} and ",zone(owner))).unwrap_or_default();
        return format!("Record {} in the {} collection of {} while {}those members remain {}",describe_choose_spec(&record.target),record.name,source,owner,zone(record.member_zone));
    }
    if effect.downcast_ref::<ironsmith_core::effect::RememberOriginalMovementArrivalsEffect>().is_some() {
        return "remember the original cards exiled this way".to_string();
    }
    if let Some(inspection)=effect.downcast_ref::<crate::effects::GrantExileControllerInspectionEffect>() {
        return format!("Allow the controllers of {} to look at {} for as long as it remains exiled",describe_choose_spec(&inspection.sources),describe_choose_spec(&inspection.target));
    }
    if let Some(designation) = effect.downcast_ref::<crate::effects::SetPermanentDesignationEffect>() {
        return match &designation.designation {
            ironsmith_core::PermanentDesignation::CustomStatusInZone { name, zone, present, carry_to_stack } => {
                let zone = match zone { crate::zone::Zone::Command => "in the command zone", crate::zone::Zone::Exile => "in exile", _ => "in its zone" };
                if *present { format!("Give {} the {name} status {zone}{}", describe_choose_spec(&designation.target), if *carry_to_stack { " and on the spell it becomes" } else { "" }) }
                else { format!("Remove the {name} status from {} {zone}", describe_choose_spec(&designation.target)) }
            },
            ironsmith_core::PermanentDesignation::Harnessed => format!("If {} isn't harnessed, it becomes harnessed", describe_choose_spec(&designation.target)),
            ironsmith_core::PermanentDesignation::CustomStatusUntilEvent { name, event } => format!("Give {} the {name} status until it {}", describe_choose_spec(&designation.target), match event { ironsmith_core::CustomStatusExpiryEvent::TurnsFaceUp => "turns face up".to_string(), ironsmith_core::CustomStatusExpiryEvent::PhasesIn => "phases in".to_string(), ironsmith_core::CustomStatusExpiryEvent::NoCounters(kind) => format!("has no {} counters on it", kind.description()) }),
            ironsmith_core::PermanentDesignation::CustomStatus { name, until_end_of_turn } => format!("Give {} the {name} status{}", describe_choose_spec(&designation.target), if *until_end_of_turn { " until end of turn" } else { "" }),
        };
    }
    if let Some(program) = effect.downcast_ref::<crate::effects::FirstResolutionEachTurnEffect>() {
        return format!("Resolve the first {} ability you control this turn as follows: {}", program.label, describe_effect_list(&program.effects));
    }
    if let Some(program) = effect.downcast_ref::<crate::effects::NamedActionProgramEffect>() {
        let header = match program.completion {
            ironsmith_core::effect::NamedActionProgramCompletion::ProgramCompleted => "as follows",
            ironsmith_core::effect::NamedActionProgramCompletion::NonemptyObjects => "with tokens created this way if any are created",
            ironsmith_core::effect::NamedActionProgramCompletion::ProposedObjects => "on the proposed objects as follows",
            ironsmith_core::effect::NamedActionProgramCompletion::ProposedObjectsWithAvailableChoices => "on the proposed objects as follows, completing the action only if all choices were available",
            ironsmith_core::effect::NamedActionProgramCompletion::AcceptedPayment => "with objects chosen this way if the following cost is paid",
        };
        let actor = if program.player == crate::target::PlayerFilter::You { "Perform".to_owned() }
            else { format!("{} performs", describe_player_filter(&program.player)) };
        return format!("{actor} the {} action {header}: {}", program.label, describe_effect_list(&program.effects));
    }
    if let Some(action) = effect.downcast_ref::<crate::effects::PerformNamedActionEffect>() {
        let objects = if let Some((_, prior)) = action.prior_objects {
            if prior == ironsmith_core::PriorEffectAction::CountersPut { " with objects given counters this way".into() }
            else { format!(" with objects {} this way", crate::compiled_text::normalize_common::describe_prior_effect_action(prior)) }
        } else {action.objects.as_ref().map(|objects| format!(" with {}", describe_choose_spec(objects))).unwrap_or_default()};
        return if let Some(performer)=&action.performer {format!("Have {} perform the {} action{}",describe_choose_spec(performer),action.label,objects)}else{format!("Perform the {} action{}", action.label, objects)};
    }
    if let Some(keyword) = effect.downcast_ref::<crate::effects::EmitKeywordActionEffect>() {
        if keyword.action == crate::events::KeywordActionKind::Harness && keyword.amount == 1 {
            return "harness this permanent".to_string();
        }
        if keyword.action == crate::events::KeywordActionKind::Forage && keyword.amount == 1 {
            return "forage".to_string();
        }
        if keyword.action == crate::events::KeywordActionKind::Planeswalk && keyword.amount == 1 {
            return "planeswalk".to_string();
        }
        if keyword.action == crate::events::KeywordActionKind::AssembleContraption
            && keyword.amount == 1
        {
            return "assemble a Contraption".to_string();
        }
        if keyword.action == crate::events::KeywordActionKind::ChaosEnsues && keyword.amount == 1 {
            return "chaos ensues".to_string();
        }
        // Runtime keyword-action events are instrumentation; they should not leak
        // into oracle-like rendered rules text.
        return String::new();
    }
    if effect
        .downcast_ref::<crate::effects::EmitGiftGivenEffect>()
        .is_some()
    {
        // Gift trigger instrumentation is runtime-only and should stay hidden.
        return String::new();
    }
    if effect
        .downcast_ref::<crate::effects::VariableCasualtyPlaneswalkerCopyEffect>()
        .is_some()
    {
        // Casualty X on a planeswalker spell (CR 702.153a, CR 707.10): the
        // copy's exceptions are part of the printed keyword line.
        return "copy this spell. The copy isn't legendary and has starting loyalty X, where X is the sacrificed creature's power".to_string();
    }
    if let Some(group) = effect.downcast_ref::<crate::effects::ForEachAnnouncedTargetSlotEffect>() {
        // Generic fallback; card-level renderers recover the printed
        // per-payment sentences when the whole program is recognized.
        return format!(
            "for each of {}, {}",
            describe_choose_spec(&group.target_spec),
            lowercase_first(&describe_effect_list(&group.effects))
        );
    }
    "Unsupported effect".to_string()
}

