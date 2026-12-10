use super::*;

pub(super) fn describe_for_players_keep_hand_then_shuffle_remainder(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.starting_with_controller || for_players.stop_after_first_happened {
        return None;
    }
    let subject = match for_players.filter {
        PlayerFilter::Any => "Each player",
        PlayerFilter::Opponent => "Each opponent",
        PlayerFilter::NotYou => "Each other player",
        _ => return None,
    };
    let [choose, shuffle] = for_players.effects.as_slice() else {
        return None;
    };
    let choose = structural_unwrap_render_wrappers(choose)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let shuffle = structural_unwrap_render_wrappers(shuffle)
        .downcast_ref::<crate::effects::ShuffleObjectsIntoLibraryEffect>()?;
    if choose.chooser != PlayerFilter::IteratedPlayer
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || choose.count.random
        || choose.top_only
        || choose.bottom_only
        || !choose.additional_zones.is_empty()
        || choose.zone != Some(Zone::Hand)
        || shuffle.player != PlayerFilter::IteratedPlayer
        || shuffle.owner_library_destination
        || shuffle.possessive_owner_subject
    {
        return None;
    }
    let mut selected_filter = choose.filter.clone();
    selected_filter.union_surface = Default::default();
    let mut expected = ObjectFilter::default();
    expected.zone = Some(Zone::Hand);
    expected.owner = Some(PlayerFilter::IteratedPlayer);
    if selected_filter != expected {
        return None;
    }
    let ChooseSpec::All(remainder) = shuffle.target.base() else {
        return None;
    };
    let mut remainder = remainder.clone();
    remainder.union_surface = Default::default();
    if remainder != expected.not_tagged(choose.tag.clone()) {
        return None;
    }
    let count = describe_choice_count(&choose.count);
    let noun = if choose.count.min == 1 && choose.count.max == Some(1) {
        "card"
    } else {
        "cards"
    };
    Some(format!(
        "{subject} chooses {count} {noun} in their hand, then shuffles the rest into their library"
    ))
}

pub(super) fn describe_for_players_choose_each_graveyard_then_owner_shuffle(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.filter != PlayerFilter::Any
        || for_players.starting_with_controller
        || for_players.stop_after_first_happened
    {
        return None;
    }
    let [choose_effect, shuffle_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if choose.chooser != PlayerFilter::You
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || choose.zone != Some(Zone::Graveyard)
        || !choose.additional_zones.is_empty()
    {
        return None;
    }
    let exact = match (choose.count.min, choose.count.max) {
        (min, Some(max))
            if min == max && min >= 2 && !choose.count.dynamic_x && !choose.count.random =>
        {
            min
        }
        _ => return None,
    };

    let mut normalized_filter = choose.filter.clone();
    normalized_filter.union_surface = Default::default();
    let mut expected_filter = ObjectFilter::default();
    expected_filter.zone = Some(Zone::Graveyard);
    expected_filter.owner = Some(PlayerFilter::IteratedPlayer);
    if normalized_filter != expected_filter {
        return None;
    }

    let (shuffle_effect, _) = unwrap_with_id(shuffle_effect);
    let shuffle =
        shuffle_effect.downcast_ref::<crate::effects::ShuffleObjectsIntoLibraryEffect>()?;
    let ChooseSpec::Tagged(shuffle_tag) = shuffle.target.base() else {
        return None;
    };
    if shuffle_tag != &choose.tag
        || shuffle.owner_library_destination
        || shuffle.possessive_owner_subject
        || !matches!(
            &shuffle.player,
            PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(owner_tag))
                | PlayerFilter::AliasedOwnerOf(crate::filter::ObjectRef::Tagged(owner_tag))
                if owner_tag == shuffle_tag
        )
    {
        return None;
    }

    let count = number_word(exact as i32).unwrap_or_else(|| exact.to_string());
    Some(format!(
        "Choose {count} cards in each graveyard. Their owners shuffle those cards into their libraries"
    ))
}

pub(in crate::compiled_text) fn describe_for_players_unless_pays(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.starting_with_controller || for_players.stop_after_first_happened {
        return None;
    }
    let [effect_root] = for_players.effects.as_slice() else {
        return None;
    };
    let effect_root = structural_unwrap_render_wrappers(effect_root);
    let effect = effect_root
        .downcast_ref::<crate::effects::SequenceEffect>()
        .filter(|sequence| {
            sequence.surface == ironsmith_core::SequenceSurface::Coordinated
                && sequence.result_label.is_none()
                && sequence.effects.len() == 1
        })
        .map_or(effect_root, |sequence| &sequence.effects[0]);
    let effect = structural_unwrap_render_wrappers(effect);
    let unless_pays = effect.downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless_pays.player != PlayerFilter::IteratedPlayer {
        return None;
    }

    if !for_players.starting_with_controller
        && !for_players.stop_after_first_happened
        && matches!(
            for_players.filter,
            PlayerFilter::Any | PlayerFilter::Opponent
        )
        && let [consequence_effect] = unless_pays.effects.as_slice()
        && let Some(lose_life) = consequence_effect.downcast_ref::<crate::effects::LoseLifeEffect>()
        && lose_life.player == ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        && let ironsmith_core::TotalCostKind::OneOf(branches) = unless_pays.cost.kind()
        && branches.len() == 2
    {
        fn participant_payment_branch(
            branch: &crate::cost::TotalCost,
        ) -> Option<(&'static str, String)> {
            let [cost] = branch.as_all()? else {
                return None;
            };
            let effect = structural_unwrap_render_wrappers(cost.effect_ref()?);
            if let Some(sacrifice) = sacrifice_view(effect)
                && sacrifice.player == &PlayerFilter::You
                && *sacrifice.count == Value::Fixed(1)
            {
                let display = describe_total_cost_payment(branch);
                let object = display.strip_prefix("Sacrifice ")?;
                return Some(("sacrifice", format!("sacrifices {object} of their choice")));
            }
            let discard = effect.downcast_ref::<crate::effects::DiscardEffect>()?;
            if discard.player != PlayerFilter::You
                || discard.count != Value::Fixed(1)
                || discard.random
                || discard.any_number
                || discard.card_filter.is_some()
            {
                return None;
            }
            Some(("discard", "discards a card".to_string()))
        }

        let payments = branches
            .iter()
            .map(participant_payment_branch)
            .collect::<Option<Vec<_>>>()?;
        let kinds = payments.iter().map(|(kind, _)| *kind).collect::<Vec<_>>();
        if kinds.contains(&"sacrifice") && kinds.contains(&"discard") {
            let subject = if for_players.filter == PlayerFilter::Opponent {
                "Each opponent"
            } else {
                "Each player"
            };
            let consequence = describe_effect_list(&unless_pays.effects);
            let consequence = consequence
                .trim()
                .trim_end_matches('.')
                .strip_prefix("that player ")
                .or_else(|| {
                    consequence
                        .trim()
                        .trim_end_matches('.')
                        .strip_prefix("That player ")
                })?;
            return Some(format!(
                "{subject} {consequence} unless that player {}",
                payments
                    .into_iter()
                    .map(|(_, text)| text)
                    .collect::<Vec<_>>()
                    .join(" or ")
            ));
        }
    }

    if for_players.filter == PlayerFilter::Opponent
        && let [create_effect] = unless_pays.effects.as_slice()
        && let Some(create) = create_effect.downcast_ref::<crate::effects::CreateTokenEffect>()
        && create.controller == PlayerFilter::You
        && create.controller_target.is_none()
        && create.actor_surface_explicit
        && let Some([cost]) = unless_pays.cost.as_all()
        && let Some(sacrifice) = cost
            .effect_ref()
            .map(structural_unwrap_render_wrappers)
            .and_then(|effect| effect.downcast_ref::<crate::effects::SacrificeEffect>())
        && sacrifice.player == PlayerFilter::You
        && sacrifice.count == Value::Fixed(1)
        && sacrifice.filter == ObjectFilter::creature().controlled_by(PlayerFilter::You)
    {
        let consequence = lowercase_first(
            describe_effect_list(&unless_pays.effects)
                .trim()
                .trim_end_matches('.'),
        );
        return Some(format!(
            "For each opponent, {consequence} unless that player sacrifices a creature of their choice"
        ));
    }

    let player_filter_text = describe_for_each_player_filter(&for_players.filter);
    let each_player = strip_leading_article(&player_filter_text);
    // The consequence continues the leading "For each ..." clause.
    let consequence = lowercase_first(describe_effect_list(&unless_pays.effects).trim_start());
    let payment = describe_total_cost_payment(&unless_pays.cost);
    let payment_action = if let Some([cost]) = unless_pays.cost.as_all()
        && let Some(effect) = cost.effect_ref()
        && let Some(sacrifice) = sacrifice_view(structural_unwrap_render_wrappers(effect))
        && sacrifice.player == &PlayerFilter::You
        && *sacrifice.count == Value::Fixed(1)
        && let Some(object) = payment.strip_prefix("Sacrifice ")
    {
        format!("sacrifice {object} of their choice")
    } else {
        format!("pay {payment}")
    };
    Some(format!(
        "For each {each_player}, {consequence} unless they {payment_action}"
    ))
}

pub(super) fn describe_for_each_prevent_combat_damage_unless_pays(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    let [effect] = for_each.effects.as_slice() else {
        return None;
    };
    let unless_pays = effect.downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    let [prevent_effect] = unless_pays.effects.as_slice() else {
        return None;
    };
    let prevents_iterated_until_eot = prevent_effect
        .downcast_ref::<crate::effects::PreventAllCombatDamageFromEffect>()
        .is_some_and(|prevent_from| {
            matches!(prevent_from.source, ChooseSpec::Iterated)
                && matches!(prevent_from.until, Until::EndOfTurn)
        })
        || prevent_effect
            .downcast_ref::<crate::effects::PreventAllCombatDamageEffect>()
            .is_some_and(|prevent_combat| {
                matches!(
                    prevent_combat.target,
                    crate::effects::CombatDamagePreventionTarget::From(ChooseSpec::Iterated)
                ) && matches!(prevent_combat.until, Until::EndOfTurn)
            });
    if !prevents_iterated_until_eot {
        return None;
    }

    let filter_text = strip_indefinite_article(&for_each.filter.description()).to_string();
    let source_text = if for_each
        .filter
        .card_types
        .contains(&crate::types::CardType::Creature)
    {
        "that creature"
    } else {
        "that object"
    };
    let payer = describe_player_filter(&unless_pays.player);
    let payment = describe_total_cost_payment(&unless_pays.cost);
    Some(format!(
        "For each {filter_text}, prevent all combat damage that would be dealt by {source_text} this turn unless {payer} pays {payment}"
    ))
}

pub(super) fn filter_is_tagged_it(filter: &ObjectFilter) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == "__it__"
    })
}

pub(super) fn describe_tagged_it_damage_source(filter: &ObjectFilter) -> Option<&'static str> {
    if !filter_is_tagged_it(filter) {
        return None;
    }
    if filter
        .card_types
        .contains(&crate::types::CardType::Creature)
    {
        return Some("that creature");
    }
    if filter
        .card_types
        .contains(&crate::types::CardType::Artifact)
    {
        return Some("that artifact");
    }
    if filter
        .card_types
        .contains(&crate::types::CardType::Enchantment)
    {
        return Some("that enchantment");
    }
    if filter.card_types.contains(&crate::types::CardType::Land) {
        return Some("that land");
    }
    Some("that object")
}

pub(super) fn describe_colored_card_type_damage_sources(filter: &ObjectFilter) -> Option<String> {
    if filter.card_types.len() != 1 {
        return None;
    }
    let colors = filter.colors?;
    if colors.is_empty() {
        return None;
    }
    if filter.zone.is_some_and(|zone| zone != Zone::Battlefield) {
        return None;
    }
    let expected = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        zone: filter.zone,
        card_types: filter.card_types.clone(),
        colors: Some(colors),
        ..Default::default()
    });
    if filter != &expected {
        return None;
    }
    let type_text = pluralize_noun_phrase(filter.card_types[0].name());
    let sources = crate::color::Color::ALL
        .into_iter()
        .filter(|color| colors.contains(*color))
        .map(|color| format!("{} {type_text}", color.name()))
        .collect::<Vec<_>>();
    Some(join_with_and(&sources))
}

pub(crate) fn describe_tagged_this_way_action(filter: &ObjectFilter) -> Option<&'static str> {
    filter.tagged_constraints.iter().find_map(|constraint| {
        if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject {
            return None;
        }
        let tag = constraint.tag.as_str();
        if tag == "__it__" && filter.zone == Some(Zone::Exile) {
            return Some("exiled");
        }
        this_way_action_from_tag(&constraint.tag)
    })
}

pub(crate) fn describe_each_controlled_by_iterated(filter: &ObjectFilter) -> Option<String> {
    if filter.controller != Some(PlayerFilter::IteratedPlayer) {
        return None;
    }
    if !filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && filter.subtypes.is_empty()
        && filter.supertypes.is_empty()
        && filter.colors.is_none()
        && filter.excluded_card_types.is_empty()
        && filter.excluded_subtypes.is_empty()
        && filter.excluded_supertypes.is_empty()
        && filter.excluded_colors.is_empty()
        && !filter.token
        && !filter.nontoken
        && !filter.tapped
        && !filter.untapped
        && !filter.attacking
        && !filter.nonattacking
        && !filter.blocking
        && !filter.nonblocking
        && !filter.blocked
        && !filter.unblocked
        && matches!(filter.zone, None | Some(Zone::Battlefield))
        && filter.tagged_constraints.is_empty()
        && filter.targets_object.is_none()
        && filter.targets_player.is_none()
        && filter.ability_markers.is_empty()
        && filter.excluded_ability_markers.is_empty()
        && !filter.noncommander
    {
        let words = filter
            .card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect::<Vec<_>>();
        let list = match words.len() {
            0 => String::new(),
            1 => words[0].clone(),
            2 => format!("{} and {}", words[0], words[1]),
            _ => {
                let mut out = words[..words.len() - 1].join(", ");
                out.push_str(", and ");
                out.push_str(&words[words.len() - 1]);
                out
            }
        };
        let other = if filter.other { "other " } else { "" };
        return Some(format!("each {other}{list} they control"));
    }
    None
}

/// The sacrifice names exactly the chosen object, by tag or by an identity
/// constraint against that choice.
pub(crate) fn sacrifices_exactly_chosen(target: &ChooseSpec, chosen: &crate::TagKey) -> bool {
    match target.base() {
        ChooseSpec::Tagged(tag) => tag == chosen,
        ChooseSpec::Object(filter) => {
            let [constraint] = filter.tagged_constraints.as_slice() else {
                return false;
            };
            let mut rest = filter.clone();
            rest.tagged_constraints.clear();
            rest.zone = None;
            constraint.tag == *chosen
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        | crate::filter::TaggedOpbjectRelation::SameObjectId
                        | crate::filter::TaggedOpbjectRelation::SameStableId
                )
                && rest == ObjectFilter::default()
        }
        _ => false,
    }
}

/// "Each opponent chooses a <permanent> they control and sacrifices it": the
/// iterated player's single choice among permanents they control, then that
/// same player's sacrifice of exactly the chosen object.
pub(crate) fn describe_for_players_choose_then_sacrifice_chosen(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    let [choose_effect, sacrifice_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let sacrifice = unwrap_basic_tag_wrappers(sacrifice_effect)
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()?;
    if choose.chooser != PlayerFilter::IteratedPlayer
        || !choose.count.is_single()
        || choose.is_search
        || choose.reveal
        || choose.filter.controller != Some(PlayerFilter::IteratedPlayer)
        || choose_primary_zone(choose).is_some_and(|zone| zone != Zone::Battlefield)
        || !sacrifices_exactly_chosen(&sacrifice.target, &choose.tag)
        || !matches!(sacrifice.player, None | Some(PlayerFilter::IteratedPlayer))
    {
        return None;
    }
    let selection = ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
        describe_choose_selection(choose)
    });
    let player_filter_text = describe_for_each_player_filter(&for_players.filter);
    let each_player = strip_leading_article(&player_filter_text);
    Some(format!(
        "Each {each_player} chooses {selection} and sacrifices it"
    ))
}

/// "Each player puts a vow counter on a creature they control and
/// sacrifices the rest." (Promise of Loyalty): a per-player choice that only
/// selects the counter recipient, followed by sacrificing every other object
/// of the same kind.
pub(crate) fn describe_for_players_counter_on_chosen_sacrifice_rest(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    let members: &[Effect] = match for_players.effects.as_slice() {
        [only] => match only.downcast_ref::<crate::effects::SequenceEffect>() {
            Some(sequence) => sequence.effects.as_slice(),
            None => return None,
        },
        effects => effects,
    };
    let [choose_effect, counters_effect, sacrifice_effect] = members else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let counters = unwrap_basic_tag_wrappers(counters_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    let sacrifice = sacrifice_view(unwrap_basic_tag_wrappers(sacrifice_effect))?;
    if choose.chooser != PlayerFilter::IteratedPlayer
        || !choose.count.is_single()
        || choose.is_search
        || choose.reveal
        || choose.filter.controller != Some(PlayerFilter::IteratedPlayer)
        || choose_primary_zone(choose).is_some_and(|zone| zone != Zone::Battlefield)
        || !matches!(counters.target.base(), ChooseSpec::Tagged(tag) if *tag == choose.tag)
        || counters.amount.unhinted() != &Value::Fixed(1)
        || sacrifice.player != &PlayerFilter::IteratedPlayer
        || !matches!(sacrifice.count.unhinted(), Value::Count(_))
    {
        return None;
    }
    // The sacrificed set is exactly the choice's population minus the chosen
    // object.
    let rest = sacrifice.filter;
    let [constraint] = rest.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
        || constraint.tag != choose.tag
    {
        return None;
    }
    if rest.card_types != choose.filter.card_types
        || rest.subtypes != choose.filter.subtypes
        || rest.controller != choose.filter.controller
        || rest.token != choose.filter.token
        || rest.nontoken != choose.filter.nontoken
    {
        return None;
    }
    let selection = ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
        describe_choose_selection(choose)
    });
    let counter = describe_counter_type(counters.counter_type);
    let player_filter_text = describe_for_each_player_filter(&for_players.filter);
    let each_player = strip_leading_article(&player_filter_text);
    Some(format!(
        "Each {each_player} puts {} on {selection} and sacrifices the rest",
        with_indefinite_article(&format!("{counter} counter"))
    ))
}

pub(crate) fn describe_for_players_damage_and_controlled_damage(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.effects.len() != 2 {
        return None;
    }
    let deal_player = for_players.effects[0].downcast_ref::<crate::effects::DealDamageEffect>()?;
    if !matches!(
        deal_player.target,
        ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    ) {
        return None;
    }
    // One source dealing the same damage to each object the iterated player
    // controls is the same "and each <object> they control" recipient list.
    if let Some(each) = unwrap_basic_tag_wrappers(&for_players.effects[1])
        .downcast_ref::<crate::effects::DealDamageEachEffect>()
        && each.amount == deal_player.amount
        && matches!(each.filter.controller, Some(PlayerFilter::IteratedPlayer))
        && let Some(objects) = describe_each_controlled_by_iterated(&each.filter)
    {
        let player_filter_text = describe_for_each_player_filter(&for_players.filter);
        let each_player = strip_leading_article(&player_filter_text);
        // A shared dynamic amount keeps its "where X is" tail (Impending Flux).
        if let (amount, Some(where_x)) = describe_damage_amount_clause(&deal_player.amount) {
            return Some(format!(
                "{} {amount} to each {each_player} and {objects}, where X is {where_x}", crate::compiled_text::render_effects::deal_lead()
            ));
        }
        return Some(format!(
            "{} {} damage to each {} and {}", crate::compiled_text::render_effects::deal_lead(),
            describe_value(&deal_player.amount),
            each_player,
            objects
        ));
    }
    let for_each = for_players.effects[1].downcast_ref::<crate::effects::ForEachObject>()?;
    if for_each.effects.len() != 1 {
        return None;
    }
    let deal_object = if let Some(deal) =
        for_each.effects[0].downcast_ref::<crate::effects::DealDamageEffect>()
    {
        deal
    } else if let Some(tagged) = for_each.effects[0].downcast_ref::<crate::effects::TaggedEffect>()
    {
        tagged
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>()?
    } else {
        return None;
    };
    if deal_object.amount != deal_player.amount {
        return None;
    }
    if !matches!(deal_object.target, ChooseSpec::Iterated) {
        return None;
    }
    let objects = describe_each_controlled_by_iterated(&for_each.filter)?;
    if for_players.filter == PlayerFilter::Any
        && matches!(
            for_each.filter.controller,
            Some(PlayerFilter::IteratedPlayer)
        )
        && for_each.filter.other
        && for_each.filter.card_types == vec![CardType::Creature]
    {
        return Some(format!(
            "{} {} damage to each player and each other creature", crate::compiled_text::render_effects::deal_lead(),
            describe_value(&deal_player.amount)
        ));
    }
    let player_filter_text = describe_for_each_player_filter(&for_players.filter);
    let each_player = strip_leading_article(&player_filter_text);
    Some(format!(
        "{} {} damage to each {} and {}", crate::compiled_text::render_effects::deal_lead(),
        describe_value(&deal_player.amount),
        each_player,
        objects
    ))
}

pub(crate) fn describe_for_players_reveal_top_mana_value_life_then_put_into_hand(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    let (subject, possessive) = match for_players.filter {
        PlayerFilter::Any => ("Each player", "their"),
        PlayerFilter::Opponent => ("Each opponent", "their"),
        _ => return None,
    };
    if for_players.effects.len() != 3 {
        return None;
    }
    let reveal_effect =
        crate::compiled_text::render_effects::sequences_and_votes::unwrap_basic_tag_wrappers(
            &for_players.effects[0],
        );
    let reveal = reveal_effect.downcast_ref::<crate::effects::RevealTopEffect>()?;
    // The reveal's tag may live on the effect itself or on a Tagged/WithId
    // wrapper the sentence lowering added around it.
    let reveal_tag = reveal.tag.as_ref().or_else(|| {
        crate::compiled_text::render_effects::sequences_and_votes::wrapped_effect_tag(
            &for_players.effects[0],
        )
    })?;
    if reveal.player != PlayerFilter::IteratedPlayer
        || !(reveal_tag.as_str().starts_with("revealed_")
            || crate::cards::is_sentence_helper_tag(reveal_tag.as_str(), "revealed"))
    {
        return None;
    }
    let lose =
        crate::compiled_text::render_effects::sequences_and_votes::unwrap_basic_tag_wrappers(
            &for_players.effects[1],
        )
        .downcast_ref::<crate::effects::LoseLifeEffect>()?;
    if lose.player != ChooseSpec::Player(PlayerFilter::IteratedPlayer) {
        return None;
    }
    let Value::ManaValueOf(spec) = lose.amount.unhinted() else {
        return None;
    };
    if !matches!(spec.base(), ChooseSpec::Tagged(tag) if tag == reveal_tag) {
        return None;
    }
    let move_to_zone =
        crate::compiled_text::render_effects::sequences_and_votes::unwrap_basic_tag_wrappers(
            &for_players.effects[2],
        )
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_zone.zone != Zone::Hand {
        return None;
    }
    if !matches!(
        move_to_zone.target.base(),
        ChooseSpec::Tagged(tag) if tag == reveal_tag
    ) {
        return None;
    }

    Some(format!(
        "{subject} reveals the top card of {possessive} library, loses life equal to that card's mana value, then puts it into {possessive} hand"
    ))
}

pub(super) fn describe_for_players_shuffle_then_conditional_consult(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    fn unwrap_tagged(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return unwrap_tagged(&tagged.effect);
        }
        effect
    }

    if for_players.filter != PlayerFilter::Any || for_players.effects.len() != 5 {
        return None;
    }

    let tagged_all =
        for_players.effects[0].downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    if tagged_all.zone != Some(Zone::Battlefield) || !tagged_all.additional_zones.is_empty() {
        return None;
    }
    if tagged_all.filter.zone != Some(Zone::Battlefield)
        || tagged_all.filter.owner != Some(PlayerFilter::IteratedPlayer)
        || tagged_all.filter.card_types != vec![crate::types::CardType::Creature]
        || tagged_all.filter.nontoken
    {
        return None;
    }

    let tagged =
        for_players.effects[1].downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    if tagged.zone != Some(Zone::Battlefield) || !tagged.additional_zones.is_empty() {
        return None;
    }
    if tagged.filter.zone != Some(Zone::Battlefield)
        || tagged.filter.owner != Some(PlayerFilter::IteratedPlayer)
        || tagged.filter.card_types != vec![crate::types::CardType::Creature]
        || !tagged.filter.nontoken
    {
        return None;
    }

    let move_to_library = unwrap_tagged(&for_players.effects[2])
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_library.zone != Zone::Library || move_to_library.to_top {
        return None;
    }
    let ChooseSpec::Tagged(shuffle_tag) = move_to_library.target.base() else {
        return None;
    };
    if shuffle_tag != &tagged_all.tag {
        return None;
    }

    let is_iterated_or_shuffled_owner = |player: &PlayerFilter| {
        *player == PlayerFilter::IteratedPlayer
            || matches!(
                player,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(tag))
                    if tag == &tagged_all.tag
            )
    };

    let shuffle = for_players.effects[3].downcast_ref::<crate::effects::ShuffleLibraryEffect>()?;
    if !is_iterated_or_shuffled_owner(&shuffle.player) {
        return None;
    }

    let conditional = for_players.effects[4].downcast_ref::<crate::effects::ConditionalEffect>()?;
    let crate::effect::Condition::PlayerTaggedObjectMatches {
        player,
        tag,
        filter,
        mode,
    } = &conditional.condition
    else {
        return None;
    };
    if !is_iterated_or_shuffled_owner(player)
        || *mode != crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown
        || tag != &tagged.tag
        || filter.zone != Some(Zone::Library)
        || !conditional.if_false.is_empty()
        || conditional.if_true.len() != 3
    {
        return None;
    }

    let consult =
        conditional.if_true[0].downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>()?;
    if !is_iterated_or_shuffled_owner(&consult.player)
        || consult.mode != crate::effects::consult_helpers::LibraryConsultMode::Reveal
        || consult.stop_rule != crate::effects::ConsultTopOfLibraryStopRule::FirstMatch
        || consult.filter.zone.is_some()
        || consult.filter.card_types != vec![crate::types::CardType::Creature]
    {
        return None;
    }

    let move_to_battlefield = unwrap_tagged(&conditional.if_true[1])
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_battlefield.zone != Zone::Battlefield
        || move_to_battlefield.to_top
        || move_to_battlefield.enters_tapped
    {
        return None;
    }
    let ChooseSpec::Tagged(matched_tag) = move_to_battlefield.target.base() else {
        return None;
    };
    if matched_tag != &consult.match_tag {
        return None;
    }

    let rest = conditional.if_true[2]
        .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()?;
    if !is_iterated_or_shuffled_owner(&rest.player)
        || rest.tag != consult.all_tag
        || rest
            .keep_tagged
            .as_ref()
            .is_none_or(|tag| tag != &consult.match_tag)
        || rest.order != crate::effects::consult_helpers::LibraryBottomOrder::Random
    {
        return None;
    }

    Some("Each player shuffles all creatures they own into their library. Each player who shuffled a nontoken creature into their library this way reveals cards from the top of their library until they reveal a creature card, then puts that card onto the battlefield and the rest on the bottom of their library in a random order.".to_string())
}

pub(super) fn describe_for_players_shuffle_reveal_permanents_put_rest_bottom(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.filter != PlayerFilter::Any
        || for_players.starting_with_controller
        || for_players.stop_after_first_happened
        || for_players.effects.len() < 4
    {
        return None;
    }
    let effects = &for_players.effects;
    let with_id = wrapped_with_id(&effects[0])?;
    let shuffle = structural_unwrap_render_wrappers(&with_id.effect)
        .downcast_ref::<crate::effects::ShuffleObjectsIntoLibraryEffect>()?;
    if shuffle.player != PlayerFilter::IteratedPlayer || shuffle.owner_library_destination {
        return None;
    }
    let ChooseSpec::All(shuffled_filter) = shuffle.target.base() else {
        return None;
    };
    if shuffled_filter.zone != Some(Zone::Battlefield)
        || shuffled_filter.owner != Some(PlayerFilter::IteratedPlayer)
    {
        return None;
    }
    let look = structural_unwrap_render_wrappers(&effects[1])
        .downcast_ref::<crate::effects::LookAtTopCardsEffect>()?;
    if look.player != PlayerFilter::IteratedPlayer
        || !look.reveal
        || !matches!(&look.count, Value::EffectMetric { effect_id, metric: crate::effect::EffectMetric::Count, .. } if *effect_id == with_id.id)
    {
        return None;
    }
    let mut pool = ObjectFilter::tagged(look.tag.clone());
    pool.zone = Some(Zone::Library);
    let (last, categories) = effects[2..].split_last()?;
    let rest = structural_unwrap_render_wrappers(last)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if rest.zone != Zone::Library
        || rest.to_top
        || rest.battlefield_controller != crate::effects::BattlefieldController::Preserve
        || !matches!(rest.target.base(), ChooseSpec::All(filter) if filter == &pool)
    {
        return None;
    }
    let mut phrases = Vec::new();
    for effect in categories {
        let movement = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
        if movement.zone != Zone::Battlefield
            || movement.enters_tapped
            || movement.battlefield_controller != crate::effects::BattlefieldController::Owner
            || movement.enters_attacking
            || movement.enters_face_down
            || movement.enters_transformed
            || !movement.enters_with_counters.is_empty()
        {
            return None;
        }
        let ChooseSpec::All(filter) = movement.target.base() else {
            return None;
        };
        if filter.zone != pool.zone || filter.tagged_constraints != pool.tagged_constraints {
            return None;
        }
        let mut display = filter.clone();
        display.zone = None;
        display.tagged_constraints.clear();
        display.set_explicit_card_noun(true);
        phrases.push(describe_count_filter_value_subject(&display));
    }
    let mut shuffled = shuffled_filter.clone();
    shuffled.zone = None;
    shuffled.owner = None;
    let shuffled = describe_count_filter_value_subject(&shuffled);
    let (first, later) = phrases.split_first()?;
    let mut result = format!(
        "Each player shuffles all {shuffled} they own into their library, then reveals that many cards from the top of their library. Each player puts all {first} revealed this way onto the battlefield"
    );
    for category in later {
        result.push_str(&format!(", then does the same for {category}"));
    }
    result.push_str(", then puts all cards revealed this way that weren't put onto the battlefield on the bottom of their library");
    Some(result)
}

/// The kicked source a kick count names: the card's own name where Oracle
/// printed it ("each time Spell Contortion was kicked"), else "this spell".
pub(crate) fn describe_kick_count_source(count: &Value) -> String {
    if count.has_surface_hint(ironsmith_core::ValueSurfaceHint::NamedSourceReference) {
        crate::compiled_text::source_card_name_surface()
    } else {
        "this spell".to_string()
    }
}

pub(crate) fn describe_draw_for_each(draw: &crate::effects::DrawCardsEffect) -> Option<String> {
    // An instruction of yours whose subject is implied reads in the
    // imperative ("If you would gain life, draw that many cards instead").
    let lead = player_clause_lead(draw, &draw.player, "draw", "draws");
    // Integer division of a nonnegative distinct-type count is exactly one
    // card per complete group of N types. Keep the unit and filter visible.
    if let Value::DividedRoundedDown(inner, divisor) = draw.count.unhinted()
        && *divisor > 1
    {
        let basis = match inner.unhinted() {
            Value::CreatureTypesAmong(filter) => Some(("creature types", filter)),
            Value::CardTypesAmong(filter) => Some(("card types", filter)),
            Value::PermanentTypesAmong(filter) => Some(("permanent types", filter)),
            Value::BasicLandTypesAmong(filter) => Some(("basic land types", filter)),
            _ => None,
        };
        if let Some((unit, filter)) = basis {
            let count = number_word(*divisor).unwrap_or_else(|| divisor.to_string());
            return Some(format!("{lead} a card for every {count} {unit} among {}",
                describe_count_filter_value_subject(filter)));
        }
    }
    if let Value::Count(filter) = draw.count.unhinted()
        && filter.zone == Some(Zone::Hand)
        && matches!(draw.player, PlayerFilter::Target(_))
        && filter
            .owner
            .as_ref()
            .is_some_and(|owner| player_filters_refer_to_same_player(&draw.player, owner))
    {
        return Some(format!(
            "{lead} cards equal to the number of cards in their hand"
        ));
    }
    if let Some(equal_to) = describe_equal_to_card_action_count(&draw.count) {
        return Some(format!("{lead} {equal_to}"));
    }
    if let Some(dynamic_for_each) = describe_draw_count_for_each_phrase(&draw.count) {
        return Some(format!("{lead} {dynamic_for_each}"));
    }
    if matches!(draw.count.unhinted(), Value::KickCount) {
        return Some(format!(
            "{lead} a card for each time {} was kicked",
            describe_kick_count_source(&draw.count)
        ));
    }
    match &draw.count {
        Value::SourcePower => Some(format!("{lead} cards equal to its power")),
        Value::PowerOf(spec) => {
            if let Some(basis) = describe_tagged_creature_power_count_basis(spec) {
                Some(format!("{lead} X cards, where X is {basis}"))
            } else {
                Some(format!(
                    "{lead} cards equal to {}",
                    describe_power_card_count_basis(spec)
                ))
            }
        }
        Value::Count(filter) => Some(format!(
            "{lead} a card for each {}",
            describe_for_each_filter(filter)
        )),
        Value::CreaturesDiedThisTurnControlledBy(controller) => {
            let suffix = match controller {
                PlayerFilter::You => "under your control this turn".to_string(),
                PlayerFilter::Opponent => "under an opponent's control this turn".to_string(),
                PlayerFilter::Any => "this turn".to_string(),
                other => format!(
                    "under {} control this turn",
                    describe_possessive_player_filter(other)
                ),
            };
            Some(format!(
                "{lead} a card for each creature that died {suffix}"
            ))
        }
        Value::SpellsCastThisTurn(spell_caster) => Some(format!(
            "{lead} a card for each {}",
            describe_spells_cast_this_turn_each(spell_caster)
        )),
        Value::KickCount => Some(format!(
            "{lead} a card for each time this spell was kicked"
        )),
        Value::SpellsCastThisTurnMatching {
            player: spell_caster,
            filter,
            exclude_source,
        } => {
            let base = describe_for_each_filter(filter);
            let prefix = if *exclude_source { "other " } else { "" };
            let tail = match spell_caster {
                PlayerFilter::You => "you've cast this turn".to_string(),
                PlayerFilter::Opponent => "an opponent has cast this turn".to_string(),
                PlayerFilter::Any => "cast this turn".to_string(),
                other => format!(
                    "cast this turn by {}",
                    strip_leading_article(&describe_player_filter(other))
                ),
            };
            Some(format!(
                "{lead} a card for each {prefix}{base} {tail}"
            ))
        }
        Value::PlayerCounters(counter_player, counter_type) => Some(format!(
            "{lead} a card for each {} counter {}",
            describe_counter_type(*counter_type),
            describe_player_counter_holder(counter_player)
        )),
        Value::CountersOnSource(counter_type) => Some(format!(
            "{lead} a card for each {} counter on this permanent",
            describe_counter_type(*counter_type)
        )),
        Value::CountersOn(spec, Some(counter_type)) => Some(format!(
            "{lead} a card for each {} counter on {}",
            describe_counter_type(*counter_type),
            describe_choose_spec(spec)
        )),
        Value::CountersOn(spec, None) => Some(format!(
            "{lead} a card for each counter on {}",
            describe_choose_spec(spec)
        )),
        Value::BasicLandTypesAmong(filter) => Some(format!(
            "{lead} a card for each {}",
            describe_basic_land_types_among(filter)
        )),
        Value::CreatureTypesAmong(filter) => Some(format!(
            "{lead} a card for each creature type among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::SubtypesAmong { family, filter } => Some(format!(
            "{lead} a card for each {} among {}",
            ironsmith_core::DistinctCharacteristic::Subtypes(*family).singular_phrase(),
            describe_count_filter_value_subject(filter)
        )),
        Value::CardTypesAmong(filter) => Some(format!(
            "{lead} a card for each card type among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::PermanentTypesAmong(filter) => Some(format!(
            "{lead} a card for each permanent type among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::ColorsAmong(filter) => Some(format!(
            "{lead} a card for each {}",
            describe_colors_among(filter)
        )),
        _ => None,
    }
}

/// Render an authored `cards equal to ...` count for actions such as draw and
/// mill. Other card-count effects use an object noun phrase (for example,
/// "discard a number of cards equal to ..."), but draw and mill take the
/// shorter oracle action surface without the indefinite quantifier.
pub(crate) fn describe_equal_to_card_action_count(value: &Value) -> Option<String> {
    if !value.has_surface_hint(ValueSurfaceHint::EqualTo)
        || describe_effect_count_backref(value).is_some()
    {
        return None;
    }

    let amount = value
        .clone()
        .without_surface_hint(ValueSurfaceHint::EqualTo);
    // Preserve explicit object/characteristic surfaces before applying the
    // fallback wording for an otherwise unqualified power reference.
    let basis = match &amount {
        Value::PowerOf(spec) => describe_power_card_count_basis(spec),
        _ => describe_value(&amount),
    };
    let count = format!("cards equal to {basis}");
    Some(
        if value.has_surface_hint(ValueSurfaceHint::AdditionalCards) {
            additionalize_card_count_phrase(&count)
        } else {
            count
        },
    )
}

pub(super) fn singularize_for_each_basis(basis: &str) -> String {
    if let Some((head, tail)) = basis.split_once(" counters on ") {
        return format!("{head} counter on {tail}");
    }
    // "the number of past votes" -> "for each past vote".
    if let Some(option) = basis.strip_suffix(" votes") {
        return format!("{option} vote");
    }
    basis.to_string()
}

pub(super) fn describe_tagged_creature_power_count_basis(
    spec: &ChooseSpec,
) -> Option<&'static str> {
    match spec.base() {
        ChooseSpec::Tagged(tag)
            if tag.as_str() == "__it__" || tag.as_str().starts_with("sacrifice_cost_") =>
        {
            Some("that creature's power")
        }
        _ => None,
    }
}

pub(super) fn describe_power_card_count_basis(spec: &ChooseSpec) -> String {
    match spec.base() {
        ChooseSpec::Tagged(tag)
            if tag.as_str() == "__it__"
                || tag.as_str().starts_with("sacrifice_cost_")
                || tag_action_from_name(tag.as_str()) == Some("sacrificed") =>
        {
            "that creature's power".to_string()
        }
        ChooseSpec::Source => "its power".to_string(),
        _ => format!("{} power", describe_possessive_choose_spec(spec)),
    }
}

pub(super) fn describe_dynamic_counter_amount_phrase(
    value: &Value,
    counter_type: CounterType,
    target: &str,
) -> Option<(String, String)> {
    let counter_name = describe_counter_type(counter_type);
    let amount_text = format!("X {counter_name} counters");
    let attribute = match value {
        Value::SourcePower | Value::PowerOf(_) => "power",
        Value::SourceToughness | Value::ToughnessOf(_) => "toughness",
        Value::ManaValueOf(_) => "mana value",
        _ => return None,
    };
    let basis = match value {
        Value::SourcePower => "its power".to_string(),
        Value::SourceToughness => "its toughness".to_string(),
        Value::PowerOf(spec) => describe_dynamic_counter_basis(spec, "power"),
        Value::ToughnessOf(spec) => describe_dynamic_counter_basis(spec, "toughness"),
        Value::ManaValueOf(spec) => describe_dynamic_counter_basis(spec, "mana value"),
        _ => return None,
    };
    let basis = if target.contains("target creature")
        && basis == format!("target permanent's {attribute}")
    {
        format!("that creature's {attribute}")
    } else {
        basis
    };
    Some((amount_text, basis))
}

pub(super) fn describe_dynamic_counter_basis(spec: &ChooseSpec, attribute: &str) -> String {
    if let Some(kind) = spec.sacrificed_object_kind() {
        return format!("the sacrificed {}'s {attribute}", kind.noun());
    }
    if let Some(surface) = spec.source_reference_surface() {
        return format!("{} {attribute}", possessive_object_subject(&surface.display_text()));
    }
    // A consult match is a revealed card even when the lowering wraps its
    // helper tag in a target-like ChooseSpec for the follow-up effect. Check
    // that provenance before the broad target fallback, which otherwise
    // invents a creature reference for values such as its mana value.
    if matches!(
        spec.base(),
        ChooseSpec::Tagged(tag)
            if crate::cards::is_sentence_helper_tag(tag.as_str(), "consult_match")
    ) {
        return format!("the {attribute} of that card");
    }
    if spec.is_target() {
        return format!("that creature's {attribute}");
    }
    match spec.base() {
        ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG => {
            format!("the exiled card's {attribute}")
        }
        ChooseSpec::Tagged(tag) if tag.as_str() == crate::effects::PUBLIC_REVEALED_TAG => {
            format!("the revealed card's {attribute}")
        }
        ChooseSpec::Tagged(tag)
            if tag.as_str().starts_with("revealed_")
                || crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed") =>
        {
            format!("the revealed card's {attribute}")
        }
        ChooseSpec::Tagged(tag) if tag_action_from_name(tag.as_str()) == Some("sacrificed") => {
            format!("the sacrificed creature's {attribute}")
        }
        ChooseSpec::Tagged(tag)
            if tag.as_str() == "discarded_cost" || tag.as_str().starts_with("discard_cost_") =>
        {
            format!("the discarded card's {attribute}")
        }
        ChooseSpec::Tagged(tag) if tag.as_str().starts_with("exile_cost_") => {
            format!("the exiled card's {attribute}")
        }
        ChooseSpec::Tagged(tag)
            if attribute == "mana value" && tag.as_str().starts_with("countered_") =>
        {
            "that spell's mana value".to_string()
        }
        ChooseSpec::Tagged(tag)
            if tag.as_str().starts_with("exiled_")
                || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled") =>
        {
            format!("that card's {attribute}")
        }
        ChooseSpec::Tagged(_) | ChooseSpec::Target(_) => {
            format!("that creature's {attribute}")
        }
        ChooseSpec::Source => format!("its {attribute}"),
        _ => format!("{} {attribute}", describe_possessive_choose_spec(spec)),
    }
}

fn describe_repeated_each_union_count(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 2 {
        return None;
    }

    // Repeated "each" is materially different from an ordinary noun union:
    // it counts every arm separately. Limit this surface to a semantically
    // bare union whose arms live in distinct zones, so same-domain phrases
    // such as "each artifact or enchantment" retain their ordinary wording.
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = Default::default();
    if outer != ObjectFilter::default() {
        return None;
    }

    let mut zones = Vec::with_capacity(filter.any_of.len());
    let mut arms = Vec::with_capacity(filter.any_of.len());
    for arm in &filter.any_of {
        if !arm.any_of.is_empty() {
            return None;
        }
        let zone = arm.zone?;
        if zones.contains(&zone) {
            return None;
        }
        zones.push(zone);
        arms.push(describe_repeated_each_union_arm(arm));
    }

    let mut rendered = arms.first()?.clone();
    for (index, arm) in arms.iter().enumerate().skip(1) {
        if index + 1 == arms.len() && arms.len() > 2 {
            rendered.push_str(", and each ");
        } else if index + 1 == arms.len() {
            rendered.push_str(" and each ");
        } else {
            rendered.push_str(", each ");
        }
        rendered.push_str(arm);
    }
    Some(rendered)
}

fn describe_repeated_each_union_arm(filter: &ObjectFilter) -> String {
    let mut suspended = filter.clone();
    let is_suspended_card_you_own = suspended.zone == Some(Zone::Exile)
        && suspended.alternative_cast == Some(crate::filter::AlternativeCastKind::Suspend)
        && suspended.owner == Some(PlayerFilter::You);
    if is_suspended_card_you_own {
        suspended.zone = None;
        suspended.alternative_cast = None;
        suspended.owner = None;
        suspended.union_surface = Default::default();
        if suspended == ObjectFilter::default() {
            return "suspended card you own".to_string();
        }
    }

    describe_for_each_count_filter(filter)
}

/// "counter among players and permanents" (Lumbering Megasloth): counters on
/// every player plus counters on every permanent, rendered as printed.
pub(crate) fn describe_counters_among_players_and_permanents(value: &Value) -> Option<String> {
    let Value::Add(left, right) = value.unhinted() else {
        return None;
    };
    let is_player_counters = |value: &Value| {
        matches!(value.unhinted(), Value::CountersOn(spec, None)
            if matches!(spec.unhinted(), ChooseSpec::EachPlayer(PlayerFilter::Any)))
    };
    let is_permanent_counters = |value: &Value| {
        matches!(value.unhinted(), Value::CountersOn(spec, None)
            if matches!(spec.unhinted(), ChooseSpec::All(filter) if *filter == ObjectFilter::permanent()))
    };
    (is_player_counters(left) && is_permanent_counters(right))
        .then(|| "counter among players and permanents".to_string())
}

pub(crate) fn describe_create_for_each_count(value: &Value) -> Option<String> {
    if value.has_surface_hint(ValueSurfaceHint::EqualTo) || value_prefers_where_x(value) {
        return None;
    }
    // "for each {G}{G} spent to cast it" (Clay Champion): pairs of one mana
    // symbol, lowered as the symbol count divided and rounded down.
    if let Value::DividedRoundedDown(inner, divisor) = value.unhinted()
        && *divisor > 0
        && let Value::ManaSymbolSpentToCastThisSpell { symbol, reference } = inner.unhinted()
    {
        return Some(format!(
            "{} spent to cast {}",
            describe_mana_symbol(*symbol).repeat(*divisor as usize),
            reference.text()
        ));
    }
    if let Value::EventValue(EventValueSpec::ManaSpentOnKeyword { colors }) = value.unhinted() {
        let symbols = [(crate::color::Color::White, "{W}"), (crate::color::Color::Blue, "{U}"),
            (crate::color::Color::Black, "{B}"), (crate::color::Color::Red, "{R}"),
            (crate::color::Color::Green, "{G}")].into_iter()
            .filter(|(color, _)| colors.contains(*color)).map(|(_, symbol)| symbol)
            .collect::<Vec<_>>().join(" or ");
        return Some(format!("{symbols} spent this way"));
    }
    if let Some(counters) = describe_counters_among_players_and_permanents(value) {
        return Some(counters);
    }
    if let Some(coin) = describe_coin_result_for_each_basis(value) {
        return Some(coin.to_string());
    }
    if let Some(history) = describe_turn_history_for_each_basis(value) {
        return Some(history);
    }
    if let Some((1, party)) = describe_party_size_for_each_basis(value) {
        return Some(party);
    }
    if value.has_surface_hint(ValueSurfaceHint::CardsDrawnThisWay) {
        return Some("card drawn this way".to_string());
    }
    if value.has_surface_hint(ValueSurfaceHint::CardsDiscardedThisWay) {
        if let Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) =
            value.unhinted()
            && query.metric == crate::effect::EffectMetric::Count
            && query.action == Some(crate::effect::PriorEffectAction::Discarded)
        {
            return Some(describe_prior_effect_metric_basis(query, false));
        }
        return Some("card discarded this way".to_string());
    }
    // Let typed prior-effect metrics render their own filter below.  A broad
    // "cards revealed this way" hint is useful for an unfiltered reveal, but
    // it must not erase distinctions such as "nonland card revealed this
    // way".
    if value.has_surface_hint(ValueSurfaceHint::CardsPutIntoYourGraveyardThisWay) {
        return Some("creature card put into your graveyard this way".to_string());
    }
    if value.has_surface_hint(ValueSurfaceHint::CardsLookedAtWhileScryingThisWay) {
        return Some("card looked at while scrying this way".to_string());
    }
    if value.has_surface_hint(ValueSurfaceHint::CreaturesBlockingIt) {
        return match value.unhinted() {
            Value::EventValue(EventValueSpec::BlockersBeyondFirst { multiplier: 1 }) => {
                Some("creature blocking it beyond the first".to_string())
            }
            Value::EventValueOffset(EventValueSpec::BlockersBeyondFirst { multiplier: 1 }, 1) => {
                Some("creature blocking it".to_string())
            }
            _ => None,
        };
    }
    if value.has_surface_hint(ValueSurfaceHint::CreaturesChosenBeforeIt) {
        return Some("creature chosen before it".to_string());
    }
    match value.unhinted() {
        Value::EventValue(EventValueSpec::LifeChange { gained, for_controller }) => Some(format!(
            "1 life {} {}", if *for_controller { "you" } else { "that player" },
            if *gained { "gained" } else { "lost" },
        )),
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query)
            if query.source == crate::effect::EffectMetricSource::Outcome
                && matches!(query.metric, crate::effect::EffectMetric::LifeGained | crate::effect::EffectMetric::LifeLost)
                && query.filter.is_none() => Some(format!(
                    "1 life {} {}", if query.player == Some(PlayerFilter::You) { "you" } else { "that player" },
                    if query.metric == crate::effect::EffectMetric::LifeGained { "gained" } else { "lost" },
                )),
        Value::Count(filter) => Some(
            describe_prior_effect_source_count_basis(filter, false)
                .or_else(|| describe_repeated_each_union_count(filter))
                .unwrap_or_else(|| describe_for_each_count_filter(filter)),
        ),
        Value::ManaSymbolsInManaCostOf { spec, color } => {
            let ChooseSpec::All(filter) = spec.unhinted() else {
                return None;
            };
            let subject = describe_count_filter_value_subject(filter);
            // "for each green mana symbol in those cards' mana costs"
            // (Phosphorescent Feast): a bare back-reference to the revealed
            // set (no authored card noun) reads as the possessive anaphor.
            if !filter.has_explicit_card_noun() && subject == "cards revealed this way" {
                return Some(format!(
                    "{} mana symbol in those cards' mana costs",
                    color.name()
                ));
            }
            Some(format!(
                "{} mana symbol in the mana costs of {}",
                color.name(),
                describe_count_filter_value_subject(filter)
            ))
        }
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query)
            if query.metric == crate::effect::EffectMetric::Count =>
        {
            Some(describe_prior_effect_metric_basis(query, false))
        }
        Value::BasicLandTypesAmong(filter) => Some(format!(
            "basic land type among {}",
            describe_basic_land_type_scope(filter)
        )),
        Value::CreatureTypesAmong(filter) => Some(format!(
            "creature type among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::SubtypesAmong { family, filter } => Some(format!(
            "{} among {}",
            ironsmith_core::DistinctCharacteristic::Subtypes(*family).singular_phrase(),
            describe_count_filter_value_subject(filter)
        )),
        Value::DistinctAmongSpellsCastThisTurn {
            characteristic,
            player,
            filter,
        } => Some(format!(
            "{} among {}",
            characteristic.singular_phrase(),
            describe_spells_cast_this_turn_phrase(player, filter)
        )),
        Value::CardTypesAmong(filter) => Some(format!(
            "card type among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::PermanentTypesAmong(filter) => Some(format!(
            "permanent type among {}",
            describe_count_filter_value_subject(filter)
        )),
        // "draw a card for each card type among cards discarded this way"
        // (Kefka, Court Mage).
        Value::EffectMetric {
            source: crate::effect::EffectMetricSource::Outcome,
            metric: crate::effect::EffectMetric::CardTypesAmong,
            ..
        } => Some("card type among those cards".to_string()),
        Value::ColorsAmong(filter) => Some(format!(
            "color among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::ColorsOfManaSpentToCastThisSpell => {
            Some("color of mana spent to cast this spell".to_string())
        }
        // "for each card fewer than three in their hand": the shortfall
        // max(0, N - count) is lowered as -min(0, count - N).
        Value::Scaled(inner, -1) => {
            let Value::Min(left, right) = inner.unhinted() else {
                return None;
            };
            let difference = match (left.unhinted(), right.unhinted()) {
                (Value::Fixed(0), other) | (other, Value::Fixed(0)) => other,
                _ => return None,
            };
            let Value::Add(count, offset) = difference else {
                return None;
            };
            let (Value::Count(filter), Value::Fixed(offset)) = (count.unhinted(), offset.unhinted())
            else {
                return None;
            };
            if *offset >= 0 {
                return None;
            }
            let bound = ironsmith_core::cardinal_word(offset.unsigned_abs())
                .unwrap_or_else(|| (-*offset).to_string());
            let basis = ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
                describe_for_each_count_filter(filter)
            });
            Some(match basis.split_once(" in ") {
                Some((noun, location)) => format!("{noun} fewer than {bound} in {location}"),
                None => format!("{basis} fewer than {bound}"),
            })
        }
        // "for each of the chosen colors it is"
        Value::ChosenColorsOf(_) => Some("of the chosen colors it is".to_string()),
        // "for each creature type noted for target permanent ..."
        Value::NotedCreatureTypeCount(spec) => {
            Some(format!("creature type noted for {}", describe_choose_spec(spec)))
        }
        // "for each supertype, card type, and subtype it has" (Embiggen)
        Value::TypeCountOf(spec) => {
            if matches!(spec.base(), ChooseSpec::Tagged(_)) {
                Some("supertype, card type, and subtype it has".to_string())
            } else {
                Some(format!(
                    "supertype, card type, and subtype {} has",
                    describe_choose_spec(spec)
                ))
            }
        }
        // "for each of that spell's colors"
        Value::ColorsOf(spec) => {
            let owner = if let ChooseSpec::Tagged(tag) = spec.base()
                && tag.as_str() == "triggering"
            {
                "that spell's".to_string()
            } else {
                describe_possessive_choose_spec(spec)
            };
            Some(format!("of {owner} colors"))
        }
        // "for each graveyard with seven or more cards in it"
        Value::CountPlayersWithCardsInGraveyardAtLeast(filter, minimum) => {
            let minimum =
                ironsmith_core::cardinal_word(*minimum).unwrap_or_else(|| minimum.to_string());
            Some(match filter {
                PlayerFilter::Any => format!("graveyard with {minimum} or more cards in it"),
                other => format!(
                    "graveyard of {} with {minimum} or more cards in it",
                    describe_player_set_filter(other)
                ),
            })
        }
        Value::ManaFromSourceSpentToCastThisSpell {
            source_filter,
            include_source_noun,
            reference,
        } => {
            let mut source = source_filter.description();
            if *include_source_noun {
                source.push_str(" source");
            }
            // "for each mana from a Treasure that was spent to cast this
            // spell" (Spoils of the Hunt): the authored relative clause.
            let relative = if value.has_surface_hint(ValueSurfaceHint::ThatWasSpent) {
                "that was "
            } else {
                ""
            };
            Some(format!(
                "mana from {} {relative}spent to cast {}",
                with_indefinite_article(&source),
                reference.text()
            ))
        }
        Value::CreaturesDiedThisTurn => Some("creature that died this turn".to_string()),
        Value::CreaturesDiedThisTurnControlledBy(controller) => {
            let controller = match controller {
                PlayerFilter::You => "you controlled".to_string(),
                PlayerFilter::Opponent => "an opponent controlled".to_string(),
                PlayerFilter::Any => return Some("creature that died this turn".to_string()),
                other => format!("{} controlled", describe_player_filter(other)),
            };
            Some(format!("creature {controller} that died this turn"))
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::Died {
            filter,
            controller_surface,
        }) => {
            let mut subject_filter = filter.clone();
            let controller = subject_filter.controller.take();
            subject_filter.zone = None;
            let subject = describe_for_each_filter(&subject_filter);
            Some(describe_death_history_subject(
                &subject,
                controller.as_ref(),
                *controller_surface,
            ))
        }
        // "for each creature that left the battlefield under your control
        // this turn" (Kutzil's Flanker): the controller is the one it left
        // under, not a current-controller qualifier.
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::MovedZones {
            filter,
            from: Some(Zone::Battlefield),
            to: None,
        }) => {
            let mut subject_filter = filter.clone();
            let controller = subject_filter.controller.take();
            subject_filter.zone = None;
            let subject = describe_for_each_filter(&subject_filter);
            Some(match controller {
                Some(controller) => format!(
                    "{subject} that left the battlefield under {} control this turn",
                    describe_possessive_player_filter(&controller)
                ),
                None => format!("{subject} that left the battlefield this turn"),
            })
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::EnteredBattlefield(filter)) => {
            let mut subject_filter = filter.clone();
            let controller = subject_filter.controller.take();
            subject_filter.zone = None;
            let subject = describe_for_each_filter(&subject_filter);
            Some(match controller {
                Some(controller) => format!(
                    "{subject} that entered the battlefield under {} control this turn",
                    describe_possessive_player_filter(&controller)
                ),
                None => format!("{subject} that entered the battlefield this turn"),
            })
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersDiscarded(player)) => {
            let player =
                strip_leading_article(&describe_for_each_player_filter(player)).to_string();
            Some(format!("{player} who discarded a card this turn"))
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersDealtDamage(player)) => {
            let player =
                strip_leading_article(&describe_for_each_player_filter(player)).to_string();
            Some(format!("{player} who was dealt damage this turn"))
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersDealtCombatDamageBy {
            players,
            sources,
        }) => {
            let player =
                strip_leading_article(&describe_for_each_player_filter(players)).to_string();
            if sources == &ObjectFilter::default() {
                Some(format!("{player} who was dealt combat damage this turn"))
            } else {
                Some(format!(
                    "{player} who was dealt combat damage by {} this turn",
                    describe_for_each_filter(sources)
                ))
            }
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersLostLife(player)) => {
            let player =
                strip_leading_article(&describe_for_each_player_filter(player)).to_string();
            Some(format!("{player} who lost life this turn"))
        }
        // "for each creature you controlled that dealt combat damage to a
        // player this turn" (Excess): history over the damage-time sources.
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::CombatDamageSourcesToPlayers {
            player,
            recipients,
            filter,
        }) => {
            let mut subject_filter = filter.clone();
            subject_filter.zone = None;
            let subject = describe_for_each_filter(&subject_filter);
            let recipients = if *recipients == PlayerFilter::Any {
                "a player".to_string()
            } else {
                describe_player_filter(recipients)
            };
            Some(format!(
                "{subject} {} controlled that dealt combat damage to {recipients} this turn",
                describe_player_filter(player)
            ))
        }
        Value::CountPlayers(PlayerFilter::Opponent) => Some("opponent you have".to_string()),
        Value::CountPlayers(PlayerFilter::Any) => Some("player".to_string()),
        Value::CountPlayers(PlayerFilter::NotYou) => Some("player other than you".to_string()),
        // "for each opponent dealt damage" (Malcolm, Keen-Eyed Navigator):
        // the players a grouped damage trigger's batch damaged.
        Value::CountPlayers(PlayerFilter::TaggedPlayer(tag))
            if tag.as_str() == ironsmith_core::tag::DAMAGE_BATCH_PLAYERS_TAG =>
        {
            Some(format!(
                "{} dealt damage",
                super::single_effects_early::damage_batch_player_noun()
            ))
        }
        Value::CountPlayers(player) => Some(
            strip_leading_article(&describe_for_each_player_filter(player)).to_string(),
        ),
        Value::CommanderCastCount(PlayerFilter::You) => Some(format!(
            "time you've cast {} commander from the command zone this game",
            if value.has_surface_hint(ValueSurfaceHint::IndefiniteCommanderReference) {
                "a"
            } else {
                "your"
            }
        )),
        Value::CommanderCastCount(PlayerFilter::Opponent) => Some(
            "time an opponent has cast their commander from the command zone this game".to_string(),
        ),
        Value::CommanderCastCount(PlayerFilter::Any) => Some(
            "time a player has cast their commander from the command zone this game".to_string(),
        ),
        Value::CommanderCastCount(player) => Some(format!(
            "time {} has cast their commander from the command zone this game",
            describe_player_filter(player)
        )),
        Value::CommandersCastFromCommandZoneBy(PlayerFilter::You) => Some(
            "time you've cast a commander from the command zone this game".to_string(),
        ),
        Value::CommandersCastFromCommandZoneBy(PlayerFilter::IteratedPlayer) => Some(
            "time they've cast a commander from the command zone this game".to_string(),
        ),
        Value::CommandersCastFromCommandZoneBy(player) => Some(format!(
            "time {} has cast a commander from the command zone this game",
            describe_player_filter(player)
        )),
        Value::CommanderCastCountOf(_) => {
            Some("time it's been cast from the command zone this game".to_string())
        }
        Value::DistinctManaCosts(filter) => Some(format!(
            "different mana cost among {}",
            crate::compiled_text::normalize_common::describe_count_filter_value_subject(filter)
        )),
        Value::KickCount => Some("time it was kicked".to_string()),
        // "+3/+3 for each opponent whose life total is less than half their
        // starting life total" (Anya, Merciless Angel).
        Value::CountPlayersBelowHalfStartingLifeTotal(players) => {
            let player = match players {
                PlayerFilter::Opponent => "opponent".to_string(),
                PlayerFilter::Any => "player".to_string(),
                other => describe_player_filter(other),
            };
            Some(format!(
                "{player} whose life total is less than half their starting life total"
            ))
        }
        Value::SpellsCastThisTurn(player) => Some(describe_spells_cast_this_turn_each(player)),
        Value::SpellsCastThisTurnMatching {
            player,
            filter,
            exclude_source,
        } => {
            let described = describe_for_each_filter(filter);
            let prefix = if *exclude_source && !described.starts_with("other ") {
                "other "
            } else {
                ""
            };
            let tail = match player {
                PlayerFilter::You => "you've cast this turn".to_string(),
                PlayerFilter::Opponent => "an opponent has cast this turn".to_string(),
                PlayerFilter::Any => "cast this turn".to_string(),
                other => format!("cast this turn by {}", describe_player_filter(other)),
            };
            Some(format!("{prefix}{described} {tail}"))
        }
        Value::SourceRegeneratedThisTurnCount => Some("time it regenerated this turn".to_string()),
        Value::SpellsOrAbilitiesThatMadePilesOrGuessesThisTurn => Some(
            "spell or ability that caused one or more players to guess or to group cards or permanents into a pile this turn"
                .to_string(),
        ),
        Value::SourceDevouredCreatureCount => Some("creature it devoured".to_string()),
        Value::Add(inner, offset)
            if matches!(offset.unhinted(), Value::Fixed(-1))
                && matches!(inner.unhinted(), Value::SpellsCastThisTurn(_)) =>
        {
            let Value::SpellsCastThisTurn(player) = inner.unhinted() else {
                unreachable!();
            };
            Some(describe_for_each_spells_cast_this_turn(player, true))
        }
        Value::PlayerCounters(player, counter_type) => Some(format!(
            "{} counter {}",
            describe_counter_type(*counter_type),
            describe_player_counter_holder(player)
        )),
        Value::CountersOnSource(counter_type) => Some(format!(
            "{} counter on it",
            describe_counter_type(*counter_type)
        )),
        Value::CountersOn(spec, Some(counter_type)) => {
            let objects = match spec.unhinted() {
                ChooseSpec::All(filter) => {
                    pluralize_noun_phrase(strip_indefinite_article(&filter.description()))
                }
                _ => describe_choose_spec(spec),
            };
            Some(format!(
                "{} counter on {objects}",
                describe_counter_type(*counter_type),
            ))
        }
        Value::CountersOn(spec, None) => Some(format!("counter on {}", describe_choose_spec(spec))),
        _ => None,
    }
}

#[cfg(test)]
mod create_for_each_player_count_surface_tests {
    use super::*;

    #[test]
    fn opponent_count_with_for_each_surface_is_a_singular_iteration_basis() {
        let count = Value::CountPlayers(PlayerFilter::Opponent)
            .with_surface_hint(ValueSurfaceHint::ForEach);
        assert_eq!(
            describe_create_for_each_count(&count).as_deref(),
            Some("opponent you have")
        );
    }
}

fn factor_positive_for_each_value(value: Value) -> Option<(i32, Value)> {
    match value {
        Value::SurfaceHinted { value, hints } => {
            let (multiplier, basis) = factor_positive_for_each_value(*value)?;
            Some((multiplier, basis.with_surface_hints(hints)))
        }
        Value::Scaled(value, multiplier) if multiplier > 0 => {
            let (inner_multiplier, basis) = factor_positive_for_each_value(*value)?;
            Some((inner_multiplier.checked_mul(multiplier)?, basis))
        }
        Value::CountScaled(filter, multiplier) if multiplier > 0 => {
            Some((multiplier, Value::Count(filter)))
        }
        // Repeated equal addends, including left-nested sums ("three +1/+1
        // counters for each {G}{G}" lowers as `(B + B) + B`).
        Value::Add(left, right) => {
            if let (Some((left_multiplier, left_basis)), Some((right_multiplier, right_basis))) = (
                factor_positive_for_each_value((*left).clone()),
                factor_positive_for_each_value((*right).clone()),
            ) && left_basis == right_basis
            {
                return Some((left_multiplier.checked_add(right_multiplier)?, left_basis));
            }
            Some((1, Value::Add(left, right)))
        }
        basis => Some((1, basis)),
    }
}

/// Decompose a typed authored `for each` value into the number applied per
/// qualifying object/event and its singular basis. This keeps the multiplier
/// structural (`Scaled`, `CountScaled`, or repeated equal addends) instead of
/// inferring it from rendered "twice the number of ..." text.
pub(crate) fn describe_for_each_multiplier_and_basis(value: &Value) -> Option<(i32, String)> {
    if !value.has_surface_hint(ValueSurfaceHint::ForEach)
        || value.has_surface_hint(ValueSurfaceHint::EqualTo)
        || value_prefers_where_x(value)
    {
        return None;
    }
    let value = value
        .clone()
        .without_surface_hint(ValueSurfaceHint::ForEach);
    let (multiplier, basis) = factor_positive_for_each_value(value)?;
    let basis = basis.with_surface_hint(ValueSurfaceHint::ForEach);
    Some((multiplier, describe_create_for_each_count(&basis)?))
}

pub(super) fn is_graveyard_same_stable_tagged_spec(spec: &ChooseSpec) -> bool {
    let ChooseSpec::All(filter) = spec else {
        return false;
    };
    filter.zone == Some(Zone::Graveyard)
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::SameStableId
        })
}

pub(crate) fn value_is_iterated_object_count(value: &Value) -> bool {
    let Value::Count(filter) = value.unhinted() else {
        return false;
    };
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == "__it__"
    })
}

pub(crate) fn pluralize_token_phrase(token_phrase: &str) -> String {
    if let Some((head, tail)) = token_phrase.split_once(" token. It has ") {
        return format!("{head} tokens. They have {tail}");
    }
    if let Some((head, tail)) = token_phrase.split_once(" token. It gains ") {
        return format!("{head} tokens. They gain {tail}");
    }
    if let Some((head, tail)) = token_phrase.split_once(" token with ") {
        return format!("{head} tokens with {tail}");
    }
    if let Some((head, tail)) = token_phrase.split_once(" token named ") {
        return format!("{head} tokens named {tail}");
    }
    if let Some((head, tail)) = token_phrase.split_once(" token of ") {
        return format!("{head} tokens of {tail}");
    }
    if let Some(head) = token_phrase.strip_suffix(" token") {
        return format!("{head} tokens");
    }
    format!("{token_phrase}s")
}

pub(super) fn split_token_ability_sentence(token_phrase: &str) -> (&str, Option<String>) {
    if let Some((head, tail)) = token_phrase.split_once(". It has ") {
        return (head, Some(format!(". It has {tail}")));
    }
    if let Some((head, tail)) = token_phrase.split_once(". They have ") {
        return (head, Some(format!(". They have {tail}")));
    }
    if let Some((head, tail)) = token_phrase.split_once(". It gains ") {
        return (head, Some(format!(". It gains {tail}")));
    }
    if let Some((head, tail)) = token_phrase.split_once(". They gain ") {
        return (head, Some(format!(". They gain {tail}")));
    }
    for lead in PLURAL_TOKEN_ABILITY_LEADS {
        if let Some((head, tail)) = token_phrase.split_once(lead) {
            return (head, Some(format!("{lead}{tail}")));
        }
    }
    (token_phrase, None)
}

pub(super) fn normalize_dynamic_equal_pt_token_phrase(
    token_main: &str,
) -> Option<(String, String)> {
    let (left, right) = token_main.split_once('/')?;
    let left = left.trim();
    let right = right.trim_start();
    if left.is_empty()
        || left.chars().all(|ch| ch.is_ascii_digit())
        || matches!(left, "*" | "X" | "x")
    {
        return None;
    }
    let rest = right.strip_prefix(left)?.trim_start();
    if rest.is_empty() {
        return None;
    }
    Some((format!("X/X {rest}"), left.to_string()))
}

pub(super) fn singular_token_phrase_with_article(token_main: &str) -> String {
    let trimmed = token_main.trim();
    if trimmed.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        let leading_number = trimmed.split_once('/').map_or(trimmed, |(power, _)| power);
        let vowel_sound = leading_number.starts_with('8') || matches!(leading_number, "11" | "18");
        let article = if vowel_sound { "an" } else { "a" };
        format!("{article} {trimmed}")
    } else {
        with_indefinite_article(trimmed)
    }
}

#[cfg(test)]
mod singular_token_article_tests {
    use super::singular_token_phrase_with_article;

    #[test]
    fn numeric_power_toughness_uses_its_spoken_indefinite_article() {
        assert_eq!(
            singular_token_phrase_with_article("8/8 blue Octopus creature token"),
            "an 8/8 blue Octopus creature token"
        );
        assert_eq!(
            singular_token_phrase_with_article("1/1 white Soldier creature token"),
            "a 1/1 white Soldier creature token"
        );
    }
}

pub(super) fn append_token_ability_sentence(
    mut text: String,
    ability_sentence: Option<String>,
) -> String {
    if let Some(sentence) = ability_sentence {
        text.push_str(&sentence);
    }
    text
}

pub(super) fn append_token_where_x_continuation(mut text: String, basis: &str) -> String {
    if let Some(before_quote) = text.strip_suffix('"') {
        let before_quote = before_quote.trim_end_matches(['.', ',', '!', '?']);
        return format!("{before_quote},\" where X is {basis}");
    }
    text.push_str(", where X is ");
    text.push_str(basis);
    text
}

pub(super) fn describe_token_creator_subject(controller: &PlayerFilter) -> Option<String> {
    match controller {
        PlayerFilter::You => None,
        PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == crate::tag::SOURCE_EXILED_TAG =>
        {
            Some("the exiled card's owner".to_string())
        }
        PlayerFilter::DamagedPlayer => Some("that player".to_string()),
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Target) => {
            Some("its controller".to_string())
        }
        other => Some(describe_player_filter(other)),
    }
}

pub(super) fn describe_create_token_action(
    object_text: &str,
    controller: &PlayerFilter,
    actor_surface_explicit: bool,
) -> String {
    if actor_surface_explicit && matches!(controller, PlayerFilter::You) {
        return format!("You create {object_text}");
    }
    if let Some(subject) = describe_token_creator_subject(controller) {
        format!("{} creates {object_text}", capitalize_first(&subject))
    } else {
        format!("Create {object_text}")
    }
}

/// Restore an authored post-create token definition when lowering represents
/// its intrinsic end-step sacrifice as cleanup on the same creation effect.
/// The cleanup flag schedules the exact created object, while the separate
/// ability presentation proves that the source used `It has ...` rather than
/// an independent delayed instruction.
pub(super) fn describe_token_definition_with_end_step_sacrifice(
    create: &crate::effects::CreateTokenEffect,
) -> Option<String> {
    if create.count != Value::Fixed(1)
        || !matches!(
            create.ability_presentation,
            Some(
                ironsmith_core::TokenAbilityPresentation::SeparateSentence
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined
            )
        )
        || create.exile_at_end_of_combat
        || create.sacrifice_at_end_of_combat
        || !create.sacrifice_at_next_end_step
        || create.exile_at_next_end_step
        || create.next_end_step_player != PlayerFilter::Any
    {
        return None;
    }

    let mut ability_texts = Vec::new();
    for ability in &create.token.abilities {
        let AbilityKind::Static(static_ability) = &ability.kind else {
            return None;
        };
        if !static_ability.is_keyword() {
            return None;
        }
        let keyword = static_ability.display().to_ascii_lowercase();
        if !ability_texts.contains(&keyword) {
            ability_texts.push(keyword);
        }
    }
    ability_texts.push("\"At the beginning of the end step, sacrifice this token.\"".to_string());

    let mut creation_only = create.clone();
    creation_only.sacrifice_at_next_end_step = false;
    let rendered_creation = describe_effect(&Effect::new(creation_only));
    let creation = rendered_creation
        .split_once(". It has ")
        .map_or(rendered_creation.as_str(), |(creation, _)| creation)
        .trim()
        .trim_end_matches('.');
    if creation.is_empty() {
        return None;
    }

    Some(format!(
        "{creation}. It has {}",
        join_with_and(&ability_texts)
    ))
}

pub(crate) fn should_render_token_count_with_where_x(value: &Value) -> bool {
    if value_has_surface_hint(value, ValueSurfaceHint::ForEach)
        || value_has_surface_hint(value, ValueSurfaceHint::EqualTo)
    {
        return false;
    }
    if matches!(
        value.unhinted(),
        Value::Fixed(_)
            | Value::X
            | Value::XTimes(_)
            | Value::EffectValue(_)
            | Value::EffectValueOffset(_, _)
            | Value::EventValue(_)
            | Value::EventValueOffset(_, _)
            | Value::EffectMetric { .. }
            | Value::EffectMetricOffset { .. }
            | Value::PendingEffectMetric { .. }
            | Value::PendingEffectMetricOffset { .. }
            | Value::WasKicked
            | Value::WasBoughtBack
            | Value::WasEntwined
            | Value::WasPaid(_)
            | Value::WasPaidLabel(_)
            | Value::TimesPaid(_)
            | Value::TimesPaidLabel(_)
            | Value::KickCount
            | Value::SourceRegeneratedThisTurnCount
            | Value::SourceDevouredCreatureCount
            | Value::MagicGamesLostToOpponentsSinceLastWin
    ) {
        return false;
    }
    // "create twice that many 2/2 black Zombie creature tokens" (Tainted
    // Adversary): a scaled back-reference reads inline; as a where-X basis
    // it would define X in terms of itself.
    if matches!(
        value.unhinted(),
        Value::Scaled(inner, _)
            if matches!(inner.unhinted(), Value::EffectValue(_) | Value::EffectValueOffset(_, _))
    ) {
        return false;
    }

    let rendered = describe_value(value);
    rendered.chars().any(char::is_whitespace) || rendered.contains('\'')
}

pub(crate) fn describe_compact_token_count(value: &Value, token_name: &str) -> String {
    if value.has_surface_hint(ValueSurfaceHint::ForEach)
        && let Some(basis) = describe_create_for_each_count(value)
    {
        return format!("a {token_name} token for each {basis}");
    }
    if value.has_surface_hint(ValueSurfaceHint::DamageDealt) {
        return format!("a number of {token_name} tokens equal to the damage dealt this way");
    }
    if value.has_surface_hint(ValueSurfaceHint::EqualTo) {
        let amount = value
            .clone()
            .without_surface_hint(ValueSurfaceHint::EqualTo);
        return format!(
            "a number of {token_name} tokens equal to {}",
            describe_value(&amount)
        );
    }
    if let Some(amount) = describe_effect_count_backref(value) {
        return format!("{amount} {token_name} tokens");
    }
    match value.unhinted() {
        Value::Fixed(1) => format!("a {token_name} token"),
        Value::Fixed(n) if *n > 1 => format!(
            "{} {token_name} tokens",
            number_word(*n).unwrap_or_else(|| n.to_string())
        ),
        Value::Fixed(n) => format!("{n} {token_name} tokens"),
        Value::X => format!("X {token_name} tokens"),
        Value::EffectMetric {
            metric: crate::effect::EffectMetric::OtherNumber,
            ..
        }
        | Value::PendingEffectMetric {
            metric: crate::effect::EffectMetric::OtherNumber,
            ..
        } => format!("a number of {token_name} tokens equal to the other result"),
        Value::Count(filter) => {
            format!(
                "a {token_name} token for each {}",
                describe_for_each_count_filter(filter)
            )
        }
        Value::CountScaled(filter, multiplier) => {
            if *multiplier == 1 {
                format!(
                    "a {token_name} token for each {}",
                    describe_for_each_count_filter(filter)
                )
            } else {
                format!(
                    "{multiplier} {token_name} tokens for each {}",
                    describe_for_each_count_filter(filter)
                )
            }
        }
        Value::BasicLandTypesAmong(filter) => {
            let lands = describe_for_each_filter(filter);
            let lands = if lands == "land" {
                "lands".to_string()
            } else if let Some(rest) = lands.strip_prefix("land ") {
                format!("lands {rest}")
            } else {
                lands
            };
            format!("a {token_name} token for each basic land type among {lands}")
        }
        Value::CardTypesAmong(filter) => {
            format!(
                "a {token_name} token for each card type among {}",
                describe_count_filter_value_subject(filter)
            )
        }
        Value::PermanentTypesAmong(filter) => {
            format!(
                "a {token_name} token for each permanent type among {}",
                describe_count_filter_value_subject(filter)
            )
        }
        Value::ColorsAmong(filter) => {
            format!(
                "a {token_name} token for each color among {}",
                describe_for_each_filter(filter)
            )
        }
        Value::CreaturesDiedThisTurn => {
            format!("a {token_name} token for each creature that died this turn")
        }
        Value::CreaturesDiedThisTurnControlledBy(filter) => {
            let suffix = match filter {
                PlayerFilter::You => "under your control this turn".to_string(),
                PlayerFilter::Opponent => "under an opponent's control this turn".to_string(),
                PlayerFilter::Any => "this turn".to_string(),
                other => format!(
                    "under {} control this turn",
                    describe_possessive_player_filter(other)
                ),
            };
            format!("a {token_name} token for each creature that died {suffix}")
        }
        Value::ColorsOfManaSpentToCastThisSpell => {
            format!("a {token_name} token for each color of mana spent to cast this spell")
        }
        Value::SourceRegeneratedThisTurnCount => {
            format!("a {token_name} token for each time it regenerated this turn")
        }
        _ => format!("{} {token_name} token(s)", describe_value(value)),
    }
}

pub(crate) fn describe_compact_create_token(
    create_token: &crate::effects::CreateTokenEffect,
) -> Option<String> {
    // Only a token whose every characteristic is rules-implied (CR 111.10)
    // reads as its bare predefined name.
    if let Some(roles) = &create_token.text_roles
        && (roles.colors != ironsmith_core::TokenWordRole::RulesImplied
            || roles.subtypes != ironsmith_core::TokenWordRole::RulesImplied
            || !roles.has_complete_ability_inventory(create_token.token.abilities.len())
            || roles
                .abilities
                .iter()
                .any(|role| *role != ironsmith_core::TokenWordRole::RulesImplied))
    {
        return None;
    }
    if create_token.exile_at_end_of_combat
        || create_token.sacrifice_at_end_of_combat
        || create_token.sacrifice_at_next_end_step
        || create_token.exile_at_next_end_step
    {
        return None;
    }

    // CR 111.4: a subtype-named token is "<Subtype> Token".
    let token_name = create_token.token.name().trim_end_matches(" Token");
    let is_compact_named_token = matches!(
        token_name,
        "Treasure" | "Clue" | "Food" | "Blood" | "Gold" | "Powerstone" | "Junk" | "Mutagen"
    );
    if !is_compact_named_token {
        return None;
    }

    if value_prefers_where_x(&create_token.count)
        && !create_token
            .count
            .has_surface_hint(ValueSurfaceHint::DamageDealt)
    {
        let mut amount = format!("X {token_name} tokens");
        let state = if create_token.enters_tapped && create_token.enters_attacking {
            Some("tapped and attacking")
        } else if create_token.enters_tapped {
            Some("tapped")
        } else if create_token.enters_attacking {
            Some("attacking")
        } else {
            None
        };
        if let Some(state) = state {
            amount = amount.replacen(token_name, &format!("{state} {token_name}"), 1);
        }
        let mut text = describe_create_token_action(
            &amount,
            &create_token.controller,
            create_token.actor_surface_explicit,
        );
        text.push_str(&format!(
            ", where X is {}",
            describe_value(&create_token.count)
        ));
        return Some(text);
    }

    let mut amount = describe_compact_token_count(&create_token.count, token_name);
    let state = if create_token.enters_tapped && create_token.enters_attacking {
        Some("tapped and attacking")
    } else if create_token.enters_tapped {
        Some("tapped")
    } else if create_token.enters_attacking {
        Some("attacking")
    } else {
        None
    };
    if let Some(state) = state {
        amount = amount.replacen(token_name, &format!("{state} {token_name}"), 1);
    }

    Some(describe_create_token_action(
        &amount,
        &create_token.controller,
        create_token.actor_surface_explicit,
    ))
}

pub(crate) fn describe_create_token_and_manifest_top_card(
    create: &crate::effects::CreateTokenEffect,
    manifest: &crate::effects::ManifestTopCardOfLibraryEffect,
) -> Option<String> {
    if manifest.cloak || manifest.controller.is_some() {
        return None;
    }
    let create_text = describe_compact_create_token(create)?;
    let owner = match manifest.player {
        crate::filter::PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player's".to_string()
        }
        _ => describe_possessive_player_filter(&manifest.player),
    };
    Some(format!(
        "{create_text} and manifest the top card of {owner} library"
    ))
}

pub(crate) fn choose_exact_count(choose: &crate::effects::ChooseObjectsEffect) -> Option<usize> {
    choose.count.max.filter(|max| *max == choose.count.min)
}

pub(super) fn describe_runtime_choice_count(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    if !choose.count.dynamic_x || choose.count_value.is_none() {
        return None;
    }
    if let Some(count_value) = choose.count_value.as_ref() {
        if (choose.count.up_to_x || choose.search_mode == SearchSelectionMode::Optional)
            && count_value.has_surface_hint(ValueSurfaceHint::Difference)
        {
            return Some("a number of".to_string());
        }
        if is_effect_count_reference(count_value, None) {
            return Some(
                if choose.count.up_to_x || choose.search_mode == SearchSelectionMode::Optional {
                    "up to that many".to_string()
                } else {
                    "that many".to_string()
                },
            );
        }
    }
    Some(
        if choose.count.up_to_x || choose.search_mode == SearchSelectionMode::Optional {
            "up to X"
        } else {
            "X"
        }
        .to_string(),
    )
}

pub(super) fn describe_runtime_choice_where_clause(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    let count_value = choose.count_value.as_ref()?;
    if !choose.count.dynamic_x {
        return None;
    }
    if (choose.count.up_to_x || choose.search_mode == SearchSelectionMode::Optional)
        && count_value.has_surface_hint(ValueSurfaceHint::Difference)
    {
        return Some(" less than or equal to the difference".to_string());
    }
    if is_effect_count_reference(count_value, None) {
        return None;
    }
    Some(format!(", where X is {}", describe_value(count_value)))
}

/// The exact count of a bare choice from an earlier revealed or looked-at
/// set, as the words that quantify it ("two" in "two of those cards").
fn bare_prior_set_choice_count(choose: &crate::effects::ChooseObjectsEffect) -> Option<String> {
    let exact = choose_exact_count(choose).filter(|exact| *exact >= 1)?;
    let [constraint] = choose.filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || !(crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed")
            || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "looked"))
    {
        return None;
    }
    let mut bare = choose.filter.clone();
    bare.tagged_constraints.clear();
    bare.zone = None;
    bare.owner = None;
    bare.controller = None;
    bare.union_surface = Default::default();
    bare.set_explicit_card_noun(false);
    (bare == crate::target::ObjectFilter::default())
        .then(|| number_word(exact as i32).unwrap_or_else(|| exact.to_string()))
}

/// The for-each basis of a choice count, read from the chooser's side: "that
/// player chooses a permanent for each card in their graveyard" (Mist of
/// Stagnation).
fn describe_choice_count_basis(count_value: &Value, chooser: &PlayerFilter) -> Option<String> {
    match chooser {
        PlayerFilter::IteratedPlayer => {
            with_iterated_player_as_subject(|| describe_create_for_each_count(count_value))
        }
        PlayerFilter::Active => {
            with_subject_player(chooser, || describe_create_for_each_count(count_value))
        }
        _ => describe_create_for_each_count(count_value),
    }
}

pub(super) fn revealed_keyword_choice_label(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<&'static str> {
    if choose.is_search
        || choose.count.min != 0
        || choose.count.max != Some(1)
        || choose.filter.static_abilities.len() != 1
    {
        return None;
    }
    let zones = choose_search_zones(choose)?;
    if ![
        Zone::Battlefield,
        Zone::Hand,
        Zone::Graveyard,
        Zone::Library,
        Zone::Exile,
    ]
    .iter()
    .all(|zone| zones.contains(zone))
    {
        return None;
    }
    let references_revealed_cards = choose.filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint
                .tag
                .as_str()
                .starts_with("__sentence_helper_revealed")
    });
    references_revealed_cards
        .then(|| keyword_label_from_static_ability_id(choose.filter.static_abilities[0]))
        .flatten()
}

pub(super) fn describe_revealed_keyword_choice_selection(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    let label = revealed_keyword_choice_label(choose)?;
    Some(format!("up to one other cards with {label}"))
}

pub(crate) fn describe_choose_selection(choose: &crate::effects::ChooseObjectsEffect) -> String {
    let selection = describe_choose_selection_inner(choose);
    // "search your library, graveyard, and/or outside the game for an
    // instant or sorcery card you own" (Invasion of Arcavios): a card from
    // outside the game is not implicitly yours, so the owner stays authored.
    if choose.is_search
        && choose.filter.owner == Some(PlayerFilter::You)
        && (choose.zone == Some(Zone::OutsideGame)
            || choose.additional_zones.contains(&Zone::OutsideGame))
        && !selection.contains(" you own")
    {
        return match selection.split_once(" with ") {
            Some((noun, qualifier)) => format!("{noun} you own with {qualifier}"),
            None => format!("{selection} you own"),
        };
    }
    selection
}

fn describe_choose_selection_inner(choose: &crate::effects::ChooseObjectsEffect) -> String {
    if choose
        .count_value
        .as_ref()
        .is_some_and(|value| value.has_surface_hint(ValueSurfaceHint::ChooseAllInOrder))
    {
        let singular = describe_for_each_count_filter(&choose.filter);
        let plural = pluralize_noun_phrase(&singular);
        return format!("{plural} one at a time until each {singular} has been chosen");
    }
    if choose.top_only {
        if let Some(exact) = choose_exact_count(choose)
            && exact > 1
        {
            let count_text = number_word(exact as i32).unwrap_or_else(|| exact.to_string());
            // "the top three black cards of your graveyard" (Spinning
            // Darkness): keep the qualified noun the count applies to.
            let mut ordinary_choice = choose.clone();
            ordinary_choice.top_only = false;
            let ordinary_selection = describe_choose_selection(&ordinary_choice);
            if let Some(noun) = ordinary_selection
                .strip_prefix(&format!("{count_text} "))
                .filter(|noun| noun.ends_with("cards") || noun.contains(" cards "))
                && noun != "cards"
            {
                return format!("the top {count_text} {noun}");
            }
            return format!("the top {count_text} cards");
        }
        let mut ordinary_choice = choose.clone();
        ordinary_choice.top_only = false;
        let ordinary_selection = describe_choose_selection(&ordinary_choice);
        let noun = ordinary_selection
            .strip_prefix("a ")
            .or_else(|| ordinary_selection.strip_prefix("an "))
            .unwrap_or(ordinary_selection.as_str());
        return format!("the top {noun}");
    }
    if choose.bottom_only && choose.count.is_single() {
        let mut ordinary_choice = choose.clone();
        ordinary_choice.bottom_only = false;
        let ordinary_selection = describe_choose_selection(&ordinary_choice);
        let noun = ordinary_selection
            .strip_prefix("a ")
            .or_else(|| ordinary_selection.strip_prefix("an "))
            .unwrap_or(ordinary_selection.as_str());
        return format!("the bottom {noun}");
    }

    // A bare choice from an earlier revealed/looked set back-references it
    // ("You choose two of those cards" — Bamboozle), not the tag surface
    // ("two permanents revealed this way").
    if let Some(count_text) = bare_prior_set_choice_count(choose) {
        return format!("{count_text} of those cards");
    }
    // "you choose a card of that color from it" (Addle): one card of the
    // chosen color from the revealed hand.
    if choose_exact_count(choose) == Some(1)
        && choose.filter.chosen_color
        && choose.filter.zone == Some(Zone::Hand)
        && let [constraint] = choose.filter.tagged_constraints.as_slice()
        && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        && (constraint.tag.as_str() == ironsmith_core::REVEALED_THIS_WAY_TAG
            || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed"))
        && {
            let mut bare = choose.filter.clone();
            bare.tagged_constraints.clear();
            bare.zone = None;
            bare.owner = None;
            bare.controller = None;
            bare.chosen_color = false;
            bare.union_surface = Default::default();
            bare == crate::target::ObjectFilter::default()
        }
    {
        return "a card of the chosen color from it".to_string();
    }

    // Source-object choices are an implementation detail used to make costs
    // executable. Oracle refers to that object demonstratively ("this"), not
    // as an ordinary filtered selection such as "a this you control".
    if choose.count.is_single() && choose.filter.source {
        return "this".to_string();
    }
    if choose.count.is_single() && choose.filter.has_one_of_tagged_set_surface() {
        return "one of them".to_string();
    }

    if let Some(selection) = describe_source_exiled_choose_selection(choose) {
        return selection;
    }
    if let Some(selection) = describe_revealed_keyword_choice_selection(choose) {
        return selection;
    }

    let described_filter = choose.filter.clone();
    let has_extremum = [
        &described_filter.power,
        &described_filter.toughness,
        &described_filter.mana_value,
    ]
    .into_iter()
    .flatten()
    .any(|comparison| {
        let crate::filter::Comparison::EqualExpr(value) = comparison else {
            return false;
        };
        matches!(
            value.unhinted(),
            Value::GreatestPower(_)
                | Value::GreatestToughness(_)
                | Value::GreatestManaValue(_)
                | Value::LeastPower(_)
                | Value::LeastToughness(_)
                | Value::LeastManaValue(_)
        )
    });
    let render_filter = || {
        described_filter
            .zone
            .or(choose.zone)
            .filter(|zone| is_nonbattlefield_card_zone(*zone))
            .map_or_else(
                || described_filter.description(),
                |zone| describe_nonbattlefield_card_filter_without_zone(&described_filter, zone),
            )
    };
    // "exiles a creature or planeswalker they control with the greatest mana
    // value among creatures and planeswalkers they control" (Blot Out): the
    // chooser is the subject of the extremum clause. Under a per-player loop
    // ("for each opponent, choose a creature they control with the greatest
    // power among creatures they control", Highcliff Felidar) the iterated
    // player is referred to by pronoun.
    let filter_text = if has_extremum {
        ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
            ironsmith_core::filter_model::with_clause_subject_player(&choose.chooser, render_filter)
        })
    } else {
        render_filter()
    };
    let mut card_desc = filter_text
        .split(" in ")
        .next()
        .unwrap_or(filter_text.as_str())
        .trim()
        .to_string();
    let explicit_owner_needed = !choose.additional_zones.is_empty()
        && choose.filter.owner == Some(PlayerFilter::You)
        && card_desc.starts_with("your ");
    let mut stripped_owner_prefix = None;
    for owner_prefix in [
        "target player's ",
        "that player's ",
        "their ",
        "your ",
        "an opponent's ",
    ] {
        if let Some(rest) = card_desc.strip_prefix(owner_prefix) {
            card_desc = rest.to_string();
            stripped_owner_prefix = Some(owner_prefix);
            break;
        }
    }
    if explicit_owner_needed {
        card_desc.push_str(" you own");
    }
    // Exile is a shared zone, so an owner possessive there is ownership, not
    // a location: "a land card that player owns exiled this way" (Ensign
    // Pavel Chekov) keeps the iterated owner as a relative clause.
    if matches!(stripped_owner_prefix, None | Some("that player's "))
        && described_filter.zone.or(choose.zone) == Some(Zone::Exile)
        && choose.filter.owner == Some(PlayerFilter::IteratedPlayer)
        && !card_desc.contains("that player")
        && !card_desc.contains(" they own")
    {
        if let Some(head) = card_desc.strip_suffix(" exiled this way") {
            card_desc = format!("{head} that player owns exiled this way");
        } else {
            card_desc.push_str(" that player owns");
        }
    }
    if let Some(rest) = card_desc.strip_suffix(" hands") {
        card_desc = format!("{rest} hand");
    }
    if let Some(action) = describe_tagged_this_way_action(&choose.filter)
        && !card_desc.ends_with("this way")
    {
        card_desc.push_str(&format!(" {action} this way"));
    }
    let where_x_suffix = apply_mana_value_where_x_surface(&mut card_desc, &choose.filter);
    if card_desc == "with different names" {
        card_desc = "card with different names".to_string();
    } else if card_desc == "with different powers" {
        card_desc = "card with different powers".to_string();
    } else if let Some(base) = card_desc.strip_prefix("with different names ") {
        card_desc = format!("{base} with different names");
    } else if let Some(base) = card_desc.strip_prefix("with different powers ") {
        card_desc = format!("{base} with different powers");
    } else if let Some(rest) = card_desc.strip_prefix("card ")
        && !rest.starts_with("with ")
        && !rest.starts_with("without ")
        && !rest.starts_with("that ")
        // Relative clauses stay after the noun ("a card you exiled with
        // cards named Arcane Savant").
        && !rest.starts_with("you ")
        // "a card exiled this way", never "an exiled this way card".
        && !rest.ends_with(" this way")
    {
        card_desc = format!("{rest} card");
    }
    let distinct_names_suffix = if choose.filter.distinct_names {
        if let Some(base) = card_desc.strip_suffix(" with different names") {
            card_desc = base.to_string();
            true
        } else {
            false
        }
    } else {
        false
    };
    let distinct_powers_suffix = if choose.filter.distinct_powers {
        if let Some(base) = card_desc.strip_suffix(" with different powers") {
            card_desc = base.to_string();
            true
        } else {
            false
        }
    } else {
        false
    };
    let describe_plural_selection = |count_prefix: String, card_desc: &str| -> String {
        let mut selection = format!("{count_prefix} {}", pluralize_noun_phrase(card_desc));
        if distinct_names_suffix {
            selection.push_str(" with different names");
        }
        if distinct_powers_suffix {
            selection.push_str(" with different powers");
        }
        selection
    };

    if choose.count.is_dynamic_x()
        && !choose.count.is_up_to_dynamic_x()
        && !choose.count.is_random()
        && let Some(count_value) = choose.count_value.as_ref()
        && count_value.has_surface_hint(ValueSurfaceHint::ForEach)
        && let Some(basis) = describe_choice_count_basis(count_value, &choose.chooser)
    {
        let mut selection = with_indefinite_article(&card_desc);
        if distinct_names_suffix {
            selection.push_str(" with a different name");
        }
        if distinct_powers_suffix {
            selection.push_str(" with a different power");
        }
        selection.push_str(&format!(" for each {basis}"));
        selection.push_str(&where_x_suffix);
        return selection;
    }
    // Cost choices can retain a singular fallback count alongside an executable
    // value. The value controls how many objects must be paid, so render it
    // before consulting the fallback ChoiceCount.
    if !choose.count.is_dynamic_x()
        && let Some(count_value) = choose.count_value.as_ref()
        && !matches!(count_value.unhinted(), Value::Fixed(_))
    {
        let mut count_text = describe_value(count_value);
        if matches!(count_value.unhinted(), Value::CountPlayers(PlayerFilter::Opponent)) {
            count_text.push_str(" you have");
        }
        let mut selection = format!(
            "{} equal to {count_text}",
            pluralize_noun_phrase(&card_desc)
        );
        if distinct_names_suffix {
            selection.push_str(" with different names");
        }
        if distinct_powers_suffix {
            selection.push_str(" with different powers");
        }
        selection.push_str(&where_x_suffix);
        return selection;
    }
    if choose.count.is_single() {
        let mut selection = with_indefinite_article(&card_desc);
        if choose.count.random {
            selection.push_str(" at random");
        }
        selection.push_str(&where_x_suffix);
        return selection;
    }
    if let Some(runtime_count) = describe_runtime_choice_count(choose) {
        let mut selection = describe_plural_selection(runtime_count, &card_desc);
        if choose.count.is_random() {
            selection.push_str(" at random");
        }
        selection.push_str(&describe_runtime_choice_where_clause(choose).unwrap_or_default());
        selection.push_str(&where_x_suffix);
        return selection;
    }
    if let Some(exact) = choose_exact_count(choose) {
        let count_text = number_word(exact as i32).unwrap_or_else(|| exact.to_string());
        let count_text = if choose.count.explicit_exactly {
            format!("exactly {count_text}")
        } else {
            count_text
        };
        let mut selection = describe_plural_selection(count_text, &card_desc);
        if choose.count.is_random() {
            selection.push_str(" at random");
        }
        selection.push_str(&where_x_suffix);
        return selection;
    }
    // A max-one choice keeps its singular noun ("up to one creature").
    let mut count_without_method = choose.count;
    count_without_method.random = false;
    let count_text = describe_choice_count(&count_without_method);
    let mut selection = if choose.count.max == Some(1) {
        format!("{count_text} {card_desc}")
    } else {
        let count_prefix = if choose.count.is_any_number() {
            format!("{count_text} of")
        } else {
            count_text
        };
        describe_plural_selection(count_prefix, &card_desc)
    };
    if let Some(constraint) = &choose.aggregate_constraint {
        let metric = match constraint.metric {
            crate::effect::ChoiceAggregateMetric::Power => "power",
            crate::effect::ChoiceAggregateMetric::Toughness => "toughness",
            crate::effect::ChoiceAggregateMetric::ManaValue => "mana value",
            crate::effect::ChoiceAggregateMetric::DistinctCardTypes => "distinct card types",
            crate::effect::ChoiceAggregateMetric::DistinctColorRepresentatives => "distinct represented colors",
            crate::effect::ChoiceAggregateMetric::ManaSymbolsOfColor(_) => "mana symbols",
        };
        if let crate::effect::ChoiceAggregateMetric::ManaSymbolsOfColor(color) = constraint.metric
            && let Some(minimum) = constraint.minimum.as_ref()
        {
            // "with fifteen or more black mana symbols among their mana costs"
            let minimum = match minimum.unhinted() {
                Value::Fixed(minimum) => number_word(*minimum).unwrap_or_else(|| minimum.to_string()),
                _ => describe_value(minimum),
            };
            selection.push_str(&format!(
                " with {minimum} or more {} mana symbols among their mana costs",
                color.name()
            ));
        } else if constraint.metric == crate::effect::ChoiceAggregateMetric::DistinctCardTypes
            && let Some(Value::Fixed(minimum)) = constraint.minimum.as_ref().map(Value::unhinted)
        {
            // CR 205.2a phrasing: "with four or more card types among them".
            let minimum = number_word(*minimum).unwrap_or_else(|| minimum.to_string());
            selection.push_str(&format!(" with {minimum} or more card types among them"));
        } else if let Some(minimum) = constraint.minimum.as_ref() {
            let minimum = describe_value(minimum);
            selection.push_str(&format!(" with total {metric} {minimum} or greater"));
        } else if constraint
            .maximum
            .has_surface_hint(ValueSurfaceHint::WhereXIs)
        {
            let maximum = describe_value(&constraint.maximum);
            selection.push_str(&format!(
                " with total {metric} X or less, where X is {maximum}"
            ));
        } else if matches!(constraint.maximum.unhinted(), Value::Fixed(_)) {
            let maximum = describe_value(&constraint.maximum);
            selection.push_str(&format!(" with total {metric} {maximum} or less"));
        } else {
            let maximum = describe_value(&constraint.maximum);
            selection.push_str(&format!(
                " with total {metric} less than or equal to {maximum}"
            ));
        }
    }
    if choose.count.is_random() {
        selection.push_str(" at random");
    }
    selection.push_str(&where_x_suffix);
    selection
}

pub(crate) fn describe_for_players_choose_then_untap_chosen(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.starting_with_controller || for_players.stop_after_first_happened {
        return None;
    }
    let [choose_effect, untap_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let untap = untap_effect.downcast_ref::<crate::effects::UntapEffect>()?;
    if choose.chooser != PlayerFilter::IteratedPlayer
        || !untap_target_exactly_matches_choice(untap, choose)
    {
        return None;
    }

    let subject = describe_for_players_subject(&for_players.filter)?;
    let chosen = describe_choose_selection(choose);
    let chosen_noun = pluralize_noun_phrase(choose_reference_noun(choose));
    let (choose_verb, untap_verb) = if subject == "You" {
        ("choose", "untap")
    } else {
        ("chooses", "untaps")
    };
    Some(format!(
        "{subject} {choose_verb} {chosen}, then {untap_verb} those {chosen_noun}"
    ))
}

pub(crate) fn untap_target_exactly_matches_choice(
    untap: &crate::effects::UntapEffect,
    choose: &crate::effects::ChooseObjectsEffect,
) -> bool {
    match &untap.target {
        ChooseSpec::Tagged(tag) => tag == &choose.tag,
        ChooseSpec::All(filter) => {
            let [constraint] = filter.tagged_constraints.as_slice() else {
                return false;
            };
            if constraint.tag != choose.tag
                || constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
            {
                return false;
            }
            let mut untap_kind = filter.clone();
            untap_kind.tagged_constraints.clear();
            let mut chosen_kind = choose.filter.clone();
            if choose_primary_zone(choose) == Some(Zone::Battlefield) {
                untap_kind.zone = None;
                chosen_kind.zone = None;
            }
            untap_kind == chosen_kind
        }
        _ => false,
    }
}

pub(crate) fn choose_reference_noun(choose: &crate::effects::ChooseObjectsEffect) -> &'static str {
    let permanent_types = [
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
        CardType::Planeswalker,
        CardType::Battle,
    ];
    if (choose.filter.card_types.is_empty()
        || (choose.filter.card_types.len() == permanent_types.len()
            && permanent_types
                .iter()
                .all(|card_type| choose.filter.card_types.contains(card_type))))
        && choose_primary_zone(choose) == Some(Zone::Battlefield)
    {
        "permanent"
    } else if choose.filter.card_types.contains(&CardType::Creature) {
        "creature"
    } else if choose.filter.card_types.contains(&CardType::Artifact) {
        "artifact"
    } else if choose.filter.card_types.contains(&CardType::Enchantment) {
        "enchantment"
    } else if choose.filter.card_types.contains(&CardType::Land) {
        "land"
    } else {
        "object"
    }
}

pub(crate) fn source_exiled_with_phrase(filter: &ObjectFilter) -> String {
    let description = filter.description();
    let base = description
        .split(" in ")
        .next()
        .unwrap_or(description.as_str())
        .trim();
    if let Some(source) = base
        .strip_prefix("exiled with ")
        .and_then(|rest| rest.strip_suffix(" card"))
    {
        return format!("exiled with {source}");
    }
    "exiled with this source".to_string()
}

pub(super) fn describe_source_exiled_choose_selection(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    if !choose.count.is_single() || !is_source_exiled_cards_filter(&choose.filter) {
        return None;
    }

    if choose.filter.has_craft_material_reference() {
        // CR 702.167c: one of the craft materials linked to this permanent.
        let mut selection = "an exiled card used to craft it".to_string();
        if choose.count.random {
            selection.push_str(" at random");
        }
        return Some(selection);
    }

    let mut selection = "a card".to_string();
    if choose.count.random {
        selection.push_str(" at random");
    }
    selection.push(' ');
    selection.push_str(&source_exiled_with_phrase(&choose.filter));
    Some(selection)
}

pub(super) fn apply_mana_value_where_x_surface(
    card_desc: &mut String,
    filter: &ObjectFilter,
) -> String {
    let Some(crate::filter::Comparison::LessThanOrEqualExpr(value)) = filter.mana_value.as_ref()
    else {
        return String::new();
    };
    if !value_prefers_where_x(value) {
        return String::new();
    }

    let basis = describe_value(value);
    let needle = format!("mana value {basis} or less");
    if card_desc.contains(&needle) {
        *card_desc = card_desc.replace(&needle, "mana value X or less");
    } else if let Some(start) = card_desc.find("mana value ") {
        let tail_start = start + "mana value ".len();
        if let Some(rel_end) = card_desc[tail_start..].find(" or less") {
            let end = tail_start + rel_end + " or less".len();
            card_desc.replace_range(start..end, "mana value X or less");
        }
    }
    format!(", where X is {basis}")
}

pub(super) fn describe_stack_spell_choice(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    if !choose.count.is_single() {
        return None;
    }
    let filter = &choose.filter;
    if !filter.all_card_types.is_empty()
        || !filter.excluded_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || !filter.excluded_subtypes.is_empty()
        || filter.colors.is_some()
        || filter.required_colors.is_some()
        || filter.sticker.is_some()
        || !filter.excluded_colors.is_empty()
        || filter.targets_object.is_some()
        || filter.targets_player.is_some()
    {
        return None;
    }

    let mut spell_text = if filter.card_types.is_empty() {
        "spell".to_string()
    } else {
        let type_names = filter
            .card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect::<Vec<_>>();
        format!("{} spell", join_with_or(&type_names))
    };
    if filter.controller == Some(PlayerFilter::You) {
        spell_text.push_str(" you control");
    } else if filter.controller.is_some() {
        return None;
    }
    Some(with_indefinite_article(&spell_text))
}

pub(crate) fn describe_choose_then_exile(
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
) -> Option<String> {
    if choose.is_search || !exile_uses_chosen_tag(&exile.spec, choose.tag.as_str()) {
        return None;
    }
    // "{15}, Exile The Dominion Bracelet:" — inside an ability an attachment
    // grants, the exiled object is the granting attachment, which the
    // card-level renderer names.
    if choose.count.min == 1
        && choose.count.max == Some(1)
        && choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::GRANTING_SOURCE_TAG
        })
    {
        return Some(format!(
            "Exile {}",
            crate::compiled_text::GRANTING_SOURCE_RENDER_SURFACE
        ));
    }

    let face_state_suffix = if exile.face_down {
        " face down"
    } else if exile.turn_face_up {
        " face up"
    } else {
        ""
    };

    if choose_primary_zone(choose) == Some(Zone::Stack)
        && choose.filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
    {
        let chosen = describe_stack_spell_choice(choose)
            .unwrap_or_else(|| describe_choose_selection(choose));
        return Some(format!("Exile {chosen}{face_state_suffix}"));
    }

    if choose_primary_zone(choose) == Some(Zone::Battlefield) {
        // A singular opponent may be the authored chooser rather than merely
        // the actor performing a generic exile. Preserve that choice when the
        // chosen object explicitly excludes the source ("other than this
        // creature"). The ordinary compact form below remains appropriate
        // for effects that simply instruct a player to exile something.
        if choose.chooser == PlayerFilter::Opponent
            && choose.count.min == 1
            && choose.count.max == Some(1)
            && choose.filter.other
            && let Some(source_surface) = choose.filter.source_surface.as_ref()
        {
            let mut displayed_choice = choose.clone();
            displayed_choice.filter.other = false;
            displayed_choice.filter.source_surface = None;
            let chosen = describe_choose_selection(&displayed_choice);
            return Some(format!(
                "an opponent chooses {chosen} other than {} and exiles it{face_state_suffix}",
                source_surface.display_text()
            ));
        }
        let chooser = describe_player_filter(&choose.chooser);
        let verb = player_verb(&chooser, "exile", "exiles");
        let mut chosen = describe_choose_selection(choose);
        // "Target opponent exiles a creature they control" (Doomfall): the
        // chooser's own permanents read reflexively.
        let controller_is_chooser = match (&choose.chooser, choose.filter.controller.as_ref()) {
            (PlayerFilter::Target(chooser), Some(PlayerFilter::AliasedTarget(controller))) => {
                chooser == controller
            }
            (chooser, Some(controller)) => chooser == controller && *chooser != PlayerFilter::You,
            _ => false,
        };
        if controller_is_chooser
            && let Some(head) = chosen.strip_suffix(" that player controls")
        {
            chosen = format!("{head} they control");
        }
        return Some(format!("{chooser} {verb} {chosen}{face_state_suffix}"));
    }

    let zones = choose_search_zones(choose)?;
    if !zones
        .iter()
        .all(|zone| matches!(zone, Zone::Hand | Zone::Graveyard | Zone::Library))
    {
        return None;
    }
    // A choice among an already named set ("look at the top two cards ...,
    // then exile one of them") takes its origin from that set.
    if zones.as_slice() == [Zone::Library]
        && choose.chooser == PlayerFilter::You
        && choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "looked")
        })
    {
        // The pronoun refers back to the set just looked at: "look at the top
        // two cards ..., then exile one of them" (Thoughtpicker Witch).
        let chosen = bare_prior_set_choice_count(choose).map_or_else(
            || describe_choose_selection(choose),
            |count_text| format!("{count_text} of them"),
        );
        if chosen.ends_with(" of them") {
            return Some(format!("exile {chosen}{face_state_suffix}"));
        }
    }
    let owner = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    // The exiling player's own zone reads reflexively: "that player exiles a
    // card at random from their hand", not "from that player's hand".
    let owner_text = if *owner == choose.chooser && choose.chooser != PlayerFilter::You {
        "their".to_string()
    } else if *owner == PlayerFilter::You && choose.chooser == PlayerFilter::You {
        // A cost paid by another player names that payer's own zones
        // ("Its controller may exile three cards from their graveyard",
        // Lost in Thought).
        ironsmith_core::filter_model::payer_possessive().to_string()
    } else {
        describe_possessive_player_filter(owner)
    };
    let origin_zones = if zones.as_slice() == [Zone::Graveyard]
        && choose.filter.single_graveyard
        && choose.filter.owner.is_none()
    {
        "a single graveyard".to_string()
    } else if zones.len() == 2 && zones.contains(&Zone::Hand) && zones.contains(&Zone::Graveyard) {
        format!("{owner_text} hand or graveyard")
    } else {
        match zones.as_slice() {
            [Zone::Hand] => format!("{owner_text} hand"),
            [Zone::Graveyard] => format!("{owner_text} graveyard"),
            [Zone::Library] => format!("{owner_text} library"),
            _ => describe_search_origin_zones(choose)?,
        }
    };
    let primary_zone = choose_primary_zone(choose)?;
    let origin_prefix = match primary_zone {
        Zone::Library | Zone::Graveyard if choose.top_only || choose.bottom_only => "of",
        Zone::Hand | Zone::Graveyard | Zone::Library => "from",
        _ => return None,
    };
    let chooser = describe_player_filter(&choose.chooser);
    let verb = player_verb(&chooser, "exile", "exiles");
    // The origin phrase below owns the single-graveyard qualification.
    let mut displayed_choice = choose.clone();
    displayed_choice.filter.single_graveyard = false;
    let mut chosen = describe_choose_selection(&displayed_choice);
    if zones
        .iter()
        .any(|zone| matches!(zone, Zone::Hand | Zone::Graveyard | Zone::Library))
    {
        if let Some(stripped) = chosen.strip_suffix(" you own") {
            chosen = stripped.to_string();
        }
        if !chosen.contains(" card")
            && !chosen.starts_with("card")
            && !chosen.contains(" spell")
            && !chosen.starts_with("spell")
        {
            chosen.push_str(" card");
        }
    }
    // The quantified amount follows the origin in exile costs: "Exile
    // cards from your graveyard equal to the number of opponents you have".
    let count_suffix = if choose.count_value.is_some() {
        if let Some((noun, basis)) = chosen.split_once(" equal to ") {
            let noun = noun.to_string();
            let basis = basis.to_string();
            chosen = noun;
            format!(" equal to {basis}")
        } else if let Some((noun, basis)) = chosen.split_once(", where X is ")
            && let Some(noun) = noun.strip_prefix("X ")
        {
            // "they exile cards from their hand equal to the difference"
            // (Isildur's Fateful Strike).
            let noun = noun.to_string();
            let basis = basis.to_string();
            chosen = noun;
            format!(" equal to {basis}")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    // "Exile the bottom card of target player's graveyard" (Phyrexian
    // Furnace): a fixed edge card the controller exiles reads imperatively.
    if choose.chooser == PlayerFilter::You && (choose.top_only || choose.bottom_only) {
        return Some(format!(
            "exile {chosen} {origin_prefix} {origin_zones}{count_suffix}{face_state_suffix}"
        ));
    }
    Some(format!(
        "{chooser} {verb} {chosen} {origin_prefix} {origin_zones}{count_suffix}{face_state_suffix}"
    ))
}

#[cfg(test)]
mod single_graveyard_exile_surface_tests {
    use super::*;

    fn exile_pair(
        single_graveyard: bool,
    ) -> (
        crate::effects::ChooseObjectsEffect,
        crate::effects::ExileEffect,
    ) {
        let tag = TagKey::from("graveyard_cost");
        let mut filter = ObjectFilter::creature().in_zone(Zone::Graveyard);
        filter.set_explicit_card_noun(true);
        filter.set_explicit_card_type_noun(Some(CardType::Creature));
        filter.single_graveyard = single_graveyard;
        let choose = crate::effects::ChooseObjectsEffect::new(
            filter,
            ChoiceCount::exactly(2),
            PlayerFilter::You,
            tag.clone(),
        )
        .in_zone(Zone::Graveyard);
        let exile = crate::effects::ExileEffect::with_spec(ChooseSpec::Tagged(tag));
        (choose, exile)
    }

    #[test]
    fn paired_exile_preserves_the_single_graveyard_origin() {
        let (choose, exile) = exile_pair(true);
        assert_eq!(
            describe_choose_then_exile(&choose, &exile).as_deref(),
            Some("you exile two creature cards from a single graveyard")
        );
    }

    #[test]
    fn ordinary_graveyard_cost_does_not_inherit_the_single_graveyard_surface() {
        let (choose, exile) = exile_pair(false);
        assert_eq!(
            describe_choose_then_exile(&choose, &exile).as_deref(),
            Some("you exile two creature cards from your graveyard")
        );
    }
}

pub(super) fn describe_choose_exile_then_put_counter(
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    put: &crate::effects::PutCountersEffect,
) -> Option<String> {
    let counter_follows_chosen_object = matches!(
        &put.target,
        ChooseSpec::Tagged(tag) if tag == &choose.tag
    );
    let counter_follows_source_exiled_object =
        matches!(
            &put.target,
            ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
        ) && exile_uses_chosen_tag(&exile.spec, choose.tag.as_str());
    if (!counter_follows_chosen_object && !counter_follows_source_exiled_object)
        || !choose.count.is_single()
        || put.target_count.is_some()
        || put.distributed
    {
        return None;
    }
    let exile_text = describe_choose_then_exile(choose, exile)?;
    Some(format!(
        "{exile_text} and put {} on it",
        describe_put_counter_phrase(&put.amount, put.counter_type)
    ))
}

pub(super) fn choose_spec_references_tagged_object(spec: &ChooseSpec, tag: &crate::TagKey) -> bool {
    match spec.base() {
        ChooseSpec::Tagged(found) => found == tag,
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag == *tag
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
        }
        _ => false,
    }
}

pub(super) fn filter_checks_for_suspend(filter: &ObjectFilter) -> bool {
    filter.alternative_cast == Some(crate::filter::AlternativeCastKind::Suspend)
        || filter
            .ability_markers
            .iter()
            .any(|marker| marker.eq_ignore_ascii_case("suspend"))
}

pub(super) fn condition_is_tagged_object_without_suspend(
    condition: &Condition,
    tag: &crate::TagKey,
) -> bool {
    let Condition::Not(inner) = condition else {
        return false;
    };
    matches!(
        inner.as_ref(),
        Condition::TaggedObjectMatches(found, filter)
            if found == tag && filter_checks_for_suspend(filter)
    )
}

pub(super) fn ability_is_suspend_exile_trigger(ability: &crate::ability::Ability) -> bool {
    let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
        return false;
    };
    matches!(
        triggered.presentation_label.as_ref(),
        Some(crate::ability::PresentationLabel::Keyword(
            crate::ability::PresentationKeyword::Suspend
        ))
    ) && ability.functional_zones == [Zone::Exile]
}

pub(super) fn modification_adds_suspend_exile_trigger(
    modification: &crate::continuous::Modification,
) -> bool {
    matches!(
        modification,
        crate::continuous::Modification::AddAbilityGeneric(ability)
            if ability_is_suspend_exile_trigger(ability)
    )
}

pub(super) fn apply_grants_suspend_to_tag(
    apply: &crate::effects::ApplyContinuousEffect,
    tag: &crate::TagKey,
) -> bool {
    if apply.until != Until::Forever
        || apply.condition.is_some()
        || !apply.runtime_modifications.is_empty()
        || !matches!(apply.target_spec.as_ref(), Some(spec) if choose_spec_references_tagged_object(spec, tag))
    {
        return false;
    }

    let modifications = apply
        .modification
        .iter()
        .chain(apply.additional_modifications.iter())
        .collect::<Vec<_>>();
    modifications.len() == 2
        && modifications
            .iter()
            .all(|modification| modification_adds_suspend_exile_trigger(modification))
}

/// "Each card exiled this way that doesn't have suspend gains suspend."
/// (Sinister Concierge, The Wedding of River Song): the grammar keeps one
/// result tag per exile instruction of the ability and iterates each of them
/// with the same "if it doesn't have suspend, it gains suspend" body. Returns
/// the shared helper-tag base (without the per-exile ordinal) when `effect`
/// is one of those loops.
pub(in crate::compiled_text) fn exiled_this_way_suspend_grant_base(
    effect: &Effect,
) -> Option<&str> {
    const PREFIX: &str = "__sentence_helper_exiled_gains_suspend_";
    let for_each = effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let tag = for_each.tag.as_str();
    let (base, ordinal) = tag.rsplit_once('_')?;
    if !base.starts_with(PREFIX)
        || ordinal.is_empty()
        || !ordinal.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let [conditional] = for_each.effects.as_slice() else {
        return None;
    };
    let conditional = conditional.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty() {
        return None;
    }
    let Condition::Not(inner) = &conditional.condition else {
        return None;
    };
    if !matches!(
        inner.as_ref(),
        Condition::TaggedObjectMatches(found, filter)
            if found.as_str() == "__it__" && filter_checks_for_suspend(filter)
    ) {
        return None;
    }
    let [grant] = conditional.if_true.as_slice() else {
        return None;
    };
    let apply = grant.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if apply.until != Until::Forever
        || apply.condition.is_some()
        || !apply.runtime_modifications.is_empty()
        || !matches!(
            apply.target_spec.as_ref().map(|spec| spec.base()),
            Some(ChooseSpec::Iterated)
        )
    {
        return None;
    }
    let modifications = apply
        .modification
        .iter()
        .chain(apply.additional_modifications.iter())
        .collect::<Vec<_>>();
    (modifications.len() == 2
        && modifications
            .iter()
            .all(|modification| modification_adds_suspend_exile_trigger(modification)))
    .then_some(base)
}

/// Drops the later per-exile loops of one "Each card exiled this way that
/// doesn't have suspend gains suspend" instruction: the first loop renders
/// the whole instruction, which already names every card exiled this way.
pub(in crate::compiled_text) fn collapse_exiled_this_way_suspend_grant_loops(
    effects: &[Effect],
) -> Option<Vec<Effect>> {
    let mut seen: Vec<&str> = Vec::new();
    let mut kept = Vec::with_capacity(effects.len());
    let mut dropped = false;
    for effect in effects {
        if let Some(base) = exiled_this_way_suspend_grant_base(effect) {
            if seen.contains(&base) {
                dropped = true;
                continue;
            }
            seen.push(base);
        }
        kept.push(effect.clone());
    }
    dropped.then_some(kept)
}

pub(in crate::compiled_text) fn describe_put_counters_then_gain_suspend(
    effects: &[Effect],
) -> Option<String> {
    let [put_effect, conditional_effect] = effects else {
        return None;
    };
    let tagged_put = put_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let put = tagged_put
        .effect
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    if put.counter_type != CounterType::Time || put.target_count.is_some() || put.distributed {
        return None;
    }
    let ChooseSpec::Tagged(target_tag) = put.target.base() else {
        return None;
    };

    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty() || conditional.if_true.len() != 1 {
        return None;
    }
    let apply = unwrap_basic_tag_wrappers(&conditional.if_true[0])
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    // Source-sentence lowering may bind a following "it" to the result tag of
    // this tagged counter effect rather than to the tag used by its target.
    // `TaggedEffect` captures that exact target, so the two references are
    // semantically equivalent for this single-target, nondistributed effect.
    let suspend_target_is_proven = [target_tag, &tagged_put.tag].into_iter().any(|candidate| {
        condition_is_tagged_object_without_suspend(&conditional.condition, candidate)
            && apply_grants_suspend_to_tag(apply, candidate)
    });
    if !suspend_target_is_proven {
        return None;
    }

    let target_text = describe_choose_spec(&put.target);
    let target_text = if target_text.starts_with("the tagged object '") {
        "the exiled card"
    } else {
        target_text.as_str()
    };
    Some(format!(
        "Put {} on {target_text}. If it doesn't have suspend, it gains suspend",
        describe_put_counter_phrase(&put.amount, put.counter_type)
    ))
}

pub(in crate::compiled_text) fn describe_exile_with_counters_then_gain_suspend(
    effects: &[Effect],
) -> Option<String> {
    let [exile_effect, put_effect, conditional_effect] = effects else {
        return None;
    };
    let exile_with_counters = describe_source_exile_with_counters_pair(exile_effect, put_effect)?;
    if let Some(put) = structural_unwrap_render_wrappers(put_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()
        && let ChooseSpec::Tagged(tag) = put.target.base()
        && let Some(apply) = structural_unwrap_render_wrappers(conditional_effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && apply_grants_suspend_to_tag(apply, tag)
    {
        return Some(format!("{exile_with_counters} and it gains suspend"));
    }

    let put_then_suspend =
        describe_put_counters_then_gain_suspend(&[put_effect.clone(), conditional_effect.clone()])?;
    let (_, suspend_clause) = put_then_suspend.split_once(". ")?;
    Some(format!("{exile_with_counters}. {suspend_clause}"))
}

pub(super) fn describe_countered_spell_exile_with_counters_gain_suspend(
    effects: &[Effect],
) -> Option<String> {
    let [local_effect, conditional_effect] = effects else {
        return None;
    };
    let local = local_effect.downcast_ref::<crate::effects::LocalRewriteEffect>()?;
    let counter =
        unwrap_basic_tag_wrappers(&local.effect).downcast_ref::<crate::effects::CounterEffect>()?;
    if counter.exile_permission.is_some() {
        return None;
    }
    if !describe_choose_spec(&counter.target)
        .to_ascii_lowercase()
        .contains("spell")
    {
        return None;
    }
    let countered_tag = wrapped_effect_tag(&local.effect)?;
    let [replacement] = local.zone_replacements.as_slice() else {
        return None;
    };
    if replacement.from_zone != Some(Zone::Stack)
        || replacement.to_zone != Some(Zone::Graveyard)
        || replacement.replacement_zone != Zone::Exile
        || replacement.optional
        || !choose_spec_references_tagged_object(&replacement.target, countered_tag)
    {
        return None;
    }
    let [(counter_type, count)] = replacement.counters.as_slice() else {
        return None;
    };
    if *counter_type != CounterType::Time {
        return None;
    }

    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty()
        || conditional.if_true.len() != 1
        || !condition_is_tagged_object_without_suspend(&conditional.condition, countered_tag)
    {
        return None;
    }
    let apply = unwrap_basic_tag_wrappers(&conditional.if_true[0])
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !apply_grants_suspend_to_tag(apply, countered_tag) {
        return None;
    }

    let counter_text = describe_put_counter_phrase(&Value::Fixed(*count as i32), *counter_type);
    Some(format!(
        "{}. If that spell is countered this way, exile it with {counter_text} on it instead of putting it into its owner's graveyard. If it doesn't have suspend, it gains suspend",
        describe_effect(&local.effect).trim_end_matches('.')
    ))
}

pub(in crate::compiled_text) fn describe_separated_countered_spell_exile_with_counters_gain_suspend(
    effects: &[Effect],
) -> Option<String> {
    let [counter_effect, replacement_effect, conditional_effect] = effects else {
        return None;
    };
    let counter = unwrap_basic_tag_wrappers(counter_effect)
        .downcast_ref::<crate::effects::CounterEffect>()?;
    if counter.exile_permission.is_some() {
        return None;
    }
    if !describe_choose_spec(&counter.target)
        .to_ascii_lowercase()
        .contains("spell")
    {
        return None;
    }
    let countered_tag = wrapped_effect_tag(counter_effect)?;
    let replacement =
        replacement_effect.downcast_ref::<crate::effects::RegisterZoneReplacementEffect>()?;
    if replacement.from_zone != Some(Zone::Stack)
        || replacement.to_zone != Some(Zone::Graveyard)
        || replacement.replacement_zone != Zone::Exile
        || replacement.optional
        || !choose_spec_references_tagged_object(&replacement.target, countered_tag)
    {
        return None;
    }
    let [(counter_type, count)] = replacement.counters.as_slice() else {
        return None;
    };
    if *counter_type != CounterType::Time {
        return None;
    }

    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty()
        || conditional.if_true.len() != 1
        || !condition_is_tagged_object_without_suspend(&conditional.condition, countered_tag)
    {
        return None;
    }
    let apply = unwrap_basic_tag_wrappers(&conditional.if_true[0])
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !apply_grants_suspend_to_tag(apply, countered_tag) {
        return None;
    }

    let counter_text = describe_put_counter_phrase(&Value::Fixed(*count as i32), *counter_type);
    Some(format!(
        "{}. If that spell is countered this way, exile it with {counter_text} on it instead of putting it into its owner's graveyard. If it doesn't have suspend, it gains suspend",
        describe_effect(counter_effect).trim_end_matches('.')
    ))
}

pub(super) fn describe_second_spell_counter_conditional(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if !conditional.if_false.is_empty()
        || !matches!(
            conditional.condition,
            crate::effect::Condition::TargetSpellCastOrderThisTurn(2)
        )
    {
        return None;
    }
    let [counter_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let counter = unwrap_basic_tag_wrappers(counter_effect)
        .downcast_ref::<crate::effects::CounterEffect>()?;
    if counter.exile_permission.is_some() {
        return None;
    }
    if !describe_choose_spec(&counter.target)
        .to_ascii_lowercase()
        .contains("spell")
    {
        return None;
    }
    Some("Counter target spell that's the second spell cast this turn".to_string())
}

pub(crate) fn move_to_library_uses_chosen_tag(
    move_to_zone: &crate::effects::MoveToZoneEffect,
    tag: &str,
) -> bool {
    move_to_zone.zone == Zone::Library
        // Some parser lowerings route the chosen cards through a tagged
        // for-each wrapper and leave the move target as `Iterated`.
        && match move_to_zone.target.base() {
            ChooseSpec::Iterated => true,
            ChooseSpec::Tagged(t) => t.as_str() == tag,
            _ => false,
        }
}

pub(crate) fn move_to_battlefield_uses_chosen_tag(
    move_to_zone: &crate::effects::MoveToZoneEffect,
    tag: &str,
) -> bool {
    move_to_zone.zone == Zone::Battlefield
        && match move_to_zone.target.base() {
            ChooseSpec::Iterated => true,
            ChooseSpec::Tagged(t) => t.as_str() == tag,
            _ => false,
        }
}

pub(crate) fn move_to_hand_uses_chosen_tag(
    move_to_zone: &crate::effects::MoveToZoneEffect,
    tag: &str,
) -> bool {
    move_to_zone.zone == Zone::Hand
        && matches!(move_to_zone.target.base(), ChooseSpec::Tagged(t) if t.as_str() == tag)
}

pub(crate) fn return_to_hand_uses_chosen_tag(
    return_to_hand: &crate::effects::ReturnToHandEffect,
    tag: &str,
) -> bool {
    match return_to_hand.spec.base() {
        ChooseSpec::Iterated => true,
        ChooseSpec::Tagged(found) => found.as_str() == tag,
        ChooseSpec::All(filter) | ChooseSpec::Object(filter) => {
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag.as_str() == tag
            })
        }
        _ => false,
    }
}

pub(super) fn describe_exiled_with_source_move(
    surface: &ironsmith_core::ExiledWithSourceMoveSurface,
    zone: Zone,
    contextual_player: Option<&PlayerFilter>,
    battlefield_controller: Option<&crate::effects::BattlefieldController>,
    enters_tapped: bool,
    library_placement: Option<(bool, Option<&crate::effects::LibraryPlacementOrder>)>,
) -> String {
    use ironsmith_core::{
        ExiledWithSourceDestinationSurface as DestinationSurface,
        ExiledWithSourceReferenceSurface as ReferenceSurface,
        ExiledWithSourceSubjectSurface as SubjectSurface,
    };

    let subject = match &surface.subject {
        SubjectSurface::AllCards => "all cards".to_string(),
        SubjectSurface::EachCard => "each card".to_string(),
        SubjectSurface::OwnerOfEachCard => "each card".to_string(),
        SubjectSurface::OneCard => "a card".to_string(),
        SubjectSurface::TheExiledCard => "the exiled card".to_string(),
        SubjectSurface::TheExiledCards => "the exiled cards".to_string(),
        SubjectSurface::TheCards => "the cards".to_string(),
        SubjectSurface::Custom(text) => text.clone(),
    };
    let source = match &surface.source {
        ReferenceSurface::Source(source) => format!(" exiled with {}", source.display_text()),
        ReferenceSurface::It => " exiled with it".to_string(),
        ReferenceSurface::Omitted => String::new(),
    };
    let library_position = if library_placement.is_some_and(|(top, _)| top) {
        "top"
    } else {
        "bottom"
    };
    let library_order = match library_placement.and_then(|(_, order)| order) {
        Some(crate::effects::LibraryPlacementOrder::Random) => " in a random order",
        Some(crate::effects::LibraryPlacementOrder::ChosenBy(_)) | Some(crate::effects::LibraryPlacementOrder::Owners) => " in any order",
        None => "",
    };
    if matches!(&surface.subject, SubjectSurface::OwnerOfEachCard) && zone == Zone::Library {
        return format!(
            "The owner of each card{source} puts that card on the {library_position} of their library{library_order}"
        );
    }
    let zone_noun = match zone {
        Zone::Hand => "hand",
        Zone::Graveyard => "graveyard",
        Zone::Library => "library",
        Zone::Exile => "exile",
        Zone::Battlefield => "battlefield",
        Zone::Stack => "stack",
        Zone::Command => "command zone",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside the game",
    };
    let plural_zone_noun = match zone {
        Zone::Hand => "hands",
        Zone::Graveyard => "graveyards",
        Zone::Library => "libraries",
        _ => zone_noun,
    };
    let destination = if zone == Zone::Battlefield {
        let controller = match battlefield_controller
            .copied()
            .unwrap_or(crate::effects::BattlefieldController::Preserve)
        {
            crate::effects::BattlefieldController::Preserve => String::new(),
            crate::effects::BattlefieldController::You => " under your control".to_string(),
            crate::effects::BattlefieldController::Owner => match surface.destination {
                DestinationSurface::TheirOwners => " under their owners' control".to_string(),
                DestinationSurface::TheirOwner => " under their owner's control".to_string(),
                DestinationSurface::ContextualPlayer | DestinationSurface::ItsOwner => {
                    " under its owner's control".to_string()
                }
            },
        };
        format!(
            "the battlefield{}{controller}",
            if enters_tapped { " tapped" } else { "" }
        )
    } else {
        match surface.destination {
            DestinationSurface::ContextualPlayer => contextual_player
                .map(|player| format!("{} {zone_noun}", describe_possessive_player_filter(player)))
                .unwrap_or_else(|| format!("its owner's {zone_noun}")),
            DestinationSurface::ItsOwner => format!("its owner's {zone_noun}"),
            DestinationSurface::TheirOwner => format!("their owner's {zone_noun}"),
            DestinationSurface::TheirOwners => format!("their owners' {plural_zone_noun}"),
        }
    };

    let preposition = if matches!(
        surface.verb,
        ironsmith_core::ExiledWithSourceMoveVerbSurface::Return
    ) {
        "to"
    } else if zone == Zone::Battlefield {
        "onto"
    } else {
        "into"
    };
    let verb = match surface.verb {
        ironsmith_core::ExiledWithSourceMoveVerbSurface::Put => "Put",
        ironsmith_core::ExiledWithSourceMoveVerbSurface::Return => "Return",
    };
    if zone == Zone::Library && library_placement.is_some() {
        return format!(
            "{verb} {subject}{source} on the {library_position} of {destination}{library_order}"
        );
    }
    format!("{verb} {subject}{source} {preposition} {destination}")
}

pub(super) fn describe_return_to_hand_excluded_subtypes(
    return_to_hand: &crate::effects::ReturnToHandEffect,
) -> Option<String> {
    let ChooseSpec::All(filter) = &return_to_hand.spec else {
        return None;
    };
    if filter.excluded_subtypes.is_empty() {
        return None;
    }
    if return_to_hand.destination_player_surface.is_none()
        && filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Each)
        && let Some(relative) =
            ironsmith_core::filter_model::describe_relative_characteristic_list_filter(filter)
    {
        return Some(format!("each {relative} to its owner's hand"));
    }
    // "Return each non-Dinosaur creature to its owner's hand" (Cresting
    // Mosasaurus): an "each" set keeps the excluded subtype as a prefix.
    if return_to_hand.destination_player_surface.is_none()
        && filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Each)
    {
        let mut target_text = describe_choose_spec(&return_to_hand.spec);
        for subtype in &filter.excluded_subtypes {
            target_text = target_text.replace(
                &format!("non-{}", subtype.to_string().to_ascii_lowercase()),
                &format!("non-{subtype}"),
            );
        }
        if target_text.starts_with("each non") {
            return Some(format!("{target_text} to its owner's hand"));
        }
    }

    let mut base_filter = filter.clone();
    base_filter.excluded_subtypes.clear();
    // "except for Giants, Wizards, and lands": with several excluded
    // subtypes, excluded card types join the same exception list.
    let excluded_types_in_list =
        filter.excluded_subtypes.len() > 1 && !filter.excluded_card_types.is_empty();
    if excluded_types_in_list {
        base_filter.excluded_card_types.clear();
    }
    let target_text = describe_choose_spec(&ChooseSpec::All(base_filter));
    // A single excluded subtype is the prefix "all non-Horror creatures".
    if let [excluded] = filter.excluded_subtypes.as_slice()
        && filter.excluded_card_types.is_empty()
        && let Some(rest) = target_text.strip_prefix("all ")
    {
        return Some(format!(
            "all non-{excluded} {rest} to {}",
            owner_hand_phrase_for_spec(&return_to_hand.spec)
        ));
    }
    let mut excluded = filter
        .excluded_subtypes
        .iter()
        .map(|subtype| pluralize_word(&subtype.to_string()))
        .collect::<Vec<_>>();
    if excluded_types_in_list {
        excluded.extend(
            filter
                .excluded_card_types
                .iter()
                .map(|card_type| pluralize_word(card_type.name())),
        );
    }

    Some(format!(
        "{target_text} to {} except for {}",
        owner_hand_phrase_for_spec(&return_to_hand.spec),
        join_with_and(&excluded)
    ))
}

pub(super) fn describe_each_player_return_all_from_their_graveyard(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.filter != PlayerFilter::Any || for_players.effects.len() != 1 {
        return None;
    }
    let (_, return_all) = tagged_return_all_from_graveyard(&for_players.effects[0])?;
    if return_all.filter.zone != Some(Zone::Graveyard)
        || return_all.filter.owner != Some(PlayerFilter::IteratedPlayer)
    {
        return None;
    }

    if return_all.filter.has_return_destination_first_surface()
        && !return_all.tapped
        && !return_all.face_down
        && return_all.battlefield_controller == ironsmith_core::BattlefieldController::Owner
        && return_all.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Return
    {
        let mut remaining = return_all.filter.clone();
        remaining.zone = None;
        remaining.owner = None;
        remaining.card_types.clear();
        remaining.entered_graveyard_this_turn = false;
        remaining.entered_graveyard_from_battlefield_this_turn = false;
        remaining.entered_graveyard_from_library_this_turn = false;
        if !return_all.filter.card_types.is_empty() && remaining == ObjectFilter::default() {
            let card_types = return_all
                .filter
                .card_types
                .iter()
                .map(|card_type| card_type.name().to_string())
                .collect::<Vec<_>>();
            let target_text = format!("all {} cards", join_with_and(&card_types));
            let history_clause = graveyard_entry_history_clause_for_spec(&ChooseSpec::All(
                return_all.filter.clone(),
            ));
            return Some(format!(
                "Each player returns to the battlefield {target_text} in their graveyard{history_clause}"
            ));
        }
    }

    let target_text =
        describe_choose_spec_without_graveyard_zone(&ChooseSpec::All(return_all.filter.clone()));
    Some(format!(
        "Each player returns {target_text} from their graveyard to the battlefield{}",
        if return_all.tapped { " tapped" } else { "" }
    ))
}

pub(super) fn describe_each_player_return_all_from_their_graveyard_with_counters(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if for_players.filter != PlayerFilter::Any || for_players.effects.len() != 2 {
        return None;
    }

    let (return_all_tag, return_all) = tagged_return_all_from_graveyard(&for_players.effects[0])?;
    if return_all.filter.zone != Some(Zone::Graveyard)
        || return_all.filter.owner != Some(PlayerFilter::IteratedPlayer)
    {
        return None;
    }

    let put_counters = tagged_put_counters_effect(&for_players.effects[1])?;
    if put_counters.distributed
        || put_counters.target_count.is_some()
        || !matches!(
            &put_counters.target,
            ChooseSpec::Tagged(tag) if Some(tag) == return_all_tag
        )
        || !matches!(put_counters.amount, Value::Fixed(1))
    {
        return None;
    }

    let target_text =
        describe_choose_spec_without_graveyard_zone(&ChooseSpec::All(return_all.filter.clone()));
    let target_text = target_text
        .strip_prefix("all ")
        .map(|rest| {
            rest.strip_suffix(" cards")
                .map(|singular| format!("each {singular} card"))
                .unwrap_or_else(|| format!("each {rest}"))
        })
        .unwrap_or(target_text);
    Some(format!(
        "Each player returns {target_text} from their graveyard to the battlefield with an additional {} counter on it",
        describe_counter_type(put_counters.counter_type),
    ))
}

pub(super) fn describe_move_to_battlefield_with_additional_counters(
    effects: &[Effect],
) -> Option<String> {
    let [move_effect, counter_effect] = effects else {
        return None;
    };
    let moved_tag = structural_effect_tag(move_effect)?;
    let move_to_zone = unwrap_structural_effect_tag(move_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_zone.zone != Zone::Battlefield
        || move_to_zone.enters_tapped
        || move_to_zone.enters_attacking
        || move_to_zone.enters_face_down
    {
        return None;
    }

    let put_counters = tagged_put_counters_effect(counter_effect)?;
    if put_counters.distributed
        || put_counters.target_count.is_some()
        || !matches!(put_counters.amount, Value::Fixed(1))
        || !matches!(
            &put_counters.target,
            ChooseSpec::Tagged(tag) if tag == moved_tag
        )
    {
        return None;
    }

    let target_text = if let Some(owner) = graveyard_owner_from_spec(&move_to_zone.target) {
        let target_text = describe_choose_spec_without_graveyard_zone(&move_to_zone.target);
        let from_text = match owner {
            Some(owner) => format!(
                "{} graveyard",
                describe_possessive_graveyard_owner_filter(&owner)
            ),
            None if matches!(
                move_to_zone.target.base(),
                ChooseSpec::Object(filter) if filter.single_graveyard
            ) =>
            {
                "a single graveyard".to_string()
            }
            None if choose_spec_allows_multiple(&move_to_zone.target) => "graveyards".to_string(),
            None => "a graveyard".to_string(),
        };
        format!("{target_text} from {from_text}")
    } else {
        describe_choose_spec(&move_to_zone.target)
    };
    let controller_suffix = match move_to_zone.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => {
            if choose_spec_allows_multiple(&move_to_zone.target) {
                " under their owners' control"
            } else {
                " under its owner's control"
            }
        }
        crate::effects::BattlefieldController::You => " under your control",
    };
    let entering_subject = if choose_spec_allows_multiple(&move_to_zone.target) {
        "Each of them enters"
    } else {
        "It enters"
    };

    if move_to_zone.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Return
        && matches!(
            move_to_zone.target.base(),
            ChooseSpec::Tagged(tag) if tag.as_str() == "triggering"
        )
    {
        let move_text = describe_effect(&Effect::new(move_to_zone.clone()))
            .trim_end_matches('.')
            .to_string();
        return Some(format!(
            "{move_text} and put {} on it",
            describe_put_counter_phrase(&put_counters.amount, put_counters.counter_type)
        ));
    }

    Some(format!(
        "Put {target_text} onto the battlefield{controller_suffix}. {entering_subject} with an additional {} counter on it",
        describe_counter_type(put_counters.counter_type),
    ))
}

pub(super) fn describe_return_from_graveyard_with_counters(effects: &[Effect]) -> Option<String> {
    let [return_effect, counter_effect] = effects else {
        return None;
    };

    fn collect_wrapper_tags<'a>(effect: &'a Effect, tags: &mut Vec<&'a TagKey>) {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            tags.push(&tagged.tag);
            collect_wrapper_tags(&tagged.effect, tags);
        } else if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
            tags.push(&tag_all.tag);
            collect_wrapper_tags(&tag_all.effect, tags);
        } else if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            collect_wrapper_tags(&with_id.effect, tags);
        }
    }

    let mut return_tags = Vec::new();
    collect_wrapper_tags(return_effect, &mut return_tags);
    if return_tags.is_empty() {
        return None;
    }

    let return_to_battlefield = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().and_then(crate::effect_text_shared::GraveyardReturn::from_move)?;
    if return_to_battlefield.as_aura.is_some() {
        return None;
    }

    let put_counters = unwrap_basic_tag_wrappers(counter_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    if put_counters.distributed || put_counters.target_count.is_some() {
        return None;
    }
    if !return_tags
        .iter()
        .any(|tag| choose_spec_references_exact_tag(&put_counters.target, tag))
    {
        return None;
    }

    let source_return = matches!(return_to_battlefield.target.unhinted(), ChooseSpec::Source);
    let counter_text = if source_return {
        describe_put_counter_phrase(&put_counters.amount, put_counters.counter_type)
    } else {
        match &put_counters.amount {
            Value::Fixed(1) => format!(
                "an additional {} counter",
                describe_counter_type(put_counters.counter_type)
            ),
            Value::Fixed(amount) => {
                let count_text = number_word(*amount).unwrap_or_else(|| amount.to_string());
                format!(
                    "{count_text} additional {} counters",
                    describe_counter_type(put_counters.counter_type)
                )
            }
            _ => return None,
        }
    };

    let mut text = if source_return {
        format!(
            "Return this card from your graveyard to the battlefield{}",
            if return_to_battlefield.tapped {
                " tapped"
            } else {
                ""
            }
        )
    } else {
        describe_effect(return_effect)
            .trim_end_matches('.')
            .to_string()
    };
    text.push_str(" with ");
    text.push_str(&counter_text);
    text.push_str(" on it");
    Some(text)
}

fn battlefield_entry_object_noun(filter: Option<&ObjectFilter>) -> String {
    filter
        .map(|filter| strip_leading_article(&filter.description()).to_string())
        .filter(|description| !description.is_empty())
        .unwrap_or_else(|| "permanent".to_string())
}

pub(super) fn battlefield_entry_counter_phrase(
    counter: &ironsmith_core::BattlefieldEntryCounterSpec,
    additional: bool,
) -> String {
    let counter_type = describe_counter_type(counter.counter_type);
    let modifier = if additional { "additional " } else { "" };
    match counter.amount.unhinted() {
        Value::Fixed(1) => {
            let article = if additional { "an" } else { "a" };
            format!("{article} {modifier}{counter_type} counter")
        }
        Value::Fixed(amount) if *amount > 1 => {
            let amount = number_word(*amount).unwrap_or_else(|| amount.to_string());
            format!("{amount} {modifier}{counter_type} counters")
        }
        // "return it to the battlefield with one fewer revival counter on
        // it" (Nine-Lives Familiar): the returned object's own count of the
        // same counter kind, less one.
        Value::Add(left, right)
            if !additional
                && matches!(right.unhinted(), Value::Fixed(-1))
                && matches!(
                    left.unhinted(),
                    Value::CountersOn(_, Some(kind)) if *kind == counter.counter_type
                ) =>
        {
            format!("one fewer {counter_type} counter")
        }
        amount => format!(
            "{} {modifier}{counter_type} counters",
            describe_value(amount)
        ),
    }
}

/// Whether a rendered zone move moves every matching object ("Return all
/// creature cards ...", "Put all ... onto the battlefield").
fn moves_all_objects(rendered: &str) -> bool {
    let head = rendered
        .split(" to the battlefield")
        .next()
        .unwrap_or(rendered)
        .split(" onto the battlefield")
        .next()
        .unwrap_or(rendered);
    ["Return all ", "Put all "]
        .iter()
        .any(|prefix| head.starts_with(prefix))
}

/// Whether conditional entry counters make the return distributive ("return
/// each of them to the battlefield under its owner's control. Each of them
/// enters with ...", Semester's End): two or more object-conditioned
/// "each of them enters" arms.
pub(super) fn entry_counters_return_each_of_them(
    counters: &[ironsmith_core::BattlefieldEntryCounterSpec],
) -> bool {
    let mut index = 0usize;
    while index < counters.len() {
        let counter = &counters[index];
        if counter.surface != ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters
            || counter.object_filter.is_none()
        {
            index += 1;
            continue;
        }
        let run = counters[index..]
            .iter()
            .take_while(|other| other.surface == counter.surface && other.object_filter.is_some())
            .count();
        if run >= 2 {
            return true;
        }
        index += run;
    }
    false
}

pub(super) fn append_battlefield_entry_counter_surface(
    base: String,
    counters: &[ironsmith_core::BattlefieldEntryCounterSpec],
) -> String {
    let mut rendered = base.trim_end_matches('.').to_string();
    let mut index = 0usize;
    while index < counters.len() {
        if matches!(counters[index].surface,
            ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters |
            ironsmith_core::BattlefieldEntryCounterSurface::ItEntersIfObject)
            && counters[index].object_filter.is_some()
        {
            let end = counters[index..]
                .iter()
                .position(|counter| {
                    counter.surface != counters[index].surface
                        || counter.object_filter.is_none()
                })
                .map(|offset| index + offset)
                .unwrap_or(counters.len());
            let conditional_counters = &counters[index..end];
            if conditional_counters.len() >= 2 {
                let plural = counters[index].surface == ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters;
                let each_return_surface = if !plural {
                    None
                } else if rendered.starts_with("Return ") {
                    rendered
                        .split_once(" to the battlefield")
                        .map(|(_, suffix)| ("Return", "to", suffix))
                } else if rendered.starts_with("Put ") {
                    rendered
                        .split_once(" onto the battlefield")
                        .map(|(_, suffix)| ("Put", "onto", suffix))
                } else {
                    None
                };
                if let Some((verb, destination, suffix)) = each_return_surface {
                    rendered = format!("{verb} each of them {destination} the battlefield{suffix}");
                }
                rendered.push_str(if plural { ". Each of them enters with " } else { ". It enters with " });
                let shared_x = conditional_counters.iter().all(|counter| counter.amount == conditional_counters[0].amount)
                    && conditional_counters[0].amount.has_surface_hint(ValueSurfaceHint::WhereXIs);
                for (arm_index, counter) in conditional_counters.iter().enumerate() {
                    if arm_index > 0 {
                        if arm_index + 1 == conditional_counters.len() {
                            rendered.push_str(" and ");
                        } else {
                            rendered.push_str(", ");
                        }
                    }
                    let additional = counter
                        .amount
                        .has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter);
                    if shared_x {
                        let modifier = if additional { "additional " } else { "" };
                        rendered.push_str(&format!("X {modifier}{} counters", describe_counter_type(counter.counter_type)));
                    } else {
                        rendered.push_str(&battlefield_entry_counter_phrase(counter, additional));
                    }
                    rendered.push_str(" on it if it's ");
                    let noun = battlefield_entry_object_noun(counter.object_filter.as_ref());
                    rendered.push_str(&with_indefinite_article(&noun));
                }
                if shared_x {
                    let amount = &conditional_counters[0].amount;
                    let basis = describe_where_x_basis(amount).unwrap_or_else(|| describe_value(amount));
                    rendered.push_str(&format!(", where X is {basis}"));
                }
                index = end;
                continue;
            }
        }

        let counter = &counters[index];
        let noun = battlefield_entry_object_noun(counter.object_filter.as_ref());
        let additional = counter
            .amount
            .has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter);
        let counter_phrase = battlefield_entry_counter_phrase(counter, additional);
        let clause = match counter.surface {
            ironsmith_core::BattlefieldEntryCounterSurface::Inline => {
                if counter
                    .amount
                    .has_surface_hint(ValueSurfaceHint::EqualToAfterTarget)
                {
                    let basis = if counter
                        .amount
                        .has_surface_hint(ValueSurfaceHint::PriorEffectResult)
                        && matches!(counter.amount.unhinted(), Value::EffectValue(_))
                    {
                        "that result".to_string()
                    } else {
                        describe_value(&counter.amount)
                    };
                    let modifier = if additional { "additional " } else { "" };
                    rendered.push_str(&format!(
                        " with a number of {modifier}{} counters on it equal to {basis}",
                        describe_counter_type(counter.counter_type)
                    ));
                    index += 1;
                    continue;
                }
                rendered.push_str(" with ");
                rendered.push_str(&counter_phrase);
                // "Return all creature cards ... with a finality counter on
                // them": the pronoun follows a plural "all" mover.
                rendered.push_str(if moves_all_objects(&rendered) { " on them" } else { " on it" });
                index += 1;
                continue;
            }
            ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters => {
                let condition = if counter.object_filter.is_some() {
                    format!(" if it's {}", with_indefinite_article(&noun))
                } else {
                    String::new()
                };
                format!("Each of them enters with {counter_phrase} on it{condition}")
            }
            ironsmith_core::BattlefieldEntryCounterSurface::IfObjectEntersThisWay => {
                let counter_phrase = battlefield_entry_counter_phrase(counter, true);
                format!(
                    "If {}, it enters with {counter_phrase} on it",
                    with_indefinite_article(&format!("{noun} enters this way"))
                )
            }
            ironsmith_core::BattlefieldEntryCounterSurface::IfItEntersAsObject => {
                let counter_phrase = battlefield_entry_counter_phrase(counter, true);
                format!(
                    "If it enters as {}, it enters with {counter_phrase} on it",
                    with_indefinite_article(&noun)
                )
            }
            ironsmith_core::BattlefieldEntryCounterSurface::ItEntersIfObject => {
                let counter_phrase = battlefield_entry_counter_phrase(counter, true);
                format!(
                    "It enters with {counter_phrase} on it if it's {}",
                    with_indefinite_article(&noun)
                )
            }
            ironsmith_core::BattlefieldEntryCounterSurface::ThatObjectEntersIfCondition => {
                let counter_phrase = battlefield_entry_counter_phrase(counter, true);
                let condition = counter
                    .condition
                    .as_ref()
                    .map(describe_condition)
                    .unwrap_or_else(|| "the condition is met".to_string());
                format!("If {condition}, that {noun} enters with {counter_phrase} on it")
            }
        };
        rendered.push_str(". ");
        rendered.push_str(&clause);
        index += 1;
    }
    rendered
}

pub(super) fn tagged_return_all_from_graveyard(
    effect: &Effect,
) -> Option<(
    Option<&crate::TagKey>,
    &crate::effects::ReturnAllToBattlefieldEffect,
)> {
    if let Some(return_all) = effect.downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()
    {
        return Some((None, return_all));
    }
    let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let return_all = tagged
        .effect
        .downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()?;
    Some((Some(&tagged.tag), return_all))
}

pub(super) fn tagged_put_counters_effect(
    effect: &Effect,
) -> Option<&crate::effects::PutCountersEffect> {
    if let Some(put_counters) = effect.downcast_ref::<crate::effects::PutCountersEffect>() {
        return Some(put_counters);
    }
    effect
        .downcast_ref::<crate::effects::TaggedEffect>()?
        .effect
        .downcast_ref::<crate::effects::PutCountersEffect>()
}

pub(super) fn describe_no_more_counters_move_then_each_player_return(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    let Condition::SourceHasNoCounter(counter_type) = conditional.condition else {
        return None;
    };
    if !conditional.if_false.is_empty() || conditional.if_true.len() != 2 {
        return None;
    }
    let move_to_zone = conditional.if_true[0].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_zone.zone != Zone::Graveyard
        || !matches!(
            move_to_zone.target.base(),
            ChooseSpec::Tagged(_) | ChooseSpec::Source
        )
    {
        return None;
    }
    let for_players = conditional.if_true[1].downcast_ref::<crate::effects::ForPlayersEffect>()?;
    let return_text = describe_each_player_return_all_from_their_graveyard(for_players)?;

    Some(format!(
        "If there are no more {} counters on it, put it into your graveyard and {}",
        counter_type.description(),
        lowercase_first(&return_text)
    ))
}

pub(super) fn half_rounded_up_subject(value: &Value) -> Option<String> {
    let Value::HalfRoundedDown(inner) = value else {
        return None;
    };
    let Value::Add(left, right) = inner.as_ref() else {
        return None;
    };
    let count_filter = match (left.as_ref(), right.as_ref()) {
        (Value::Count(filter), Value::Fixed(1)) | (Value::Fixed(1), Value::Count(filter)) => {
            Some(filter)
        }
        _ => None,
    }?;
    Some(describe_count_filter_value_subject(count_filter))
}

pub(crate) fn describe_choose_zone_origin(
    choose: &crate::effects::ChooseObjectsEffect,
    zone_text: &str,
) -> String {
    match choose.filter.owner.as_ref() {
        Some(PlayerFilter::IteratedPlayer) => format!("from their {zone_text}"),
        Some(owner) => format!(
            "from {} {zone_text}",
            describe_possessive_player_filter(owner)
        ),
        None => format!("from a {zone_text}"),
    }
}

pub(super) fn describe_choose_zone_location(
    choose: &crate::effects::ChooseObjectsEffect,
    zone_text: &str,
) -> String {
    match choose.filter.owner.as_ref() {
        Some(PlayerFilter::IteratedPlayer) => format!("in their {zone_text}"),
        Some(owner) => format!(
            "in {} {zone_text}",
            describe_possessive_player_filter(owner)
        ),
        None => format!("in a {zone_text}"),
    }
}

pub(crate) fn describe_choose_then_move_to_battlefield(
    choose: &crate::effects::ChooseObjectsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if !move_to_zone.enters_with_counters.is_empty() {
        let mut bare_move = move_to_zone.clone();
        let mut counters = std::mem::take(&mut bare_move.enters_with_counters);
        let base = describe_choose_then_move_to_battlefield(choose, &bare_move)?;
        // A tagged movement loses the selector's cardinality. Recover it from
        // the actual choice before describing a conditional entry modifier.
        if choose.count.max == Some(1) {
            for counter in &mut counters {
                if counter.surface == ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters
                    && counter.object_filter.is_some()
                {
                    counter.surface = ironsmith_core::BattlefieldEntryCounterSurface::ItEntersIfObject;
                }
            }
        }
        return Some(append_battlefield_entry_counter_surface(base, &counters));
    }
    if choose.is_search || !move_to_battlefield_uses_chosen_tag(move_to_zone, choose.tag.as_str()) {
        return None;
    }

    let zones = choose_search_zones(choose)?;
    let primary_zone = *zones.first()?;
    let origin =
        if zones.len() == 2 && zones.contains(&Zone::Hand) && zones.contains(&Zone::Graveyard) {
            let owner = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
            format!(
                "from {} hand or graveyard",
                describe_possessive_player_filter(owner)
            )
        } else if zones.len() > 1 {
            let parts = zones.iter().map(|zone| match zone {
                Zone::Hand => describe_choose_zone_origin(choose, "hand"),
                Zone::Graveyard => describe_choose_zone_origin(choose, "graveyard"),
                Zone::Library => describe_choose_zone_origin(choose, "library"),
                Zone::Command => "from the command zone".to_string(),
                Zone::Exile => "from exile".to_string(),
                Zone::Battlefield => "from the battlefield".to_string(),
                Zone::Stack => "from the stack".to_string(),
                Zone::Ante => "from ante".to_string(),
                Zone::OutsideGame => "from outside the game".to_string(),
            }).collect::<Vec<_>>();
            join_with_or(&parts)
        } else {
            match primary_zone {
                Zone::Hand => describe_choose_zone_origin(choose, "hand"),
                Zone::Graveyard => describe_choose_zone_origin(choose, "graveyard"),
                Zone::Library => {
                    if choose.top_only {
                        match choose.filter.owner.as_ref() {
                            Some(PlayerFilter::IteratedPlayer) => {
                                "from the top of their library".to_string()
                            }
                            Some(owner) => format!(
                                "from the top of {} library",
                                describe_possessive_player_filter(owner)
                            ),
                            None => "from the top of a library".to_string(),
                        }
                    } else {
                        describe_choose_zone_origin(choose, "library")
                    }
                }
                _ => return None,
            }
        };

    let chooser = describe_player_filter(&choose.chooser);
    let mut chosen = describe_choose_selection(choose);
    // "the top two cards of that player's library" (Cybership), "the top
    // creature card of defending player's graveyard" (Bone Dancer): the edge
    // selection already names the ordered zone's top.
    let origin = if choose.top_only
        && chosen.starts_with("the top ")
        && zones.len() == 1
        && matches!(primary_zone, Zone::Library | Zone::Graveyard)
    {
        let zone_text = if primary_zone == Zone::Library { "library" } else { "graveyard" };
        match choose.filter.owner.as_ref() {
            Some(PlayerFilter::IteratedPlayer) => format!("of their {zone_text}"),
            Some(owner) => format!("of {} {zone_text}", describe_possessive_player_filter(owner)),
            None => format!("of a {zone_text}"),
        }
    } else {
        origin
    };
    let where_x_clause = if let Some((head, tail)) = chosen.split_once(", where X is ") {
        let tail = tail.to_string();
        chosen = head.to_string();
        format!(", where X is {tail}")
    } else {
        String::new()
    };
    let tapped = if move_to_zone.enters_tapped {
        " tapped"
    } else {
        ""
    };
    let attacking = if move_to_zone.enters_attacking {
        " and attacking"
    } else {
        ""
    };
    let face_down = if move_to_zone.enters_face_down {
        " face down"
    } else {
        ""
    };
    // "Return it to the battlefield tapped and transformed".
    let transformed = if move_to_zone.enters_transformed && move_to_zone.enters_tapped {
        " and transformed"
    } else if move_to_zone.enters_transformed {
        " transformed"
    } else {
        ""
    };
    let control_suffix = match move_to_zone.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => String::new(),
        crate::effects::BattlefieldController::Owner => " under its owner's control".to_string(),
        crate::effects::BattlefieldController::You => {
            if chooser == "you" && !move_to_zone.controller_surface_explicit {
                String::new()
            } else {
                " under your control".to_string()
            }
        }
    };
    // "... onto the battlefield blocking that creature" (Aetherplasm,
    // CR 509.4): the attacker the entering creature blocks.
    let control_suffix = match move_to_zone.enters_blocking.as_ref() {
        Some(attacker) => format!("{control_suffix} blocking {}", describe_choose_spec(attacker)),
        None => control_suffix,
    };

    if let Some(actor) = move_to_zone.actor_surface.as_ref()
        && !player_filters_refer_to_same_player(actor, &choose.chooser)
    {
        // A choice and its linked move are not necessarily performed by the
        // same player ("that player chooses ..., then you put it ...").
        // Keep the two typed roles explicit instead of folding the chooser
        // into an "of their choice" modifier on the move.
        if !choose.count.is_single() {
            return None;
        }
        let location = if zones.len() == 1 {
            match primary_zone {
                Zone::Hand => describe_choose_zone_location(choose, "hand"),
                Zone::Graveyard => describe_choose_zone_location(choose, "graveyard"),
                _ => origin.clone(),
            }
        } else {
            origin.clone()
        };
        let choose_clause = if chooser == "you" {
            format!("Choose {chosen} {location}")
        } else {
            let choose_verb = player_verb(&chooser, "choose", "chooses");
            format!(
                "{} {choose_verb} {chosen} {location}",
                capitalize_first(&chooser)
            )
        };
        let move_clause = describe_effect(&Effect::new(move_to_zone.clone()));
        return Some(format!(
            "{choose_clause}, then {}",
            lowercase_first(&move_clause)
        ));
    }

    if chooser != "you"
        && move_to_zone.battlefield_controller == crate::effects::BattlefieldController::You
    {
        let origin = if choose
            .filter
            .owner
            .as_ref()
            .is_some_and(|owner| player_filters_refer_to_same_player(owner, &choose.chooser))
        {
            match primary_zone {
                Zone::Hand => "from their hand".to_string(),
                Zone::Graveyard => "from their graveyard".to_string(),
                Zone::Library if choose.top_only => "from the top of their library".to_string(),
                Zone::Library => "from their library".to_string(),
                _ => origin,
            }
        } else {
            origin
        };
        let put_verb = player_verb(&chooser, "put", "puts");
        return Some(format!(
            "{} {put_verb} {chosen} of their choice {origin} onto the battlefield{tapped}{attacking}{face_down}{transformed}{control_suffix}{where_x_clause}",
            capitalize_first(&chooser)
        ));
    }

    if move_to_zone.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Return {
        let actor = if chooser == "you" {
            "Return".to_string()
        } else {
            format!(
                "{} {}",
                capitalize_first(&chooser),
                player_verb(&chooser, "return", "returns")
            )
        };
        return Some(format!(
            "{actor} {chosen} {origin} to the battlefield{tapped}{attacking}{face_down}{transformed}{control_suffix}{where_x_clause}"
        ));
    }
    let put_verb = player_verb(&chooser, "put", "puts");
    // "put a creature card from it onto the battlefield under your control
    // tapped and attacking that player or a planeswalker they control"
    // (Zara, Renegade Recruiter): the attack target follows the entry state.
    if move_to_zone.enters_attacking
        && matches!(
            move_to_zone.attack_target_mode,
            Some(crate::effects::MoveToZoneAttackTargetMode::PlayerOrPlaneswalkerControlledBy(
                PlayerFilter::Defending,
            ))
        )
    {
        return Some(format!(
            "{chooser} {put_verb} {chosen} {origin} onto the battlefield{control_suffix}{tapped}{attacking} that player or a planeswalker they control{face_down}{transformed}{where_x_clause}"
        ));
    }
    Some(format!(
        "{chooser} {put_verb} {chosen} {origin} onto the battlefield{tapped}{attacking}{face_down}{transformed}{control_suffix}{where_x_clause}"
    ))
}

pub(crate) fn describe_choose_then_move_to_hand(
    choose: &crate::effects::ChooseObjectsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if choose.is_search
        || !is_source_exiled_cards_filter(&choose.filter)
        || !move_to_hand_uses_chosen_tag(move_to_zone, choose.tag.as_str())
    {
        return None;
    }

    let chooser = describe_player_filter(&choose.chooser);
    let choose_verb = player_verb(&chooser, "choose", "chooses");
    let put_verb = player_verb(&chooser, "put", "puts");
    let chosen = describe_choose_selection(choose);
    let moved_ref = if choose.count.is_single() {
        "that card"
    } else {
        "those cards"
    };

    Some(format!(
        "{chooser} {choose_verb} {chosen} and {put_verb} {moved_ref} into its owner's hand"
    ))
}

pub(crate) fn describe_choose_then_move_to_graveyard(
    choose: &crate::effects::ChooseObjectsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if move_to_zone.zone != Zone::Graveyard
        || !matches!(
            move_to_zone.target.base(),
            ChooseSpec::Tagged(tag) if tag == &choose.tag
        )
    {
        return None;
    }

    // "Put the bottom card of your library into your graveyard" (Grenzo,
    // Dungeon Warden): the edge-card choice is fixed, not a free choice.
    if (choose.top_only || choose.bottom_only)
        && choose.count.is_single()
        && choose.chooser == PlayerFilter::You
        && choose_primary_zone(choose) == Some(Zone::Library)
    {
        let owner = choose.filter.owner.clone().unwrap_or(PlayerFilter::You);
        let possessive = describe_possessive_player_filter(&owner);
        let edge = if choose.top_only { "top" } else { "bottom" };
        return Some(format!(
            "You put the {edge} card of {possessive} library into {possessive} graveyard"
        ));
    }

    let chooser = describe_player_filter(&choose.chooser);
    let chosen = describe_choose_selection(choose);
    let move_text = describe_effect(&Effect::new(move_to_zone.clone()));
    if chooser == "you" {
        let action = move_text
            .strip_prefix("You ")
            .or_else(|| move_text.strip_prefix("you "))
            .unwrap_or(&move_text);
        return Some(format!(
            "You choose {chosen} and {}",
            lowercase_first(action)
        ));
    }

    None
}

pub(crate) fn describe_choose_then_move_to_library(
    choose: &crate::effects::ChooseObjectsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if !move_to_library_uses_chosen_tag(move_to_zone, choose.tag.as_str()) {
        return None;
    }

    let primary_zone = choose_primary_zone(choose)?;
    let origin = match primary_zone {
        Zone::Hand => describe_choose_zone_origin(choose, "hand"),
        Zone::Graveyard => describe_choose_zone_origin(choose, "graveyard"),
        Zone::Library => {
            if choose.top_only {
                match choose.filter.owner.as_ref() {
                    Some(PlayerFilter::IteratedPlayer) => {
                        "from the top of their library".to_string()
                    }
                    Some(owner) => format!(
                        "from the top of {} library",
                        describe_possessive_player_filter(owner)
                    ),
                    None => "from the top of a library".to_string(),
                }
            } else {
                describe_choose_zone_origin(choose, "library")
            }
        }
        _ => return None,
    };

    let chooser = describe_player_filter(&choose.chooser);
    let choose_verb = player_verb(&chooser, "choose", "chooses");
    let put_verb = player_verb(&chooser, "put", "puts");
    let chosen = describe_choose_selection(choose);
    let moved_ref = if choose.count.is_single() {
        "it"
    } else {
        "them"
    };

    let destination = match choose.filter.owner.as_ref() {
        Some(PlayerFilter::IteratedPlayer) => "their library".to_string(),
        Some(owner) => format!("{} library", describe_possessive_player_filter(owner)),
        None => owner_library_phrase_for_spec(&move_to_zone.target).to_string(),
    };
    let placement = if move_to_zone.to_top {
        "on top of"
    } else {
        "on the bottom of"
    };
    let order_suffix = if choose.count.is_single() {
        ""
    } else {
        " in any order"
    };
    let connector = if choose_primary_zone(choose) == Some(Zone::Hand)
        && choose.filter.owner.as_ref() == Some(&PlayerFilter::IteratedPlayer)
    {
        " and "
    } else {
        ", then "
    };

    if choose.top_only && primary_zone == Zone::Graveyard {
        let origin = origin
            .strip_prefix("from ")
            .map_or(origin.clone(), |rest| format!("of {rest}"));
        return Some(format!(
            "{chooser} {put_verb} {chosen} {origin} {placement} {destination}{order_suffix}"
        ));
    }

    Some(format!(
        "{chooser} {choose_verb} {chosen} {origin}{connector}{put_verb} {moved_ref} {placement} {destination}{order_suffix}"
    ))
}

pub(crate) fn describe_target_player_choose_half_then_return_to_hand(
    choose: &crate::effects::ChooseObjectsEffect,
    return_to_hand: &crate::effects::ReturnToHandEffect,
) -> Option<String> {
    if choose_primary_zone(choose) != Some(Zone::Battlefield)
        || choose.is_search
        || !choose.count.dynamic_x
        || !return_to_hand_uses_chosen_tag(return_to_hand, choose.tag.as_str())
    {
        return None;
    }

    // Reference resolution intentionally turns a declared target into an
    // alias for subsequent effects. This bundle is itself responsible for
    // rendering that declaration, so recover the underlying targeted player
    // surface from either representation.
    let chooser = match &choose.chooser {
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner) => {
            format!(
                "target {}",
                strip_indefinite_article(&describe_player_filter(inner))
            )
        }
        _ => return None,
    };

    let subject = half_rounded_up_subject(choose.count_value.as_ref()?)?;
    Some(format!(
        "Choose {chooser}. Return half the {subject} to their owner's hand, rounded up"
    ))
}

pub(crate) fn describe_look_at_top_then_choose_exile(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
) -> Option<String> {
    if !exile_uses_chosen_tag(&exile.spec, choose.tag.as_str()) {
        return None;
    }
    describe_look_at_top_then_choose_exile_text(look_at_top, choose, exile.face_down)
}

pub(crate) fn describe_look_at_top_then_choose_move_to_exile(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if !move_to_exile_uses_chosen_tag(move_to_zone, choose.tag.as_str()) {
        return None;
    }
    describe_look_at_top_then_choose_exile_text(look_at_top, choose, false)
}

pub(crate) fn describe_look_at_top_then_move_to_exile(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if move_to_zone.zone != Zone::Exile {
        return None;
    }
    if !matches!(move_to_zone.target.base(), ChooseSpec::Tagged(tag) if tag == &look_at_top.tag) {
        return None;
    }

    Some(describe_exile_top_of_library(
        &look_at_top.player,
        &look_at_top.count,
        false,
    ))
}

pub(super) fn looked_card_choice_filter_is_plain_remainder(
    choose: &crate::effects::ChooseObjectsEffect,
    looked_tag: &str,
    excluded_tags: &[&str],
) -> bool {
    if choose_primary_zone(choose) != Some(Zone::Library)
        || choose.is_search
        || !choose.count.is_single()
    {
        return false;
    }

    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == looked_tag
            && matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
    });
    if !references_looked {
        return false;
    }

    let excludes_expected = excluded_tags.iter().all(|expected| {
        choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == *expected
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                )
        })
    });
    if !excludes_expected {
        return false;
    }

    let mut bare = choose.filter.clone();
    bare.zone = None;
    bare.tagged_constraints.retain(|constraint| {
        !(constraint.tag.as_str() == looked_tag
            && matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsTaggedObject
            ))
            && !(excluded_tags.contains(&constraint.tag.as_str())
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                ))
    });
    bare == ObjectFilter::default()
}

pub(super) fn tagged_move_to_zone(
    move_to_zone: &crate::effects::MoveToZoneEffect,
    tag: &TagKey,
    zone: Zone,
    to_top: bool,
) -> bool {
    move_to_zone.zone == zone
        && move_to_zone.to_top == to_top
        && matches!(move_to_zone.target.base(), ChooseSpec::Tagged(move_tag) if move_tag == tag)
}

pub(super) fn describe_reveal_top_then_temporarily_play_revealed_top_card(
    reveal_top: &crate::effects::RevealTopEffect,
    reveal_permission: &crate::effects::ApplyContinuousEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
    grant_free_cast: &crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect,
) -> Option<String> {
    let tag = reveal_top.tag.as_ref()?;
    if reveal_top.player != PlayerFilter::You
        || !matches!(
            reveal_permission.target,
            crate::continuous::EffectTarget::Source
        )
        || reveal_permission.until != Until::EndOfTurn
        || !apply_continuous_adds_static_ability(
            reveal_permission,
            crate::static_abilities::StaticAbilityId::AllPlayersLookAtYourTopLibraryCard,
        )
        || grant_play.tag != *tag
        || grant_free_cast.tag != *tag
        || grant_play.player != grant_free_cast.player
        || grant_play.player != PlayerFilter::You
        || grant_play.duration != crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
        || !grant_play.allow_land
        || !grant_play.while_on_top_of_library
        || !grant_free_cast.while_on_top_of_library
        || !matches!(
            reveal_permission.condition,
            Some(crate::ConditionExpr::TaggedObjectIsTopOfLibrary { .. })
                | Some(crate::ConditionExpr::StableObjectIsTopOfLibrary { .. })
        )
    {
        return None;
    }

    Some(
        concat!(
            "Reveal the top card of your library. Until end of turn, ",
            "for as long as that card remains on top of your library, ",
            "play with the top card of your library revealed and you may play ",
            "that card without paying its mana cost"
        )
        .to_string(),
    )
}

pub(in crate::compiled_text) fn describe_shuffle_then_reveal_top_then_temporarily_play_revealed_top_card(
    shuffle: &crate::effects::ShuffleLibraryEffect,
    reveal_top: &crate::effects::RevealTopEffect,
    reveal_permission: &crate::effects::ApplyContinuousEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
    grant_free_cast: &crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect,
) -> Option<String> {
    if shuffle.player != PlayerFilter::You {
        return None;
    }

    describe_reveal_top_then_temporarily_play_revealed_top_card(
        reveal_top,
        reveal_permission,
        grant_play,
        grant_free_cast,
    )?;

    Some(
        concat!(
            "Shuffle your library, then reveal the top card. Until end of turn, ",
            "for as long as that card remains on top of your library, ",
            "play with the top card of your library revealed and you may play ",
            "that card without paying its mana cost"
        )
        .to_string(),
    )
}

pub(crate) fn describe_exile_top_then_play_without_paying_mana(
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
    grant_free_cast: &crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect,
) -> Option<String> {
    let Some(first_tag) = exile_top.moved_tags.first() else {
        return None;
    };
    if grant_play.player != grant_free_cast.player
        || grant_play.tag != grant_free_cast.tag
        || grant_play.tag != *first_tag
        || grant_play.duration != crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
        || !grant_play.allow_land
        || !matches!(
            exile_top.player,
            PlayerFilter::DamagedPlayer | PlayerFilter::You
        )
        || !matches!(grant_play.player, PlayerFilter::You)
    {
        return None;
    }

    let (count_text, noun, singular_count) = describe_look_count_and_noun(&exile_top.count);
    let cards_text = if singular_count {
        "that card"
    } else {
        "those cards"
    };
    let mana_cost_text = if singular_count {
        "its mana cost"
    } else {
        "their mana costs"
    };
    let exile_clause = if exile_top.player == PlayerFilter::DamagedPlayer {
        // Preserve the established combat-damage antecedent surface while the
        // same structural helper also accepts a controller-owned exile.
        format!("That player exiles the top {count_text} {noun} of their library")
    } else {
        describe_exile_top_clause(exile_top, false)?.0
    };
    if let Some(permission) = describe_temporary_tagged_permission_surface(grant_play, true) {
        return Some(format!("{exile_clause}. {}", capitalize_first(&permission)));
    }
    Some(format!(
        "{exile_clause}. Until end of turn, you may play {cards_text} without paying {mana_cost_text}"
    ))
}

pub(super) fn describe_exile_top_clause(
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    suppress_count_where_clause: bool,
) -> Option<(String, bool)> {
    // "that player exiles that card face up" (Uba Mask): the would-be-drawn
    // card of a draw replacement, named as Oracle names it.
    if exile_top.surface == Some(ironsmith_core::ExileTopLibrarySurface::DrawnCardFaceUp)
        && matches!(exile_top.count.unhinted(), Value::Fixed(1))
        && !exile_top.face_down
    {
        let actor = capitalize_first(&describe_player_filter(&exile_top.player));
        let verb = if exile_top.player == PlayerFilter::You { "exile" } else { "exiles" };
        return Some((format!("{actor} {verb} that card face up"), true));
    }
    let owner = if exile_top.player == PlayerFilter::DamagedPlayer {
        // This action immediately follows the combat-damage trigger that
        // introduced the player, so Oracle keeps the demonstrative antecedent
        // rather than switching to a free pronoun.
        "that player's".to_string()
    } else {
        describe_possessive_player_filter(&exile_top.player)
    };
    let dynamic_count_basis = match exile_top.count.unhinted() {
        Value::ManaValueOf(spec) if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering" || tag.as_str().starts_with("sacrificed")) => {
            Some("its mana value")
        }
        Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering") => {
            Some("its power")
        }
        _ => None,
    };
    let for_each_count = describe_for_each_multiplier_and_basis(&exile_top.count);
    let singular_count = for_each_count
        .as_ref()
        .is_some_and(|(multiplier, _)| *multiplier == 1)
        || matches!(exile_top.count, Value::Fixed(1));
    let face_down = if exile_top.face_down {
        " face down"
    } else {
        ""
    };
    // "exile the top X cards of their library, where X is the amount of
    // damage dealt": the damage event's amount authored as an X basis.
    let damage_amount_where_x = value_has_surface_hint(&exile_top.count, ValueSurfaceHint::WhereXIs)
        && matches!(
            exile_top.count.unhinted(),
            Value::EventValue(EventValueSpec::Amount)
        )
        && exile_top.player == PlayerFilter::DamagedPlayer;
    let exile_clause = if damage_amount_where_x {
        if suppress_count_where_clause {
            format!("Exile the top X cards of their library{face_down}")
        } else {
            format!(
                "Exile the top X cards of their library{face_down}, where X is the amount of damage dealt"
            )
        }
    } else if let Some((multiplier, basis)) = for_each_count {
        let cards = if multiplier == 1 {
            "a card".to_string()
        } else {
            let count = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
            format!("{count} cards")
        };
        format!("Exile {cards} from the top of {owner} library{face_down} for each {basis}")
    } else if let Some(backref) = describe_effect_count_backref(&exile_top.count) {
        format!("Exile {backref} cards from the top of {owner} library{face_down}")
    } else if let Some(basis) = dynamic_count_basis {
        format!("Exile cards equal to {basis} from the top of {owner} library{face_down}")
    } else if let Value::Fixed(n) = &exile_top.count {
        if *n < 0 {
            return None;
        }
        let count_u32 = *n as u32;
        let (count_text, noun) = if *n == 1 {
            (String::new(), "card")
        } else {
            let word = small_number_word(count_u32).unwrap_or_else(|| n.to_string());
            (format!("{word} "), "cards")
        };
        if super::library_named_by_prior_clause() {
            format!("Exile the top {count_text}{noun}{face_down}")
        } else {
            format!("Exile the top {count_text}{noun} of {owner} library{face_down}")
        }
    } else if let Value::Add(left, right) = exile_top.count.unhinted()
        && matches!(left.unhinted(), Value::CardsInLibrary(player) if *player == exile_top.player)
        && let Value::Fixed(offset) = right.unhinted()
        && *offset < 0
    {
        // "Exile all but the bottom card of target player's library" (Nicol
        // Bolas, the Arisen): the library size minus a fixed bottom remainder.
        let kept = -*offset;
        let kept_text = if kept == 1 {
            "card".to_string()
        } else {
            let word = small_number_word(kept as u32).unwrap_or_else(|| kept.to_string());
            format!("{word} cards")
        };
        format!("Exile all but the bottom {kept_text} of {owner} library{face_down}")
    } else if let Some(rounding) = half_library_rounding(&exile_top.count, &exile_top.player) {
        format!("Exile the top half of {owner} library{face_down}, rounded {rounding}")
    } else {
        let value_text = describe_value(&exile_top.count);
        if value_has_surface_hint(&exile_top.count, ValueSurfaceHint::ANumberOf)
            && value_text != "X"
        {
            // "exile a number of cards from the top of your library equal to
            // the number of differently named tokens you control" (Neriv).
            format!(
                "Exile a number of cards from the top of {owner} library{face_down} equal to {}",
                describe_value(exile_top.count.unhinted())
            )
        } else if value_text == "X"
            || (suppress_count_where_clause
                && value_has_surface_hint(&exile_top.count, ValueSurfaceHint::WhereXIs))
        {
            format!("Exile the top X cards of {owner} library{face_down}")
        } else {
            format!("Exile the top X cards of {owner} library{face_down}, where X is {value_text}")
        }
    };
    // The library owner as actor names a third party ("target player
    // exiles the top card of their library"); your own action stays an
    // imperative ("Exile the top card of your library").
    let exile_clause =
        if exile_top.surface == Some(ironsmith_core::ExileTopLibrarySurface::LibraryOwnerAsActor)
            && exile_top.player != PlayerFilter::You
        {
            let actor = capitalize_first(&describe_player_filter(&exile_top.player));
            let owner_library = format!("{owner} library");
            let pronoun_library = if exile_top.player == PlayerFilter::You {
                "your library"
            } else {
                "their library"
            };
            let action = exile_clause.strip_prefix("Exile ")?;
            let verb = if exile_top.player == PlayerFilter::You {
                "exile"
            } else {
                "exiles"
            };
            format!(
                "{actor} {verb} {}",
                action.replace(&owner_library, pronoun_library)
            )
        } else {
            exile_clause
        };
    Some((exile_clause, singular_count))
}

#[cfg(test)]
mod exile_top_for_each_surface_tests {
    use super::*;

    #[test]
    fn fixed_top_card_preserves_face_down_surface() {
        let exile =
            crate::effects::ExileTopOfLibraryEffect::new(Value::Fixed(1), PlayerFilter::You)
                .face_down();

        assert_eq!(
            describe_exile_top_clause(&exile, false),
            Some((
                "Exile the top card of your library face down".to_string(),
                true,
            ))
        );
    }

    #[test]
    fn typed_player_count_renders_one_top_card_per_opponent_with_face_state() {
        let count = Value::CountPlayers(PlayerFilter::Opponent)
            .with_surface_hint(ValueSurfaceHint::ForEach);
        let face_down =
            crate::effects::ExileTopOfLibraryEffect::new(count.clone(), PlayerFilter::You)
                .face_down();
        let face_up = crate::effects::ExileTopOfLibraryEffect::new(count, PlayerFilter::You);

        assert_eq!(
            describe_exile_top_clause(&face_down, false),
            Some((
                "Exile a card from the top of your library face down for each opponent you have"
                    .to_string(),
                true,
            ))
        );
        assert_eq!(
            describe_exile_top_clause(&face_up, false),
            Some((
                "Exile a card from the top of your library for each opponent you have".to_string(),
                true,
            ))
        );
    }

    #[test]
    fn unhinted_player_count_keeps_numeric_x_surface() {
        let exile = crate::effects::ExileTopOfLibraryEffect::new(
            Value::CountPlayers(PlayerFilter::Opponent),
            PlayerFilter::You,
        );
        let rendered = describe_exile_top_clause(&exile, false)
            .expect("dynamic exile-top should render")
            .0;

        assert_eq!(
            rendered,
            "Exile the top X cards of your library, where X is the number of opponents"
        );
    }

    #[test]
    fn prior_object_power_and_owner_render_the_shared_possessive_reference() {
        let count = Value::PowerOf(Box::new(ChooseSpec::Tagged(TagKey::from("triggering"))))
            .with_surface_hint(ValueSurfaceHint::EqualTo);
        let exile = crate::effects::ExileTopOfLibraryEffect::new(
            count,
            PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(TagKey::from("triggering"))),
        );
        assert_eq!(
            describe_exile_top_clause(&exile, false),
            Some((
                "Exile cards equal to its power from the top of its owner's library".to_string(),
                false,
            ))
        );

        let source_power = crate::effects::ExileTopOfLibraryEffect::new(
            Value::SourcePower.with_surface_hint(ValueSurfaceHint::EqualTo),
            PlayerFilter::You,
        );
        assert_ne!(
            describe_exile_top_clause(&source_power, false),
            describe_exile_top_clause(&exile, false),
            "a source-power count must not inherit the triggering-object possessive surface"
        );
    }
}

pub(super) fn filter_is_exactly_tagged_in_zone(
    filter: &ObjectFilter,
    tag: &crate::TagKey,
    zone: Zone,
) -> bool {
    let mut expected = ObjectFilter::default().in_zone(zone);
    expected
        .tagged_constraints
        .push(crate::filter::TaggedObjectConstraint {
            tag: tag.clone(),
            relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        });
    filter == &expected
}

pub(in crate::compiled_text) fn describe_exile_top_choose_one_then_play(
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    let [exiled_tag] = exile_top.moved_tags.as_slice() else {
        return None;
    };
    if !exile_top.accumulated_tags.is_empty()
        || choose.chooser != PlayerFilter::You
        || choose_primary_zone(choose) != Some(Zone::Exile)
        || !choose.additional_zones.is_empty()
        || choose_exact_count(choose) != Some(1)
        || choose.is_search
        || choose.reveal
        || choose.top_only
        || choose.bottom_only
        || choose.replace_tagged_objects
        || !filter_is_exactly_tagged_in_zone(&choose.filter, exiled_tag, Zone::Exile)
        || grant_play.tag != choose.tag
        || grant_play.player != PlayerFilter::You
        || !matches!(
            grant_play.duration,
            crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
                | crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd
        )
        || grant_play.allow_any_color_for_cast
        || grant_play.while_on_top_of_library
        || grant_play.filter.is_some()
        || grant_play.cast_pool_is_plural
    {
        return None;
    }

    let (exile_clause, singular_count) = describe_exile_top_clause(exile_top, false)?;
    if singular_count {
        return None;
    }
    let verb = if grant_play.allow_land {
        "play"
    } else {
        "cast"
    };
    if grant_play.duration == crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd {
        return Some(format!(
            "{exile_clause}. Choose one of them. Until the end of your next turn, you may {verb} that card"
        ));
    }
    if grant_play
        .surface
        .as_ref()
        .is_some_and(|surface| !surface.leading_duration)
    {
        return Some(format!(
            "{exile_clause}. Choose one of them. You may {verb} that card this turn"
        ));
    }
    Some(format!(
        "{exile_clause}. Choose one of them. Until end of turn, you may {verb} that card"
    ))
}

pub(super) fn describe_exile_top_then_may_cast(
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    may: &crate::effects::MayEffect,
) -> Option<String> {
    if may
        .decider
        .as_ref()
        .is_some_and(|decider| *decider != PlayerFilter::You)
    {
        return None;
    }
    let [cast_effect] = may.effects.as_slice() else {
        return None;
    };
    let cast = unwrap_basic_tag_wrappers(cast_effect)
        .downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())?;
    if cast.player != PlayerFilter::You || cast.as_copy || cast.cost_reduction.is_some() {
        return None;
    }
    let exiled_tag_matches = exile_top
        .moved_tags
        .iter()
        .chain(exile_top.accumulated_tags.iter())
        .any(|tag| tag == &cast.tag)
        || cast.tag.as_str() == crate::tag::SOURCE_EXILED_TAG;
    if !exiled_tag_matches {
        return None;
    }

    let (exile_clause, singular_count) = describe_exile_top_clause(exile_top, false)?;
    if !singular_count {
        return None;
    }
    let verb = if cast.allow_land { "play" } else { "cast" };
    let mut permission = format!("You may {verb} it");
    if cast.without_paying_mana_cost {
        permission.push_str(" without paying its mana cost");
    }
    Some(format!("{exile_clause}. {permission}"))
}

pub(super) fn describe_exile_top_then_play(
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
    suppress_count_where_clause: bool,
) -> Option<String> {
    let Some(first_tag) = exile_top.moved_tags.first() else {
        return None;
    };
    if grant_play.tag != *first_tag {
        return None;
    }
    // A capped pool ("You may play up to two of those cards", March of
    // Reckless Joy) keeps the permission's own count surface.
    if grant_play.spell_filter.is_some() || grant_play.max_plays.is_some_and(|max| max >= 2) {
        let (exile_clause, _) = describe_exile_top_clause(exile_top, suppress_count_where_clause)?;
        return Some(format!(
            "{exile_clause}. {}",
            describe_effect(&Effect::new(grant_play.clone()))
        ));
    }
    let duration_text = match grant_play.duration {
        crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn => "Until end of turn",
        crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd => {
            "Until the end of your next turn"
        }
        crate::effects::GrantPlayTaggedDuration::UntilYourNextEndStep => "Until your next end step",
        crate::effects::GrantPlayTaggedDuration::DuringYourNextTurn => "During your next turn",
        crate::effects::GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn => {
            "Until end of combat on your next turn"
        }
        _ => return None,
    };

    let (exile_clause, singular_count) =
        describe_exile_top_clause(exile_top, suppress_count_where_clause)?;
    let cards_text = if singular_count {
        "that card"
    } else {
        "those cards"
    };
    let verb = if grant_play.allow_land {
        "play"
    } else {
        "cast"
    };
    let player = describe_player_filter(&grant_play.player);
    let spell_ref = if grant_play.allow_land {
        if singular_count {
            "that spell"
        } else {
            "those spells"
        }
    } else if singular_count {
        "that spell"
    } else {
        "them"
    };
    let mana_suffix = grant_play
        .mana_spend_cast_suffix(spell_ref)
        .unwrap_or_default();

    if !grant_play.allow_land && !singular_count {
        let pool_text = if grant_play.tag.as_str() == "exiled"
            || crate::cards::is_sentence_helper_tag(grant_play.tag.as_str(), "exiled")
        {
            "those exiled cards"
        } else {
            "those cards"
        };
        return Some(format!(
            "{exile_clause}. {duration_text}, {player} may cast spells from among {pool_text}{mana_suffix}"
        ));
    }

    if grant_play.duration == crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
        && !grant_play.allow_any_color_for_cast
        && grant_play.player == exile_top.player
    {
        return Some(format!(
            "{exile_clause}. You may {verb} {cards_text} this turn"
        ));
    }

    if player == "you" {
        return Some(format!(
            "{exile_clause}. {duration_text}, you may {verb} {cards_text}{mana_suffix}"
        ));
    }

    Some(format!(
        "{exile_clause}. {duration_text}, {player} may {verb} {cards_text}{mana_suffix}"
    ))
}

pub(super) fn describe_triggering_counter_count_exile_top_then_play(
    tag_triggering: &crate::effects::TagTriggeringObjectEffect,
    exile_top: &crate::effects::ExileTopOfLibraryEffect,
    grant_play: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    let Some(first_tag) = exile_top.moved_tags.first() else {
        return None;
    };
    if grant_play.tag != *first_tag
        || grant_play.player != PlayerFilter::You
        || !matches!(
            grant_play.duration,
            crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd
                | crate::effects::GrantPlayTaggedDuration::UntilYourNextEndStep
        )
        || grant_play.allow_any_color_for_cast
        || grant_play.while_on_top_of_library
        || grant_play.filter.is_some()
    {
        return None;
    }
    let Value::CountersOn(spec, None) = &exile_top.count else {
        return None;
    };
    if !matches!(spec.base(), ChooseSpec::Tagged(tag) if tag == &tag_triggering.tag) {
        return None;
    }

    let owner = describe_possessive_player_filter(&exile_top.player);
    let verb = if grant_play.allow_land {
        "play"
    } else {
        "cast"
    };
    let duration = match grant_play.duration {
        crate::effects::GrantPlayTaggedDuration::UntilYourNextTurnEnd => {
            "Until the end of your next turn"
        }
        crate::effects::GrantPlayTaggedDuration::UntilYourNextEndStep => "Until your next end step",
        _ => return None,
    };
    Some(format!(
        "Exile that many cards from the top of {owner} library. {duration}, you may {verb} those cards"
    ))
}

pub(crate) fn describe_look_at_top_split_hand_bottom_exile_then_play_exiled(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    hand_choose: &crate::effects::ChooseObjectsEffect,
    bottom_choose: &crate::effects::ChooseObjectsEffect,
    exile_choose: &crate::effects::ChooseObjectsEffect,
    hand_move: &crate::effects::MoveToZoneEffect,
    bottom_move: &crate::effects::MoveToZoneEffect,
    exile_move: &crate::effects::MoveToZoneEffect,
    grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    if !looked_card_choice_filter_is_plain_remainder(hand_choose, look_at_top.tag.as_str(), &[])
        || !looked_card_choice_filter_is_plain_remainder(
            bottom_choose,
            look_at_top.tag.as_str(),
            &[hand_choose.tag.as_str()],
        )
        || !looked_card_choice_filter_is_plain_remainder(
            exile_choose,
            look_at_top.tag.as_str(),
            &[hand_choose.tag.as_str(), bottom_choose.tag.as_str()],
        )
        || !tagged_move_to_zone(hand_move, &hand_choose.tag, Zone::Hand, false)
        || !tagged_move_to_zone(bottom_move, &bottom_choose.tag, Zone::Library, false)
        || exile_move.zone != Zone::Exile
        || !matches!(exile_move.target.base(), ChooseSpec::Tagged(tag) if tag == &exile_choose.tag)
        || grant.tag != exile_choose.tag
        || grant.duration != crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
        || !matches!(grant.player, PlayerFilter::You)
    {
        return None;
    }

    let owner = describe_possessive_player_filter(&look_at_top.player);
    let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
    if singular_count {
        return None;
    }
    let play_verb = if grant.allow_land { "play" } else { "cast" };
    Some(format!(
        "Look at the top {count_text} {noun} of {owner} library. Put one of them into your hand, put one of them on the bottom of your library, and exile one of them. You may {play_verb} the exiled card this turn"
    ))
}

pub(super) fn describe_looked_card_split_destinations_structural(
    effects: &[Effect],
) -> Option<String> {
    let [
        look_at_top_effect,
        hand_choose_effect,
        bottom_choose_effect,
        exile_choose_effect,
        hand_move_effect,
        bottom_move_effect,
        exile_move_effect,
        grant_effect,
    ] = effects
    else {
        return None;
    };
    let look_at_top = look_at_top_effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>()?;
    let hand_choose = hand_choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let bottom_choose =
        bottom_choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let exile_choose = exile_choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let hand_move = unwrap_basic_tag_wrappers(hand_move_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let bottom_move = unwrap_basic_tag_wrappers(bottom_move_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let exile_move = move_to_zone_surface_view(unwrap_basic_tag_wrappers(exile_move_effect))?;
    let grant = grant_effect.downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())?;

    describe_look_at_top_split_hand_bottom_exile_then_play_exiled(
        look_at_top,
        hand_choose,
        bottom_choose,
        exile_choose,
        hand_move,
        bottom_move,
        &exile_move,
        grant,
    )
}

pub(crate) fn describe_look_at_top_exile_face_down_then_play_while_exiled(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    exile: &crate::effects::ExileEffect,
    grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    if !exile.face_down
        || !matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if tag == &look_at_top.tag)
        || grant.tag != look_at_top.tag
        || grant.duration != crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled
    {
        return None;
    }

    let owner = if look_at_top.player == PlayerFilter::DamagedPlayer {
        "their".to_string()
    } else {
        describe_possessive_player_filter(&look_at_top.player)
    };
    let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
    let look_clause = if singular_count {
        format!("Look at the top card of {owner} library")
    } else {
        format!("Look at the top {count_text} {noun} of {owner} library")
    };
    let object_ref = if singular_count { "it" } else { "them" };
    let duration_ref = if singular_count { "it" } else { "they" };
    let cast_ref = if singular_count { "that spell" } else { "them" };
    let player = describe_player_filter(&grant.player);
    let verb = if grant.allow_land { "play" } else { "cast" };
    let mana_suffix = grant.mana_spend_cast_suffix(cast_ref).unwrap_or_default();

    Some(format!(
        "{look_clause}, then exile {object_ref} face down. For as long as {duration_ref} remains exiled, {player} may {verb} {object_ref}{mana_suffix}"
    ))
}

pub(super) fn describe_look_at_top_choose_exile_face_down_rest_bottom_then_play_while_exiled(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    rest: &crate::effects::PutTaggedRemainderOnLibraryBottomEffect,
    look_permission: Option<&crate::effects::LookAtObjectsEffect>,
    grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    if look_at_top.reveal
        || choose.chooser != PlayerFilter::You
        || choose_primary_zone(choose) != Some(Zone::Library)
        || !choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag == look_at_top.tag
        })
        || !matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if tag == &choose.tag)
        || !exile.face_down
        || rest.tag != look_at_top.tag
        || rest.keep_tagged.as_ref() != Some(&choose.tag)
        || rest.player != look_at_top.player
        || grant.tag != choose.tag
        || grant.duration != crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled
    {
        return None;
    }

    if let Some(look_permission) = look_permission {
        let mut exact_look_filter = look_permission.filter.clone();
        exact_look_filter.controller = None;
        let mut expected_look_filter = ObjectFilter::tagged(choose.tag.clone());
        expected_look_filter.zone = Some(Zone::Exile);
        if look_permission.viewer != PlayerFilter::You
            || look_permission.subject != PlayerFilter::You
            || exact_look_filter != expected_look_filter
            || !choose.count.is_single()
            || rest.order != crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses
            || grant.player != PlayerFilter::You
            || grant.allow_land
            || grant.mana_spend_mode != ironsmith_core::value_model::ManaSpendMode::Normal
        {
            return None;
        }
        let mut spell_filter = grant.filter.clone()?;
        spell_filter.zone = None;
        spell_filter
            .excluded_card_types
            .retain(|kind| *kind != CardType::Land);
        let mut expected_spell_filter = ObjectFilter::default();
        expected_spell_filter.card_types = vec![CardType::Creature];
        if spell_filter != expected_spell_filter {
            return None;
        }
        let owner = describe_possessive_player_filter(&look_at_top.player);
        let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
        if singular_count {
            return None;
        }
        return Some(format!(
            "Look at the top {count_text} {noun} of {owner} library. Exile one face down and put the rest on the bottom of {owner} library in any order. For as long as it remains exiled, you may look at that card and you may cast it if it's a creature spell"
        ));
    }
    if let Some(mut spell_filter) = grant.filter.clone() {
        spell_filter.zone = None;
        spell_filter
            .excluded_card_types
            .retain(|kind| *kind != CardType::Land);
        let mut expected_spell_filter = ObjectFilter::default();
        expected_spell_filter.card_types = vec![CardType::Creature];
        if spell_filter != expected_spell_filter
            || !choose.count.is_single()
            || rest.order != crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses
            || grant.player != PlayerFilter::You
            || grant.allow_land
            || grant.mana_spend_mode != ironsmith_core::value_model::ManaSpendMode::Normal
        {
            return None;
        }
        let owner = describe_possessive_player_filter(&look_at_top.player);
        let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
        if singular_count {
            return None;
        }
        return Some(format!(
            "Look at the top {count_text} {noun} of {owner} library. Exile one face down and put the rest on the bottom of {owner} library in any order. For as long as it remains exiled, you may cast it if it's a creature spell"
        ));
    }

    let singleton_complement = matches!(look_at_top.count.unhinted(), Value::Fixed(2))
        && choose.count.is_single()
        && rest.order == crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses;
    let randomly_ordered_remainder =
        rest.order == crate::effects::consult_helpers::LibraryBottomOrder::Random;
    if !singleton_complement && !randomly_ordered_remainder {
        return None;
    }

    let chosen_ref = if choose.count.is_single() {
        "one of them".to_string()
    } else if choose.count.min == 0 {
        let max = choose.count.max?;
        let count_text = small_number_word(max as u32).unwrap_or_else(|| max.to_string());
        format!("up to {count_text} of them")
    } else if choose.count.max == Some(choose.count.min) {
        let count_text = small_number_word(choose.count.min as u32)
            .unwrap_or_else(|| choose.count.min.to_string());
        format!("{count_text} of them")
    } else {
        return None;
    };

    let owner = describe_possessive_player_filter(&look_at_top.player);
    let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
    if singular_count {
        return None;
    }

    if singleton_complement {
        if grant.player != PlayerFilter::You || !grant.allow_land {
            return None;
        }
        let mana_clause = grant.mana_spend_cast_clause("that spell")?;
        return Some(format!(
            "Look at the top {count_text} {noun} of {owner} library. Exile one of them face down and put the other on the bottom of that library. You may play the exiled card for as long as it remains exiled, and {mana_clause}"
        ));
    }

    let player = describe_player_filter(&grant.player);
    let verb = if grant.allow_land { "play" } else { "cast" };
    // "Mana of any type can be spent to cast spells this way" (Black Cat,
    // Cunning Thief): an authored follow-up sentence names the spells cast
    // through the permission rather than the exiled cards.
    let mana_sentence = if !grant.allow_any_color_for_cast {
        ""
    } else if grant
        .surface
        .as_ref()
        .is_some_and(|surface| surface.mana_spend_followup)
    {
        ". Mana of any type can be spent to cast spells this way"
    } else {
        ". Mana of any type can be spent to cast them"
    };
    // The remainder goes back to the library just named; a declared player
    // is referred back to with the pronoun.
    let remainder_owner = if matches!(
        look_at_top.player,
        PlayerFilter::Target(_) | PlayerFilter::DamagedPlayer | PlayerFilter::ChosenPlayer
    ) {
        "their".to_string()
    } else {
        owner.clone()
    };

    Some(format!(
        "Look at the top {count_text} {noun} of {owner} library, exile {chosen_ref} face down, then put the rest on the bottom of {remainder_owner} library in a random order. {player} may {verb} the exiled cards for as long as they remain exiled{mana_sentence}"
    ))
}

pub(super) fn describe_look_at_top_choose_exile_rest_bottom_play_and_any_mana_while_exiled(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    rest: &crate::effects::PutTaggedRemainderOnLibraryBottomEffect,
    may_play: &crate::effects::MayEffect,
    any_mana_grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    let [play_effect] = may_play.effects.as_slice() else {
        return None;
    };
    let play_grant = play_effect.downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())?;
    describe_look_at_top_choose_exile_rest_bottom_play_grants_and_any_mana_while_exiled(
        look_at_top,
        choose,
        exile,
        rest,
        play_grant,
        any_mana_grant,
    )
}

pub(super) fn describe_look_at_top_choose_exile_rest_bottom_play_grants_and_any_mana_while_exiled(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    rest: &crate::effects::PutTaggedRemainderOnLibraryBottomEffect,
    play_grant: &crate::effects::GrantPlayTaggedEffect,
    any_mana_grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    let exiled_tag = rest.keep_tagged.as_ref()?;
    if look_at_top.reveal
        || choose.chooser != PlayerFilter::You
        || choose_primary_zone(choose) != Some(Zone::Library)
        || !choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag == look_at_top.tag
        })
        || !matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if tag == &choose.tag)
        || !exile.face_down
        || rest.tag != look_at_top.tag
        || rest.order != crate::effects::consult_helpers::LibraryBottomOrder::Random
        || rest.player != look_at_top.player
        || play_grant.tag != *exiled_tag
        || any_mana_grant.tag != *exiled_tag
        || play_grant.duration != crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled
        || any_mana_grant.duration != crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled
        || !play_grant.allow_land
        || play_grant.allow_any_color_for_cast
        || any_mana_grant.allow_land
        || !any_mana_grant.allow_any_color_for_cast
    {
        return None;
    }

    let chosen_ref = if choose.count.is_single() {
        "one of them".to_string()
    } else if choose.count.min == 0 {
        let max = choose.count.max?;
        let count_text = small_number_word(max as u32).unwrap_or_else(|| max.to_string());
        format!("up to {count_text} of them")
    } else if choose.count.max == Some(choose.count.min) {
        let count_text = small_number_word(choose.count.min as u32)
            .unwrap_or_else(|| choose.count.min.to_string());
        format!("{count_text} of them")
    } else {
        return None;
    };
    let owner = describe_possessive_player_filter(&look_at_top.player);
    let remainder_owner = if matches!(
        look_at_top.player,
        PlayerFilter::Target(_) | PlayerFilter::DamagedPlayer | PlayerFilter::ChosenPlayer
    ) {
        "their".to_string()
    } else {
        owner.clone()
    };
    let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
    if singular_count {
        return None;
    }

    Some(format!(
        "Look at the top {count_text} {noun} of {owner} library, exile {chosen_ref} face down, then put the rest on the bottom of {remainder_owner} library in a random order. You may play the exiled cards for as long as they remain exiled. Mana of any type can be spent to cast spells this way"
    ))
}

pub(crate) fn describe_look_at_top_then_choose_exile_text(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    face_down: bool,
) -> Option<String> {
    if choose_primary_zone(choose) != Some(Zone::Library)
        || choose.is_search
        || !choose.count.is_single()
    {
        return None;
    }
    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str()
    });
    if !references_looked {
        return None;
    }

    let owner = describe_possessive_player_filter(&look_at_top.player);
    let (count_text, noun, singular_count) = describe_look_count_and_noun(&look_at_top.count);
    let exile_ref = if singular_count { "it" } else { "one of them" };
    let face_down_suffix = if face_down { " face down" } else { "" };
    Some(format!(
        "Look at the top {count_text} {noun} of {owner} library, then exile {exile_ref}{face_down_suffix}"
    ))
}

/// "exiles the top half of their library, rounded up" (Ulamog, the
/// Defiler): half the same player's library size, with its rounding.
fn half_library_rounding(count: &Value, player: &PlayerFilter) -> Option<&'static str> {
    let Value::HalfRoundedDown(inner) = count.unhinted() else {
        return None;
    };
    let (base, rounding) = match inner.as_ref() {
        Value::Add(left, right) if matches!(right.as_ref(), Value::Fixed(1)) => {
            (left.as_ref(), "up")
        }
        other => (other, "down"),
    };
    matches!(base, Value::CardsInLibrary(library_owner) if library_owner == player)
        .then_some(rounding)
}

pub(crate) fn describe_exile_top_of_library(
    player: &PlayerFilter,
    count: &Value,
    face_down: bool,
) -> String {
    let owner = if *player == PlayerFilter::DamagedPlayer {
        "that player's".to_string()
    } else {
        describe_possessive_player_filter(player)
    };
    let face_down_suffix = if face_down { " face down" } else { "" };
    if let Some(count_text) = describe_effect_count_backref(count) {
        return format!(
            "Exile {count_text} cards from the top of {owner} library{face_down_suffix}"
        );
    }
    if let Value::Fixed(n) = count
        && *n >= 0
    {
        let count_u32 = *n as u32;
        // MTG never writes "the top one card" — elide the count word for a single card.
        let (count_text, noun) = if *n == 1 {
            (String::new(), "card")
        } else {
            let word = small_number_word(count_u32).unwrap_or_else(|| n.to_string());
            (format!("{word} "), "cards")
        };
        return format!("Exile the top {count_text}{noun} of {owner} library{face_down_suffix}");
    }

    if let Some(rounding) = half_library_rounding(count, player) {
        return format!("Exile the top half of {owner} library{face_down_suffix}, rounded {rounding}");
    }

    if let Some(where_x) = describe_where_x_basis(count) {
        return format!(
            "Exile the top X cards of {owner} library{face_down_suffix}, where X is {where_x}"
        );
    }

    let value_text = describe_value(count);
    if value_text == "X" {
        return format!("Exile the top X cards of {owner} library{face_down_suffix}");
    }

    format!(
        "Exile a number of cards from the top of {owner} library equal to {value_text}{face_down_suffix}"
    )
}

pub(crate) fn for_each_reveals_tag(
    for_each: &crate::effects::ForEachTaggedEffect,
    tag: &str,
) -> bool {
    if for_each.tag.as_str() != tag || for_each.effects.len() != 1 {
        return false;
    }
    matches!(
        for_each.effects[0].downcast_ref::<crate::effects::RevealTaggedEffect>(),
        Some(reveal)
            if reveal.tag.as_str() == tag || reveal.tag.as_str() == "__it__"
    )
}

pub(crate) fn for_each_tagged_for_compaction(
    effect: &Effect,
) -> Option<(
    Option<&crate::effects::WithIdEffect>,
    &crate::effects::ForEachTaggedEffect,
)> {
    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachTaggedEffect>() {
        return Some((None, for_each));
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>()
        && let Some(for_each) = with_id
            .effect
            .downcast_ref::<crate::effects::ForEachTaggedEffect>()
    {
        return Some((Some(with_id), for_each));
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>()
        && is_implicit_reference_tag(tagged.tag.as_str())
    {
        return for_each_tagged_for_compaction(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>()
        && is_implicit_reference_tag(tag_all.tag.as_str())
    {
        return for_each_tagged_for_compaction(&tag_all.effect);
    }
    None
}

pub(crate) fn for_each_moves_tag_to_hand(
    for_each: &crate::effects::ForEachTaggedEffect,
    tag: &str,
) -> bool {
    fn iterated_or_tagged(spec: &ChooseSpec, tag: &str) -> bool {
        match spec.base() {
            ChooseSpec::Iterated => true,
            ChooseSpec::Tagged(move_tag) => move_tag.as_str() == tag,
            _ => false,
        }
    }

    if for_each.tag.as_str() != tag || for_each.effects.len() != 1 {
        return false;
    }
    let unwrapped = unwrap_tag_wrapped_effect(&for_each.effects[0]);
    if matches!(
        unwrapped.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move),
        Some(move_to_zone)
            if move_to_zone.zone == Zone::Hand
                && iterated_or_tagged(&move_to_zone.target, tag)
    ) {
        return true;
    }
    matches!(
        unwrapped.downcast_ref::<crate::effects::ReturnToHandEffect>(),
        Some(return_to_hand) if iterated_or_tagged(&return_to_hand.spec, tag)
    )
}

pub(crate) fn filter_is_membership_test_for_chosen(
    filter: &crate::filter::ObjectFilter,
    chosen_tag: &str,
) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == "__it__"
            && matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::SameStableId
            )
    }) && !chosen_tag.is_empty()
}

pub(crate) fn for_each_moves_unselected_to_zone(
    for_each: &crate::effects::ForEachTaggedEffect,
    looked_tag: &str,
    chosen_tag: &str,
    zone: Zone,
) -> bool {
    if for_each.tag.as_str() != looked_tag || for_each.effects.len() != 1 {
        return false;
    }
    let Some(conditional) = for_each.effects[0].downcast_ref::<crate::effects::ConditionalEffect>()
    else {
        return false;
    };
    if !conditional.if_true.is_empty() || conditional.if_false.len() != 1 {
        return false;
    }
    let Some(move_to_zone) = unwrap_tag_wrapped_effect(&conditional.if_false[0])
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
    else {
        return false;
    };
    let moves_iterated_object = matches!(move_to_zone.target.base(), ChooseSpec::Iterated)
        || matches!(
            move_to_zone.target.base(),
            ChooseSpec::Tagged(tag) if tag.as_str() == "__it__"
        );
    if move_to_zone.zone != zone
        || (zone == Zone::Library && move_to_zone.to_top)
        || (zone != Zone::Library && move_to_zone.to_top)
        || !moves_iterated_object
    {
        return false;
    }
    condition_matches_tagged_object_membership(&conditional.condition, chosen_tag)
}

pub(in crate::compiled_text) fn condition_matches_tagged_object_membership(
    condition: &crate::effect::Condition,
    tag: &str,
) -> bool {
    let matches_membership = |condition_tag: &crate::tag::TagKey,
                              filter: &crate::filter::ObjectFilter| {
        if condition_tag.as_str() == tag {
            return filter_is_membership_test_for_chosen(filter, tag);
        }
        condition_tag.as_str() == "__it__"
            && filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == tag
                    && matches!(
                        constraint.relation,
                        crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            | crate::filter::TaggedOpbjectRelation::SameStableId
                    )
            })
    };

    match condition {
        crate::effect::Condition::PlayerTaggedObjectMatches {
            tag: condition_tag,
            filter,
            ..
        }
        | crate::effect::Condition::TaggedObjectMatches(condition_tag, filter) => {
            matches_membership(condition_tag, filter)
        }
        _ => false,
    }
}

pub(super) fn effect_moves_iterated_to_zone(effect: &Effect, zone: Zone) -> bool {
    matches!(
        effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move),
        Some(move_to_zone)
            if move_to_zone.zone == zone
                && !move_to_zone.to_top
                && matches!(move_to_zone.target, ChooseSpec::Iterated)
    )
}

pub(super) fn effect_moves_iterated_if_not_tagged_to_zone(
    effect: &Effect,
    excluded_tags: &[&str],
    zone: Zone,
) -> bool {
    let Some((first_tag, remaining_tags)) = excluded_tags.split_first() else {
        return effect_moves_iterated_to_zone(effect, zone);
    };
    let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() else {
        return false;
    };
    conditional.if_true.is_empty()
        && conditional.if_false.len() == 1
        && condition_matches_tagged_object_membership(&conditional.condition, first_tag)
        && effect_moves_iterated_if_not_tagged_to_zone(
            &conditional.if_false[0],
            remaining_tags,
            zone,
        )
}

pub(super) fn for_each_moves_unselected_from_any_to_zone(
    for_each: &crate::effects::ForEachTaggedEffect,
    looked_tag: &str,
    excluded_tags: &[&str],
    zone: Zone,
) -> bool {
    if for_each.tag.as_str() != looked_tag || for_each.effects.len() != 1 {
        return false;
    }
    effect_moves_iterated_if_not_tagged_to_zone(&for_each.effects[0], excluded_tags, zone)
}

pub(crate) fn describe_choose_filter_from_looked_cards(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str()
    });
    if !references_looked || choose.is_search || choose.count.max != Some(1) {
        return None;
    }

    let mut base_filter = choose.filter.clone();
    base_filter.zone = None;
    base_filter.tagged_constraints.retain(|constraint| {
        !(matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str())
    });
    if base_filter == ObjectFilter::default() {
        return Some(format!(
            "a card{}",
            describe_choice_aggregate_constraint_suffix(choose)
        ));
    }

    let filter_text = base_filter.description();
    let mut card_desc = filter_text
        .split(" in ")
        .next()
        .unwrap_or(filter_text.as_str())
        .trim()
        .to_string();
    for owner_prefix in [
        "target player's ",
        "that player's ",
        "their ",
        "your ",
        "an opponent's ",
    ] {
        if let Some(rest) = card_desc.strip_prefix(owner_prefix) {
            card_desc = rest.to_string();
            break;
        }
    }
    card_desc = normalize_looked_card_filter_description(&base_filter, &card_desc);
    if !looked_card_clause_follows_noun(&base_filter) {
        if let Some(rest) = card_desc.strip_prefix("card ") {
            card_desc = format!("{rest} card");
        }
        if !card_desc.contains(" card") {
            card_desc = format!("{card_desc} card");
        }
    }

    Some(format!(
        "{}{}",
        with_indefinite_article(&card_desc),
        describe_choice_aggregate_constraint_suffix(choose)
    ))
}

pub(super) fn describe_choice_aggregate_constraint_suffix(
    choose: &crate::effects::ChooseObjectsEffect,
) -> String {
    let Some(constraint) = &choose.aggregate_constraint else {
        return String::new();
    };
    let metric = match constraint.metric {
        crate::effect::ChoiceAggregateMetric::Power => "power",
        crate::effect::ChoiceAggregateMetric::Toughness => "toughness",
        crate::effect::ChoiceAggregateMetric::ManaValue => "mana value",
        crate::effect::ChoiceAggregateMetric::DistinctCardTypes => "distinct card types",
        crate::effect::ChoiceAggregateMetric::DistinctColorRepresentatives => "distinct represented colors",
        crate::effect::ChoiceAggregateMetric::ManaSymbolsOfColor(_) => "mana symbols",
    };
    if let crate::effect::ChoiceAggregateMetric::ManaSymbolsOfColor(color) = constraint.metric
        && let Some(minimum) = constraint.minimum.as_ref()
    {
        let minimum = match minimum.unhinted() {
            Value::Fixed(minimum) => number_word(*minimum).unwrap_or_else(|| minimum.to_string()),
            _ => describe_value(minimum),
        };
        return format!(
            " with {minimum} or more {} mana symbols among their mana costs",
            color.name()
        );
    }
    if constraint.metric == crate::effect::ChoiceAggregateMetric::DistinctCardTypes
        && let Some(Value::Fixed(minimum)) = constraint.minimum.as_ref().map(Value::unhinted)
    {
        let minimum = number_word(*minimum).unwrap_or_else(|| minimum.to_string());
        return format!(" with {minimum} or more card types among them");
    }
    if let Some(minimum_value) = constraint.minimum.as_ref() {
        let minimum = describe_value(minimum_value);
        return if matches!(minimum_value.unhinted(), Value::Fixed(_)) {
            format!(" with total {metric} {minimum} or greater")
        } else {
            format!(" with total {metric} greater than or equal to {minimum}")
        };
    }
    let maximum = describe_value(&constraint.maximum);
    if matches!(constraint.maximum.unhinted(), Value::Fixed(_)) {
        format!(" with total {metric} {maximum} or less")
    } else {
        format!(" with total {metric} less than or equal to {maximum}")
    }
}

pub(super) fn describe_counted_choose_filter_from_looked_cards(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    if choose.count.max == Some(1) {
        return describe_choose_filter_from_looked_cards(look_at_top, choose);
    }
    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str()
    });
    if !references_looked || choose.is_search {
        return None;
    }

    let mut base_filter = choose.filter.clone();
    base_filter.zone = None;
    base_filter.tagged_constraints.retain(|constraint| {
        !(matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str())
    });

    let singular = if base_filter == ObjectFilter::default() {
        "card".to_string()
    } else {
        let filter_text = base_filter.description();
        let mut card_desc = filter_text
            .split(" in ")
            .next()
            .unwrap_or(filter_text.as_str())
            .trim()
            .to_string();
        for owner_prefix in [
            "target player's ",
            "that player's ",
            "their ",
            "your ",
            "an opponent's ",
        ] {
            if let Some(rest) = card_desc.strip_prefix(owner_prefix) {
                card_desc = rest.to_string();
                break;
            }
        }
        card_desc = normalize_looked_card_filter_description(&base_filter, &card_desc);
        if !looked_card_clause_follows_noun(&base_filter) {
            if let Some(rest) = card_desc.strip_prefix("card ") {
                card_desc = format!("{rest} card");
            }
            if !card_desc.contains(" card") {
                card_desc = format!("{card_desc} card");
            }
        }
        strip_leading_article(&card_desc).to_string()
    };
    let plural = pluralize_noun_phrase(&singular);
    let aggregate_suffix = describe_choice_aggregate_constraint_suffix(choose);

    if choose.count.dynamic_x {
        let count_text =
            if choose.count.up_to_x || choose.search_mode == SearchSelectionMode::Optional {
                "up to X"
            } else {
                "X"
            };
        let where_clause = describe_runtime_choice_where_clause(choose).unwrap_or_default();
        return Some(format!(
            "{count_text} {plural}{aggregate_suffix}{where_clause}"
        ));
    }
    if choose.count.min == 0 {
        let max = choose.count.max?;
        let count_text = small_number_word(max as u32).unwrap_or_else(|| max.to_string());
        return Some(format!("up to {count_text} {plural}{aggregate_suffix}"));
    }
    if choose.count.max == Some(choose.count.min) && choose.count.min > 0 {
        let count_text = small_number_word(choose.count.min as u32)
            .unwrap_or_else(|| choose.count.min.to_string());
        return Some(format!("{count_text} {plural}{aggregate_suffix}"));
    }

    None
}

pub(super) fn describe_any_number_filter_from_looked_cards(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str()
    });
    if !references_looked || choose.is_search || !choose.count.is_any_number() {
        return None;
    }

    let mut base_filter = choose.filter.clone();
    base_filter.zone = None;
    base_filter.tagged_constraints.retain(|constraint| {
        !(matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str())
    });
    if base_filter == ObjectFilter::default() {
        return Some(format!(
            "cards{}",
            describe_choice_aggregate_constraint_suffix(choose)
        ));
    }
    if let Some(description) = describe_land_or_legendary_permanent_looked_filter(&base_filter) {
        return Some(format!(
            "{description}{}",
            describe_choice_aggregate_constraint_suffix(choose)
        ));
    }

    let filter_text = base_filter.description();
    let mut card_desc = filter_text
        .split(" in ")
        .next()
        .unwrap_or(filter_text.as_str())
        .trim()
        .to_string();
    for owner_prefix in [
        "target player's ",
        "that player's ",
        "their ",
        "your ",
        "an opponent's ",
    ] {
        if let Some(rest) = card_desc.strip_prefix(owner_prefix) {
            card_desc = rest.to_string();
            break;
        }
    }
    card_desc = normalize_looked_card_filter_description(&base_filter, &card_desc);
    if !looked_card_clause_follows_noun(&base_filter) {
        if let Some(rest) = card_desc.strip_prefix("card ") {
            card_desc = format!("{rest} card");
        }
        if !card_desc.contains(" card") {
            card_desc = format!("{card_desc} card");
        }
    }
    Some(format!(
        "{}{}",
        pluralize_noun_phrase(strip_leading_article(&card_desc)),
        describe_choice_aggregate_constraint_suffix(choose)
    ))
}

pub(super) fn describe_choose_filter_from_looked_cards_with_ignored_tags(
    look_at_top: &crate::effects::LookAtTopCardsEffect,
    choose: &crate::effects::ChooseObjectsEffect,
    ignored_tags: &[&str],
) -> Option<String> {
    let references_looked = choose.filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str()
    });
    if !references_looked || choose.is_search || choose.count.max != Some(1) {
        return None;
    }

    let mut base_filter = choose.filter.clone();
    base_filter.zone = None;
    base_filter.tagged_constraints.retain(|constraint| {
        !(matches!(
            constraint.relation,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject
        ) && constraint.tag.as_str() == look_at_top.tag.as_str())
            && !(matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
            ) && ignored_tags.contains(&constraint.tag.as_str()))
    });
    if base_filter == ObjectFilter::default() {
        return Some(format!(
            "a card{}",
            describe_choice_aggregate_constraint_suffix(choose)
        ));
    }

    let filter_text = base_filter.description();
    let mut card_desc = filter_text
        .split(" in ")
        .next()
        .unwrap_or(filter_text.as_str())
        .trim()
        .to_string();
    for owner_prefix in [
        "target player's ",
        "that player's ",
        "their ",
        "your ",
        "an opponent's ",
    ] {
        if let Some(rest) = card_desc.strip_prefix(owner_prefix) {
            card_desc = rest.to_string();
            break;
        }
    }
    card_desc = normalize_looked_card_filter_description(&base_filter, &card_desc);
    if !looked_card_clause_follows_noun(&base_filter) {
        if let Some(rest) = card_desc.strip_prefix("card ") {
            card_desc = format!("{rest} card");
        }
        if !card_desc.contains(" card") {
            card_desc = format!("{card_desc} card");
        }
    }

    Some(format!(
        "{}{}",
        with_indefinite_article(&card_desc),
        describe_choice_aggregate_constraint_suffix(choose)
    ))
}

/// A single ability restriction on the exact collection produced by exile.
/// Strip rendering facts only after validating the collection identity.
pub(super) fn filtered_exiled_collection_ability(
    filter: &ObjectFilter,
    excluded: bool,
) -> Option<&str> {
    let markers = if excluded {
        &filter.excluded_ability_markers
    } else {
        &filter.ability_markers
    };
    let [marker] = markers.as_slice() else {
        return None;
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || !(constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "exiled"))
        || !matches!(filter.zone, None | Some(Zone::Exile))
    {
        return None;
    }
    let mut plain = filter.clone();
    plain.zone = None;
    plain.tagged_constraints.clear();
    plain.set_explicit_card_type_noun(None);
    if excluded {
        plain.excluded_ability_markers.clear();
    } else {
        plain.ability_markers.clear();
    }
    (plain == ObjectFilter::default()).then_some(marker.as_str())
}

pub(super) fn describe_hand_reveal_and_same_actor_exile(effects: &[Effect]) -> Option<String> {
    if let [reveal, exile] = effects
        && let Some(reveal) =
            unwrap_basic_tag_wrappers(reveal).downcast_ref::<crate::effects::LookAtHandEffect>()
        && reveal.reveal
        && let Some(exile) =
            unwrap_basic_tag_wrappers(exile).downcast_ref::<crate::effects::ExileEffect>()
        && let ChooseSpec::Player(player) = reveal.target.base()
        && let ChooseSpec::All(filter) = exile.spec.base()
        && filter.zone == Some(Zone::Hand)
        && filter
            .owner
            .as_ref()
            .is_some_and(|owner| player_filters_refer_to_same_player(owner, player))
        && !exile.face_down
    {
        let mut cards = filter.clone();
        cards.zone = None;
        cards.owner = None;
        cards.set_explicit_card_noun(true);
        let cards = pluralize_noun_phrase(&describe_for_each_count_filter(&cards));
        let actor = describe_player_filter(player);
        let possessive = if *player == PlayerFilter::You {
            "your"
        } else {
            "their"
        };
        return Some(format!(
            "{} {} {possessive} hand and {} all {cards} from it",
            capitalize_first(&actor),
            player_verb(&actor, "reveal", "reveals"),
            player_verb(&actor, "exile", "exiles")
        ));
    }
    None
}

/// The filter's description already places its qualifier after the noun
/// ("card that's exactly two colors", Guildpact Paragon; "a card with a
/// kicker ability", Coralhelm Chronicler), so the looked-card noun stays
/// first.
fn looked_card_clause_follows_noun(filter: &ObjectFilter) -> bool {
    filter.exactly_two_colors.is_some() || filter.has_keyword_ability_noun_surface()
}
