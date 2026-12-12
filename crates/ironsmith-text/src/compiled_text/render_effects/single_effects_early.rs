use super::*;

/// Rejoin a temporary flash permission with the delayed cast trigger that
/// applies to the exact same spell filter. Both effects are optional under
/// one `MayEffect`; the grant already renders its own "You may" surface, so
/// the outer wrapper must not add a second `may` or split the authored
/// coordination into two sentences.
pub(super) fn describe_may_temporary_flash_and_cast_trigger(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    if !matches!(may.decider, None | Some(PlayerFilter::You)) {
        return None;
    }
    let [grant_effect, schedule_effect] = may.effects.as_slice() else {
        return None;
    };
    let grant = structural_unwrap_render_wrappers(grant_effect)
        .downcast_ref::<crate::effects::GrantBySpecEffect>()?;
    if grant.player != PlayerFilter::You
        || grant.duration != crate::grant::GrantDuration::UntilEndOfTurn
        || grant.spec.zone != Zone::Hand
        || grant.spec.beneficiary != PlayerFilter::You
        || !matches!(
            &grant.spec.grantable,
            crate::grant::Grantable::Ability(ability) if ability.has_flash()
        )
    {
        return None;
    }
    let schedule = structural_unwrap_render_wrappers(schedule_effect)
        .downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    let spell_cast = schedule
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    if schedule.controller != PlayerFilter::You
        || schedule.one_shot
        || !schedule.until_end_of_turn
        || spell_cast.caster != PlayerFilter::You
        || spell_cast.timing.is_some()
        || spell_cast.during_turn.is_some()
        || spell_cast.min_spells_this_turn.is_some()
        || spell_cast.exact_spells_this_turn.is_some()
        || spell_cast.count_all_spells_this_turn
        || spell_cast.from_not_hand
        || spell_cast.first_spell_of_game
    {
        return None;
    }
    let mut trigger_filter = spell_cast.filter.clone()?;
    trigger_filter.zone = None;
    trigger_filter.cast_by = None;
    trigger_filter.stack_kind = None;
    trigger_filter.has_mana_cost = false;
    trigger_filter.union_surface = Default::default();
    let mut grant_filter = grant.spec.filter.clone();
    grant_filter.union_surface = Default::default();
    if trigger_filter != grant_filter {
        return None;
    }

    let permission = describe_effect(grant_effect);
    let delayed = describe_effect(schedule_effect);
    if !permission.starts_with("You may cast ") || !delayed.starts_with("Whenever you cast ") {
        return None;
    }
    Some(format!("{permission}, and {}", lowercase_first(&delayed)))
}

/// Preserve the authored antecedent and chooser on an optional Aura move such
/// as "That land's controller may attach this Aura to a land of their choice."
/// The chooser, optional decider, and attachment target all have to be tied to
/// the same typed tags; otherwise the ordinary effect renderer remains safer.
pub(super) fn describe_triggering_object_controller_may_attach_source(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    let decider = may.decider.as_ref()?;
    let PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(triggering_tag)) = decider
    else {
        return None;
    };
    if triggering_tag.as_str() != "triggering" {
        return None;
    }
    let [choose_effect, attach_effect] = may.effects.as_slice() else {
        return None;
    };
    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let attach = structural_unwrap_render_wrappers(attach_effect)
        .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    let mut normalized_filter = choose.filter.clone();
    normalized_filter.union_surface = Default::default();
    if normalized_filter != ObjectFilter::land()
        || !choose.count.is_single()
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || choose.chooser != *decider
        || attach.objects != ChooseSpec::Source
        || attach.individual_targets
        || !matches!(&attach.target, ChooseSpec::Tagged(tag) if tag == &choose.tag)
    {
        return None;
    }

    Some("That land's controller may attach this Aura to a land of their choice".to_string())
}

fn repeat_branch_with_id(effect: &Effect) -> Option<&crate::effects::WithIdEffect> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return Some(with_id);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return repeat_branch_with_id(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return repeat_branch_with_id(&tag_all.effect);
    }
    None
}

fn describe_optional_repeat_action(may: &crate::effects::MayEffect) -> Option<String> {
    if may
        .decider
        .as_ref()
        .is_some_and(|decider| *decider != PlayerFilter::IteratedPlayer)
    {
        return None;
    }
    if let [effect] = may.effects.as_slice()
        && structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::PayAnyLifeEffect>()
            .is_some()
    {
        return Some("pays life".to_string());
    }

    // A typed choose-then-move action may retain a detailed first-pass
    // selection ("a permanent card from their hand"), while Oracle abbreviates
    // the loop gate to the action that occurred ("puts a card onto the
    // battlefield"). Derive that gate from the executable destination.
    if may.effects.iter().any(|effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            .is_some()
    }) && may.effects.last().is_some_and(|effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            .is_some_and(|move_to_zone| move_to_zone.zone == Zone::Battlefield)
    }) {
        return Some("puts a card onto the battlefield".to_string());
    }

    let action = describe_effect_list(&may.effects);
    let action = action.trim().trim_end_matches('.');
    if action.is_empty() || action.contains(". ") {
        return None;
    }
    let action = action
        .strip_prefix("that player ")
        .or_else(|| action.strip_prefix("you "))
        .unwrap_or(action);
    Some(lowercase_first(&normalize_third_person_verb_phrase(action)))
}

/// Compact a repeat whose continuation gate is the same typed prior-result
/// predicate as its final conditional action. The two executable gates remain
/// independent, but Oracle presents the shared condition once and joins the
/// action to "repeat this process".
pub(crate) fn describe_prior_result_action_and_repeat_process(
    repeat: &crate::effects::RepeatProcessEffect,
) -> Option<String> {
    let [body_effect, conditional_effect] = repeat.effects.as_slice() else {
        return None;
    };
    let with_id = body_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let conditional = conditional_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if with_id.id != repeat.condition
        || conditional.condition != repeat.condition
        || conditional.predicate != repeat.predicate
        || !matches!(repeat.predicate, EffectPredicate::PriorEffectResult(_))
        || !conditional.else_.is_empty()
    {
        return None;
    }

    let body = describe_effect(&with_id.effect);
    let action = describe_effect_list(&conditional.then);
    let body = body.trim().trim_end_matches('.');
    let action = action.trim().trim_end_matches('.');
    if body.is_empty()
        || action.is_empty()
        || body.contains(". ")
        || action.contains(". ")
        || action.starts_with("If ")
    {
        return None;
    }
    Some(format!(
        "{body}. If {}, {action} and repeat this process",
        describe_effect_predicate(&repeat.predicate)
    ))
}

/// Render a process whose executable gate is an ordered each-player optional
/// action. A `Happened` aggregate repeats exactly while at least one player
/// acted, which is the typed meaning of "until no one ...".
pub(crate) fn describe_starting_each_player_optional_repeat_process(
    repeat: &crate::effects::RepeatProcessEffect,
) -> Option<String> {
    if repeat.predicate != EffectPredicate::Happened {
        return None;
    }
    let [condition_effect] = repeat.effects.as_slice() else {
        return None;
    };
    let with_id = condition_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    if with_id.id != repeat.condition {
        return None;
    }
    let for_players = structural_unwrap_render_wrappers(&with_id.effect)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_players.filter != PlayerFilter::Any
        || !for_players.starting_with_controller
        || for_players.stop_after_first_happened
    {
        return None;
    }
    let [may_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let may = structural_unwrap_render_wrappers(may_effect)
        .downcast_ref::<crate::effects::MayEffect>()?;
    let repeated_action = describe_optional_repeat_action(may)?;

    let body = describe_effect(&with_id.effect);
    let body = body.trim().trim_end_matches('.');
    let ordered_body = if let Some(rest) = body.strip_prefix("Each player ") {
        format!("Starting with you, each player {rest}")
    } else if let Some(rest) = body.strip_prefix("For each player, that player ") {
        format!("Starting with you, each player {rest}")
    } else {
        return None;
    };
    Some(format!(
        "{ordered_body}. Repeat this process until no one {repeated_action}"
    ))
}

/// Render a called-coin process whose losing branch offers a payment to
/// prevent its consequence and repeats only when that payment is made.
///
/// The continuation ID points at the complete losing branch, so this surface
/// is justified by executable structure: a win skips it, a successful payment
/// returns `Declined`, and that typed outcome is the repeat gate.
/// "You and target opponent each flip a coin. ~ deals 1 damage to each player
/// whose coin comes up tails. Repeat this process until both players' coins
/// come up heads on the same flip." The round is a face-only flip per
/// participant; the per-player `DidNotHappen` branch is the tails result and
/// the loop continues while fewer than two coins came up heads.
pub(crate) fn describe_paired_face_coin_repeat_process(
    repeat: &crate::effects::RepeatProcessEffect,
) -> Option<String> {
    if repeat.predicate != EffectPredicate::Value(Comparison::LessThan(2)) {
        return None;
    }
    let [round_effect, consequence_effect] = repeat.effects.as_slice() else {
        return None;
    };
    let round = repeat_branch_with_id(round_effect)?;
    if round.id != repeat.condition {
        return None;
    }
    let participants = structural_unwrap_render_wrappers(&round.effect)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    let [flip_effect] = participants.effects.as_slice() else {
        return None;
    };
    let coin = structural_unwrap_render_wrappers(flip_effect)
        .downcast_ref::<crate::effects::FlipCoinEffect>()?;
    if coin.player != PlayerFilter::IteratedPlayer
        || coin.kind != ironsmith_core::CoinFlipKind::FaceOnly
        || coin.count != 1
        || coin.repeat_until_loss
    {
        return None;
    }
    let tails = structural_unwrap_render_wrappers(consequence_effect)
        .downcast_ref::<crate::effects::IfEffect>()?;
    if tails.condition != round.id
        || tails.predicate != EffectPredicate::DidNotHappen
        || !tails.else_.is_empty()
    {
        return None;
    }
    let [damage_effect] = tails.then.as_slice() else {
        return None;
    };
    let damage = structural_unwrap_render_wrappers(damage_effect)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if damage.target != ChooseSpec::Player(PlayerFilter::IteratedPlayer) {
        return None;
    }
    let damage_text = describe_effect(damage_effect);
    let damage_text = damage_text
        .trim()
        .trim_end_matches('.')
        .strip_suffix(" to that player")?;
    Some(format!(
        "{} each flip a coin. {damage_text} to each player whose coin comes up tails. Repeat this process until both players' coins come up heads on the same flip",
        capitalize_first(&describe_player_filter(&participants.filter))
    ))
}

pub(crate) fn describe_coin_flip_unless_payment_repeat_process(
    repeat: &crate::effects::RepeatProcessEffect,
) -> Option<String> {
    if repeat.predicate != EffectPredicate::WasDeclined {
        return None;
    }
    let branch_effects = repeat
        .effects
        .iter()
        .filter(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    let [flip_effect, win_effect, loss_effect] = branch_effects.as_slice() else {
        return None;
    };
    let flip = repeat_branch_with_id(flip_effect)?;
    let coin = structural_unwrap_render_wrappers(&flip.effect)
        .downcast_ref::<crate::effects::FlipCoinEffect>()?;
    if coin.player != PlayerFilter::You
        || coin.kind != ironsmith_core::CoinFlipKind::Called
        || coin.forced_face.is_some()
        || coin.forced_winner.is_some()
        || coin.forced_loser.is_some()
    {
        return None;
    }

    let win =
        structural_unwrap_render_wrappers(win_effect).downcast_ref::<crate::effects::IfEffect>()?;
    if win.condition != flip.id
        || win.predicate != EffectPredicate::Happened
        || !win.else_.is_empty()
    {
        return None;
    }

    let loss_result = repeat_branch_with_id(loss_effect)?;
    if loss_result.id != repeat.condition {
        return None;
    }
    let loss = structural_unwrap_render_wrappers(&loss_result.effect)
        .downcast_ref::<crate::effects::IfEffect>()?;
    if loss.condition != flip.id
        || loss.predicate != EffectPredicate::DidNotHappen
        || !loss.else_.is_empty()
    {
        return None;
    }
    let [loss_body] = loss.then.as_slice() else {
        return None;
    };
    let coordinated = structural_unwrap_render_wrappers(loss_body)
        .downcast_ref::<crate::effects::SequenceEffect>()?;
    if coordinated.surface != ironsmith_core::SequenceSurface::Coordinated {
        return None;
    }
    let [unless_effect] = coordinated.effects.as_slice() else {
        return None;
    };
    let unless_pays = structural_unwrap_render_wrappers(unless_effect)
        .downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless_pays.player != PlayerFilter::You {
        return None;
    }

    let win_text = describe_effect_list(&win.then);
    let loss_text = describe_effect(unless_effect);
    let win_text = lowercase_first(win_text.trim().trim_end_matches('.'));
    let loss_text = lowercase_first(loss_text.trim().trim_end_matches('.'));
    if win_text.is_empty() || loss_text.is_empty() {
        return None;
    }
    Some(format!(
        "Flip a coin. If you win the flip, {win_text}. If you lose the flip, {loss_text} and repeat this process"
    ))
}

pub(crate) fn describe_same_actor_draw_then_gain(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let draw =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::DrawCardsEffect>()?;
    let gain =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()?;

    let actor = choose_spec_player_filter(&gain.player)?;
    if !player_filters_refer_to_same_player(&draw.player, &actor)
        || draw.count.unhinted() != gain.amount.unhinted()
    {
        return None;
    }

    let draw_basis = describe_where_x_basis(&draw.count)?;
    let gain_basis = describe_where_x_basis(&gain.amount)?;
    if draw_basis != gain_basis {
        return None;
    }

    let subject = describe_player_filter(&actor);
    let displayed_subject = capitalize_first(&subject);
    Some(format!(
        "{displayed_subject} {} X cards and {} X life, where X is {draw_basis}",
        player_verb(&subject, "draw", "draws"),
        player_verb(&subject, "gain", "gains"),
    ))
}

/// The number a [`crate::effects::ChooseNumberEffect`] asks for: "a number
/// between 1 and 5", "a number greater than 0".
pub(crate) fn describe_choose_number_object(choose: &crate::effects::ChooseNumberEffect) -> String {
    match choose.max {
        Some(max) => format!("a number between {} and {max}", choose.min),
        None if choose.min > 0 => format!("a number greater than {}", choose.min - 1),
        None => "a number".to_string(),
    }
}

/// "Choose a nonland card name and a number greater than 0" (Mindblaze): one
/// chooser's card-name choice followed by their number choice is one
/// instruction with two objects.
pub(crate) fn describe_same_chooser_card_name_and_number(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let name =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ChooseCardNameEffect>()?;
    let number =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::ChooseNumberEffect>()?;
    if name.chooser != number.chooser {
        return None;
    }
    let name_choice = describe_effect(first);
    Some(format!(
        "{} and {}",
        name_choice.trim().trim_end_matches('.'),
        describe_choose_number_object(number)
    ))
}

pub(crate) fn describe_same_actor_gain_then_draw(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let gain = unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::GainLifeEffect>()?;
    let draw =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::DrawCardsEffect>()?;

    let actor = choose_spec_player_filter(&gain.player)?;
    if !player_filters_refer_to_same_player(&actor, &draw.player) {
        return None;
    }

    let gain_basis = describe_where_x_basis(&gain.amount);
    let draw_basis = describe_where_x_basis(&draw.count);
    let (life, cards, suffix) = match (gain_basis, draw_basis) {
        (None, None) => (
            describe_life_amount_phrase(&gain.amount),
            describe_card_count(&draw.count),
            String::new(),
        ),
        (Some(gain_basis), Some(draw_basis)) if gain_basis == draw_basis => (
            "X life".to_string(),
            "X cards".to_string(),
            format!(", where X is {gain_basis}"),
        ),
        _ => return None,
    };

    let subject = describe_player_filter(&actor);
    let displayed_subject = capitalize_first(&subject);
    Some(format!(
        "{displayed_subject} {} {life} and {} {cards}{suffix}",
        player_verb(&subject, "gain", "gains"),
        player_verb(&subject, "draw", "draws"),
    ))
}

pub(crate) fn describe_gain_life_then_scry(
    gain: &crate::effects::GainLifeEffect,
    scry: &crate::effects::ScryEffect,
) -> Option<String> {
    let crate::target::ChooseSpec::Player(gain_player) = gain.player.base() else {
        return None;
    };
    if !player_filters_refer_to_same_player(gain_player, &scry.player) {
        return None;
    }
    if !matches!(gain.amount, Value::Fixed(_) | Value::X) {
        return None;
    }

    let player = describe_player_filter(gain_player);
    let gain_clause = format!(
        "{player} {} {} life",
        player_verb(&player, "gain", "gains"),
        describe_value(&gain.amount)
    );
    if *gain_player == PlayerFilter::You {
        return Some(format!(
            "{gain_clause} and scry {}",
            describe_value(&scry.count)
        ));
    }
    Some(format!(
        "{gain_clause} and {player} {} {}",
        player_verb(&player, "scry", "scries"),
        describe_value(&scry.count)
    ))
}

pub(crate) fn describe_scry_then_draw(
    scry: &crate::effects::ScryEffect,
    draw: &crate::effects::DrawCardsEffect,
) -> Option<String> {
    if !player_filters_refer_to_same_player(&scry.player, &draw.player) {
        return None;
    }
    let scry_count = describe_where_x_basis(&scry.count)
        .map(|basis| format!("X, where X is {basis}"))
        .unwrap_or_else(|| describe_value(&scry.count));
    if scry.player == PlayerFilter::You {
        return Some(format!(
            "Scry {}, then draw {}",
            scry_count,
            describe_card_count(&draw.count)
        ));
    }

    let player = describe_player_filter(&scry.player);
    Some(format!(
        "{player} {} {}, then {} {}",
        player_verb(&player, "scry", "scries"),
        scry_count,
        player_verb(&player, "draw", "draws"),
        describe_card_count(&draw.count)
    ))
}

pub(crate) fn describe_draw_for_each_turn_history(
    draw: &crate::effects::DrawCardsEffect,
) -> Option<String> {
    let basis = describe_turn_history_for_each_basis(&draw.count)?;
    Some(format!(
        "{} a card for each {basis}",
        player_clause_lead(draw, &draw.player, "draw", "draws")
    ))
}

/// Keep a shared dynamic amount intact when a quantified player and each
/// permanent they control receive the same damage. The older generic bundle
/// surface rendered only the amount head and silently discarded its `where X`
/// clause.
pub(crate) fn describe_for_players_history_damage_and_controlled_damage(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    let [player_effect, controlled_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let player_damage = player_effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if !matches!(
        player_damage.target,
        ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    ) {
        return None;
    }

    let for_each = controlled_effect.downcast_ref::<crate::effects::ForEachObject>()?;
    let [object_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let object_effect = unwrap_basic_tag_wrappers(object_effect);
    let object_damage = object_effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if object_damage.amount != player_damage.amount
        || !matches!(object_damage.target, ChooseSpec::Iterated)
    {
        return None;
    }

    let (amount, where_x) = describe_damage_amount_clause(&player_damage.amount);
    let where_x = where_x?;
    let objects = describe_each_controlled_by_iterated(&for_each.filter)?;
    let player_filter = describe_for_each_player_filter(&for_players.filter);
    let each_player = strip_leading_article(&player_filter);
    Some(format!(
        "{} {amount} to each {each_player} and {objects}, where X is {where_x}", crate::compiled_text::render_effects::deal_lead()
    ))
}

pub(crate) fn describe_where_x_basis(value: &Value) -> Option<String> {
    if value.has_surface_hint(ValueSurfaceHint::AsYouActivateThisAbility) {
        let sampled = value
            .clone()
            .without_surface_hint(ValueSurfaceHint::AsYouActivateThisAbility);
        return describe_where_x_basis(&sampled)
            .map(|basis| format!("{basis} as you activate this ability"));
    }
    if value_prefers_equal_to(value) && !value_prefers_where_x(value) {
        return None;
    }
    if let Some(surface) = describe_explicit_where_x_surface(value) {
        return Some(surface.to_string());
    }
    // "where X is the sacrificed artifact's mana value" (Forge Armor): the
    // value's own sacrificed-object surface names the sacrificed kind.
    if let Some(kind) = value.surface_hints().iter().find_map(|hint| match hint {
        ValueSurfaceHint::SacrificedObject(kind) => Some(*kind),
        _ => None,
    }) {
        let attribute = match value.unhinted() {
            Value::ManaValueOf(_) => Some("mana value"),
            Value::PowerOf(_) => Some("power"),
            Value::ToughnessOf(_) => Some("toughness"),
            _ => None,
        };
        if let Some(attribute) = attribute {
            return Some(format!("the sacrificed {}'s {attribute}", kind.noun()));
        }
    }
    match value.unhinted() {
        Value::Count(filter) => {
            // "the number of Equipment attached to him" (Whiplash): the
            // count subject owns the pronoun host.
            if filter.attached_to_object.as_deref().is_some_and(|host| host.source)
                && filter.attached_to_player.is_none()
            {
                return Some(format!(
                    "the number of {}",
                    describe_count_filter_value_subject(filter)
                ));
            }
            let mut subject = describe_domain_union_count_filter_subject(filter)
                .or_else(|| describe_plural_number_noun_phrase(filter))
                .unwrap_or_else(|| pluralize_noun_phrase(&describe_for_each_count_filter(filter)));
            if value.has_surface_hint(ValueSurfaceHint::ExplicitAbilityNoun)
                && filter.ability_markers.len() == 1
            {
                let marker = filter.ability_markers[0].to_ascii_lowercase();
                let compact = format!("with {marker}");
                let explicit = format!(
                    "with {}",
                    with_indefinite_article(&format!("{marker} ability"))
                );
                subject = subject.replacen(&compact, &explicit, 1);
            }
            // A controller or owner phrase already scopes an object count to
            // permanents, so repeating "on the battlefield" is redundant.
            // Unscoped counts need the zone to distinguish permanents from
            // matching cards in every zone.
            let subject = if filter.zone == Some(Zone::Battlefield)
                && filter.controller.is_none()
                && filter.owner.is_none()
            {
                subject.as_str()
            } else {
                subject
                    .strip_suffix(" on the battlefield")
                    .unwrap_or(&subject)
            };
            Some(format!("the number of {subject}"))
        }
        Value::BasicLandTypesAmong(filter) => Some(format!(
            "the number of {}",
            describe_basic_land_types_among(filter)
        )),
        Value::CardTypesAmong(filter) => Some(format!(
            "the number of card types among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::PermanentTypesAmong(filter) => Some(format!(
            "the number of permanent types among {}",
            describe_count_filter_value_subject(filter)
        )),
        Value::ColorsAmong(filter) => {
            Some(format!("the number of {}", describe_colors_among(filter)))
        }
        Value::DistinctPowers(filter) => Some(format!(
            "the number of different powers among {}",
            describe_for_each_count_filter(filter)
        )),
        Value::GreatestCount(filter) => Some(format!(
            "the greatest number of {}",
            pluralize_noun_phrase(&describe_for_each_count_filter(filter))
        )),
        Value::LeastCount(filter) => Some(format!(
            "the number of {} of the player with the fewest",
            pluralize_noun_phrase(&describe_for_each_count_filter(filter))
        )),
        Value::GreatestSharedCreatureTypeCount(filter) => Some(format!(
            "the greatest number of {} that have a creature type in common",
            pluralize_noun_phrase(&describe_for_each_count_filter(filter))
        )),
        Value::TotalPower(filter) => Some(format!(
            "the total power of {}",
            describe_aggregate_filter_value_subject(filter)
        )),
        Value::TotalToughness(filter) => Some(format!(
            "the total toughness of {}",
            describe_aggregate_filter_value_subject(filter)
        )),
        Value::TotalManaValue(filter) => Some(format!(
            "the total mana value of {}",
            describe_aggregate_filter_value_subject(filter)
        )),
        Value::LifeTotalDifference(_) => Some(describe_value(value)),
        Value::CountScaled(filter, multiplier) => {
            let counted = pluralize_noun_phrase(&describe_for_each_count_filter(filter));
            Some(if *multiplier == 1 {
                format!("the number of {counted}")
            } else if *multiplier == 2 {
                format!("twice the number of {counted}")
            } else {
                format!("{multiplier} times the number of {counted}")
            })
        }
        Value::SourcePower => Some("this creature's power".to_string()),
        Value::SourceToughness => Some("this creature's toughness".to_string()),
        Value::SourceMutationCount => {
            Some("the number of times this creature has mutated".to_string())
        }
        Value::SourceDevouredCreatureCount => {
            Some("the number of creatures it devoured".to_string())
        }
        Value::PowerOf(spec) => Some(describe_dynamic_counter_basis(spec, "power")),
        Value::ToughnessOf(spec) => Some(describe_dynamic_counter_basis(spec, "toughness")),
        Value::ManaValueOf(spec) => Some(describe_dynamic_counter_basis(spec, "mana value")),
        Value::Devotion { .. } | Value::DevotionToColors { .. } | Value::DevotionToChosenColor(_) => Some(describe_value(value)),
        _ => {
            let rendered = describe_value(value);
            if value_prefers_where_x(value)
                || rendered.starts_with("the number of ")
                || rendered.starts_with("the greatest power ")
                || rendered.starts_with("the greatest toughness ")
                || rendered.starts_with("the greatest mana value ")
                || rendered.contains(" plus the number of ")
            {
                Some(rendered)
            } else {
                None
            }
        }
    }
}

pub(super) fn describe_shared_spells_cast_modal_x_basis(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() < 2 {
        return None;
    }

    let mut shared_value: Option<&Value> = None;
    for mode in &choose_mode.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let effect = unwrap_basic_tag_wrappers(effect);
        let value = if let Some(scry) = effect.downcast_ref::<crate::effects::ScryEffect>() {
            &scry.count
        } else if let Some(deal) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
            &deal.amount
        } else if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>() {
            &gain.amount
        } else {
            return None;
        };
        let value = value.unhinted();
        if !matches!(
            value,
            Value::SpellsCastThisTurn(_)
                | Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::SpellsCast { .. })
        ) {
            return None;
        }
        if let Some(existing) = shared_value {
            if existing != value {
                return None;
            }
        } else {
            shared_value = Some(value);
        }
    }

    match shared_value? {
        Value::SpellsCastThisTurn(PlayerFilter::You) => {
            Some("the number of spells you've cast this turn".to_string())
        }
        value => describe_where_x_basis(value),
    }
}

pub(crate) fn describe_deal_damage_then_gain_life(
    deal: &crate::effects::DealDamageEffect,
    gain: &crate::effects::GainLifeEffect,
) -> Option<String> {
    let where_x = if deal.amount == gain.amount {
        describe_where_x_basis(&deal.amount)
    } else if matches!(deal.amount, Value::X) {
        describe_where_x_basis(&gain.amount)
    } else if matches!(gain.amount, Value::X) {
        describe_where_x_basis(&deal.amount)
    } else {
        None
    }?;

    let target = describe_choose_spec(&deal.target);
    let player = describe_choose_spec(&gain.player);
    Some(format!(
        "{} X damage to {target} and {player} {} X life, where X is {where_x}", crate::compiled_text::render_effects::deal_lead(),
        player_verb(&player, "gain", "gains")
    ))
}

pub(super) fn deal_damage_effect_view(
    effect: &Effect,
) -> Option<&crate::effects::DealDamageEffect> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return deal_damage_effect_view(&tagged.effect);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return deal_damage_effect_view(&with_id.effect);
    }
    effect.downcast_ref::<crate::effects::DealDamageEffect>()
}

pub(super) fn describe_for_players_lose_life_then_gain_life(
    for_players: &crate::effects::ForPlayersEffect,
    gain: &crate::effects::GainLifeEffect,
) -> Option<String> {
    if for_players.filter != PlayerFilter::Opponent
        || for_players.effects.len() != 1
        || gain.player != ChooseSpec::Player(PlayerFilter::You)
    {
        return None;
    }
    let lose = for_players.effects[0].downcast_ref::<crate::effects::LoseLifeEffect>()?;
    if lose.player != ChooseSpec::Player(PlayerFilter::IteratedPlayer) || lose.amount != gain.amount
    {
        return None;
    }
    if lose.amount == Value::X {
        return Some("Each opponent loses X life and you gain X life".to_string());
    }
    let where_x = describe_where_x_basis(&lose.amount)?;
    Some(format!(
        "Each opponent loses X life and you gain X life, where X is {where_x}"
    ))
}

pub(crate) fn describe_lose_life_then_gain_life(
    lose: &crate::effects::LoseLifeEffect,
    gain: &crate::effects::GainLifeEffect,
) -> Option<String> {
    let where_x = if lose.amount == gain.amount {
        describe_where_x_basis(&lose.amount)
    } else if matches!(lose.amount, Value::X) {
        describe_where_x_basis(&gain.amount)
    } else if matches!(gain.amount, Value::X) {
        describe_where_x_basis(&lose.amount)
    } else {
        None
    }?;

    let lose_player = describe_choose_spec(&lose.player);
    let gain_player = describe_choose_spec(&gain.player);
    Some(format!(
        "{lose_player} {} X life and {gain_player} {} X life, where X is {where_x}",
        player_verb(&lose_player, "lose", "loses"),
        player_verb(&gain_player, "gain", "gains")
    ))
}

pub(super) fn is_clash_win_predicate(predicate: &EffectPredicate) -> bool {
    matches!(
        predicate,
        EffectPredicate::Value(Comparison::GreaterThan(0))
    )
}

/// Render a result-controlled clash loop from its structured repeat effect.
/// The loop predicate is the count returned by `ClashEffect`: one when the
/// resolving effect's controller wins and zero otherwise.
pub(super) fn describe_clash_repeat_process(
    repeat: &crate::effects::RepeatProcessEffect,
) -> Option<String> {
    if !is_clash_win_predicate(&repeat.predicate) {
        return None;
    }

    // Coordinated source clauses remain a singleton SequenceEffect after
    // lowering. Inspect that authored body without discarding its surface so
    // the terminal, ID-bearing clash still controls the loop.
    let body = if let [effect] = repeat.effects.as_slice()
        && let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
        && matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::Coordinated
                | ironsmith_core::SequenceSurface::Sequential
                | ironsmith_core::SequenceSurface::CommaThen
        ) {
        sequence.effects.as_slice()
    } else {
        repeat.effects.as_slice()
    };

    let (clash_index, clash) = body.iter().enumerate().find_map(|(index, effect)| {
        let with_id = wrapped_with_id(effect)?;
        (with_id.id == repeat.condition)
            .then(|| {
                with_id
                    .effect
                    .downcast_ref::<crate::effects::ClashEffect>()
                    .map(|clash| (index, clash))
            })
            .flatten()
    })?;
    if clash.descriptive || clash_index + 1 != body.len() {
        return None;
    }

    let clash_text = match clash.opponent_mode {
        crate::effects::ClashOpponentMode::AnyOpponent => "Clash with an opponent",
        crate::effects::ClashOpponentMode::TargetOpponent => "Clash with target opponent",
        crate::effects::ClashOpponentMode::DefendingPlayer => "Clash with defending player",
    };
    let mut setup = describe_effect_list(&body[..clash_index]);
    setup = setup.trim().trim_end_matches('.').to_string();
    if setup.is_empty() {
        return Some(format!("{clash_text}. If you win, repeat this process"));
    }

    if setup.starts_with("Lose ")
        && body.first().is_some_and(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::LoseLifeEffect>()
                .is_some_and(|lose| lose.player == ChooseSpec::Player(PlayerFilter::You))
        })
    {
        setup = format!("You {}", lowercase_first(&setup));
    }

    Some(format!(
        "{setup}, then {}. If you win, repeat this process",
        lowercase_first(clash_text)
    ))
}

fn linked_result_actor(effect: &Effect) -> Option<PlayerFilter> {
    let effect = linked_result_setup_effect(effect);
    if let Some(discard) = effect.downcast_ref::<crate::effects::DiscardEffect>() {
        return Some(discard.player.clone());
    }
    if let Some(sacrifice) = sacrifice_view(effect) {
        return Some(sacrifice.player.clone());
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayManaEffect>() {
        return choose_spec_player_filter(&pay.player);
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayLifeEffect>() {
        return choose_spec_player_filter(&pay.player);
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayAnyEnergyEffect>() {
        return choose_spec_player_filter(&pay.player);
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayAnyLifeEffect>() {
        return choose_spec_player_filter(&pay.player);
    }
    // "Turn this creature face up. If you can't, exile it" (Etrata, Deadly
    // Fugitive): the ability's controller turns its source face up.
    if effect.downcast_ref::<crate::effects::TurnFaceUpEffect>().is_some() {
        return Some(PlayerFilter::You);
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) {
        return Some(
            move_to_zone
                .actor_surface
                .clone()
                .unwrap_or(PlayerFilter::You),
        );
    }
    // "Target opponent gains control of target nonland permanent you
    // control. If they do, you draw three cards." (Rules of Acquisition):
    // the control change reports the gaining player's result.
    if let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && apply.modification.is_none()
        && apply.additional_modifications.is_empty()
        && let [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(player)] =
            apply.runtime_modifications.as_slice()
    {
        return Some(player.clone());
    }
    if effect
        .downcast_ref::<crate::effects::ReturnToHandEffect>()
        .is_some()
    {
        return Some(PlayerFilter::You);
    }
    if effect
        .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
        .is_some()
    {
        return Some(PlayerFilter::You);
    }
    effect
        .downcast_ref::<crate::effects::ExileEffect>()
        .map(|_| PlayerFilter::You)
}

/// View the executable action behind a result-producing setup while retaining
/// its typed identity. Sentence lowering can preserve an authored clause as a
/// singleton sequence; that boundary is presentation metadata, not a distinct
/// action for an immediately linked `IfEffect` or reflexive trigger.
/// "this creature deals 3 damage to you unless you discard a card. If it
/// deals damage to you this way, ...": the linked setup damages only you.
fn linked_setup_is_damage_to_you(effect: &Effect) -> bool {
    let effect = linked_result_setup_effect(effect);
    let effects = if let Some(unless) = effect.downcast_ref::<crate::effects::UnlessActionEffect>()
    {
        unless.effects.as_slice()
    } else if let Some(unless) = effect.downcast_ref::<crate::effects::UnlessPaysEffect>() {
        // "deals 5 damage to you unless you sacrifice a creature" (Minion of
        // Leshrac) lowers the sacrifice as a payment.
        unless.effects.as_slice()
    } else {
        std::slice::from_ref(effect)
    };
    matches!(effects, [only] if structural_unwrap_render_wrappers(only)
        .downcast_ref::<crate::effects::DealDamageEffect>()
        .is_some_and(|damage| matches!(
            damage.target.base(),
            ChooseSpec::Player(PlayerFilter::You) | ChooseSpec::SourceController
        )))
}

fn linked_result_setup_effect(effect: &Effect) -> &Effect {
    let effect = structural_unwrap_render_wrappers(effect);
    let effect = unwrap_singleton_sequence_member(effect);
    structural_unwrap_render_wrappers(effect)
}

fn target_sacrifice_followup_uses_target_controller(effect: &Effect, followups: &[Effect]) -> bool {
    if structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()
        .is_none()
    {
        return false;
    }
    let Some(consult) = followups
        .first()
        .map(structural_unwrap_render_wrappers)
        .and_then(|effect| effect.downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>())
    else {
        return false;
    };
    matches!(
        consult.player,
        PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target)
            | PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Target)
    )
}

/// A linked optional characteristic change can be followed by another
/// characteristic change to that same source ("If you do, it isn't an
/// Equipment").  The shared source target is the structural antecedent for
/// `it`; retaining the standalone source noun in the result branch loses that
/// authored link.
fn describe_linked_source_subtype_removal_branch(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::Happened)
        || !if_effect.else_.is_empty()
    {
        return None;
    }
    let may =
        linked_result_setup_effect(&with_id.effect).downcast_ref::<crate::effects::MayEffect>()?;
    let [setup_effect] = may.effects.as_slice() else {
        return None;
    };
    let setup = structural_unwrap_render_wrappers(setup_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let [result_effect] = if_effect.then.as_slice() else {
        return None;
    };
    let result = structural_unwrap_render_wrappers(result_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if setup.target != result.target
        || !matches!(result.target, crate::continuous::EffectTarget::Source)
    {
        return None;
    }
    let crate::continuous::Modification::RemoveSubtypes(subtypes) = result.modification.as_ref()?
    else {
        return None;
    };
    if subtypes.is_empty() {
        return None;
    }
    let descriptor = join_with_or(
        &subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    );
    Some(format!("it isn't {}", with_indefinite_article(&descriptor)))
}

/// The trailing optional clause of a coordinated two-player sequence whose
/// decider is a different player than the leading clause's actor.
fn terminal_coordinated_sequence_may(effect: &Effect) -> Option<&crate::effects::MayEffect> {
    let sequence = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::SequenceEffect>()?;
    if !sequence.surface.is_coordinated() || sequence.effects.len() < 2 {
        return None;
    }
    let (last, leading) = sequence.effects.split_last()?;
    if leading.iter().any(|effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::MayEffect>()
            .is_some()
    }) {
        return None;
    }
    let may = structural_unwrap_render_wrappers(last).downcast_ref::<crate::effects::MayEffect>()?;
    // Only a non-controller decider changes the surfaced pronoun.
    (!matches!(may.decider, None | Some(PlayerFilter::You))).then_some(may)
}

fn linked_result_player_pronoun(player: &PlayerFilter) -> &'static str {
    if *player == PlayerFilter::You {
        "you"
    } else {
        "they"
    }
}

fn describe_linked_action_result_condition(
    effect: &Effect,
    predicate: &EffectPredicate,
) -> Option<String> {
    let effect = linked_result_setup_effect(effect);
    // "remove a +1/+1 counter from it instead. If you do, untap it"
    // (Bewitching Leechcraft): the removal is the controller's own action.
    if effect.downcast_ref::<crate::effects::RemoveCountersEffect>().is_some()
        && matches!(predicate, EffectPredicate::Happened)
    {
        return Some("If you do".to_string());
    }
    if let Some(unless_pays) = effect.downcast_ref::<crate::effects::UnlessPaysEffect>() {
        let who = linked_result_player_pronoun(&unless_pays.player);
        return match predicate {
            EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined => {
                Some(format!("If {who} do"))
            }
            EffectPredicate::Happened => Some(format!("If {who} don't")),
            _ => None,
        };
    }

    // "If you don't or can't make an exchange, ..." (Gilded Drake): an
    // exchange of control fails when a target is absent or illegal.
    if effect
        .downcast_ref::<crate::effects::ExchangeControlEffect>()
        .is_some()
        && matches!(predicate, EffectPredicate::DidNotHappen)
    {
        return Some("If you don't or can't make an exchange".to_string());
    }
    // "If you do, create a token that's a copy of that creature. If you
    // didn't create a token this way, ..." (Springheart Nantuko): a negated
    // result of a gated token creation names that creation.
    if let Some(gate) = effect.downcast_ref::<crate::effects::IfEffect>()
        && matches!(predicate, EffectPredicate::DidNotHappen)
        && gate.else_.is_empty()
        && let [created] = gate.then.as_slice()
    {
        let created = structural_unwrap_render_wrappers(created);
        let creates_token = created
            .downcast_ref::<crate::effects::CreateTokenCopyEffect>()
            .is_some()
            || created
                .downcast_ref::<crate::effects::CreateTokenEffect>()
                .is_some();
        if creates_token {
            return Some("If you didn't create a token this way".to_string());
        }
    }
    // "that creature's controller chooses a creature ... If the player
    // does, ... If they don't, ..." (Takklemaggot): a choice made by another
    // player reports that player's result.
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && choose.chooser != PlayerFilter::You
    {
        return match predicate {
            EffectPredicate::Happened | EffectPredicate::Chosen => {
                Some("If the player does".to_string())
            }
            EffectPredicate::DidNotHappen => Some("If they don't".to_string()),
            _ => None,
        };
    }
    // "<player> may cast a spell from their hand without paying its mana
    // cost. If they do, ... If they don't, ..." (Cmdr. Troi): the offered
    // cast reports whether its player cast a spell.
    if let Some(offer) =
        effect.downcast_ref::<crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>()
    {
        let who = linked_result_player_pronoun(&offer.player);
        return match predicate {
            EffectPredicate::Happened => Some(format!("If {who} do")),
            EffectPredicate::DidNotHappen => Some(format!("If {who} don't")),
            _ => None,
        };
    }
    let actor = linked_result_actor(effect)?;
    let who = linked_result_player_pronoun(&actor);
    if effect
        .downcast_ref::<crate::effects::PayManaEffect>()
        .is_some()
        || effect
            .downcast_ref::<crate::effects::PayLifeEffect>()
            .is_some()
        || effect
            .downcast_ref::<crate::effects::PayAnyEnergyEffect>()
            .is_some()
        || effect
            .downcast_ref::<crate::effects::PayAnyLifeEffect>()
            .is_some()
    {
        return match predicate {
            EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined => {
                Some(format!("If {who} don't"))
            }
            EffectPredicate::Happened | EffectPredicate::Chosen => Some(format!("If {who} do")),
            _ => None,
        };
    }
    match predicate {
        EffectPredicate::DidNotHappen => Some(format!("If {who} can't")),
        EffectPredicate::Happened | EffectPredicate::Chosen => Some(format!("If {who} do")),
        _ => None,
    }
}

fn describe_may_result_condition(may: &crate::effects::MayEffect, accepted: bool) -> String {
    let who = may
        .decider
        .as_ref()
        .map(describe_player_filter)
        .unwrap_or_else(|| "you".to_string());
    match may.decider.as_ref() {
        None | Some(PlayerFilter::You) => {
            if accepted {
                "If you do".to_string()
            } else {
                "If you don't".to_string()
            }
        }
        Some(PlayerFilter::Target(inner)) if matches!(inner.as_ref(), PlayerFilter::Opponent) => {
            if accepted {
                "If they do".to_string()
            } else {
                "If they don't".to_string()
            }
        }
        // "that player may pay {1} for each artifact they control. If they
        // don't, ..." (Overencumbered): the enchanted player was just named.
        // "Its owner may put it on top of their library. If they do, ..."
        // (Clash of Elements): the owner was just named by the may clause.
        Some(PlayerFilter::OwnerOf(_)) => {
            if accepted {
                "If they do".to_string()
            } else {
                "If they don't".to_string()
            }
        }
        Some(PlayerFilter::TaggedPlayer(tag)) if tag.as_str() == "enchanted" => {
            if accepted {
                "If they do".to_string()
            } else {
                "If they don't".to_string()
            }
        }
        // "that attacking player may discard a card. If the player does,
        // they draw a card." (Curse of Chaos)
        Some(PlayerFilter::Attacking) => {
            if accepted {
                "If the player does".to_string()
            } else {
                "If they don't".to_string()
            }
        }
        // "that player may pay {R}{R} or 2 life. If they do, ..." (Emberwilde
        // Djinn): the iterated player already reads as a pronoun.
        Some(PlayerFilter::IteratedPlayer)
            if ironsmith_core::filter_model::iterated_player_reads_as_pronoun() =>
        {
            if accepted {
                "If they do".to_string()
            } else {
                "If they don't".to_string()
            }
        }
        // "Defending player may pay {4}. If that player doesn't, ...": the
        // decider was just named by the preceding may clause.
        Some(PlayerFilter::Defending) => {
            if accepted {
                "If that player does".to_string()
            } else {
                "If that player doesn't".to_string()
            }
        }
        _ => {
            if accepted {
                format!("If {who} does")
            } else {
                format!("If {who} doesn't")
            }
        }
    }
}

/// The non-taken branch of these exact result-producing actions has an
/// explicit, structurally provable condition. Other setup/predicate pairs do
/// not imply an authored inverse clause and retain the generic `Otherwise`.
pub(crate) fn describe_explicit_alternative_result_condition(
    effect: &Effect,
    predicate: &EffectPredicate,
) -> Option<String> {
    if result_setup_coin_flip(effect).is_some_and(|flip| flip.player == PlayerFilter::You)
    {
        return match predicate {
            EffectPredicate::Happened => Some("If you lose the flip".to_string()),
            EffectPredicate::DidNotHappen => Some("If you win the flip".to_string()),
            _ => None,
        };
    }
    if let Some(choose) = linked_result_setup_effect(effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && choose.chooser != PlayerFilter::You
    {
        return match predicate {
            EffectPredicate::Happened | EffectPredicate::Chosen => {
                Some("If they don't".to_string())
            }
            EffectPredicate::DidNotHappen => Some("If the player does".to_string()),
            _ => None,
        };
    }
    if let Some(offer) = linked_result_setup_effect(effect)
        .downcast_ref::<crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>()
    {
        let who = linked_result_player_pronoun(&offer.player);
        return match predicate {
            EffectPredicate::Happened => Some(format!("If {who} don't")),
            EffectPredicate::DidNotHappen => Some(format!("If {who} do")),
            _ => None,
        };
    }
    let may = effect.downcast_ref::<crate::effects::MayEffect>()?;
    match predicate {
        EffectPredicate::Happened | EffectPredicate::Chosen => {
            Some(describe_may_result_condition(may, false))
        }
        EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined => {
            Some(describe_may_result_condition(may, true))
        }
        _ => None,
    }
}

fn describe_bounded_x_payment_draw_branch(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::Happened)
        || !if_effect.else_.is_empty()
    {
        return None;
    }
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    let [payment] = may.effects.as_slice() else {
        return None;
    };
    let payment =
        unwrap_basic_tag_wrappers(payment).downcast_ref::<crate::effects::PayManaEffect>()?;
    if payment.x_maximum.is_none() || describe_choose_spec(&payment.player) != "you" {
        return None;
    }
    let [draw] = if_effect.then.as_slice() else {
        return None;
    };
    let draw = unwrap_basic_tag_wrappers(draw).downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if draw.player != PlayerFilter::You
        || !matches!(draw.count.unhinted(), Value::EffectValue(id) if *id == with_id.id)
    {
        return None;
    }
    Some("Draw X cards".to_string())
}

pub(crate) fn describe_unless_payer_tap_controlled_set_and_empty_mana(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::Happened)
        || !if_effect.else_.is_empty()
    {
        return None;
    }
    let payer_result_tag = with_id
        .effect
        .downcast_ref::<crate::effects::TaggedEffect>()
        .map(|tagged| &tagged.tag);
    let unless_pays = structural_unwrap_render_wrappers(&with_id.effect)
        .downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if !matches!(
        &unless_pays.player,
        PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target)
            | PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Target)
    ) {
        return None;
    }

    let [branch] = if_effect.then.as_slice() else {
        return None;
    };
    let sequence =
        unwrap_basic_tag_wrappers(branch).downcast_ref::<crate::effects::SequenceEffect>()?;
    if !matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction { .. }
            | ironsmith_core::SequenceSurface::Coordinated
    ) {
        return None;
    }
    let [capture_effect, tap_effect, empty_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let capture = unwrap_basic_tag_wrappers(capture_effect)
        .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let tap = unwrap_basic_tag_wrappers(tap_effect).downcast_ref::<crate::effects::TapEffect>()?;
    let empty = unwrap_basic_tag_wrappers(empty_effect)
        .downcast_ref::<crate::effects::EmptyManaPoolEffect>()?;

    let Some(
        controller @ PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Tagged(actor_tag)),
    ) = capture.filter.controller.as_ref()
    else {
        return None;
    };
    let ChooseSpec::All(tap_filter) = tap.target.base() else {
        return None;
    };
    if tap_filter != &capture.filter
        || &empty.player != controller
        || payer_result_tag.is_some_and(|payer_tag| payer_tag != actor_tag)
    {
        return None;
    }

    let mut subject_filter = capture.filter.clone();
    subject_filter.controller = None;
    subject_filter.zone = None;
    let subject = pluralize_noun_phrase(&subject_filter.description());
    Some(format!(
        "If that player doesn't, they tap all {subject} they control and lose all unspent mana"
    ))
}

/// The registration is conditional on the optional cast solely to acquire
/// the cast spell's tag. Its own "If that spell would ..." already names the
/// complete condition; repeating the outer result gate invents a second one.
fn describe_cast_result_zone_replacement(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || if_effect.predicate != EffectPredicate::Happened
        || !if_effect.else_.is_empty()
        || if_effect.per_player_result
        || if_effect.prior_result_replacement_surface
    { return None; }
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.decider != Some(PlayerFilter::You)
        || may.fallback != crate::decision::FallbackStrategy::Decline
        || may.pay_as_cost
    { return None; }
    let [cast_effect] = may.effects.as_slice() else { return None; };
    let tagged = cast_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    if !tagged.outcome_only
        || tagged.effect.downcast_ref::<crate::effects::CastTaggedEffect>().is_none()
    { return None; }
    let [replacement_effect] = if_effect.then.as_slice() else { return None; };
    let replacement = replacement_effect
        .downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()?;
    if replacement.from_zone != Some(Zone::Stack)
        || replacement.to_zone != Some(Zone::Graveyard)
        || replacement.replacement_zone != Zone::Exile
        || replacement.mode != crate::effects::ReplacementApplyMode::OneShot
        || replacement.cause_filter.is_some()
        || replacement.require_cause_source_match
        || replacement.link_exiled_to_source
        || replacement.cast_this_way_surface
        || replacement.those_spells_surface
        || !matches!(replacement.filter.tagged_constraints.as_slice(), [constraint]
            if constraint.tag == tagged.tag
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
    { return None; }
    let mut bare = replacement.filter.clone();
    bare.tagged_constraints.clear();
    if bare != ObjectFilter::spell()
        && bare != ObjectFilter::spell().owned_by(PlayerFilter::You)
    { return None; }
    let text = describe_effect(replacement_effect);
    text.starts_with("If ").then_some(text)
}

/// "You may discard a card. If you do, draw two cards." (Abandon
/// Attachments): an "If you do" branch whose first instruction is your own
/// draw or discard continues the actor already named by the condition, so
/// the instruction is imperative. The draw and discard renderers lead with
/// the player subject; this branch owns the voice and drops it.
pub(crate) fn if_you_do_branch_text(then: &[Effect], then_text: String) -> String {
    // The instruction that opens the branch: the first effect of a
    // coordinated sequence, and for a conditional instruction ("discard a
    // card unless ...", "draw a card. If ..., draw two cards instead") the
    // first effect of every branch it can take.
    fn leads_with_your_card_action(effects: &[Effect]) -> bool {
        let Some(first) = effects.first().map(unwrap_basic_tag_wrappers) else {
            return false;
        };
        if let Some(sequence) = first.downcast_ref::<crate::effects::SequenceEffect>() {
            return leads_with_your_card_action(&sequence.effects);
        }
        if let Some(conditional) = first.downcast_ref::<crate::effects::ConditionalEffect>() {
            let branches = [&conditional.if_true, &conditional.if_false];
            return branches.iter().any(|branch| !branch.is_empty())
                && branches
                    .iter()
                    .filter(|branch| !branch.is_empty())
                    .all(|branch| leads_with_your_card_action(branch));
        }
        first
            .downcast_ref::<crate::effects::DrawCardsEffect>()
            .is_some_and(|draw| draw.player == PlayerFilter::You)
            || first
                .downcast_ref::<crate::effects::DiscardEffect>()
                .is_some_and(|discard| discard.player == PlayerFilter::You)
            || first
                .downcast_ref::<crate::effects::DiscardHandEffect>()
                .is_some_and(|discard| discard.player == PlayerFilter::You)
    }
    if !leads_with_your_card_action(then) {
        return then_text;
    }
    match then_text
        .strip_prefix("you ")
        .or_else(|| then_text.strip_prefix("You "))
    {
        Some(rest) if rest.starts_with("draw ") || rest.starts_with("discard ") => {
            rest.to_string()
        }
        _ => then_text,
    }
}

pub(crate) fn describe_with_id_if_clause(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    // A per-player search result is correlated with search events, not with
    // the generic action/count outcome used by the "if a player does" surface.
    if if_effect.per_player_result && if_effect.predicate == EffectPredicate::SearchedLibrary {
        return None;
    }
    if if_effect.condition != with_id.id {
        return None;
    }
    if let Some(text) = describe_cast_result_zone_replacement(with_id, if_effect) {
        return Some(text);
    }

    if let Some(compact) = describe_declined_may_mill_then_damage(with_id, if_effect) {
        return Some(compact);
    }
    if let Some(compact) = describe_removed_counters_then_exile_by_mana_value(with_id, if_effect) {
        return Some(compact);
    }
    if let Some(compact) =
        describe_unless_payer_tap_controlled_set_and_empty_mana(with_id, if_effect)
    {
        return Some(compact);
    }
    // "Then if any player pays {2}, discard three cards." (Rhystic Scrying):
    // a bare payment offer whose only consequence is gated on its payment.
    if let Some(unless_pays) = with_id.effect.downcast_ref::<crate::effects::UnlessPaysEffect>()
        && unless_pays.effects.is_empty()
        && if_effect.predicate == EffectPredicate::WasDeclined
        && if_effect.else_.is_empty()
        && !if_effect.then.is_empty()
    {
        let offer = describe_effect(&with_id.effect);
        if let Some(payment) = offer.trim().trim_end_matches('.').strip_prefix("unless ") {
            let then_text = describe_effect_list(&if_effect.then);
            let then_text = then_text.trim().trim_end_matches('.');
            if !then_text.is_empty() {
                return Some(format!("If {payment}, {}", lowercase_first(then_text)));
            }
        }
    }

    // A gate nested inside the identical gate ("If you do, if you did, ...")
    // adds nothing; render its consequence directly.
    let flattened_if;
    let if_effect = if if_effect.then.iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::IfEffect>()
            .is_some_and(|inner| {
                inner.condition == if_effect.condition
                    && inner.predicate == if_effect.predicate
                    && inner.else_.is_empty()
            })
    }) {
        let mut flattened = if_effect.clone();
        flattened.then = if_effect
            .then
            .iter()
            .flat_map(|effect| match effect.downcast_ref::<crate::effects::IfEffect>() {
                Some(inner)
                    if inner.condition == if_effect.condition
                        && inner.predicate == if_effect.predicate
                        && inner.else_.is_empty() =>
                {
                    inner.then.clone()
                }
                _ => vec![effect.clone()],
            })
            .collect();
        flattened_if = flattened;
        &flattened_if
    } else {
        if_effect
    };
    let setup_is_coin_flip = result_setup_coin_flip(&with_id.effect).is_some();
    // The result gate continues the controller's instructions: "If you do,
    // choose a creature".
    let setup_is_yours = !another_player_acts()
        && !another_player_acts_in(&with_id.effect)
        && (implied_controller_clause_leaf(&with_id.effect).is_some()
            || with_id
                .effect
                .downcast_ref::<crate::effects::MayEffect>()
                .is_some_and(|may| matches!(may.decider, None | Some(PlayerFilter::You))));
    let then_leaf = setup_is_yours
        .then(|| leading_controller_consequence_leaf(&if_effect.then))
        .flatten();
    // After another player's action or choice the branch's opening draw of
    // yours keeps its subject: "If they don't, you draw a card".
    let restated_draw = (!setup_is_yours)
        .then(|| leading_draw_clause_leaf(&if_effect.then))
        .flatten()
        .into_iter()
        .collect::<Vec<_>>();
    // "that player may pay 2 life. If they don't, they return ..."
    // (Umbilicus): once the iterated player reads as a pronoun, the branch of
    // the optional action they took or declined names them as "they".
    let iterated_decider = ironsmith_core::filter_model::iterated_player_reads_as_pronoun()
        && linked_result_setup_effect(&with_id.effect)
            .downcast_ref::<crate::effects::MayEffect>()
            .is_some_and(|may| may.decider == Some(PlayerFilter::IteratedPlayer));
    let branch_subject = |render: &mut dyn FnMut() -> String| -> String {
        if iterated_decider {
            ironsmith_core::filter_model::with_iterated_player_subject_pronoun(render)
        } else {
            render()
        }
    };
    let then_text = branch_subject(&mut || with_restated_controller_clauses(restated_draw.clone(), || with_implied_controller_clause(then_leaf, || describe_linked_source_subtype_removal_branch(with_id, if_effect)
        .or_else(|| describe_destroy_then_token_with_destroyed_stats_branch(with_id, if_effect))
        .or_else(|| describe_bounded_x_payment_draw_branch(with_id, if_effect))
        .or_else(|| {
            setup_is_coin_flip
                .then(|| describe_coin_flip_outcome_branch(&if_effect.then))
                .flatten()
        })
        .or_else(|| describe_conditional_branch_effect_list(&if_effect.then))
        .unwrap_or_else(|| describe_result_branch_effect_list(&if_effect.then)))));
    let restated_else_draw = (!setup_is_yours)
        .then(|| leading_draw_clause_leaf(&if_effect.else_))
        .flatten()
        .into_iter()
        .collect::<Vec<_>>();
    let else_text = branch_subject(&mut || {
        with_restated_controller_clauses(restated_else_draw.clone(), || {
            describe_effect_list(&if_effect.else_)
        })
    });

    let condition = if with_id
        .effect
        .downcast_ref::<crate::effects::ClashEffect>()
        .is_some()
    {
        if is_clash_win_predicate(&if_effect.predicate) {
            "If you win".to_string()
        } else if matches!(if_effect.predicate, EffectPredicate::DidNotHappen) {
            "Otherwise".to_string()
        } else {
            format!("If {}", describe_effect_predicate(&if_effect.predicate))
        }
    } else if with_id
        .effect
        .downcast_ref::<crate::effects::ForPlayersEffect>()
        .and_then(|for_players| for_players.effects.first())
        .and_then(|effect| effect.downcast_ref::<crate::effects::TaggedEffect>())
        .and_then(|tagged| tagged.effect.downcast_ref::<crate::effects::MillEffect>())
        .is_some()
        && matches!(if_effect.predicate, EffectPredicate::Happened)
    {
        "When one or more cards are milled this way".to_string()
    } else if effect_moves_object_to_exile(&with_id.effect)
        && matches!(if_effect.predicate, EffectPredicate::Happened)
        && is_reflexive_choose_one_followup(if_effect, &then_text)
    {
        "When you do".to_string()
    } else if let Some(may) = terminal_coordinated_sequence_may(&with_id.effect)
        && matches!(
            if_effect.predicate,
            EffectPredicate::Happened | EffectPredicate::Chosen
        )
    {
        // "you draw a card and that player may draw a card. If they do"
        // (Willie Lumpkin): a sequence reports its terminal outcome, so the
        // result belongs to the trailing optional clause's decider.
        if matches!(may.decider, None | Some(PlayerFilter::You)) {
            "If you do".to_string()
        } else {
            "If they do".to_string()
        }
    } else if let Some(condition) =
        describe_linked_action_result_condition(&with_id.effect, &if_effect.predicate)
    {
        condition
    } else if matches!(if_effect.predicate, EffectPredicate::Happened)
        && target_sacrifice_followup_uses_target_controller(&with_id.effect, &if_effect.then)
    {
        "If the player does".to_string()
    } else if matches!(if_effect.predicate, EffectPredicate::DealtDamageToPlayer) {
        if linked_setup_is_damage_to_you(&with_id.effect) {
            "If it deals damage to you this way".to_string()
        } else {
            "If a player is dealt damage this way".to_string()
        }
    } else if with_id
        .effect
        .downcast_ref::<crate::effects::DiscardEffect>()
        .is_some_and(|discard| discard.player == PlayerFilter::DamagedPlayer)
        && matches!(if_effect.predicate, EffectPredicate::Happened)
    {
        "If the player does".to_string()
    } else if let Some(may) =
        linked_result_setup_effect(&with_id.effect).downcast_ref::<crate::effects::MayEffect>()
    {
        if let Some(condition) = describe_may_have_source_deal_damage_condition(may, if_effect) {
            condition
        } else {
            match if_effect.predicate {
                EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined => {
                    describe_may_result_condition(may, false)
                }
                EffectPredicate::Happened | EffectPredicate::Chosen => {
                    describe_may_result_condition(may, true)
                }
                _ => format!("If {}", describe_effect_predicate(&if_effect.predicate)),
            }
        }
    } else if let Some(for_players) = with_id
        .effect
        .downcast_ref::<crate::effects::ForPlayersEffect>()
    {
        if for_players.starting_with_controller && for_players.stop_after_first_happened {
            // "If a player does either" (Worms of the Earth): each player's
            // optional action is a pick between two alternatives.
            let either = matches!(for_players.effects.as_slice(), [only]
                if only
                    .downcast_ref::<crate::effects::MayEffect>()
                    .is_some_and(|may| matches!(may.effects.as_slice(), [choice]
                        if choice
                            .downcast_ref::<crate::effects::ChooseModeEffect>()
                            .is_some_and(|choose| choose.modes.len() == 2
                                && choose.max == Value::Fixed(1)))));
            match if_effect.predicate {
                EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined => {
                    "If no one does".to_string()
                }
                EffectPredicate::Happened | EffectPredicate::Chosen if either => {
                    "If a player does either".to_string()
                }
                EffectPredicate::Happened | EffectPredicate::Chosen => {
                    "If a player does".to_string()
                }
                _ => format!("If {}", describe_effect_predicate(&if_effect.predicate)),
            }
        } else if for_players.effects.len() == 1
            && for_players.effects[0]
                .downcast_ref::<crate::effects::MayEffect>()
                .is_some()
        {
            let who = describe_for_each_player_filter(&for_players.filter);
            match if_effect.predicate {
                EffectPredicate::DidNotHappen => format!("If {who} doesn't"),
                _ => format!("If {who} does"),
            }
        } else {
            match if_effect.predicate {
                EffectPredicate::Happened => "If you do".to_string(),
                EffectPredicate::HappenedNotReplaced => {
                    "If it happened and wasn't replaced".to_string()
                }
                _ => format!("If {}", describe_effect_predicate(&if_effect.predicate)),
            }
        }
    } else if let Some(roll_die) = with_id
        .effect
        .downcast_ref::<crate::effects::RollDieEffect>()
    {
        if let EffectPredicate::Value(cmp) = &if_effect.predicate {
            let player = describe_player_filter(&roll_die.player);
            let result_text = describe_roll_result_comparison(cmp)?;
            let verb = player_verb(&player, "roll", "rolls");
            if matches!(cmp, Comparison::Equal(_)) {
                format!("If the result is {result_text}")
            } else if player == "you" {
                format!("If you roll {result_text}")
            } else {
                format!("If {player} {verb} {result_text}")
            }
        } else {
            format!("If {}", describe_effect_predicate(&if_effect.predicate))
        }
    } else if let Some(repeat) = with_id
        .effect
        .downcast_ref::<crate::effects::RepeatEffectsEffect>()
    {
        if let EffectPredicate::Value(cmp) = &if_effect.predicate {
            if repeat.effects.len() == 1
                && let Some(roll_die) =
                    repeat.effects[0].downcast_ref::<crate::effects::RollDieEffect>()
            {
                let player = describe_player_filter(&roll_die.player);
                let result_text = describe_roll_result_comparison(cmp)?;
                let verb = player_verb(&player, "roll", "rolls");
                if matches!(cmp, Comparison::Equal(_)) {
                    format!("If the result is {result_text}")
                } else if player == "you" {
                    format!("If you roll {result_text}")
                } else {
                    format!("If {player} {verb} {result_text}")
                }
            } else {
                format!("If {}", describe_effect_predicate(&if_effect.predicate))
            }
        } else {
            format!("If {}", describe_effect_predicate(&if_effect.predicate))
        }
    } else if setup_is_coin_flip {
        match if_effect.predicate {
            EffectPredicate::Happened => "If you win the flip".to_string(),
            EffectPredicate::DidNotHappen => "If you lose the flip".to_string(),
            _ => format!("If {}", describe_effect_predicate(&if_effect.predicate)),
        }
    } else if effect_moves_object_to_exile(&with_id.effect)
        && matches!(if_effect.predicate, EffectPredicate::Happened)
    {
        if then_text.contains("except it's a ") {
            "If you exiled a card this way".to_string()
        } else {
            "If you do".to_string()
        }
    } else if let EffectPredicate::ExcessDamageDealtToObjectMatching(filter) = &if_effect.predicate
        && *filter == ObjectFilter::permanent()
    {
        "If excess damage was dealt to a permanent this way".to_string()
    } else if let Some(target) = excess_damage_condition_target_from_effect(&with_id.effect)
        && matches!(
            if_effect.predicate,
            EffectPredicate::ExcessDamageDealt
                | EffectPredicate::ExcessDamageDealtToObjectMatching(_)
        )
    {
        format!("If excess damage was dealt to {target} this way")
    } else {
        match if_effect.predicate {
            EffectPredicate::Happened => "If you do".to_string(),
            EffectPredicate::HappenedNotReplaced => {
                let destroyed_noun = unwrap_basic_tag_wrappers(&with_id.effect)
                    .downcast_ref::<crate::effects::DestroyEffect>()
                    .and_then(|destroy| destroyed_target_reference_noun(&destroy.spec));
                if let Some(noun) = destroyed_noun {
                    format!("If that {noun} dies this way")
                } else {
                    "If it happened and wasn't replaced".to_string()
                }
            }
            _ => format!("If {}", describe_effect_predicate(&if_effect.predicate)),
        }
    };

    let then_text =
        if let Some(compact) = describe_unless_damage_paid_followup_branch(with_id, if_effect) {
            compact
        } else if matches!(condition.as_str(), "If you do" | "If you don't") {
            strip_redundant_where_x_suffix_after_setup(then_text, &with_id.effect, &if_effect.then)
        } else {
            then_text
        };
    // "If it deals damage to you this way, tap it." (Mishra's War Machine)
    let then_text = if condition == "If it deals damage to you this way"
        && matches!(
            then_text.trim_end_matches('.').to_ascii_lowercase().as_str(),
            "tap this creature" | "tap this permanent"
        ) {
        "tap it".to_string()
    } else {
        then_text
    };
    let then_text = if condition == "If the player does" {
        then_text
            .strip_prefix("That player ")
            .or_else(|| then_text.strip_prefix("that player "))
            .or_else(|| then_text.strip_prefix("The attacking player "))
            .or_else(|| then_text.strip_prefix("the attacking player "))
            .map(|rest| {
                let rest = normalize_you_verb_phrase(rest);
                format!("they {rest}")
            })
            .unwrap_or(then_text)
    } else {
        then_text
    };
    let then_text = if condition == "If you do" {
        if_you_do_branch_text(&if_effect.then, then_text)
    } else {
        then_text
    };
    if else_text.is_empty() {
        Some(format!("{condition}, {}", lowercase_first(&then_text)))
    } else if let Some(alternative_condition) =
        describe_explicit_alternative_result_condition(&with_id.effect, &if_effect.predicate)
    {
        Some(format!(
            "{condition}, {}. {alternative_condition}, {}",
            lowercase_first(&then_text),
            lowercase_first(&else_text)
        ))
    } else {
        Some(format!(
            "{condition}, {}. Otherwise, {}",
            lowercase_first(&then_text),
            lowercase_first(&else_text)
        ))
    }
}

fn describe_destroy_then_token_with_destroyed_stats_branch(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    // "If that creature dies this way" (Kalitas) gates on the same
    // destruction as a plain "If you do".
    let died_this_way = matches!(
        &if_effect.predicate,
        EffectPredicate::PriorEffectResult(surface)
            if surface.action == crate::effect::PriorEffectAction::Died && !surface.negated
    );
    if if_effect.condition != with_id.id
        || !(matches!(if_effect.predicate, EffectPredicate::HappenedNotReplaced) || died_this_way)
        || !if_effect.else_.is_empty()
    {
        return None;
    }
    let destroy = unwrap_basic_tag_wrappers(&with_id.effect)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    let destroyed_noun = destroyed_target_reference_noun(&destroy.spec)?;
    let destroyed_tag = wrapped_effect_tag(&with_id.effect)?;

    let [create_effect, set_pt_effect] = if_effect.then.as_slice() else {
        return None;
    };
    let create = unwrap_basic_tag_wrappers(create_effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    let created_tag = wrapped_effect_tag(create_effect)?;
    let set_pt = unwrap_basic_tag_wrappers(set_pt_effect)
        .downcast_ref::<crate::effects::SetBasePowerToughnessEffect>()?;
    if create.count != Value::Fixed(1)
        || create.controller != PlayerFilter::You
        || create.controller_target.is_some()
        || create.enters_tapped
        || create.enters_attacking
        || create.exile_at_end_of_combat
        || create.exile_at_next_end_step
        || create.sacrifice_at_end_of_combat
        || create.sacrifice_at_next_end_step
        || set_pt.duration != Until::Forever
        || !matches!(set_pt.target.unhinted(), ChooseSpec::Tagged(tag) if tag == created_tag)
    {
        return None;
    }
    let Value::PowerOf(power_spec) = set_pt.power.unhinted() else {
        return None;
    };
    let Value::ToughnessOf(toughness_spec) = set_pt.toughness.unhinted() else {
        return None;
    };
    if !matches!(power_spec.unhinted(), ChooseSpec::Tagged(tag) if tag == destroyed_tag)
        || !matches!(toughness_spec.unhinted(), ChooseSpec::Tagged(tag) if tag == destroyed_tag)
    {
        return None;
    }

    let creation = describe_effect(create_effect);
    let creation = creation.trim().trim_end_matches('.');
    Some(format!(
        "{creation}. Its power is equal to that {destroyed_noun}'s power and its toughness is equal to that {destroyed_noun}'s toughness"
    ))
}

pub(super) fn describe_unless_damage_paid_followup_branch(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if !matches!(if_effect.predicate, EffectPredicate::DidNotHappen) {
        return None;
    }
    let unless_pays = unwrap_basic_tag_wrappers(&with_id.effect)
        .downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    single_damage_effect_view(&unless_pays.effects)?;
    let branch_damage = single_damage_effect_view(&if_effect.then)?;
    if branch_damage.unpreventable {
        return None;
    }

    let (amount, where_x) = describe_damage_amount_clause(&branch_damage.amount);
    let mut text = format!(
        "{} {amount} to {}", crate::compiled_text::render_effects::deal_lead(),
        describe_damage_target(&branch_damage.target)
    );
    if let Some(where_x) = where_x {
        text.push_str(&format!(", where X is {where_x}"));
    }
    Some(text)
}

pub(super) fn single_damage_effect_view(
    effects: &[Effect],
) -> Option<&crate::effects::DealDamageEffect> {
    let [effect] = effects else {
        return None;
    };
    damage_effect_view(effect)
}

pub(super) fn damage_effect_view(effect: &Effect) -> Option<&crate::effects::DealDamageEffect> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return damage_effect_view(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return damage_effect_view(&tag_all.effect);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return damage_effect_view(&with_id.effect);
    }
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        return with_source
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>();
    }
    effect.downcast_ref::<crate::effects::DealDamageEffect>()
}

/// Per-recipient damage can count attachments to the recipient bound as
/// `__it__` by DealDamageEach. Require the exact Aura/Equipment count shape;
/// the generic Value renderer has no damage-recipient antecedent to name.
pub(super) fn describe_attached_count_damage_each(
    damage: &crate::effects::DealDamageEachEffect,
) -> Option<String> {
    if damage.filter != ObjectFilter::creature().in_zone(Zone::Battlefield) {
        return None;
    }
    let Value::Scaled(count, multiplier) = damage.amount.unhinted() else {
        return None;
    };
    if *multiplier <= 0 || !count.has_surface_hint(ValueSurfaceHint::ForEach) {
        return None;
    }
    let Value::Count(filter) = count.unhinted() else {
        return None;
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.tag.as_str() != "__it__"
        || constraint.relation != crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
    {
        return None;
    }
    let mut untagged = filter.clone();
    untagged.tagged_constraints.clear();
    let [subtype] = untagged.subtypes.as_slice() else {
        return None;
    };
    if !matches!(subtype, crate::types::Subtype::Aura | crate::types::Subtype::Equipment)
        || untagged != ObjectFilter::default()
            .with_subtype(*subtype)
            .in_zone(Zone::Battlefield)
    {
        return None;
    }
    let amount = multiplier.to_string();
    Some(format!(
        "{} deals {amount} damage to each creature for each {subtype} attached to that creature",
        crate::compiled_text::render_effects::self_deals_subject("This")
    ))
}

/// A positive comparison gives subtraction-valued damage the precise
/// antecedent for "the difference". Without that proof, a signed amount
/// could have a different meaning or be clamped at zero by damage rules.
pub(super) fn is_positive_comparison_difference_damage(
    condition: &Condition,
    amount: &Value,
) -> bool {
    let Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::GreaterThan,
        right,
    } = condition else {
        return false;
    };
    let Value::Add(base, subtracted) = amount.unhinted() else {
        return false;
    };
    let Value::Scaled(other, -1) = subtracted.unhinted() else {
        return false;
    };
    base.unhinted() == left.unhinted() && other.unhinted() == right.unhinted()
}

/// Render a count scoped to the controller of the exact targeted permanent.
///
/// The generic filter surface sees `ControllerOf(Target)` only as "its
/// controller" and pluralizes the whole trailing phrase poorly. A damage
/// instruction retains the target's typed noun, so this bounded relationship
/// can spell both the plural counted set and its antecedent without weakening
/// the executable filter.
pub(super) fn describe_target_controller_relative_count_damage(
    damage: &crate::effects::DealDamageEffect,
    source_subject: Option<&str>,
) -> Option<String> {
    if !damage.amount.has_surface_hint(ValueSurfaceHint::EqualTo) {
        return None;
    }
    let Value::Count(count_filter) = damage.amount.unhinted() else {
        return None;
    };
    if count_filter.controller != Some(PlayerFilter::ControllerOf(crate::target::ObjectRef::Target))
        || !damage.target.is_target()
        || !damage.target.count().is_single()
    {
        return None;
    }
    let ChooseSpec::Object(target_filter) = damage.target.base() else {
        return None;
    };
    let reference = if target_filter.card_types == [CardType::Creature] {
        "that creature"
    } else if target_filter.card_types == [CardType::Planeswalker] {
        "that planeswalker"
    } else if target_filter.card_types == [CardType::Land] {
        "that land"
    } else if target_filter.card_types == [CardType::Artifact] {
        "that artifact"
    } else if target_filter.card_types == [CardType::Enchantment] {
        "that enchantment"
    } else if target_filter.card_types == [CardType::Battle] {
        "that battle"
    } else {
        return None;
    };

    let mut counted = count_filter.clone();
    counted.controller = None;
    counted.zone = None;
    let target = describe_damage_target(&damage.target);
    let amount = format!(
        "the number of {} {reference}'s controller controls",
        describe_count_filter_value_subject(&counted)
    );
    Some(match source_subject {
        Some(subject) => format!("{subject} deals damage to {target} equal to {amount}"),
        None => format!("{} damage to {target} equal to {amount}", crate::compiled_text::render_effects::deal_lead()),
    })
}

/// Render a count of attachments scoped to the same player receiving damage.
/// `AliasedTarget` is the executable proof that the plural pronoun names the
/// damage target rather than an arbitrary permanent collection.
pub(super) fn describe_same_player_attachment_count_damage(
    damage: &crate::effects::DealDamageEffect,
    source_subject: Option<&str>,
) -> Option<String> {
    if !damage.amount.has_surface_hint(ValueSurfaceHint::EqualTo) {
        return None;
    }
    let Value::Count(count_filter) = damage.amount.unhinted() else {
        return None;
    };
    let ChooseSpec::Player(damage_player) = damage.target.base() else {
        return None;
    };
    let attached_player = count_filter.attached_to_player.as_ref()?;
    let same_target = attached_player == damage_player
        || matches!(attached_player, PlayerFilter::AliasedTarget(_))
            && matches!(
                damage_player,
                PlayerFilter::Target(_) | PlayerFilter::TaggedPlayer(_)
            );
    if !same_target || count_filter.attached_to_object.is_some() {
        return None;
    }

    let mut counted = count_filter.clone();
    counted.attached_to_player = None;
    counted.zone = None;
    let counted = pluralize_noun_phrase(&describe_count_filter_value_subject(&counted));
    let target = if matches!(
        damage_player,
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted"
    ) {
        "that player".to_string()
    } else {
        describe_damage_target(&damage.target)
    };
    let subject = source_subject.unwrap_or("This source");
    Some(format!(
        "{subject} deals damage to {target} equal to the number of {counted} attached to them"
    ))
}

pub(super) fn describe_target_controller_hand_difference_pt(
    modify: &crate::effects::ModifyPowerToughnessEffect,
) -> Option<String> {
    if modify.power != modify.toughness
        || !matches!(modify.duration, Until::EndOfTurn)
        || !modify.target.is_target()
        || !modify.target.count().is_single()
    {
        return None;
    }
    let ChooseSpec::Object(target_filter) = modify.target.base() else {
        return None;
    };
    if target_filter.card_types != [CardType::Creature] {
        return None;
    }
    let Value::Scaled(difference, -1) = modify.power.unhinted() else {
        return None;
    };
    if !difference.has_surface_hint(ValueSurfaceHint::WhereXIs) {
        return None;
    }
    let Value::Add(base, subtracted) = difference.unhinted() else {
        return None;
    };
    let Value::Fixed(base) = base.unhinted() else {
        return None;
    };
    let Value::Scaled(count, -1) = subtracted.unhinted() else {
        return None;
    };
    let Value::Count(filter) = count.unhinted() else {
        return None;
    };
    if filter.zone != Some(Zone::Hand)
        || filter.owner != Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
    {
        return None;
    }
    let mut plain = filter.clone();
    plain.zone = None;
    plain.owner = None;
    if plain != ObjectFilter::default() {
        return None;
    }
    Some(format!(
        "{} gets -X/-X until end of turn, where X is {base} minus the number of cards in that creature's controller's hand",
        capitalize_first(&describe_choose_spec(&modify.target))
    ))
}

pub(in crate::compiled_text) fn damage_with_source_view(
    effect: &Effect,
) -> Option<(Option<&ChooseSpec>, &crate::effects::DealDamageEffect)> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return damage_with_source_view(&with_id.effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return damage_with_source_view(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return damage_with_source_view(&tag_all.effect);
    }
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        let damage = with_source
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>()?;
        return Some((Some(&with_source.source), damage));
    }
    effect
        .downcast_ref::<crate::effects::DealDamageEffect>()
        .map(|damage| (None, damage))
}

pub(super) fn compatible_damage_sources<'a>(
    outer: Option<&'a ChooseSpec>,
    inner: Option<&'a ChooseSpec>,
) -> Option<Option<&'a ChooseSpec>> {
    match (outer, inner) {
        (None, None) => Some(None),
        (Some(source), None) | (None, Some(source)) => Some(Some(source)),
        (Some(outer), Some(inner)) if outer.unhinted() == inner.unhinted() => Some(Some(outer)),
        _ => None,
    }
}

pub(super) fn describe_damage_fanout_filter(filter: &ObjectFilter) -> Option<String> {
    if !matches!(filter.zone, None | Some(Zone::Battlefield))
        || describe_tagged_this_way_action(filter).is_some()
    {
        return None;
    }

    // Creature/permanent damage instructions conventionally quantify the
    // battlefield implicitly ("each creature"), while the generic filter
    // renderer must retain explicit provenance for zone-sensitive actions.
    // Remove the zone only in this tightly scoped damage surface.
    let mut display_filter = filter.clone();
    display_filter.zone = None;
    // In an exhaustive damage fanout the damage-history qualifier is the
    // printed participial noun modifier ("each creature dealt damage this
    // turn"), not the relative clause the generic filter renderer uses.
    let dealt_damage_participle = display_filter.was_dealt_damage_this_turn;
    display_filter.was_dealt_damage_this_turn = false;
    let demonstrative = display_filter.set_quantifier_surface()
        == Some(ironsmith_core::SetQuantifierSurface::Those);
    if demonstrative {
        // The tag is the semantic identity of the previously selected set;
        // `Those` is its authored reference surface. Describe only the noun
        // here so the fanout renderer can say "each of those creatures".
        display_filter.tagged_constraints.clear();
        display_filter.set_set_quantifier_surface(None);
    }
    let mut rendered = describe_for_each_count_filter(&display_filter);
    // Planeswalker subtypes are proper names in Oracle text. The generic
    // filter description intentionally lowercases excluded subtypes for its
    // rules/debug surface, so restore the proper-name spelling here.
    for subtype in &display_filter.excluded_subtypes {
        if subtype.is_planeswalker_subtype() {
            rendered = rendered.replace(
                &format!("non-{}", subtype.to_string().to_ascii_lowercase()),
                &format!("non-{subtype}"),
            );
        }
    }
    let mut rendered = conjoin_quantified_card_types(rendered, &display_filter.card_types);
    if dealt_damage_participle {
        rendered.push_str(" dealt damage this turn");
    }
    let rendered = if demonstrative {
        format!("of those {}", pluralize_noun_phrase(&rendered))
    } else {
        rendered
    };
    (!rendered.trim().is_empty()).then_some(rendered)
}

fn conjoin_quantified_card_types(mut rendered: String, card_types: &[CardType]) -> String {
    if card_types.len() < 2 {
        return rendered;
    }

    let names = card_types
        .iter()
        .map(|card_type| describe_card_type_word_local(*card_type).to_string())
        .collect::<Vec<_>>();
    let conjunction = join_with_and(&names);
    let disjunction = join_with_or(&names);
    if rendered.contains(&disjunction) {
        return rendered.replacen(&disjunction, &conjunction, 1);
    }

    // Count surfaces pluralize the first type in a compound card noun
    // ("instants or sorcery cards"). A quantified union instead uses the
    // singular type adjectives: "instant and sorcery cards".
    let mut plural_first_names = names.clone();
    plural_first_names[0] = pluralize_noun_phrase(&plural_first_names[0]);
    let plural_first_disjunction = join_with_or(&plural_first_names);
    if rendered.contains(&plural_first_disjunction) {
        rendered = rendered.replacen(&plural_first_disjunction, &conjunction, 1);
    }
    rendered
}

fn damage_count_filter(value: &Value) -> Option<&ObjectFilter> {
    match value.unhinted() {
        Value::Count(filter)
        | Value::CountScaled(filter, _)
        | Value::GreatestCount(filter)
        | Value::LeastCount(filter)
        | Value::GreatestSharedCreatureTypeCount(filter) => Some(filter),
        Value::Scaled(inner, _) => damage_count_filter(inner),
        _ => None,
    }
}

pub(super) fn describe_damage_source_subject(source: &ChooseSpec) -> String {
    let has_explicit_surface = source.source_reference_surface().is_some();
    // The damage-source subject keeps its own generic self-reference; the
    // spell paragraph names its damage source separately.
    let mut subject = {
        let _generic = ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name();
        describe_choose_spec(source)
    };
    // The resolving spell's own damage names the spell ("Creeping Chill
    // deals 3 damage to each opponent").
    // A demonstrative self-reference ("this", "this permanent") on a
    // resolving spell's own damage names the spell; the authored pronoun
    // ("it deals 2 damage instead") stays.
    if matches!(source.base(), ChooseSpec::Source)
        && matches!(
            source.source_reference_surface(),
            Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(noun)) if noun != "it"
        )
        && let Some(name) = ironsmith_core::filter_model::spell_self_name()
    {
        subject = name.to_string();
    } else if subject == "this source" {
        subject = "this creature".to_string();
    } else if subject == "it" && !has_explicit_surface {
        subject = "that creature".to_string();
    } else if subject.eq_ignore_ascii_case("target creature") {
        subject = "that creature".to_string();
    }
    subject
}

/// Render the structural bulk-damage shape produced by `DealDamageEach` and
/// by power-damage whose target is an unselected object set. This intentionally
/// runs before the generic per-object loop surface: the loop is an execution
/// detail, while oracle text uses "each ..." and states the source/amount once.
pub(super) fn describe_for_each_iterated_damage(
    for_each: &crate::effects::ForEachObject,
    outer_source: Option<&ChooseSpec>,
) -> Option<String> {
    let [inner_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let (inner_source, damage) = damage_with_source_view(inner_effect)?;
    let source = compatible_damage_sources(outer_source, inner_source)?;
    let source_is_iterated =
        source.is_some_and(|source| matches!(source.base(), ChooseSpec::Iterated));
    let target_is_iterated = matches!(damage.target.base(), ChooseSpec::Iterated)
        || (source_is_iterated && matches!(damage.target.base(), ChooseSpec::Source));
    if damage.unpreventable || !target_is_iterated {
        return None;
    }

    let filter = describe_damage_fanout_filter(&for_each.filter)?;
    if source_is_iterated {
        let stat = match damage.amount.unhinted() {
            Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Iterated) => "power",
            Value::ToughnessOf(spec) if matches!(spec.base(), ChooseSpec::Iterated) => "toughness",
            Value::SourcePower => "power",
            Value::SourceToughness => "toughness",
            _ => return None,
        };
        return Some(format!(
            "Each {filter} deals damage to itself equal to its {stat}"
        ));
    }

    let (mut amount, mut where_x) = describe_damage_amount_clause(&damage.amount);
    if let Some(count_filter) = damage_count_filter(&damage.amount) {
        amount = conjoin_quantified_card_types(amount, &count_filter.card_types);
        where_x =
            where_x.map(|basis| conjoin_quantified_card_types(basis, &count_filter.card_types));
    }
    // A blocker-tagged fanout names a single demonstrative object: "deals 2
    // damage to that creature", not "to each creature".
    let target_phrase = if for_each.filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == "blocking"
    }) {
        let noun = filter
            .strip_prefix("that ")
            .map(str::to_string)
            .unwrap_or(filter);
        format!("that {noun}")
    } else {
        format!("each {filter}")
    };
    let recipient_before_equal = damage.amount.has_surface_hint(ValueSurfaceHint::EqualTo)
        && matches!(
            damage.amount.unhinted(),
            Value::TotalManaValueOfSpellsCastThisTurnMatching { .. }
        );
    let mut rendered = if let Some(source) = source {
        let subject = describe_damage_source_subject(source);
        let verb = if choose_spec_is_plural(source) {
            "deal"
        } else {
            "deals"
        };
        if recipient_before_equal {
            let basis = amount.strip_prefix("damage equal to ")?;
            format!("{subject} {verb} damage to {target_phrase} equal to {basis}")
        } else {
            format!("{subject} {verb} {amount} to {target_phrase}")
        }
    } else if recipient_before_equal {
        let basis = amount.strip_prefix("damage equal to ")?;
        format!("{} damage to {target_phrase} equal to {basis}", crate::compiled_text::render_effects::deal_lead())
    } else {
        format!("{} {amount} to {target_phrase}", crate::compiled_text::render_effects::deal_lead())
    };
    if let Some(where_x) = where_x {
        rendered.push_str(&format!(", where X is {where_x}"));
    }
    Some(rendered)
}

#[cfg(test)]
mod iterated_self_damage_surface_tests {
    use super::*;

    fn iterated_self_damage(target: ChooseSpec) -> crate::effects::ForEachObject {
        let damage = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            ChooseSpec::Iterated,
            Effect::deal_damage(Value::PowerOf(Box::new(ChooseSpec::Iterated)), target),
        ));
        crate::effects::ForEachObject::new(
            ObjectFilter::creature().in_zone(Zone::Battlefield),
            vec![damage],
        )
    }

    #[test]
    fn iterated_source_target_is_the_same_iterated_creature() {
        let effect = iterated_self_damage(ChooseSpec::Source);
        assert_eq!(
            describe_for_each_iterated_damage(&effect, None).as_deref(),
            Some("Each creature deals damage to itself equal to its power")
        );
        assert_eq!(describe_for_each_iterated_source_damage(&effect), None);

        let unrelated = iterated_self_damage(ChooseSpec::SourceController);
        assert_eq!(describe_for_each_iterated_damage(&unrelated, None), None);
    }
}

/// Render a per-object source loop as authored: "Each creature ... deals
/// damage equal to its power to that permanent." The typed source wrapper and
/// iterated value must agree, while the recipient must remain outside the
/// source loop.
pub(super) fn describe_for_each_iterated_source_damage(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    let [inner_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let (Some(source), damage) = damage_with_source_view(inner_effect)? else {
        return None;
    };
    if damage.unpreventable
        || !matches!(source.base(), ChooseSpec::Iterated)
        || matches!(
            damage.target.base(),
            ChooseSpec::Iterated | ChooseSpec::Source
        )
    {
        return None;
    }

    let mut source_filter = describe_damage_fanout_filter(&for_each.filter).or_else(|| {
        describe_for_each_tagged_this_way_subject(&for_each.filter)
            .and_then(|subject| subject.strip_prefix("For each ").map(str::to_string))
    })?;
    if for_each.filter.power.is_some()
        && matches!(for_each.filter.controller, Some(PlayerFilter::You))
        && let Some((subject, power_clause)) = source_filter.split_once(" you control with power")
    {
        source_filter = format!("{subject} with power{power_clause} you control");
    }
    let amount = match damage.amount.unhinted() {
        Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Iterated) => {
            "damage equal to its power".to_string()
        }
        Value::ToughnessOf(spec) if matches!(spec.base(), ChooseSpec::Iterated) => {
            "damage equal to its toughness".to_string()
        }
        Value::SourcePower => "damage equal to its power".to_string(),
        Value::SourceToughness => "damage equal to its toughness".to_string(),
        _ => {
            let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
            if where_x.is_some() {
                return None;
            }
            amount
        }
    };
    Some(format!(
        "Each {source_filter} deals {amount} to {}",
        describe_choose_spec(&damage.target)
    ))
}

pub(super) fn strip_redundant_where_x_suffix_after_setup(
    then_text: String,
    setup_effect: &Effect,
    then_effects: &[Effect],
) -> String {
    let setup_text = describe_effect(setup_effect);
    let Some((then_head, then_basis)) = then_text.rsplit_once(", where X is ") else {
        return then_text;
    };
    let text_basis_matches = setup_text
        .rsplit_once(", where X is ")
        .filter(|(setup_head, _)| !setup_head.is_empty())
        .is_some_and(|(_, setup_basis)| {
            then_basis.trim_end_matches('.') == setup_basis.trim_end_matches('.')
        });
    // A setup that never names X ("you may pay one or more {E}", Pia
    // Nalaar) leaves the where-X clause as the only definition of X.
    let setup_names_x = setup_text
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|word| word == "X");
    let value_basis_matches = setup_names_x
        && setup_where_x_value(setup_effect)
            .zip(then_where_x_value(then_effects))
            .is_some_and(|(setup_value, then_value)| {
                values_equivalent_ignoring_source_surface(setup_value, then_value)
            });
    if text_basis_matches || value_basis_matches {
        then_head.to_string()
    } else {
        then_text
    }
}

pub(super) fn setup_where_x_value(effect: &Effect) -> Option<&Value> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return setup_where_x_value(&with_id.effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return setup_where_x_value(&tagged.effect);
    }
    if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect>() {
        return may.effects.iter().find_map(effect_where_x_value);
    }
    if let Some(pay_mana) = effect.downcast_ref::<crate::effects::PayManaEffect>() {
        return pay_mana.x_value.as_ref();
    }
    effect_where_x_value(effect)
}

pub(super) fn then_where_x_value(effects: &[Effect]) -> Option<&Value> {
    effects.iter().find_map(effect_where_x_value)
}

pub(super) fn effect_where_x_value(effect: &Effect) -> Option<&Value> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return effect_where_x_value(&with_id.effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return effect_where_x_value(&tagged.effect);
    }
    if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect>() {
        return may.effects.iter().find_map(effect_where_x_value);
    }
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>() {
        return Some(&draw.count);
    }
    if let Some(lose) = effect.downcast_ref::<crate::effects::LoseLifeEffect>() {
        return Some(&lose.amount);
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayLifeEffect>() {
        return Some(&pay.amount);
    }
    if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>() {
        return Some(&gain.amount);
    }
    if let Some(mill) = effect.downcast_ref::<crate::effects::MillEffect>() {
        return Some(&mill.count);
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
        return Some(&damage.amount);
    }
    None
}

pub(super) fn values_equivalent_ignoring_source_surface(left: &Value, right: &Value) -> bool {
    let left = left.unhinted();
    let right = right.unhinted();
    if left == right {
        return true;
    }
    match (left, right) {
        (
            Value::CountersOn(left_spec, left_counter),
            Value::CountersOn(right_spec, right_counter),
        ) => {
            left_counter == right_counter
                && choose_specs_equivalent_ignoring_source_surface(left_spec, right_spec)
        }
        (
            Value::CountersOnSource(left_counter),
            Value::CountersOn(right_spec, Some(right_counter)),
        )
        | (
            Value::CountersOn(right_spec, Some(right_counter)),
            Value::CountersOnSource(left_counter),
        ) => left_counter == right_counter && matches!(right_spec.unhinted(), ChooseSpec::Source),
        _ => false,
    }
}

pub(super) fn choose_specs_equivalent_ignoring_source_surface(
    left: &ChooseSpec,
    right: &ChooseSpec,
) -> bool {
    left.unhinted() == right.unhinted()
}

pub(super) fn object_filters_equivalent_ignoring_source_surface(
    left: &ObjectFilter,
    right: &ObjectFilter,
) -> bool {
    if left == right {
        return true;
    }
    fn clear_surface(filter: &mut ObjectFilter) {
        filter.source_surface = None;
        for child in &mut filter.any_of {
            clear_surface(child);
        }
    }
    let mut left = left.clone();
    let mut right = right.clone();
    clear_surface(&mut left);
    clear_surface(&mut right);
    left == right
}

pub(super) fn describe_conditional_branch_effect_list(effects: &[Effect]) -> Option<String> {
    describe_lose_life_then_create_shared_dynamic_branch(effects)
        .or_else(|| describe_destroy_no_regeneration_this_way_branch(effects))
        .or_else(|| describe_conditional_dynamic_token_branch(effects))
        .or_else(|| describe_copy_then_choose_new_targets_branch(effects))
        .or_else(|| describe_remove_from_combat_then_tap_branch(effects))
        .or_else(|| describe_gain_control_then_may_retarget_branch(effects))
        .or_else(|| describe_compact_choose_mode_branch(effects))
        .or_else(|| describe_source_labeled_choose_mode_branch(effects))
        .or_else(|| describe_choose_kept_then_sacrifice_all_but(effects))
        .or_else(|| describe_must_attack_then_end_step_destroy_unless_attacked(effects))
}

/// "the creature attacks this turn if able, and at the beginning of the next
/// end step, destroy it if it didn't attack this turn" (Arcum's Whistle): a
/// forced attack this turn plus a one-shot end-step check on the same object.
fn describe_must_attack_then_end_step_destroy_unless_attacked(
    effects: &[Effect],
) -> Option<String> {
    let [cant_effect, schedule_effect] = effects else {
        return None;
    };
    let cant = cant_effect.downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::MustAttack(attacker) = &cant.restriction else {
        return None;
    };
    let [constraint] = attacker.tagged_constraints.as_slice() else {
        return None;
    };
    if cant.duration != Until::EndOfTurn
        || constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
    {
        return None;
    }
    let tag = &constraint.tag;
    let schedule = schedule_effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    if !schedule.one_shot
        || schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
        || !schedule
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>()
            .is_some_and(|trigger| trigger.player == PlayerFilter::Any)
    {
        return None;
    }
    let [segment] = schedule.effects.segments.as_slice() else {
        return None;
    };
    let [check_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let check = check_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let Condition::Not(inner) = &check.condition else {
        return None;
    };
    let Condition::TaggedObjectMatches(checked_tag, attacked) = inner.as_ref() else {
        return None;
    };
    let [destroy_effect] = check.if_true.as_slice() else {
        return None;
    };
    let destroy = destroy_effect.downcast_ref::<crate::effects::DestroyEffect>()?;
    if checked_tag != tag
        || !attacked.attacked_this_turn
        || !check.if_false.is_empty()
        || !matches!(destroy.spec.base(), ChooseSpec::Tagged(destroyed) if destroyed == tag)
    {
        return None;
    }
    let cant_text = describe_effect(cant_effect);
    let cant_text = cant_text.trim().trim_end_matches('.');
    let check_text = describe_effect(check_effect);
    let check_text = check_text.trim().trim_end_matches('.');
    if cant_text.is_empty()
        || cant_text.contains(". ")
        || !(check_text.starts_with("Destroy ") || check_text.starts_with("destroy "))
        || check_text.contains(". ")
    {
        return None;
    }
    Some(format!(
        "{}, and at the beginning of the next end step, {}",
        lowercase_first(cant_text),
        lowercase_first(check_text)
    ))
}

fn describe_coin_flip_outcome_branch(effects: &[Effect]) -> Option<String> {
    let effects = if let [only] = effects {
        if let Some(sequence) =
            unwrap_basic_tag_wrappers(only).downcast_ref::<crate::effects::SequenceEffect>()
        {
            if sequence.surface != ironsmith_core::SequenceSurface::Coordinated {
                return None;
            }
            sequence.effects.as_slice()
        } else {
            effects
        }
    } else {
        effects
    };
    describe_exile_and_return_at_next_end_step_branch(effects)
        .or_else(|| describe_conditional_branch_effect_list(effects))
        .or_else(|| describe_triggering_spell_return_branch(effects))
        .or_else(|| describe_tagged_counter_spell_branch(effects))
}

pub(in crate::compiled_text) fn wrapped_with_id(
    effect: &Effect,
) -> Option<&crate::effects::WithIdEffect> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return Some(with_id);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return wrapped_with_id(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return wrapped_with_id(&tag_all.effect);
    }
    if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
        && let [only] = sequence.effects.as_slice()
    {
        return wrapped_with_id(only);
    }
    None
}

fn describe_copy_then_choose_new_targets_branch(effects: &[Effect]) -> Option<String> {
    let [copy_effect, retarget_effect] = effects else {
        return None;
    };
    let copy_with_id = wrapped_with_id(copy_effect)?;
    let copy = copy_with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    let retarget = unwrap_basic_tag_wrappers(retarget_effect)
        .downcast_ref::<crate::effects::ChooseNewTargetsEffect>()?;
    if copy.count != Value::Fixed(1)
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
        || retarget.from_effect != copy_with_id.id
        || !retarget.may
        || !matches!(retarget.chooser, None | Some(PlayerFilter::You))
    {
        return None;
    }

    let copied_spell = describe_stack_object_copy_target(&copy.target);
    Some(format!(
        "Copy {copied_spell}, and you may choose new targets for the copy"
    ))
}

pub(super) fn describe_may_copy_then_choose_new_targets(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    // The deciding player both copies and may retarget ("the player to your
    // left may copy this spell and may choose new targets for the copy").
    let decider = may.decider.clone().unwrap_or(PlayerFilter::You);
    let [copy_effect, retarget_effect] = may.effects.as_slice() else {
        return None;
    };
    let copy_with_id = wrapped_with_id(copy_effect)?;
    let copy = copy_with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    let retarget = unwrap_basic_tag_wrappers(retarget_effect)
        .downcast_ref::<crate::effects::ChooseNewTargetsEffect>()?;
    if copy.count != Value::Fixed(1)
        || copy.copier != decider
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
        || retarget.from_effect != copy_with_id.id
        || !retarget.may
        || !(retarget.chooser.as_ref() == Some(&decider)
            || (retarget.chooser.is_none() && decider == PlayerFilter::You))
    {
        return None;
    }
    let subject = if decider == PlayerFilter::You {
        "You".to_string()
    } else {
        capitalize_first(&describe_player_filter(&decider))
    };

    let copied_spell = describe_stack_object_copy_target(&copy.target);
    let target_text = if retarget.single_target_surface {
        "a new target"
    } else {
        "new targets"
    };
    Some(format!(
        "{subject} may copy {copied_spell} and may choose {target_text} for the copy"
    ))
}

pub(super) fn describe_may_copy_then_assign_fixed_source_target(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    if may.decider != Some(PlayerFilter::You) {
        return None;
    }
    let [copy_effect, retarget_effect] = may.effects.as_slice() else {
        return None;
    };
    let tagged_copy = copy_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    if tagged_copy.tag.as_str() != "__copied_stack_object__" {
        return None;
    }
    let copy_with_id = tagged_copy
        .effect
        .downcast_ref::<crate::effects::WithIdEffect>()?;
    let copy = copy_with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    let retarget = retarget_effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    let Some(fixed) = retarget.mode.fixed_target() else {
        return None;
    };
    if copy.target_reference_kind != Some(crate::filter::StackObjectKind::Spell)
        || copy.target_reference_pronoun
        || copy.count != Value::Fixed(1)
        || copy.count_surface.is_some()
        || copy.copier != PlayerFilter::You
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
        || retarget.chooser != PlayerFilter::You
        || retarget.require_change
        || retarget.copy_reference_plural
        || retarget.new_target_restriction.is_some()
        || !matches!(
            retarget.target.base(),
            ChooseSpec::Tagged(tag) if tag == &tagged_copy.tag
        )
        || !matches!(fixed.base(), ChooseSpec::Source)
    {
        return None;
    }

    Some(format!(
        "You may copy {}. The copy targets {}",
        describe_stack_object_copy_target(&copy.target),
        describe_choose_spec(fixed)
    ))
}

pub(super) fn describe_may_choose_tagged_subset_then_phase_out(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    if !matches!(may.decider, None | Some(PlayerFilter::You)) {
        return None;
    }
    let [choose_effect, phase_out_effect] = may.effects.as_slice() else {
        return None;
    };
    let choose = unwrap_basic_tag_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let phase_out = unwrap_basic_tag_wrappers(phase_out_effect)
        .downcast_ref::<crate::effects::PhaseOutEffect>()?;
    let mut tagged_source_filter = choose.filter.clone();
    if tagged_source_filter.zone == choose.zone {
        // `ChooseObjectsEffect` may retain the same zone both on the choice
        // and its filter. It is presentation-neutral for this exact tagged-set
        // check.
        tagged_source_filter.zone = None;
    }
    if choose.count != ChoiceCount::any_number()
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.chooser != PlayerFilter::You
        || choose.is_search
        || choose.reveal
        || choose.top_only
        || choose.bottom_only
        || choose.replace_tagged_objects
        || !filter_is_exactly_one_tagged_object(&tagged_source_filter)
        || phase_out.duration != crate::effects::PhaseOutDuration::UntilNextUntap
        || phase_out.source_surface.is_some()
        || !choose_spec_is_tagged_object(&phase_out.spec, &choose.tag)
    {
        return None;
    }

    Some("You may have any number of them phase out".to_string())
}

fn describe_remove_from_combat_then_tap_branch(effects: &[Effect]) -> Option<String> {
    let [remove_effect, tap_effect] = effects else {
        return None;
    };
    let remove = unwrap_basic_tag_wrappers(remove_effect)
        .downcast_ref::<crate::effects::RemoveFromCombatEffect>()?;
    let tap = unwrap_basic_tag_wrappers(tap_effect).downcast_ref::<crate::effects::TapEffect>()?;
    if remove.spec.unhinted() != tap.target.unhinted() {
        return None;
    }

    Some(format!(
        "Remove {} from combat and tap it",
        describe_choose_spec(&remove.spec)
    ))
}

fn describe_gain_control_then_may_retarget_branch(effects: &[Effect]) -> Option<String> {
    let [control_effect, may_effect] = effects else {
        return None;
    };
    let control = unwrap_basic_tag_wrappers(control_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !is_gain_control_effect(control) || control.until != Until::Forever {
        return None;
    }
    let controlled = control.target_spec.as_ref()?;

    let may = unwrap_basic_tag_wrappers(may_effect).downcast_ref::<crate::effects::MayEffect>()?;
    if !matches!(may.decider, None | Some(PlayerFilter::You)) {
        return None;
    }
    let [retarget_effect] = may.effects.as_slice() else {
        return None;
    };
    let retarget = unwrap_basic_tag_wrappers(retarget_effect)
        .downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    if retarget.chooser != PlayerFilter::You
        || !matches!(retarget.mode, crate::effects::RetargetMode::All)
        || retarget.require_change
        || retarget.new_target_restriction.is_some()
        || controlled.unhinted() != retarget.target.unhinted()
    {
        return None;
    }

    Some("Gain control of that spell and you may choose new targets for it".to_string())
}

fn describe_triggering_spell_return_branch(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let returned =
        unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::ReturnToHandEffect>()?;
    if returned.destination_player_surface.is_some()
        || returned.exiled_with_source_surface.is_some()
        || !matches!(returned.spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
    {
        return None;
    }

    Some("Return that spell to its owner's hand".to_string())
}

fn describe_tagged_counter_spell_branch(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let counter =
        unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::CounterEffect>()?;
    if counter.exile_permission.is_some()
        || !matches!(counter.target.base(), ChooseSpec::Tagged(_)) {
        return None;
    }
    Some("Counter that spell".to_string())
}

pub(super) fn describe_lose_life_then_create_shared_dynamic_branch(
    effects: &[Effect],
) -> Option<String> {
    let effects = if let [only] = effects {
        let sequence =
            unwrap_basic_tag_wrappers(only).downcast_ref::<crate::effects::SequenceEffect>()?;
        if !matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::Coordinated
                | ironsmith_core::SequenceSurface::ResultConjunction {
                    leading_duration: false
                }
        ) {
            return None;
        }
        sequence.effects.as_slice()
    } else {
        effects
    };
    let [lose_effect, create_effect] = effects else {
        return None;
    };
    let lose =
        unwrap_basic_tag_wrappers(lose_effect).downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let create = unwrap_basic_tag_wrappers(create_effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    if !values_equivalent_ignoring_source_surface(&lose.amount, &create.count) {
        return None;
    }

    let where_x = describe_where_x_basis(&lose.amount)?;
    let suffix = format!(", where X is {where_x}");
    let lose_text = describe_effect(lose_effect);
    let create_text = describe_effect(create_effect);
    let lose_clause = lose_text.strip_suffix(&suffix)?;
    let create_clause = create_text.strip_suffix(&suffix)?;
    let create_clause = if lose.player == ChooseSpec::Player(PlayerFilter::You)
        && create.controller == PlayerFilter::You
        && create.controller_target.is_none()
    {
        create_clause
            .strip_prefix("You ")
            .or_else(|| create_clause.strip_prefix("you "))
            .unwrap_or(create_clause)
    } else {
        create_clause
    };

    Some(format!(
        "{lose_clause} and {}{suffix}",
        lowercase_first(create_clause)
    ))
}

/// Compact a resolution choice whose two modes each create one ordinary
/// named token. The mode descriptions are intentionally empty: the wording
/// comes entirely from the two typed create effects.
pub(super) fn describe_inline_token_creation_choice(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose.modes.len() < 2
        || !matches!(&choose.chooser, None | Some(PlayerFilter::You))
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.allow_repeat
        || choose.random
        || choose.allow_repeated_modes
        || choose.spree
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
        || !choose.common_prefix_effects.is_empty()
        || choose.common_suffix_effect_count != 0
        || (choose.chooser.is_none()
            && choose
                .modes
                .iter()
                .any(|mode| !mode.source_text.trim().is_empty()))
    {
        return None;
    }

    let clauses = choose
        .modes
        .iter()
        .map(|mode| {
            let [effect] = mode.effects.as_slice() else {
                return None;
            };
            let create = structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::CreateTokenEffect>()?;
            // Role-described predefined tokens have no compact form but still
            // render as "Create a Clue token" through the ordinary path.
            (create.count == Value::Fixed(1))
                .then(|| {
                    describe_compact_create_token(create).or_else(|| {
                        let text = describe_effect(effect);
                        (!text.contains('"') && !text.contains(". ")).then(|| capitalize_first(&text))
                    })
                })
                .flatten()
        })
        .collect::<Option<Vec<_>>>()?;
    ["Create ", "You create "].into_iter().find_map(|prefix| {
        let items = clauses
            .iter()
            .map(|clause| clause.strip_prefix(prefix))
            .collect::<Option<Vec<_>>>()?;
        if let [first, second] = items.as_slice() {
            Some(format!("{prefix}{first} or {second}"))
        } else {
            let (last, preceding) = items.split_last()?;
            Some(format!(
                "{prefix}your choice of {}, or {last}",
                preceding.join(", ")
            ))
        }
    })
}

/// Render a choice of permanent grants from their shared target and typed abilities.
pub(super) fn describe_permanent_keyword_choice(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<(ChooseSpec, String)> {
    if choose.chooser != Some(PlayerFilter::You)
        || choose.modes.len() < 2
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.random
        || choose.allow_repeat
        || choose.allow_repeated_modes
        || choose.spree
        || choose.tiered
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
        || choose.presentation_label.is_some()
        || !choose.common_prefix_effects.is_empty()
        || choose.common_suffix_effect_count != 0
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
    {
        return None;
    }
    let mut target = None;
    let mut subject = None;
    let mut abilities = Vec::new();
    for mode in &choose.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let apply = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        if apply.until != Until::Forever
            || apply.condition.is_some()
            || !apply.additional_modifications.is_empty()
            || !apply.runtime_modifications.is_empty()
            || apply.require_creature_target
        {
            return None;
        }
        let spec = apply.target_spec.as_ref()?;
        if target.as_ref().is_some_and(|previous| previous != spec) {
            return None;
        }
        target = Some(spec.clone());
        let mode_subject = describe_apply_continuous_target(apply);
        if subject
            .as_ref()
            .is_some_and(|previous| previous != &mode_subject)
        {
            return None;
        }
        subject = Some(mode_subject);
        let Some(crate::continuous::Modification::AddAbility(ability)) = &apply.modification else {
            return None;
        };
        if ability.granted_inline_ability().is_some() {
            return None;
        }
        abilities.push(ability.display().to_ascii_lowercase());
    }
    let (subject, plural) = subject?;
    Some((
        target?,
        format!(
            "{} {} {}",
            capitalize_first(&subject),
            if plural { "gain" } else { "gains" },
            join_with_or(&abilities)
        ),
    ))
}

/// "choose flying, first strike, or trample. This creature gains that ability
/// until your next upkeep": modes that each grant one keyword to the same
/// object for the same duration (Gabriel Angelfire).
pub(super) fn describe_timed_keyword_choice(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if !matches!(choose.chooser, None | Some(PlayerFilter::You))
        || choose.modes.len() < 2
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.random
        || choose.allow_repeat
        || choose.allow_repeated_modes
        || choose.spree
        || choose.tiered
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
        || choose.presentation_label.is_some()
        || !choose.common_prefix_effects.is_empty()
        || choose.common_suffix_effect_count != 0
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
    {
        return None;
    }
    let mut until: Option<Until> = None;
    let mut subject = None;
    let mut abilities = Vec::new();
    for mode in &choose.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let apply = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        // A bare keyword marker whose granted expansion is rampage N reads as
        // that keyword (Gabriel Angelfire: "... trample, or rampage 3").
        let marker_rampage = match (&apply.modification, apply.additional_modifications.as_slice()) {
            (
                Some(crate::continuous::Modification::AddAbility(marker)),
                [crate::continuous::Modification::AddAbilityGeneric(expansion)],
            ) if marker.id() == crate::static_abilities::StaticAbilityId::KeywordMarker => {
                granted_rampage_expansion_amount(expansion)
            }
            _ => None,
        };
        if apply.until == Until::Forever
            || apply.condition.is_some()
            || (marker_rampage.is_none() && !apply.additional_modifications.is_empty())
            || !apply.runtime_modifications.is_empty()
            || apply.require_creature_target
            || until.as_ref().is_some_and(|previous| previous != &apply.until)
        {
            return None;
        }
        until = Some(apply.until.clone());
        let mode_subject = describe_apply_continuous_target(apply);
        if subject
            .as_ref()
            .is_some_and(|previous| previous != &mode_subject)
        {
            return None;
        }
        subject = Some(mode_subject);
        let Some(crate::continuous::Modification::AddAbility(ability)) = &apply.modification else {
            return None;
        };
        if ability.granted_inline_ability().is_some() {
            return None;
        }
        abilities.push(match marker_rampage {
            Some(amount) => format!("rampage {amount}"),
            None => ability.display().to_ascii_lowercase(),
        });
    }
    let (subject, plural) = subject?;
    // "This creature gains your choice of flying, vigilance, or lifelink until
    // end of turn": the controller is the stated chooser of the inline
    // alternative, rather than an imperative "choose" sentence.
    if choose.chooser == Some(PlayerFilter::You) {
        return Some(format!(
            "{} {} your choice of {} {}",
            capitalize_first(&subject),
            if plural { "gain" } else { "gains" },
            join_with_or(&abilities),
            describe_until(&until?)
        ));
    }
    Some(format!(
        "choose {}. {} {} that ability {}",
        join_with_or(&abilities),
        capitalize_first(&subject),
        if plural { "gain" } else { "gains" },
        describe_until(&until?)
    ))
}

/// Whether any mode carries authored modal text. An instruction-level "A or
/// B" choice may name its alternatives with prompt labels; a mode text that
/// only repeats its decision label is that prompt label, not a printed mode.
pub(super) fn choose_mode_has_authored_mode_text(
    choose: &crate::effects::ChooseModeEffect,
) -> bool {
    choose.modes.iter().enumerate().any(|(index, mode)| {
        let text = mode.source_text.trim();
        !text.is_empty()
            && choose
                .decision_labels
                .get(index)
                .is_none_or(|label| label.trim() != text)
    })
}

pub(super) fn describe_inline_action_choice(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    // An inline "A or B" instruction is chosen by its performer: the ability's
    // controller, or the named player who performs both alternatives
    // ("unless that player discards two cards or sacrifices a creature").
    if choose.modes.len() != 2
        || choose.chooser.is_none()
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.allow_repeat
        || choose.random
        || choose.allow_repeated_modes
        || choose.spree
        || choose.tiered
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
        || !choose.common_prefix_effects.is_empty()
        || choose.common_suffix_effect_count != 0
        || choose_mode_has_authored_mode_text(choose)
    {
        return None;
    }
    let mut branch_targets = Vec::new();
    let clauses = choose
        .modes
        .iter()
        .map(|mode| {
            let (declaration, effects) = match mode.effects.as_slice() {
                [first, rest @ ..]
                    if first
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_some_and(|target| {
                            !target.explicit_declaration && target.chooser.is_none()
                        }) =>
                {
                    (
                        first.downcast_ref::<crate::effects::TargetOnlyEffect>(),
                        rest,
                    )
                }
                effects => (None, effects),
            };
            let effect = match effects {
                [effect] => effect,
                [selection, action]
                    if declaration.is_none()
                        && selection
                            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
                            .is_some()
                        && sacrifice_view_unwrapped(action).is_some() =>
                {
                    let text = compile_effect_list(effects)
                        .trim_end_matches('.')
                        .to_string();
                    branch_targets.push(None);
                    return (!text.contains(['\n', '.'])).then_some(text);
                }
                _ => return None,
            };
            if let Some(nested) = structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::ChooseModeEffect>()
                && let Some((target, mut text)) = describe_permanent_keyword_choice(nested)
            {
                if declaration.is_some_and(|d| d.target != target) {
                    return None;
                }
                if branch_targets.first() == Some(&Some(target.clone())) {
                    let subject = capitalize_first(&describe_choose_spec(&target));
                    if let Some(noun) = subject.strip_prefix("Target ")
                        && let Some(rest) = text.strip_prefix(&subject)
                    {
                        text = format!("That {noun}{rest}");
                    }
                }
                branch_targets.push(Some(target));
                return Some(text);
            }
            let [effect] = mode.effects.as_slice() else {
                return None;
            };
            branch_targets.push(rendered_action_target(effect).cloned());
            // "sacrifice two lands of their choice or have this enchantment
            // deal 5 damage to them" (Worms of the Earth): the source deals
            // the damage to the choosing player, who doesn't deal it.
            if let Some(damage) = structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::DealDamageEffect>()
                && let ChooseSpec::Player(damaged) = &damage.target
                && choose.chooser.as_ref() == Some(damaged)
                && *damaged != PlayerFilter::You
                && !damage.source_is_combat
            {
                return Some(format!(
                    "have it deal {} damage to them",
                    describe_value(&damage.amount)
                ));
            }
            let text = describe_effect(effect);
            (!text.contains(['\n', '.'])).then_some(text)
        })
        .collect::<Option<Vec<_>>>()?;
    let shared_you = choose
        .modes
        .iter()
        .all(|mode| match mode.effects.as_slice() {
            [effect] => structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::DiscardEffect>()
                .is_some_and(|discard| discard.player == PlayerFilter::You),
            [selection, action] => {
                selection
                    .downcast_ref::<crate::effects::ChooseObjectsEffect>()
                    .is_some_and(|selection| selection.chooser == PlayerFilter::You)
                    && sacrifice_view_unwrapped(action)
                        .is_some_and(|sacrifice| *sacrifice.player == PlayerFilter::You)
            }
            _ => false,
        });
    let second = if choose.chooser == Some(PlayerFilter::You)
        && (shared_you || clauses[0].starts_with("You ") || clauses[0].starts_with("you "))
    {
        clauses[1]
            .strip_prefix("You ")
            .or_else(|| clauses[1].strip_prefix("you "))
            .unwrap_or(&clauses[1])
    } else if choose.chooser != Some(PlayerFilter::You) {
        // A non-controller chooser renders inline only when both alternatives
        // name that same performing player.
        // The performer is named as the chooser reads in this clause ("that
        // player", or "they" when the loop's player is the subject).
        let performer = match choose.chooser.as_ref() {
            Some(chooser @ PlayerFilter::IteratedPlayer) => {
                format!("{} ", describe_player_filter(chooser))
            }
            _ => "that player ".to_string(),
        };
        let shared = [capitalize_first(&performer), performer]
            .into_iter()
            .find(|prefix| clauses[0].starts_with(prefix) && clauses[1].starts_with(prefix))?;
        &clauses[1][shared.len()..]
    } else {
        &clauses[1]
    };
    Some(format!("{} or {}", clauses[0], lowercase_first(second)))
}

/// Compact an instruction-level choice between two non-targeted destruction
/// scopes. Empty mode labels prove that this came from inline "all A or all
/// B" wording rather than from a printed modal spell block.
pub(super) fn describe_inline_destroy_all_choice(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose.modes.len() != 2
        || !matches!(&choose.chooser, None | Some(PlayerFilter::You))
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.allow_repeat
        || choose.random
        || choose.allow_repeated_modes
        || choose.spree
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
        || choose_mode_has_authored_mode_text(choose)
    {
        return None;
    }

    fn branch(mode: &crate::effect::EffectMode) -> Option<(String, bool)> {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let effect = unwrap_basic_tag_wrappers(effect);
        let (spec, no_regeneration) = if let Some(destroy) =
            effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
        {
            (&destroy.spec, true)
        } else {
            let destroy = effect.downcast_ref::<crate::effects::DestroyEffect>()?;
            (&destroy.spec, false)
        };
        let ChooseSpec::All(filter) = spec.base() else {
            return None;
        };
        // Destroy effects operate on battlefield permanents even when a
        // directly constructed filter leaves its zone implicit. Normalize
        // only that implicit default before applying the strict noun check.
        let mut battlefield_filter = filter.clone();
        if battlefield_filter.zone.is_none() {
            battlefield_filter.zone = Some(Zone::Battlefield);
        }
        Some((
            simple_filter_plural_noun(&battlefield_filter)?,
            no_regeneration,
        ))
    }

    let first = branch(&choose.modes[0])?;
    let second = branch(&choose.modes[1])?;
    if first.1 != second.1 {
        return None;
    }

    let suffix = if first.1 {
        ". They can't be regenerated"
    } else {
        ""
    };
    Some(format!(
        "Destroy all {} or all {}{suffix}",
        first.0, second.0
    ))
}

/// A resolution-time choice among every ordering of three permanent types can
/// be expressed as an order instruction. The full permutation set and every
/// choose-then-sacrifice pair must agree before replacing the executable modes.
pub(super) fn describe_ordered_type_sacrifices(
    choose: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    use crate::types::CardType;

    if choose.modes.len() != 6
        || choose.chooser != Some(PlayerFilter::You)
        || choose.min != Value::Fixed(1)
        || choose.max != Value::Fixed(1)
        || choose.choose_count != Value::Fixed(1)
        || choose.min_choose_count != Value::Fixed(1)
        || choose.allow_repeat
        || choose.allow_repeated_modes
        || choose.random
        || !choose.common_prefix_effects.is_empty()
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
        || choose.spree
        || choose.tiered
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.common_suffix_effect_count != 0
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode
        || choose.conditional_mode_range.is_some()
        || choose.presentation_label.is_some()
        || choose.endure
        || choose.cast_chooser.is_some()
        || choose.optional_choice
    {
        return None;
    }

    fn mode_order(mode: &crate::effect::EffectMode) -> Option<[CardType; 3]> {
        let [first, second, third] = mode.effects.as_slice() else {
            return None;
        };
        let mut types = Vec::with_capacity(3);
        for (rank, effect) in [first, second, third].into_iter().enumerate() {
            let for_players = effect.downcast_ref::<crate::effects::ForPlayersEffect>()?;
            let [select, sacrifice] = for_players.effects.as_slice() else {
                return None;
            };
            let select = select.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
            let sacrifice = sacrifice_view(sacrifice)?;
            let [card_type] = select.filter.card_types.as_slice() else {
                return None;
            };
            if !matches!(*card_type, CardType::Artifact | CardType::Creature | CardType::Enchantment | CardType::Land | CardType::Planeswalker | CardType::Battle)
                || for_players.filter != PlayerFilter::Any
                || for_players.sequential
                || for_players.starting_with_controller
                || for_players.stop_after_first_happened
                || *select != crate::effects::ChooseObjectsEffect::new(
                    ObjectFilter::default()
                        .with_type(*card_type)
                        .controlled_by(PlayerFilter::IteratedPlayer)
                        .in_zone(Zone::Battlefield),
                    ChoiceCount::exactly(rank + 1),
                    PlayerFilter::IteratedPlayer,
                    select.tag.clone(),
                )
                || *sacrifice.player != PlayerFilter::IteratedPlayer
                || *sacrifice.count != Value::Fixed((rank + 1) as i32)
                || *sacrifice.filter != ObjectFilter::tagged(select.tag.clone())
            {
                return None;
            }
            types.push(*card_type);
        }
        let [first, second, third] = types.as_slice() else {
            return None;
        };
        if first == second || first == third || second == third {
            return None;
        }
        Some([*first, *second, *third])
    }

    let first = mode_order(choose.modes.first()?)?;
    let mut seen = [false; 6];
    let permutations = [
        [first[0], first[1], first[2]],
        [first[0], first[2], first[1]],
        [first[1], first[0], first[2]],
        [first[1], first[2], first[0]],
        [first[2], first[0], first[1]],
        [first[2], first[1], first[0]],
    ];
    for mode in &choose.modes {
        let order = mode_order(mode)?;
        let index = permutations.iter().position(|candidate| *candidate == order)?;
        if std::mem::replace(&mut seen[index], true) {
            return None;
        }
    }
    let [first_type, second_type, third_type] = first.map(|card_type| card_type.plural_name().to_ascii_lowercase());
    Some(format!(
        "Choose an order for {first_type}, {second_type}, and {third_type}. Each player sacrifices one permanent of their choice of the first type, sacrifices two of their choice of the second type, then sacrifices three of their choice of the third type"
    ))
}

pub(super) fn describe_compact_choose_mode_branch(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let choose = effect.downcast_ref::<crate::effects::ChooseModeEffect>()?;
    describe_ordered_type_sacrifices(choose)
        .or_else(|| describe_endure_mode(choose))
        .or_else(|| describe_tap_or_untap_mode(choose))
        .or_else(|| describe_add_mana_choice_mode(choose))
        .or_else(|| describe_put_counter_choice_mode(choose))
        .or_else(|| describe_put_or_remove_counter_mode(choose))
}

pub(super) fn describe_conditional_dynamic_token_branch(effects: &[Effect]) -> Option<String> {
    let [create_effect, set_pt_effect] = effects else {
        return None;
    };
    let create = unwrap_basic_tag_wrappers(create_effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    let set_pt = unwrap_basic_tag_wrappers(set_pt_effect)
        .downcast_ref::<crate::effects::SetBasePowerToughnessEffect>()?;
    let created_tag = wrapped_effect_tag(create_effect)?;
    if create.count != Value::Fixed(1)
        || create.controller != PlayerFilter::You
        || create.controller_target.is_some()
        || create.enters_attacking
        || create.exile_at_end_of_combat
        || create.sacrifice_at_end_of_combat
        || create.sacrifice_at_next_end_step
        || create.exile_at_next_end_step
        || set_pt.duration != Until::Forever
        || set_pt.power.unhinted() != set_pt.toughness.unhinted()
        || matches!(set_pt.power.unhinted(), Value::Fixed(_))
        || !matches!(&set_pt.target, ChooseSpec::Tagged(tag) if tag == created_tag)
    {
        return None;
    }

    let token_blueprint = describe_create_token_blueprint(create);
    let token_phrase = if let Some(rest) = token_blueprint.strip_prefix("0/0 ") {
        if create.enters_tapped {
            format!("tapped X/X {rest}")
        } else {
            format!("X/X {rest}")
        }
    } else if token_blueprint.starts_with("X/X ") {
        if create.enters_tapped {
            format!("tapped {token_blueprint}")
        } else {
            token_blueprint
        }
    } else {
        return None;
    };

    let where_x =
        describe_where_x_basis(&set_pt.power).unwrap_or_else(|| describe_value(&set_pt.power));
    Some(format!(
        "create {}, where X is {where_x}",
        with_indefinite_article(&token_phrase)
    ))
}

pub(super) fn describe_source_labeled_choose_mode_branch(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let choose = effect.downcast_ref::<crate::effects::ChooseModeEffect>()?;
    if choose.random
        || choose.allow_repeated_modes
        || choose.disallow_previously_chosen_modes
        || choose.mode_point_costs.iter().any(|cost| *cost != 1)
    {
        return None;
    }
    let modes = choose
        .modes
        .iter()
        .map(|mode| {
            let source = mode.source_text.trim();
            (!source.is_empty()).then(|| ensure_trailing_period(source.trim_end_matches('.')))
        })
        .collect::<Option<Vec<_>>>()?;
    if modes.is_empty() {
        return None;
    }
    let header = describe_allowed_mode_counts_header(&choose.allowed_mode_counts)
        .unwrap_or_else(|| describe_mode_choice_header(
            &choose.choose_count,
            Some(&choose.min_choose_count),
            Some(choose.modes.len()),
        ));
    Some(format!("{header}\n• {}", modes.join("\n• ")))
}

pub(super) fn conditional_branch_destroy_no_regeneration_effect(
    effect: &Effect,
) -> Option<&crate::effects::DestroyNoRegenerationEffect> {
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>() {
        return Some(destroy);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return conditional_branch_destroy_no_regeneration_effect(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return conditional_branch_destroy_no_regeneration_effect(&tag_all.effect);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return conditional_branch_destroy_no_regeneration_effect(&with_id.effect);
    }
    None
}

pub(super) fn describe_destroy_no_regeneration_this_way_branch(
    effects: &[Effect],
) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let destroy = conditional_branch_destroy_no_regeneration_effect(effect)?;
    let ChooseSpec::All(filter) = destroy.spec.base() else {
        return None;
    };
    let noun = simple_filter_plural_noun(filter)?;
    Some(format!(
        "Destroy all {noun}. {} destroyed this way can't be regenerated",
        capitalize_first(&noun)
    ))
}

pub(super) fn describe_removed_counters_then_exile_by_mana_value(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || if_effect.predicate != EffectPredicate::Happened
        || !if_effect.else_.is_empty()
        || if_effect.then.len() != 1
    {
        return None;
    }

    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    let removed_counters = may.effects.iter().any(|effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::RemoveCountersEffect>()
            .is_some()
    });
    if !removed_counters {
        return None;
    }

    let exile = if_effect.then[0].downcast_ref::<crate::effects::ExileEffect>()?;
    let ChooseSpec::All(filter) = &exile.spec else {
        return None;
    };
    if !is_nonland_permanent_filter(filter) || !filter.other {
        return None;
    }
    let Some(crate::filter::Comparison::LessThanOrEqualExpr(value)) = filter.mana_value.as_ref()
    else {
        return None;
    };
    if !matches!(value.unhinted(), Value::EffectValue(id) if *id == with_id.id) {
        return None;
    }

    let text = "If you do, exile each other nonland permanent with mana value less than or equal to the number of counters removed this way";
    Some(text.to_string())
}

fn is_target_or_aliased_opponent(player: &PlayerFilter) -> bool {
    matches!(
        player,
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
            if matches!(inner.as_ref(), PlayerFilter::Opponent)
    )
}

pub(in crate::compiled_text) fn describe_declined_may_mill_then_damage(
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::DidNotHappen)
        || !if_effect.else_.is_empty()
        || if_effect.then.len() != 2
    {
        return None;
    }
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if !may
        .decider
        .as_ref()
        .is_some_and(is_target_or_aliased_opponent)
    {
        return None;
    }

    let tagged_mill = if_effect.then[0].downcast_ref::<crate::effects::TaggedEffect>()?;
    let mill = tagged_mill
        .effect
        .downcast_ref::<crate::effects::MillEffect>()?;
    let damage = if_effect.then[1].downcast_ref::<crate::effects::DealDamageEffect>()?;
    if !matches!(mill.player, PlayerFilter::You)
        || !matches!(
            &damage.target,
            ChooseSpec::Player(player) if is_target_or_aliased_opponent(player)
        )
    {
        return None;
    }
    let Value::TotalManaValue(filter) = damage.amount.unhinted() else {
        return None;
    };
    if !filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag == tagged_mill.tag
    }) {
        return None;
    }

    let mill_text = lowercase_first(&describe_effect(&if_effect.then[0]));
    Some(format!(
        "If the player doesn't, {mill_text}, then this creature deals damage to that player equal to the total mana value of those cards"
    ))
}

pub(super) fn describe_pay_mana_cost(pay_mana: &crate::effects::PayManaEffect) -> String {
    if let Some(object) = pay_mana.mana_cost_of.as_deref() {
        let owner = match object.base() {
            ChooseSpec::Tagged(tag) if tag.as_str() == "triggering" => "that spell's",
            _ => "its",
        };
        return if pay_mana.cost.pips().is_empty() {
            format!("{owner} mana cost")
        } else {
            format!("{} plus {owner} mana cost", pay_mana.cost.to_oracle())
        };
    }
    // "pay {G}, {W}, or {U}" (Isu the Abominable): one pip with three or
    // more single-symbol alternatives is a disjunctive payment, not a
    // printable hybrid symbol.
    if let [pip] = pay_mana.cost.pips()
        && pip.len() > 2
    {
        let symbols = pip
            .iter()
            .map(|symbol| crate::mana::ManaCost::from_pips(vec![vec![*symbol]]).to_oracle())
            .collect::<Vec<_>>();
        if let Some((last, rest)) = symbols.split_last() {
            return format!("{}, or {last}", rest.join(", "));
        }
    }
    let cost = pay_mana.cost.to_oracle();
    if pay_mana.independent_x_choice && cost == "{X}"
        && pay_mana.x_value.is_none() && pay_mana.x_maximum.is_none()
    {
        let colors = pay_mana.cost.spending_restrictions().iter().find_map(|restriction| {
            if let ironsmith_core::mana::ManaSpendingRestriction::OnX { colors, .. } = restriction {
                Some(*colors)
            } else { None }
        });
        if let Some(colors) = colors {
            if colors.count() == 1 {
                for (color, symbol) in [(crate::color::Color::White, "{W}"),
                    (crate::color::Color::Blue, "{U}"), (crate::color::Color::Black, "{B}"),
                    (crate::color::Color::Red, "{R}"), (crate::color::Color::Green, "{G}")] {
                    if colors.contains(color) { return format!("any amount of {symbol}"); }
                }
            }
        } else { return "any amount of mana".to_string(); }
    }
    if let Some(maximum) = pay_mana.x_maximum.as_ref() {
        let maximum = match maximum.unhinted() {
            Value::EventValue(EventValueSpec::LifeAmount) => {
                "the amount of life you gained".to_string()
            }
            _ => describe_value(maximum),
        };
        return format!("{cost}, where X is less than or equal to {maximum}");
    }
    match pay_mana.x_value.as_ref() {
        Some(value)
            if cost == "{X}"
                && value.has_surface_hint(ValueSurfaceHint::ForEach)
                && describe_for_each_multiplier_and_basis(value).is_some() =>
        {
            let (multiplier, basis) = describe_for_each_multiplier_and_basis(value)
                .expect("for-each payment basis checked in match guard");
            format!("{{{multiplier}}} for each {basis}")
        }
        Some(value) => format!("{cost}, where X is {}", describe_value(value)),
        None => cost,
    }
}

pub(super) fn describe_optional_setup_effect_for_if_happened(
    with_id: &crate::effects::WithIdEffect,
) -> Option<String> {
    if let Some(pay_mana) = with_id
        .effect
        .downcast_ref::<crate::effects::PayManaEffect>()
    {
        let player = describe_choose_spec(&pay_mana.player);
        if player == "you" {
            return Some(format!("You may pay {}", describe_pay_mana_cost(pay_mana)));
        }
        return Some(format!(
            "{player} may pay {}",
            describe_pay_mana_cost(pay_mana)
        ));
    }
    if let Some(pay_life) = with_id
        .effect
        .downcast_ref::<crate::effects::PayLifeEffect>()
    {
        let player = describe_choose_spec(&pay_life.player);
        let payment = describe_life_amount_phrase(&pay_life.amount);
        if player == "you" {
            return Some(format!("You may pay {payment}"));
        }
        return Some(format!("{player} may pay {payment}"));
    }

    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if !matches!(may.decider.as_ref(), None | Some(PlayerFilter::You)) {
        return None;
    }
    if let [payment] = may.effects.as_slice()
        && let Some(pay_mana) =
            unwrap_basic_tag_wrappers(payment).downcast_ref::<crate::effects::PayManaEffect>()
    {
        let player = describe_choose_spec(&pay_mana.player);
        if player == "you" {
            return Some(format!("You may pay {}", describe_pay_mana_cost(pay_mana)));
        }
        return Some(format!(
            "{player} may pay {}",
            describe_pay_mana_cost(pay_mana)
        ));
    }
    if may.effects.len() != 2 {
        return None;
    }
    let pay_mana = unwrap_basic_tag_wrappers(&may.effects[0])
        .downcast_ref::<crate::effects::PayManaEffect>()?;
    let life_payment = unwrap_basic_tag_wrappers(&may.effects[1]);
    let (life_player, life_amount) = if let Some(pay_life) =
        life_payment.downcast_ref::<crate::effects::PayLifeEffect>()
    {
        (&pay_life.player, &pay_life.amount)
    } else if let Some(lose_life) = life_payment.downcast_ref::<crate::effects::LoseLifeEffect>() {
        (&lose_life.player, &lose_life.amount)
    } else {
        return None;
    };
    if describe_choose_spec(&pay_mana.player) != "you"
        || life_player != &ChooseSpec::Player(PlayerFilter::You)
    {
        return None;
    }

    Some(format!(
        "You may pay {} and {}",
        pay_mana.cost.to_oracle(),
        describe_life_amount_phrase(life_amount)
    ))
}

pub(super) fn describe_roll_result_comparison(cmp: &Comparison) -> Option<String> {
    match cmp {
        Comparison::Equal(n) => Some(n.to_string()),
        Comparison::BetweenInclusive(min, max) => Some(format!("{min}-{max}")),
        Comparison::OneOf(values) if !values.is_empty() => {
            let nums = values.iter().map(i32::to_string).collect::<Vec<_>>();
            let list = match nums.len() {
                0 => return None,
                1 => nums[0].clone(),
                2 => format!("{} or {}", nums[0], nums[1]),
                _ => format!(
                    "{}, or {}",
                    nums[..nums.len() - 1].join(", "),
                    nums[nums.len() - 1]
                ),
            };
            Some(list)
        }
        _ => None,
    }
}

pub(super) fn describe_for_players_may_clause(
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<(String, String, String)> {
    if for_players.effects.len() != 1 {
        return None;
    }
    let may = for_players.effects[0].downcast_ref::<crate::effects::MayEffect>()?;
    if may
        .decider
        .as_ref()
        .is_some_and(|decider| *decider != PlayerFilter::IteratedPlayer)
    {
        return None;
    }

    let subject = describe_for_players_subject(&for_players.filter)?.to_string();
    let each_player =
        strip_leading_article(&describe_for_each_player_filter(&for_players.filter)).to_string();

    let action = describe_for_players_may_action(&for_players.filter, &may.effects)?;

    Some((subject, each_player, action))
}

pub(super) fn describe_for_players_didnt_followup(effects: &[Effect]) -> Option<String> {
    if effects.len() == 2
        && let Some(lose) = effects[0].downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(draw) = effects[1].downcast_ref::<crate::effects::DrawCardsEffect>()
        && matches!(
            lose.player,
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        )
        && draw.player == PlayerFilter::You
        && draw.count == Value::Fixed(1)
    {
        let amount = describe_value(&lose.amount);
        return Some(format!(
            "that player loses {amount} life and you draw a card"
        ));
    }

    let mut followup = describe_effect_list(effects);
    if let Some(rest) = followup.strip_prefix("you lose ") {
        followup = format!("that player loses {rest}");
    } else if let Some(rest) = followup.strip_prefix("you ") {
        let normalized = normalize_third_person_verb_phrase(rest);
        followup = format!("that player {normalized}");
    }
    Some(followup)
}

pub(crate) fn describe_with_id_then_for_players_if_didnt(
    with_id: &crate::effects::WithIdEffect,
    for_players: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    let antecedent = with_id
        .effect
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    let same_partition = antecedent.filter == for_players.filter;
    let opponents_within_all =
        antecedent.filter == PlayerFilter::Any && for_players.filter == PlayerFilter::Opponent;
    if (!same_partition && !opponents_within_all) || for_players.effects.len() != 1 {
        return None;
    }
    let if_effect = for_players.effects[0].downcast_ref::<crate::effects::IfEffect>()?;
    if if_effect.condition != with_id.id || !if_effect.else_.is_empty() {
        return None;
    }
    if matches!(
        if_effect.predicate,
        EffectPredicate::Happened | EffectPredicate::Chosen
    ) {
        // "Each player may discard their hand and draw five cards. Then Snort
        // deals 5 damage to each opponent who did."
        let followup = describe_for_players_didnt_followup(&if_effect.then)?;
        let head = followup.strip_suffix(" to that player")?;
        if !head.contains(" deals ") && !head.starts_with("Deal ") && !head.starts_with("deal ") {
            return None;
        }
        let (subject, _, action) = describe_for_players_may_clause(antecedent)?;
        if antecedent.filter == PlayerFilter::You {
            return None;
        }
        // The follow-up partition ("each opponent") may be narrower than the
        // optional-action partition ("each player").
        let each_player =
            strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                .to_string();
        // Two independent optional actions read as one conjoined may-clause
        // ("may discard their hand and draw five cards").
        let conjoined = antecedent.effects[0]
            .downcast_ref::<crate::effects::MayEffect>()
            .filter(|may| may.effects.len() == 2)
            .and_then(|may| {
                let first =
                    describe_for_players_may_action(&antecedent.filter, &may.effects[..1])?;
                let second =
                    describe_for_players_may_action(&antecedent.filter, &may.effects[1..])?;
                (!first.contains(", ")
                    && !second.contains(", ")
                    && !first.contains(". ")
                    && !second.contains(". "))
                .then(|| (first, second))
            });
        // "... to each opponent who discarded their hand this way" (Snort):
        // the result names the leading action of a conjoined pair.
        let relative = conjoined
            .as_ref()
            .and_then(|(first, _)| {
                let (verb, rest) = first.split_once(' ')?;
                let past = match verb {
                    "discard" => "discarded",
                    "sacrifice" => "sacrificed",
                    "exile" => "exiled",
                    _ => return None,
                };
                Some(format!("{past} {rest} this way"))
            })
            .unwrap_or_else(|| "did".to_string());
        let action = conjoined
            .map(|(first, second)| format!("{first} and {second}"))
            .unwrap_or(action);
        return Some(format!(
            "{subject} may {action}. Then {head} to each {each_player} who {relative}"
        ));
    }
    if if_effect.predicate != EffectPredicate::DidNotHappen {
        return None;
    }

    let followup = describe_for_players_didnt_followup(&if_effect.then)?;

    if antecedent.effects.len() == 1 {
        let setup = describe_effect(&with_id.effect)
            .trim()
            .trim_end_matches('.')
            .to_string();
        let each_player =
            strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                .to_string();
        if !setup.is_empty()
            && let Some(action) = followup
                .strip_prefix("that player ")
                .or_else(|| followup.strip_prefix("That player "))
        {
            let is_optional_per_player = antecedent.effects[0]
                .downcast_ref::<crate::effects::MayEffect>()
                .is_some_and(|may| {
                    may.decider
                        .as_ref()
                        .is_none_or(|decider| *decider == PlayerFilter::IteratedPlayer)
                });
            if is_optional_per_player {
                return Some(format!(
                    "{setup}, then each {each_player} who didn't {action}"
                ));
            }
            return Some(format!("{setup}. Each {each_player} who can't {action}"));
        }
    }

    let (subject, each_player, action) = describe_for_players_may_clause(antecedent)?;

    if antecedent.filter == PlayerFilter::You {
        Some(format!("{subject} may {action}. If you don't, {followup}"))
    } else if (followup.contains(" deals ")
        || followup.starts_with("Deal ")
        || followup.starts_with("deal "))
        && let Some(head) = followup.strip_suffix(" to that player")
    {
        // "Zoyowa deals 3 damage to each opponent who didn't."
        Some(format!(
            "{subject} may {action}. {} to each {each_player} who didn't",
            capitalize_first(head)
        ))
    } else {
        Some(format!(
            "{subject} may {action}. For each {each_player} who doesn't, {followup}"
        ))
    }
}

pub(super) fn describe_may_sacrifice_reflexive_condition(
    may: &crate::effects::MayEffect,
    predicate: &EffectPredicate,
) -> Option<String> {
    let [choose_effect, sacrifice_effect] = may.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let sacrifice = sacrifice_view(sacrifice_effect)?;
    describe_choose_then_sacrifice(choose, sacrifice)?;
    describe_counted_reflexive_sacrifice_condition(predicate, choose, sacrifice)
}

pub(super) fn describe_may_choose_then_sacrifice(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    let [choose_effect, sacrifice_effect] = may.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let sacrifice = sacrifice_view(sacrifice_effect)?;
    let compact = describe_choose_then_sacrifice(choose, sacrifice)?;
    let decider = may.decider.as_ref().unwrap_or(&choose.chooser);
    if decider != &choose.chooser || sacrifice.player != &choose.chooser {
        return None;
    }

    let (from_prefix, to_prefix) = match decider {
        PlayerFilter::Any => ("a player sacrifices ", "any player may sacrifice "),
        PlayerFilter::Opponent => ("an opponent sacrifices ", "any opponent may sacrifice "),
        PlayerFilter::NotYou => (
            "a player other than you sacrifices ",
            "any player other than you may sacrifice ",
        ),
        PlayerFilter::You => ("you sacrifice ", "you may sacrifice "),
        _ => return None,
    };
    let action = compact.strip_prefix(from_prefix)?;
    Some(format!("{to_prefix}{action}"))
}

fn is_outcome_count_value(value: &Value) -> bool {
    matches!(
        value.unhinted(),
        Value::EffectMetric {
            source: crate::effect::EffectMetricSource::Outcome,
            metric: crate::effect::EffectMetric::Count,
            ..
        } | Value::PendingEffectMetric {
            source: crate::effect::EffectMetricSource::Outcome,
            metric: crate::effect::EffectMetric::Count,
        }
    )
}

/// Render the reusable "pay this cost any number of times" shape whose
/// reflexive continuation consumes the repeat count.
///
/// The repeat's own outcome is the number of accepted iterations. Requiring
/// both the counter amount and the dynamic target count to read that outcome
/// keeps this compactor tied to executable provenance rather than card text.
fn describe_repeated_payment_then_counted_reflexive(
    with_id: &crate::effects::WithIdEffect,
    reflexive: &crate::effects::ReflexiveTriggerEffect,
) -> Option<String> {
    if reflexive.condition != with_id.id
        || reflexive.predicate != EffectPredicate::Value(crate::effect::Comparison::GreaterThan(0))
    {
        return None;
    }

    let repeat = with_id
        .effect
        .downcast_ref::<crate::effects::RepeatProcessEffect>()?;
    if repeat.predicate != EffectPredicate::Happened {
        return None;
    }
    let [repeat_effect] = repeat.effects.as_slice() else {
        return None;
    };
    let gate = repeat_branch_with_id(repeat_effect)?;
    if gate.id != repeat.condition {
        return None;
    }
    let may = structural_unwrap_render_wrappers(&gate.effect)
        .downcast_ref::<crate::effects::MayEffect>()?;
    if may
        .decider
        .as_ref()
        .is_some_and(|decider| *decider != PlayerFilter::You)
    {
        return None;
    }
    let [payment] = may.effects.as_slice() else {
        return None;
    };
    let pay_mana = structural_unwrap_render_wrappers(payment)
        .downcast_ref::<crate::effects::PayManaEffect>()?;

    let reflexive_effects = if let [effect] = reflexive.effects.as_slice()
        && let Some(sequence) = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::SequenceEffect>()
    {
        sequence.effects.as_slice()
    } else {
        reflexive.effects.as_slice()
    };
    let [counter_effect, phase_effect] = reflexive_effects else {
        return None;
    };
    let put_counters = structural_unwrap_render_wrappers(counter_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    let phase_out = structural_unwrap_render_wrappers(phase_effect)
        .downcast_ref::<crate::effects::PhaseOutEffect>()?;
    if !is_outcome_count_value(&put_counters.amount) {
        return None;
    }
    let ChooseSpec::WithCountValue(_, count, count_value) = phase_out.spec.unhinted() else {
        return None;
    };
    if !count.is_up_to_dynamic_x() || !is_outcome_count_value(count_value) {
        return None;
    }

    let counter_text = lowercase_first(&describe_effect(counter_effect));
    let phase_subject =
        describe_choose_spec(&phase_out.spec);
    if !phase_subject.starts_with("up to that many ") {
        return None;
    }
    Some(format!(
        "You may pay {} any number of times. When you pay this cost one or more times, {counter_text}, then {phase_subject} phase out",
        describe_pay_mana_cost(pay_mana)
    ))
}

pub(super) fn plural_equipment_attach_to_tagged_creature(effect: &Effect) -> bool {
    let Some(attach) = effect.downcast_ref::<crate::effects::AttachObjectsEffect>() else {
        return false;
    };
    if !matches!(attach.target, ChooseSpec::Tagged(_)) {
        return false;
    }
    let ChooseSpec::WithCount(inner, count) = &attach.objects else {
        return false;
    };
    if count.is_single() {
        return false;
    }
    let inner = match inner.as_ref() {
        ChooseSpec::Target(inner) => inner.as_ref(),
        other => other,
    };
    let ChooseSpec::Object(filter) = inner else {
        return false;
    };
    filter.subtypes == vec![crate::types::Subtype::Equipment] && filter.card_types.is_empty()
}

pub(crate) fn describe_with_id_then_reflexive_trigger(
    with_id: &crate::effects::WithIdEffect,
    reflexive: &crate::effects::ReflexiveTriggerEffect,
) -> Option<String> {
    if reflexive.condition != with_id.id {
        return None;
    }
    if let Some(compact) = describe_repeated_payment_then_counted_reflexive(with_id, reflexive) {
        return Some(compact);
    }

    let setup = describe_optional_setup_effect_for_if_happened(with_id)
        .unwrap_or_else(|| describe_effect(&with_id.effect));
    let setup = capitalize_first(&setup);
    // The reflexive trigger is its own trigger clause ("When you do, this
    // creature deals ...").
    let nested_trigger = ironsmith_core::filter_model::SourceDamageSubjectScope::for_new_sentence();
    let triggered = describe_reflexive_targeted_graveyard_cast_with_replacement(reflexive)
        // "When you do, target opponent exiles the top five cards of their
        // library. You may cast up to two spells from among the exiled cards
        // ..." keeps the exiled-collection cast surface inside the reflexive
        // body, as it does across resolution segments.
        .or_else(|| describe_segment_prior_exiled_collection_cast(&[], &reflexive.effects))
        .unwrap_or_else(|| describe_result_branch_effect_list(&reflexive.effects));
    drop(nested_trigger);
    let triggered = lowercase_first(&rebind_reflexive_matching_count_surface(
        reflexive, &triggered,
    ));
    let condition = if let Some(opening) =
        reflexive_source_power_gate_opening(reflexive) {
        opening
    } else if let Some(may) = with_id.effect.downcast_ref::<crate::effects::MayEffect>() {
        let who = may
            .decider
            .as_ref()
            .map(describe_player_filter)
            .unwrap_or_else(|| "you".to_string());
        if let Some(condition) =
            describe_may_sacrifice_reflexive_condition(may, &reflexive.predicate)
        {
            condition
        } else {
            match reflexive.predicate {
                EffectPredicate::DidNotHappen => {
                    if who == "you" {
                        "When you don't".to_string()
                    } else {
                        format!("When {who} doesn't")
                    }
                }
                // "you may pay {2} and sacrifice an Aura ... When you
                // sacrifice an Aura this way, ..." (Three Dog): a typed
                // result gate names the completed action.
                EffectPredicate::PriorEffectResult(_) => {
                    format!("When {}", describe_effect_predicate(&reflexive.predicate))
                }
                _ => {
                    if who == "you" {
                        "When you do".to_string()
                    } else {
                        format!("When {who} does")
                    }
                }
            }
        }
    } else {
        match reflexive.predicate {
            // "attach any number of target Equipment you control to target
            // creature you control. When one or more Equipment become
            // attached to that creature this way, ..." (Thorin): a
            // multi-object attach reports whether any attachment happened.
            EffectPredicate::Happened
                if plural_equipment_attach_to_tagged_creature(&with_id.effect) =>
            {
                "When one or more Equipment become attached to that creature this way"
                    .to_string()
            }
            EffectPredicate::Happened => "When you do".to_string(),
            EffectPredicate::HappenedNotReplaced => "When you do and it isn't replaced".to_string(),
            EffectPredicate::AffectedObjectMatchesCardType {
                card_type: CardType::Land,
                negated: true,
            } if with_id
                .effect
                .downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
                .is_some() =>
            {
                "When you exile a nonland card this way".to_string()
            }
            EffectPredicate::ExcessDamageDealt
            | EffectPredicate::ExcessDamageDealtToObjectMatching(_)
                if excess_damage_condition_target_from_effect(&with_id.effect).is_some() =>
            {
                let target = excess_damage_condition_target_from_effect(&with_id.effect)
                    .expect("guarded excess-damage target");
                format!("When excess damage is dealt to {target} this way")
            }
            // A repeated optional payment counts its iterations; oracle names
            // the action ("When you pay this cost one or more times"), not the
            // renderer's loop counter.
            EffectPredicate::Value(ironsmith_core::Comparison::GreaterThan(0))
                if repeat_process_repeats_a_payment(&with_id.effect) =>
            {
                "When you pay this cost one or more times".to_string()
            }
            _ => format!("When {}", describe_effect_predicate(&reflexive.predicate)),
        }
    };

    Some(format!("{setup}. {condition}, {triggered}"))
}

/// Whether an effect is a repeat loop whose body is an optional mana payment —
/// the "you may pay {cost} any number of times" shape.
fn repeat_process_repeats_a_payment(effect: &Effect) -> bool {
    fn body_is_optional_payment(effect: &Effect) -> bool {
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return body_is_optional_payment(&with_id.effect);
        }
        if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect>() {
            return may.effects.iter().all(body_is_optional_payment);
        }
        effect
            .downcast_ref::<crate::effects::PayManaEffect>()
            .is_some()
    }

    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return repeat_process_repeats_a_payment(&with_id.effect);
    }
    effect
        .downcast_ref::<crate::effects::RepeatProcessEffect>()
        .is_some_and(|repeat| {
            !repeat.effects.is_empty() && repeat.effects.iter().all(body_is_optional_payment)
        })
}

pub(super) fn describe_exile_play_then_reflexive_trigger(
    with_id: &crate::effects::WithIdEffect,
    reflexive: &crate::effects::ReflexiveTriggerEffect,
    grant: &crate::effects::GrantPlayTaggedEffect,
) -> Option<String> {
    if reflexive.condition != with_id.id
        || reflexive.predicate
            != (EffectPredicate::AffectedObjectMatchesCardType {
                card_type: CardType::Land,
                negated: true,
            })
    {
        return None;
    }
    let exile = with_id
        .effect
        .downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()?;
    let setup = describe_exile_top_then_play(exile, grant, false)?;
    let triggered = lowercase_first(&describe_result_branch_effect_list(&reflexive.effects));
    Some(format!(
        "{setup}. When you exile a nonland card this way, {triggered}"
    ))
}

pub(crate) fn describe_with_id_then_choose_new_targets(
    with_id: &crate::effects::WithIdEffect,
    choose_new: &crate::effects::ChooseNewTargetsEffect,
) -> Option<String> {
    if choose_new.from_effect != with_id.id {
        return None;
    }

    let base = describe_effect(&with_id.effect);
    let copy = with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>();
    let copy_reference =
        if copy.is_some_and(|copy| !matches!(copy.count.unhinted(), Value::Fixed(1))) {
            "the copies"
        } else {
            "the copy"
        };
    let chooser = choose_new
        .chooser
        .as_ref()
        .map(describe_player_filter)
        .unwrap_or_else(|| "you".to_string());
    // "that player copies it and may choose new targets for the copy": when
    // the same triggering player both copies the spell and may retarget the
    // copy, oracle wording keeps a single subject across both actions.
    if choose_new.may
        && copy.is_some_and(|copy| {
            copy.copier == PlayerFilter::IteratedPlayer
                && choose_new.chooser.as_ref() == Some(&PlayerFilter::IteratedPlayer)
        })
        && let Some(copied) = base.strip_prefix("Copy ")
    {
        // Inside the trigger that introduced the spell, oracle wording backs
        // into the pronoun: "that player copies it".
        let copied = if matches!(
            &with_id
                .effect
                .downcast_ref::<crate::effects::CopySpellEffect>()
                .expect("checked above")
                .target,
            ChooseSpec::Tagged(tag) if tag.as_str() == "triggering"
        ) {
            "it"
        } else {
            copied
        };
        return Some(format!(
            "That player copies {copied} and may choose new targets for the copy"
        ));
    }
    let choose_phrase = if choose_new.may {
        if chooser == "you" {
            format!("You may choose new targets for {copy_reference}")
        } else {
            format!("{chooser} may choose new targets for {copy_reference}")
        }
    } else if chooser == "you" {
        format!("You choose new targets for {copy_reference}")
    } else {
        format!("{chooser} chooses new targets for {copy_reference}")
    };

    Some(format!("{base}. {choose_phrase}"))
}

pub(crate) fn describe_with_id_then_may_choose_new_targets(
    with_id: &crate::effects::WithIdEffect,
    may: &crate::effects::MayEffect,
) -> Option<String> {
    let copy_effect = if let Some(tagged) = with_id
        .effect
        .downcast_ref::<crate::effects::TaggedEffect>()
    {
        tagged.effect.as_ref()
    } else {
        with_id.effect.as_ref()
    };
    let copy_spell = copy_effect.downcast_ref::<crate::effects::CopySpellEffect>()?;
    if may.effects.len() != 1 {
        return None;
    }
    let retarget = may.effects[0].downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    if !matches!(retarget.target, ChooseSpec::Tagged(_))
        || !matches!(retarget.mode, crate::effects::RetargetMode::All)
        || retarget.require_change
    {
        return None;
    }

    let base = describe_effect(&with_id.effect);
    let chooser = may
        .decider
        .as_ref()
        .map(describe_player_filter)
        .unwrap_or_else(|| describe_player_filter(&retarget.chooser));
    let copy_reference = if matches!(copy_spell.count.unhinted(), Value::Fixed(1)) {
        "the copy"
    } else {
        "the copies"
    };
    let new_targets = if retarget.singular_new_target_surface {
        "a new target"
    } else {
        "new targets"
    };
    let choose_phrase = if chooser == "you" {
        format!("You may choose {new_targets} for {copy_reference}")
    } else {
        format!("{chooser} may choose {new_targets} for {copy_reference}")
    };

    Some(format!("{base}. {choose_phrase}"))
}

pub(super) enum SearchDestination {
    Battlefield {
        tapped: bool,
        controller: PlayerFilter,
        counters: Vec<ironsmith_core::BattlefieldEntryCounterSpec>,
    },
    Hand,
    Graveyard,
    Exile,
    LibraryTop,
}

pub(crate) fn describe_search_origin_zones(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    describe_search_origin_zones_with(choose, "and/or")
}

/// [`describe_search_origin_zones`] with the library-and-graveyard
/// conjunction chosen by the caller: a searched set an opponent then
/// partitions is printed "your library and graveyard" (Ecological
/// Appreciation), not the optional-zone "and/or" of a single-card search.
pub(crate) fn describe_search_origin_zones_with(
    choose: &crate::effects::ChooseObjectsEffect,
    library_graveyard_conjunction: &str,
) -> Option<String> {
    let zones = choose_search_zones(choose)?;

    let owner = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    // A controller-relative searcher promoted to the clause subject searches
    // its own controller-relative library: "its controller may search their
    // library" (Dire-Strain Rampage), however the library owner is keyed.
    let owner_text = if is_subject_player(&choose.chooser)
        && matches!(choose.chooser, PlayerFilter::ControllerOf(_))
        && matches!(owner, PlayerFilter::ControllerOf(_))
    {
        "their".to_string()
    } else {
        describe_possessive_player_filter(owner)
    };
    let has_zone = |z: Zone| zones.contains(&z);
    let zone_text = match zones.as_slice() {
        [Zone::Library] => format!("{owner_text} library"),
        _ if zones.len() == 3
            && has_zone(Zone::Graveyard)
            && has_zone(Zone::Hand)
            && has_zone(Zone::Library) =>
        {
            let conjunction = if choose.chooser == PlayerFilter::You && *owner == PlayerFilter::You
            {
                "and/or"
            } else {
                "and"
            };
            format!("{owner_text} graveyard, hand, {conjunction} library")
        }
        _ if zones.len() == 2 && has_zone(Zone::Hand) && has_zone(Zone::Library) => {
            let conjunction = if choose.optional_search_zones { "and/or" } else { "and" };
            format!("{owner_text} hand {conjunction} library")
        }
        [Zone::Library, Zone::Graveyard] => {
            format!("{owner_text} library {library_graveyard_conjunction} graveyard")
        }
        [Zone::Library, Zone::OutsideGame] => {
            format!("{owner_text} library and/or outside the game")
        }
        [Zone::Graveyard, Zone::Library] => {
            format!("{owner_text} graveyard and/or library")
        }
        _ if zones.len() == 3
            && has_zone(Zone::Library)
            && has_zone(Zone::Graveyard)
            && has_zone(Zone::OutsideGame) =>
        {
            format!("{owner_text} library, graveyard, and/or outside the game")
        }
        [Zone::Graveyard] => format!("{owner_text} graveyard"),
        [Zone::Hand] => format!("{owner_text} hand"),
        [Zone::OutsideGame] => "outside the game".to_string(),
        other => {
            let parts = other
                .iter()
                .map(|zone| match zone {
                    Zone::Battlefield => "battlefield".to_string(),
                    Zone::Hand => "hand".to_string(),
                    Zone::Graveyard => "graveyard".to_string(),
                    Zone::Library => "library".to_string(),
                    Zone::Stack => "stack".to_string(),
                    Zone::Exile => "exile".to_string(),
                    Zone::Command => "command zone".to_string(),
                    Zone::Ante => "ante".to_string(),
                    Zone::OutsideGame => "outside the game".to_string(),
                })
                .collect::<Vec<_>>();
            match parts.as_slice() {
                [only] => format!("{owner_text} {only}"),
                [first, second] => format!("{owner_text} {first} and {second}"),
                [rest @ .., last] => {
                    format!("{owner_text} {} and {last}", rest.join(", "))
                }
                [] => return None,
            }
        }
    };

    Some(zone_text)
}

pub(super) fn describe_delirium_countered_spell_same_name_search(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    let crate::effect::Condition::PlayerHasCardTypesInGraveyardOrMore { player, count } =
        &conditional.condition
    else {
        return None;
    };
    if *player != PlayerFilter::You || *count != 4 || !conditional.if_false.is_empty() {
        return None;
    }

    // Source-sentence lowering preserves the coordinated search, exile, and
    // shuffle clause in a singleton sequence. Inspect that structural wrapper
    // without weakening any of the tag, zone, owner, or cardinality checks
    // below; older callers may still provide the three effects directly.
    let branch = match conditional.if_true.as_slice() {
        [effect]
            if effect
                .downcast_ref::<crate::effects::SequenceEffect>()
                .is_some_and(|sequence| {
                    sequence.surface == ironsmith_core::SequenceSurface::CommaThen
                }) =>
        {
            &effect
                .downcast_ref::<crate::effects::SequenceEffect>()?
                .effects
        }
        effects => effects,
    };
    let [choose_effect, for_each_effect, shuffle_effect] = branch else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if !choose.is_search
        || choose.chooser != PlayerFilter::You
        || choose.count.min != 0
        || choose.count.max.is_some()
        || choose.search_mode != SearchSelectionMode::Optional
        || choose.reveal
    {
        return None;
    }
    let zones = choose_search_zones(choose)?;
    if zones.len() != 3
        || !zones.contains(&Zone::Graveyard)
        || !zones.contains(&Zone::Hand)
        || !zones.contains(&Zone::Library)
    {
        return None;
    }
    let same_name_tag = choose
        .filter
        .tagged_constraints
        .iter()
        .find(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
        })?
        .tag
        .as_str();
    let countered_spell_search = same_name_tag.starts_with("countered_")
        && matches!(
            choose.filter.owner.as_ref(),
            Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
        );
    let source_exiled_card_search = same_name_tag == crate::tag::SOURCE_EXILED_TAG
        && choose.filter.owner.as_ref() == Some(&PlayerFilter::target_opponent());
    if !countered_spell_search && !source_exiled_card_search {
        return None;
    }
    let mut unqualified_filter = choose.filter.clone();
    unqualified_filter.owner = None;
    unqualified_filter.tagged_constraints.clear();
    if unqualified_filter != ObjectFilter::default() {
        return None;
    }

    let for_each = for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    if for_each.tag != choose.tag || for_each.effects.len() != 1 {
        return None;
    }
    let move_effect =
        if let Some(tagged) = for_each.effects[0].downcast_ref::<crate::effects::TaggedEffect>() {
            tagged.effect.as_ref()
        } else {
            &for_each.effects[0]
        };
    let move_to_zone = move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_zone.zone != Zone::Exile
        || move_to_zone.to_top
        || !matches!(&move_to_zone.target, ChooseSpec::Tagged(tag) if tag == &choose.tag)
    {
        return None;
    }

    let shuffle = shuffle_effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()?;
    let expected_shuffle_player = if countered_spell_search {
        PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target)
    } else {
        PlayerFilter::target_opponent()
    };
    if shuffle.player != expected_shuffle_player {
        return None;
    }

    Some(if countered_spell_search {
        concat!(
            "Delirium — If there are four or more card types among cards in your graveyard, ",
            "search the graveyard, hand, and library of that spell's controller for any number ",
            "of cards with the same name as that spell, exile those cards, then that player shuffles"
        )
        .to_string()
    } else {
        concat!(
            "Delirium — If there are four or more card types among cards in your graveyard, ",
            "search that player's graveyard, hand, and library for any number of cards with the ",
            "same name as the exiled card, exile those cards, then that player shuffles"
        )
        .to_string()
    })
}

pub(crate) fn describe_search_choose_then_put(
    choose: &crate::effects::ChooseObjectsEffect,
    put: &crate::effects::PutOntoBattlefieldEffect,
    shuffle: Option<&crate::effects::ShuffleLibraryEffect>,
) -> Option<String> {
    if !matches!(put.target.base(), ChooseSpec::Tagged(tag) if tag == &choose.tag) {
        return None;
    }
    let collection = crate::effects::ForEachTaggedEffect::new(
        choose.tag.clone(), vec![Effect::new(put.clone())],
    );
    describe_search_choose_for_each(choose, &collection, shuffle, false)
}

/// Who a search's follow-up steps are spoken by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearcherVoice {
    /// The searched library's owner is named again for the shuffle ("Then
    /// that player shuffles") unless it is you.
    Default,
    /// The searching player is the actor of every step, in the imperative
    /// form a leading "may" governs ("each player may search their library
    /// ..., put it ..., then shuffle").
    Imperative,
    /// The searching player is the third-person subject of every step
    /// ("target player searches their library ..., puts it ..., then
    /// shuffles").
    ThirdPerson,
}

thread_local! {
    static SEARCHER_VOICE: std::cell::Cell<SearcherVoice> =
        const { std::cell::Cell::new(SearcherVoice::Default) };
}

pub(crate) fn searcher_voice() -> SearcherVoice {
    SEARCHER_VOICE.with(std::cell::Cell::get)
}

/// Render `render` with a search's follow-up steps spoken in `voice`.
pub(crate) fn with_searcher_voice<T>(voice: SearcherVoice, render: impl FnOnce() -> T) -> T {
    struct Restore(SearcherVoice);
    impl Drop for Restore {
        fn drop(&mut self) {
            SEARCHER_VOICE.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(SEARCHER_VOICE.with(|cell| cell.replace(voice)));
    render()
}

pub(crate) fn describe_search_choose_for_each(
    choose: &crate::effects::ChooseObjectsEffect,
    for_each: &crate::effects::ForEachTaggedEffect,
    shuffle: Option<&crate::effects::ShuffleLibraryEffect>,
    shuffle_before_move: bool,
) -> Option<String> {
    fn is_same_name_search(filter: &ObjectFilter) -> bool {
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
        })
    }

    fn matches_search_move_target(spec: &ChooseSpec, tag: &str) -> bool {
        matches!(spec, ChooseSpec::Iterated)
            || matches!(spec.base(), ChooseSpec::Tagged(found) if found.as_str() == tag)
            || choose_spec_references_exact_tag(spec, &TagKey::from(tag))
    }

    let search_like = choose.is_search
        || (choose.tag.as_str().starts_with("searched_")
            && choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library)));
    if !search_like {
        return None;
    }
    if for_each.tag != choose.tag || for_each.effects.is_empty() || for_each.effects.len() > 3 {
        return None;
    }
    let search_owner_filter = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    let search_origin = describe_search_origin_zones(choose)?;
    let searched_library =
        choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library));
    let searched_multiple_zones = choose_search_zones(choose).is_some_and(|zones| zones.len() > 1);
    let voice = searcher_voice();
    // The step after the search's first comma agrees with its speaker.
    let put = if voice == SearcherVoice::ThirdPerson { "puts" } else { "put" };
    let shuffle_clause = if describe_player_filter(search_owner_filter) == "you" {
        "shuffle".to_string()
    } else {
        "that player shuffles".to_string()
    };

    let move_effect = unwrap_basic_tag_wrappers(&for_each.effects[0]);
    let (attachment_suffix, attachment_target) = match for_each.effects.as_slice() {
        [_] => (None, None),
        [_, attach_effect] => {
            let attach = unwrap_basic_tag_wrappers(attach_effect)
                .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
            if !matches_search_move_target(&attach.objects, choose.tag.as_str()) {
                return None;
            }
            (
                Some(format!(
                    " attached to {}",
                    describe_choose_spec(&attach.target)
                )),
                None,
            )
        }
        [_, attachment_choice_effect, attach_effect] => {
            let attach = unwrap_basic_tag_wrappers(attach_effect)
                .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
            if !matches_search_move_target(&attach.objects, choose.tag.as_str())
                || !choose.count.is_single()
            {
                return None;
            }
            if let Some(attachment_choice) =
                attachment_choice_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            {
                if !attachment_choice.count.is_single()
                    || attachment_choice.count_value.is_some()
                    || attachment_choice.aggregate_constraint.is_some()
                    || attachment_choice.is_search
                    || attachment_choice.reveal
                    || attachment_choice.count.is_random()
                    || choose_primary_zone(attachment_choice) != Some(Zone::Battlefield)
                    || !same_search_player_filter(&attachment_choice.chooser, &choose.chooser)
                    || !choose_spec_references_exact_tag(&attach.target, &attachment_choice.tag)
                {
                    return None;
                }
                (None, Some(describe_choose_selection(attachment_choice)))
            } else {
                let (target_tag, target_only) =
                    tagged_target_only_effect(attachment_choice_effect)?;
                let target_filter = match target_only.target.unhinted() {
                    ChooseSpec::Target(target) => match target.unhinted() {
                        ChooseSpec::Object(filter) => filter,
                        _ => return None,
                    },
                    _ => return None,
                };
                if target_only.explicit_declaration
                    || target_only.chooser.is_some()
                    || target_filter.zone != Some(Zone::Battlefield)
                    || !choose_spec_references_exact_tag(&attach.target, target_tag)
                {
                    return None;
                }
                (
                    Some(format!(
                        " attached to {}",
                        describe_choose_spec(&target_only.target)
                    )),
                    None,
                )
            }
        }
        _ => return None,
    };

    let destination =
        if let Some(put) = move_effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>() {
            if !matches_search_move_target(&put.target, choose.tag.as_str()) {
                return None;
            }
            SearchDestination::Battlefield {
                tapped: put.tapped,
                controller: put.controller.clone(),
                counters: put.enters_with_counters.clone(),
            }
        } else if let Some(return_to_hand) =
            move_effect.downcast_ref::<crate::effects::ReturnToHandEffect>()
        {
            if !matches_search_move_target(&return_to_hand.spec, choose.tag.as_str()) {
                return None;
            }
            SearchDestination::Hand
        } else if let Some(move_to_zone) =
            move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
        {
            if !matches_search_move_target(&move_to_zone.target, choose.tag.as_str()) {
                return None;
            }
            if move_to_zone.zone == Zone::Battlefield {
                SearchDestination::Battlefield {
                    tapped: move_to_zone.enters_tapped,
                    controller: choose.chooser.clone(),
                    counters: move_to_zone.enters_with_counters.clone(),
                }
            } else if move_to_zone.zone == Zone::Hand {
                SearchDestination::Hand
            } else if move_to_zone.zone == Zone::Graveyard {
                SearchDestination::Graveyard
            } else if move_to_zone.zone == Zone::Exile {
                SearchDestination::Exile
            } else if move_to_zone.zone == Zone::Library && move_to_zone.to_top {
                SearchDestination::LibraryTop
            } else {
                return None;
            }
        } else {
            return None;
        };

    if let Some(shuffle) = shuffle
        && !same_search_player_filter(&shuffle.player, search_owner_filter)
    {
        return None;
    }

    let mut implied_filter = choose.filter.clone();
    // The searched library owner is already called out by "Search ... library".
    implied_filter.owner = None;
    // The search origin already names the library, so repeating "in library" in the
    // object description makes oracle-like text noisier without adding information.
    if searched_library && implied_filter.zone == Some(Zone::Library) {
        implied_filter.zone = None;
    }
    // Keep the library context available while choosing the noun, then remove
    // only its redundant location clause. Explicit permanent-card filters stay
    // on the older typed path so their subtype ordering remains unchanged.
    let implied_filter_text = if implied_filter == ObjectFilter::default() {
        "card".to_string()
    } else if searched_library
        && choose.filter.zone == Some(Zone::Library)
        && !filter_explicitly_selects_permanent_cards(&choose.filter)
    {
        describe_nonbattlefield_card_filter_without_zone(&implied_filter, Zone::Library)
    } else {
        let desc = implied_filter.description();
        // For multi-zone searches the zone is None, so the base noun defaults
        // to "permanent". Replace it with "card" for search contexts.
        if searched_multiple_zones && implied_filter.zone.is_none() {
            desc.to_string()
        } else {
            desc
        }
    };
    let filter_text = if choose.description.trim().is_empty()
        || choose.description.trim().eq_ignore_ascii_case("choose")
        || choose.description.trim().eq_ignore_ascii_case("objects")
    {
        implied_filter_text
    } else {
        normalize_search_descriptor_for_origin(choose.description.trim(), searched_library)
    };
    let selection_text = if choose.count.max == Some(1) {
        with_indefinite_article(&filter_text)
    } else if describe_runtime_choice_count(choose).is_some() {
        describe_search_selection_from_filter_text(choose, &filter_text)
    } else {
        let mut count_text = describe_choice_count(&choose.count);
        // "search your library for two basic land cards": a fixed authored
        // count names how many to find; a hidden-zone search may still find
        // fewer (CR 701.23d), so only an authored "exactly" says so.
        if searched_library
            && choose.count.max == Some(choose.count.min)
            && choose.count.min > 1
            && !choose.count.explicit_exactly
            && !choose.count.dynamic_x
            && !choose.count.random
            && let Some(word) = number_word(choose.count.min as i32)
        {
            count_text = word;
        }
        if count_text == "any number" {
            count_text = if is_same_name_search(&choose.filter)
                && choose.search_mode == crate::effect::SearchSelectionMode::AllMatching
            {
                "all".to_string()
            } else {
                "any number of".to_string()
            };
        }
        if filter_text.eq_ignore_ascii_case("card") {
            if count_text == "all" {
                "all cards".to_string()
            } else if count_text == "any number of" {
                "any number of cards".to_string()
            } else {
                format!("{count_text} cards")
            }
        } else {
            format!("{count_text} {}", pluralize_noun_phrase(&filter_text))
        }
    };
    // "any number of creature cards with total mana value 6 or less"
    // (Protean Hulk): the aggregate bound belongs to the searched set.
    let selection_text = if choose.aggregate_constraint.is_some()
        && !selection_text.contains(" with total ")
    {
        format!(
            "{selection_text}{}",
            super::player_and_zone_effects::describe_choice_aggregate_constraint_suffix(choose)
        )
    } else {
        selection_text
    };
    let selection_text = if is_same_name_search(&choose.filter)
        && (!choose.filter.card_types.is_empty()
            || !choose.filter.all_card_types.is_empty()
            || !choose.filter.subtypes.is_empty()
            || choose.filter.name.is_some())
    {
        let mut typed_filter = choose.filter.clone();
        typed_filter.tagged_constraints.retain(|constraint| {
            constraint.relation != crate::filter::TaggedOpbjectRelation::SameNameAsTagged
        });
        let typed_text = if typed_filter == ObjectFilter::default() {
            "card".to_string()
        } else {
            normalize_search_descriptor_for_origin(&typed_filter.description(), searched_library)
        };
        let type_cards = if filter_explicitly_selects_permanent_cards(&typed_filter) {
            typed_text
        } else {
            describe_search_selection_with_cards(&typed_text)
        };
        let type_cards = strip_leading_article(&type_cards);
        // "with the same name as target nontoken creature" (Bifurcate): a
        // target declaration folded into this search names the compared
        // object itself.
        let same_name_as = choose
            .filter
            .tagged_constraints
            .iter()
            .filter(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            })
            .find_map(|constraint| {
                ironsmith_core::filter_model::folded_target_declaration(constraint.tag.as_str())
            })
            .map_or_else(|| "with that name".to_string(), |declaration| {
                format!("with the same name as {declaration}")
            });
        if choose.count.max == Some(1) {
            format!("{} {same_name_as}", with_indefinite_article(type_cards))
        } else {
            let count_prefix = if choose.count.max.is_some() {
                describe_choice_count(&choose.count)
            } else if choose.search_mode == crate::effect::SearchSelectionMode::Optional {
                "any number of".to_string()
            } else {
                "all".to_string()
            };
            format!(
                "{count_prefix} {} {same_name_as}",
                pluralize_noun_phrase(type_cards)
            )
        }
    } else if searched_library
        && choose.count.max == Some(1)
        && choose.count_value.is_none()
        && filter_explicitly_selects_permanent_cards(&choose.filter)
    {
        describe_single_search_filter_in_zone(&implied_filter, Zone::Library)
    } else {
        describe_search_selection_with_cards_preserving_where(&selection_text)
    };
    // A death/cast trigger supplies the comparison object for the authored
    // shorthand "with lesser mana value". Keep the typed relation in the
    // filter for legality, but do not invent an explicit "than it" in search
    // surfaces when the comparison tag is the triggering object.
    let selection_text = if choose.filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == "triggering"
            && constraint.relation == crate::filter::TaggedOpbjectRelation::ManaValueLtTagged
    }) {
        selection_text
            .strip_suffix(" with lesser mana value than it")
            .map(|head| format!("{head} with lesser mana value"))
            .unwrap_or_else(|| selection_text.clone())
    } else {
        selection_text
    };
    let selection_text = title_case_named_card_selection(&selection_text);
    let pronoun = if choose.count.max == Some(1) {
        choose
            .search_result_reference_surface
            .map(ironsmith_core::SearchResultReferenceSurface::as_str)
            .unwrap_or("it")
    } else if choose
        .count_value
        .as_ref()
        .is_some_and(|value| value.has_surface_hint(ValueSurfaceHint::Difference))
    {
        // "A number of ... cards less than or equal to the difference"
        // introduces a named collection, so its move refers back to "those
        // cards"; ordinary plural searches retain the shorter "them".
        "those cards"
    } else {
        "them"
    };
    let move_reference = if choose.count.max == Some(1) {
        pronoun
    } else {
        match choose.search_result_reference_surface {
            Some(ironsmith_core::SearchResultReferenceSurface::ThoseCards) => "those cards",
            Some(ironsmith_core::SearchResultReferenceSurface::Them) => "them",
            _ => pronoun,
        }
    };
    let reveal_reference = if choose.count.max == Some(1) {
        choose
            .search_reveal_reference_surface
            .map(ironsmith_core::SearchResultReferenceSurface::as_str)
            .unwrap_or(pronoun)
    } else {
        match choose.search_reveal_reference_surface {
            Some(ironsmith_core::SearchResultReferenceSurface::ThoseCards) => "those cards",
            Some(ironsmith_core::SearchResultReferenceSurface::Them) => "them",
            _ => pronoun,
        }
    };
    let reveal_clause = if choose.reveal {
        format!(", reveal {reveal_reference}")
    } else {
        String::new()
    };
    let same_name_exile_search =
        is_same_name_search(&choose.filter) && matches!(destination, SearchDestination::Exile);
    if attachment_suffix.is_some() && !matches!(&destination, SearchDestination::Battlefield { .. })
    {
        return None;
    }

    let mut text;
    match destination {
        SearchDestination::Battlefield {
            tapped,
            controller,
            counters,
        } => {
            let control_suffix = if same_search_player_filter(&controller, search_owner_filter) {
                String::new()
            } else {
                format!(
                    " under {} control",
                    describe_possessive_player_filter(&controller)
                )
            };
            // Keep an iterated player's optional search and placement in one
            // clause; the definition of X belongs after the complete action.
            let deferred_where =
                if choose.chooser == PlayerFilter::IteratedPlayer && !shuffle_before_move {
                    selection_text.split_once(", where X is ")
                } else {
                    None
                };
            text = if let Some((selection, _)) = deferred_where {
                format!(
                    "Search {search_origin} for {selection}{reveal_clause} and put {pronoun} onto the battlefield{control_suffix}"
                )
            } else if selection_text.contains(", where X is ") && !shuffle_before_move {
                // "..., where X is this creature's power, put them onto the
                // battlefield" keeps the comma when the result is a bare
                // pronoun; "those cards" opens a new sentence.
                // A same-sentence "..., put those cards onto the battlefield"
                // (Harvest Season) records its authored "those cards".
                let comma_put = format!(", {put}");
                let (joiner, moved) = if pronoun == "them"
                    && reveal_clause.is_empty()
                    && choose.search_result_reference_surface
                        == Some(ironsmith_core::SearchResultReferenceSurface::Them)
                {
                    (comma_put.as_str(), pronoun)
                } else if reveal_clause.is_empty()
                    && choose.count.max != Some(1)
                    && choose.search_result_reference_surface
                        == Some(ironsmith_core::SearchResultReferenceSurface::ThoseCards)
                {
                    (comma_put.as_str(), "those cards")
                } else {
                    (". Put", pronoun)
                };
                format!(
                    "Search {search_origin} for {selection_text}{reveal_clause}{joiner} {moved} onto the battlefield{control_suffix}"
                )
            } else if shuffle.is_some() && shuffle_before_move {
                format!(
                    "Search {search_origin} for {}{}, {}, then put {} onto the battlefield{}",
                    selection_text, reveal_clause, shuffle_clause, pronoun, control_suffix
                )
            } else {
                let put_joiner = if searched_multiple_zones || attachment_suffix.is_some() {
                    " and put".to_string()
                } else {
                    format!(", {put}")
                };
                format!(
                    "Search {search_origin} for {}{}{put_joiner} {} onto the battlefield{}",
                    selection_text, reveal_clause, pronoun, control_suffix
                )
            };
            if tapped {
                text.push_str(" tapped");
            }
            text = super::player_and_zone_effects::append_battlefield_entry_counter_surface(
                text, &counters,
            );
            if let Some(attachment_suffix) = attachment_suffix.as_deref() {
                text.push_str(attachment_suffix);
            }
            if let Some(attachment_target) = attachment_target.as_deref() {
                text.push_str(&format!(", attach {pronoun} to {attachment_target}"));
            }
            if let Some((_, definition)) = deferred_where {
                text.push_str(&format!(", where X is {definition}"));
            }
        }
        SearchDestination::Hand => {
            text = if selection_text.contains(", where X is ") && !shuffle_before_move {
                if let Some(revealed) = reveal_clause.trim_start().strip_prefix(", reveal ") {
                    let move_pronoun = if pronoun == "those cards" {
                        "them"
                    } else {
                        pronoun
                    };
                    format!(
                        "Search {search_origin} for {selection_text}. Reveal {revealed}, put {move_pronoun} into {} hand",
                        describe_possessive_player_filter(search_owner_filter)
                    )
                } else {
                    format!(
                        "Search {search_origin} for {selection_text}. Put {pronoun} into {} hand",
                        describe_possessive_player_filter(search_owner_filter)
                    )
                }
            } else if shuffle.is_some() && shuffle_before_move {
                format!(
                    "Search {search_origin} for {}{}, {}, then put {} into {} hand",
                    selection_text,
                    reveal_clause,
                    shuffle_clause,
                    pronoun,
                    describe_possessive_player_filter(search_owner_filter)
                )
            } else {
                format!(
                    "Search {search_origin} for {}{}, {put} {} into {} hand",
                    selection_text,
                    reveal_clause,
                    pronoun,
                    describe_possessive_player_filter(search_owner_filter)
                )
            };
        }
        SearchDestination::Graveyard => {
            // The searched library already introduced a targeted owner
            // ("search target opponent's library ... put them into their
            // graveyard"); the destination refers back to that player.
            let graveyard_owner = if matches!(search_owner_filter, PlayerFilter::Target(_)) {
                "their".to_string()
            } else {
                describe_possessive_player_filter(search_owner_filter)
            };
            text = if shuffle.is_some() && shuffle_before_move {
                format!(
                    "Search {search_origin} for {}{}, {}, then put {} into {graveyard_owner} graveyard",
                    selection_text,
                    reveal_clause,
                    shuffle_clause,
                    pronoun,
                )
            } else {
                format!(
                    "Search {search_origin} for {}{}, {put} {} into {graveyard_owner} graveyard",
                    selection_text,
                    reveal_clause,
                    pronoun,
                )
            };
        }
        SearchDestination::Exile => {
            text = if shuffle.is_some() && shuffle_before_move {
                format!(
                    "Search {search_origin} for {}{}, {}, then exile {}",
                    selection_text, reveal_clause, shuffle_clause, pronoun,
                )
            } else if selection_text.starts_with("all ") {
                format!(
                    "Search {search_origin} for {}{} and exile {}",
                    selection_text, reveal_clause, pronoun,
                )
            } else if selection_text.contains(", where X is ") {
                format!(
                    "Search {search_origin} for {}{} and exile {}",
                    selection_text, reveal_clause, pronoun,
                )
            } else {
                format!(
                    "Search {search_origin} for {}{} and exile {}",
                    selection_text, reveal_clause, pronoun,
                )
            };
        }
        SearchDestination::LibraryTop => {
            let move_reference = if choose.count.max == Some(1)
                && choose.filter.has_explicit_card_noun()
                && choose.search_result_reference_surface.is_none()
            {
                "the card"
            } else {
                move_reference
            };
            text = if shuffle.is_some() && shuffle_before_move {
                format!(
                    "Search {search_origin} for {}{}, then {} and put {} on top",
                    selection_text, reveal_clause, shuffle_clause, move_reference
                )
            } else {
                format!(
                    "Search {search_origin} for {}{}, {put} {} on top of {} library",
                    selection_text,
                    reveal_clause,
                    move_reference,
                    describe_possessive_player_filter(search_owner_filter)
                )
            };
            if !choose.count.is_single() && choose.search_top_in_any_order_surface.unwrap_or(false)
            {
                text.push_str(" in any order");
            }
        }
    }
    if shuffle.is_some() && !shuffle_before_move && searched_library {
        if searched_multiple_zones {
            if same_name_exile_search {
                text.push_str(". ");
                text.push_str(if describe_player_filter(search_owner_filter) == "you" {
                    "Then shuffle"
                } else {
                    "Then that player shuffles"
                });
            } else {
                let conditional_shuffle_clause =
                    if describe_player_filter(search_owner_filter) == "you" {
                        "If you search your library this way, shuffle".to_string()
                    } else {
                        format!(
                            "If {} searches their library this way, {}",
                            describe_player_filter(search_owner_filter),
                            shuffle_clause
                        )
                    };
                text.push_str(". ");
                text.push_str(&conditional_shuffle_clause);
            }
        } else if describe_player_filter(search_owner_filter) == "you"
            || voice == SearcherVoice::Imperative
        {
            text.push_str(", ");
            text.push_str(super::search_shuffle_connective());
            text.push_str("shuffle");
        } else if voice == SearcherVoice::ThirdPerson {
            text.push_str(", ");
            text.push_str(super::search_shuffle_connective());
            text.push_str("shuffles");
        } else {
            text.push_str(". Then that player shuffles");
        }
    }
    Some(text)
}

#[cfg(test)]
mod search_shuffle_top_provenance_tests {
    use super::*;

    #[test]
    fn plural_search_shuffle_top_uses_authored_collection_reference() {
        let tag = TagKey::from("searched");
        let choose = crate::effects::ChooseObjectsEffect::new(
            ObjectFilter::creature().in_zone(Zone::Library),
            crate::effect::ChoiceCount::up_to(3),
            PlayerFilter::You,
            tag.clone(),
        )
        .in_zone(Zone::Library)
        .as_optional_search()
        .reveal()
        .with_search_reveal_reference_surface(Some(
            ironsmith_core::SearchResultReferenceSurface::Them,
        ))
        .with_search_result_reference_surface(
            ironsmith_core::SearchResultReferenceSurface::ThoseCards,
        )
        .with_search_top_in_any_order_surface(true);
        let put_on_top = crate::effects::ForEachTaggedEffect::new(
            tag,
            vec![Effect::move_to_zone(
                ChooseSpec::Iterated,
                Zone::Library,
                true,
            )],
        );
        let shuffle = crate::effects::ShuffleLibraryEffect::new(PlayerFilter::You);

        assert_eq!(
            describe_search_choose_for_each(&choose, &put_on_top, Some(&shuffle), true).as_deref(),
            Some(
                "Search your library for up to three creature cards, reveal them, then shuffle and put those cards on top in any order"
            )
        );
    }

    #[test]
    fn plural_search_shuffle_top_keeps_independent_reveal_and_order_surfaces() {
        let tag = TagKey::from("searched");
        let choose = crate::effects::ChooseObjectsEffect::new(
            ObjectFilter::land()
                .with_supertype(crate::types::Supertype::Basic)
                .in_zone(Zone::Library),
            crate::effect::ChoiceCount::any_number(),
            PlayerFilter::You,
            tag.clone(),
        )
        .in_zone(Zone::Library)
        .as_optional_search()
        .reveal()
        .with_search_reveal_reference_surface(Some(
            ironsmith_core::SearchResultReferenceSurface::ThoseCards,
        ))
        .with_search_result_reference_surface(ironsmith_core::SearchResultReferenceSurface::Them);
        let put_on_top = crate::effects::ForEachTaggedEffect::new(
            tag,
            vec![Effect::move_to_zone(
                ChooseSpec::Iterated,
                Zone::Library,
                true,
            )],
        );
        let shuffle = crate::effects::ShuffleLibraryEffect::new(PlayerFilter::You);

        assert_eq!(
            describe_search_choose_for_each(&choose, &put_on_top, Some(&shuffle), true).as_deref(),
            Some(
                "Search your library for any number of basic land cards, reveal those cards, then shuffle and put them on top"
            )
        );
    }
}

#[cfg(test)]
mod search_battlefield_entry_counter_tests {
    use super::*;

    #[test]
    fn searched_permanent_keeps_inline_battlefield_entry_counter() {
        let destroyed = TagKey::from("destroyed");
        let searched = TagKey::from("searched");
        let searcher = PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(destroyed));
        let mut filter = ObjectFilter::land()
            .with_supertype(crate::types::Supertype::Basic)
            .in_zone(Zone::Library);
        filter.owner = Some(searcher.clone());
        let choose = crate::effects::ChooseObjectsEffect::new(
            filter,
            crate::effect::ChoiceCount::exactly(1),
            searcher.clone(),
            searched.clone(),
        )
        .in_zone(Zone::Library)
        .as_search()
        .with_description("objects");
        let put = crate::effects::PutOntoBattlefieldEffect::new(
            ChooseSpec::Iterated,
            true,
            searcher.clone(),
        )
        .with_entry_counter(ironsmith_core::BattlefieldEntryCounterSpec::new(
            crate::object::CounterType::Stun,
            Value::Fixed(1),
            ironsmith_core::BattlefieldEntryCounterSurface::Inline,
        ));
        let for_each = crate::effects::ForEachTaggedEffect::new(searched, vec![Effect::new(put)]);
        let shuffle = crate::effects::ShuffleLibraryEffect::new(searcher);

        assert_eq!(
            describe_search_choose_for_each(&choose, &for_each, Some(&shuffle), false).as_deref(),
            Some(
                "Search its controller's library for a basic land card, put it onto the battlefield tapped with a stun counter on it. Then that player shuffles"
            )
        );
    }
}

pub(crate) fn describe_search_choose_then_move(
    choose: &crate::effects::ChooseObjectsEffect,
    reveal: Option<&crate::effects::RevealTaggedEffect>,
    move_to_zone: &crate::effects::MoveToZoneEffect,
    shuffle: Option<&crate::effects::ShuffleLibraryEffect>,
) -> Option<String> {
    let search_like = choose.is_search
        || (choose.tag.as_str().starts_with("searched_")
            && choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library)));
    if !search_like {
        return None;
    }
    if let Some(reveal) = reveal
        && reveal.tag != choose.tag
    {
        return None;
    }
    if !matches!(move_to_zone.target.base(), ChooseSpec::Tagged(found) if found.as_str() == choose.tag.as_str())
    {
        return None;
    }

    let search_owner_filter = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    let search_origin = describe_search_origin_zones(choose)?;
    let searched_library =
        choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library));
    let shuffle_clause = if describe_player_filter(search_owner_filter) == "you" {
        "shuffle".to_string()
    } else {
        "that player shuffles".to_string()
    };

    let mut display_filter = choose.filter.clone();
    display_filter.owner = None;
    if searched_library && display_filter.zone == Some(Zone::Library) {
        display_filter.zone = None;
    }
    // For multi-zone searches the filter zone is None, causing the description
    // to default to "permanent".  Set it to Library so the noun is "card".
    // NOTE: do not set display_filter.zone to Library here for multi-zone
    // searches — that would leak "in library" into the description. Instead,
    // we post-process the noun from "permanent" to "card" below.
    let searched_multiple_zones = choose_search_zones(choose).is_some_and(|zones| zones.len() > 1);
    let raw_filter_text = if display_filter == ObjectFilter::default() {
        "card".to_string()
    } else {
        let desc =
            normalize_search_descriptor_for_origin(&display_filter.description(), searched_library);
        if searched_multiple_zones && display_filter.zone.is_none() {
            desc.to_string()
        } else {
            desc
        }
    };
    let filter_text = describe_search_selection_with_cards_preserving_where(
        &describe_search_selection_from_filter_text(choose, &raw_filter_text),
    );
    let pronoun = if choose.count.max == Some(1) {
        "it"
    } else if filter_text.contains(" cards") {
        "those cards"
    } else {
        "them"
    };
    let reveal_clause = if reveal.is_some() {
        format!(", reveal {pronoun}")
    } else {
        String::new()
    };
    // A separate "Put that card onto the battlefield" sentence keeps its
    // authored noun for the moved search result.
    let battlefield_reference = match move_to_zone.target_reference_surface {
        Some(
            surface @ (ironsmith_core::SearchResultReferenceSurface::ThatCard
            | ironsmith_core::SearchResultReferenceSurface::TheCard),
        ) if choose.count.max == Some(1) => surface.as_str(),
        _ => pronoun,
    };

    let mut text = match move_to_zone.zone {
        Zone::Hand => {
            if filter_text.contains(", where X is ") {
                if let Some(revealed) = reveal_clause.trim_start().strip_prefix(", reveal ") {
                    let move_pronoun = if pronoun == "those cards" {
                        "them"
                    } else {
                        pronoun
                    };
                    format!(
                        "Search {search_origin} for {filter_text}. Reveal {revealed}, put {move_pronoun} into {} hand",
                        describe_possessive_player_filter(search_owner_filter)
                    )
                } else {
                    format!(
                        "Search {search_origin} for {filter_text}. Put {pronoun} into {} hand",
                        describe_possessive_player_filter(search_owner_filter)
                    )
                }
            } else {
                format!(
                    "Search {search_origin} for {filter_text}{reveal_clause}, put {pronoun} into {} hand",
                    describe_possessive_player_filter(search_owner_filter)
                )
            }
        }
        Zone::Battlefield => {
            let tapped = if move_to_zone.enters_tapped {
                " tapped"
            } else {
                ""
            };
            let controller_suffix = match move_to_zone.battlefield_controller {
                crate::effects::BattlefieldController::Preserve => "",
                crate::effects::BattlefieldController::Owner => {
                    if choose.count.max == Some(1) {
                        " under its owner's control"
                    } else {
                        " under their owners' control"
                    }
                }
                crate::effects::BattlefieldController::You
                    if move_to_zone.controller_surface_explicit =>
                {
                    " under your control"
                }
                crate::effects::BattlefieldController::You => "",
            };
            if filter_text.contains(", where X is ") {
                format!(
                    "Search {search_origin} for {filter_text}{reveal_clause}. Put {battlefield_reference} onto the battlefield{tapped}{controller_suffix}"
                )
            } else {
                format!(
                    "Search {search_origin} for {filter_text}{reveal_clause}, put {battlefield_reference} onto the battlefield{tapped}{controller_suffix}"
                )
            }
        }
        Zone::Graveyard => format!(
            "Search {search_origin} for {filter_text}{reveal_clause}, put {pronoun} into {} graveyard",
            describe_possessive_player_filter(search_owner_filter)
        ),
        Zone::Exile => {
            format!("Search {search_origin} for {filter_text}{reveal_clause}, exile {pronoun}")
        }
        Zone::Library if move_to_zone.to_top => format!(
            "Search {search_origin} for {filter_text}{reveal_clause}, put {pronoun} on top of {} library",
            describe_possessive_player_filter(search_owner_filter)
        ),
        _ => return None,
    };
    if let Some(shuffle) = shuffle {
        if !same_search_player_filter(&shuffle.player, search_owner_filter) {
            return None;
        }
        text.push_str(", then ");
        text.push_str(&shuffle_clause);
    }
    Some(text)
}

pub(super) fn describe_search_choose_then_exile(
    choose: &crate::effects::ChooseObjectsEffect,
    reveal: Option<&crate::effects::RevealTaggedEffect>,
    exile: &crate::effects::ExileEffect,
    shuffle: Option<&crate::effects::ShuffleLibraryEffect>,
) -> Option<String> {
    let search_like = choose.is_search
        || (choose.tag.as_str().starts_with("searched_")
            && choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library)));
    if !search_like {
        return None;
    }
    if let Some(reveal) = reveal
        && reveal.tag != choose.tag
    {
        return None;
    }
    if !matches!(exile.spec.base(), ChooseSpec::Tagged(found) if found.as_str() == choose.tag.as_str())
    {
        return None;
    }

    let search_owner_filter = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    let search_origin = describe_search_origin_zones(choose)?;
    let searched_library =
        choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library));
    let shuffle_clause = if describe_player_filter(search_owner_filter) == "you" {
        "shuffle".to_string()
    } else {
        "that player shuffles".to_string()
    };

    let mut display_filter = choose.filter.clone();
    display_filter.owner = None;
    if searched_library && display_filter.zone == Some(Zone::Library) {
        display_filter.zone = None;
    }
    // For multi-zone searches the filter zone is None, so an untyped filter
    // would take the battlefield noun "permanent". The searched objects are
    // cards; setting the zone to Library instead would leak "in library"
    // into the description.
    let searched_multiple_zones = choose_search_zones(choose).is_some_and(|zones| zones.len() > 1);
    let raw_filter_text = if display_filter == ObjectFilter::default() {
        "card".to_string()
    } else {
        let description = if searched_multiple_zones && display_filter.zone.is_none() {
            display_filter.description_with_default_noun("card")
        } else {
            display_filter.description()
        };
        normalize_search_descriptor_for_origin(&description, searched_library)
    };
    let filter_text = describe_search_selection_with_cards_preserving_where(
        &describe_search_selection_from_filter_text(choose, &raw_filter_text),
    );
    let pronoun = if choose.count.max == Some(1) {
        "it"
    } else {
        "them"
    };
    let reveal_clause = if reveal.is_some() {
        format!(", reveal {pronoun}")
    } else {
        String::new()
    };
    let face_down_suffix = if exile.face_down { " face down" } else { "" };

    let mut text = format!(
        "Search {search_origin} for {filter_text}{reveal_clause}, exile {pronoun}{face_down_suffix}"
    );
    if let Some(shuffle) = shuffle {
        if !same_search_player_filter(&shuffle.player, search_owner_filter) {
            return None;
        }
        text.push_str(", then ");
        text.push_str(&shuffle_clause);
    }
    Some(text)
}

pub(super) fn describe_search_choose_then_return_to_hand(
    choose: &crate::effects::ChooseObjectsEffect,
    reveal: Option<&crate::effects::RevealTaggedEffect>,
    return_to_hand: &crate::effects::ReturnToHandEffect,
    shuffle: Option<&crate::effects::ShuffleLibraryEffect>,
) -> Option<String> {
    let search_like = choose.is_search
        || (choose.tag.as_str().starts_with("searched_")
            && choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library)));
    if !search_like {
        return None;
    }
    if let Some(reveal) = reveal
        && reveal.tag != choose.tag
    {
        return None;
    }
    if !return_to_hand_uses_chosen_tag(return_to_hand, choose.tag.as_str()) {
        return None;
    }

    let search_owner_filter = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    let search_origin = describe_search_origin_zones(choose)?;
    let searched_library =
        choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Library));
    let shuffle_clause = if describe_player_filter(search_owner_filter) == "you" {
        "shuffle".to_string()
    } else {
        "that player shuffles".to_string()
    };

    let mut display_filter = choose.filter.clone();
    display_filter.owner = None;
    if searched_library && display_filter.zone == Some(Zone::Library) {
        display_filter.zone = None;
    }
    // For multi-zone searches the filter zone is None, causing the description
    // noun to default to "permanent". Replace with "card" in search contexts.
    let searched_multiple_zones = choose_search_zones(choose).is_some_and(|zones| zones.len() > 1);
    let filter_desc = if display_filter == ObjectFilter::default() {
        "card".to_string()
    } else {
        let desc =
            normalize_search_descriptor_for_origin(&display_filter.description(), searched_library);
        if searched_multiple_zones && display_filter.zone.is_none() {
            desc.to_string()
        } else {
            desc
        }
    };
    let selection = describe_search_selection_with_cards_preserving_where(
        &describe_search_selection_from_filter_text(choose, &filter_desc),
    );
    let pronoun = if choose.count.max == Some(1) {
        "it"
    } else {
        "them"
    };
    let reveal_clause = if reveal.is_some() {
        format!(", reveal {pronoun}")
    } else {
        String::new()
    };

    let mut text = format!(
        "Search {search_origin} for {selection}{reveal_clause}, put {pronoun} into {} hand",
        describe_possessive_player_filter(search_owner_filter)
    );
    if let Some(shuffle) = shuffle {
        if !same_search_player_filter(&shuffle.player, search_owner_filter) {
            return None;
        }
        text.push_str(", then ");
        text.push_str(&shuffle_clause);
    }
    Some(text)
}

pub(super) fn describe_search_color_count_selection(
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    let crate::filter::Comparison::EqualExpr(color_count) = choose.filter.color_count.as_ref()?
    else {
        return None;
    };
    let crate::effect::Value::Add(left, right) = color_count.as_ref() else {
        return None;
    };
    if !matches!(
        (left.as_ref(), right.as_ref()),
        (
            crate::effect::Value::ColorsAmong(_),
            crate::effect::Value::Fixed(1)
        ) | (
            crate::effect::Value::Fixed(1),
            crate::effect::Value::ColorsAmong(_)
        )
    ) {
        return None;
    }

    let mut filter = choose.filter.clone();
    filter.zone = None;
    filter.owner = None;
    filter.controller = None;
    filter.color_count = None;
    let selection = describe_search_selection_with_cards(&filter.description());
    Some(format!(
        "{} that's exactly that many colors plus one",
        with_indefinite_article(&selection)
    ))
}

pub(super) fn search_color_count_references_sacrifice_cost(
    choose: &crate::effects::ChooseObjectsEffect,
) -> bool {
    fn colors_among_sacrifice_cost(value: &Value) -> bool {
        let Value::ColorsAmong(filter) = value else {
            return false;
        };
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str().starts_with("sacrifice_cost_")
        })
    }

    let Some(crate::filter::Comparison::EqualExpr(color_count)) =
        choose.filter.color_count.as_ref()
    else {
        return false;
    };
    let Value::Add(left, right) = color_count.as_ref() else {
        return false;
    };
    colors_among_sacrifice_cost(left.as_ref()) || colors_among_sacrifice_cost(right.as_ref())
}

pub(super) fn describe_search_face_down_exile_shuffle_conditional_cast_else_hand(
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return unwrap_effect(tagged.effect.as_ref());
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return unwrap_effect(with_id.effect.as_ref());
        }
        effect
    }

    fn bargained_mana_value_limit(condition: &Condition, tag: &str) -> Option<i32> {
        fn mana_value_limit(condition: &Condition, tag: &str) -> Option<i32> {
            let Condition::ValueComparison {
                left,
                operator,
                right,
            } = condition
            else {
                return None;
            };
            if !matches!(
                operator,
                crate::effect::ValueComparisonOperator::LessThanOrEqual
            ) {
                return None;
            }
            let Value::ManaValueOf(spec) = left else {
                return None;
            };
            if !matches!(spec.as_ref(), ChooseSpec::Tagged(found) if found.as_str() == tag) {
                return None;
            }
            let Value::Fixed(limit) = right else {
                return None;
            };
            Some(*limit)
        }

        let Condition::And(left, right) = condition else {
            return None;
        };
        match (left.as_ref(), right.as_ref()) {
            (Condition::ThisSpellPaidLabel(label), value_condition)
                if label.display_label().eq_ignore_ascii_case("bargain") =>
            {
                mana_value_limit(value_condition, tag)
            }
            (value_condition, Condition::ThisSpellPaidLabel(label))
                if label.display_label().eq_ignore_ascii_case("bargain") =>
            {
                mana_value_limit(value_condition, tag)
            }
            _ => None,
        }
    }

    fn cast_tagged_from_may(effect: &Effect) -> Option<&crate::effects::CastTaggedEffect> {
        let may = unwrap_effect(effect).downcast_ref::<crate::effects::MayEffect>()?;
        let [cast_effect] = may.effects.as_slice() else {
            return None;
        };
        unwrap_effect(cast_effect).downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
    }

    fn effects_move_tag_to_hand(effects: &[Effect], tag: &str) -> bool {
        let [effect] = effects else {
            return false;
        };
        unwrap_effect(effect)
            .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            .is_some_and(|move_to_zone| move_to_hand_uses_chosen_tag(move_to_zone, tag))
    }

    if !choose.is_search
        || choose.count.max != Some(1)
        || choose_search_zones(choose) != Some(vec![Zone::Library])
        || !exile.face_down
        || !exile_uses_chosen_tag(&exile.spec, choose.tag.as_str())
        || shuffle.player != choose.chooser
    {
        return None;
    }

    let limit = bargained_mana_value_limit(&conditional.condition, choose.tag.as_str())?;
    let [may_cast, declined_fallback] = conditional.if_true.as_slice() else {
        return None;
    };
    let cast_tagged = cast_tagged_from_may(may_cast)?;
    if cast_tagged.tag != choose.tag
        || cast_tagged.allow_land
        || !cast_tagged.without_paying_mana_cost
    {
        return None;
    }

    let if_declined =
        unwrap_effect(declined_fallback).downcast_ref::<crate::effects::IfEffect>()?;
    if !matches!(
        &if_declined.predicate,
        crate::effect::EffectPredicate::WasDeclined
    ) || !if_declined.else_.is_empty()
        || !effects_move_tag_to_hand(&if_declined.then, choose.tag.as_str())
        || !effects_move_tag_to_hand(&conditional.if_false, choose.tag.as_str())
    {
        return None;
    }

    let search_clause = describe_search_choose_then_exile(choose, None, exile, Some(shuffle))?;
    Some(format!(
        "{search_clause}. If this spell was bargained, you may cast the exiled card without paying its mana cost if that spell's mana value is {limit} or less. Put it into your hand if it wasn't cast this way"
    ))
}

/// Render the same linked search/cast/fallback pipeline when sentence
/// preservation keeps the bargain gate, mana-value gate, and not-cast
/// fallback as separate conditionals. The executable lowering deliberately
/// uses the source-exiled tag for last-known-information checks, while the
/// searched-object and sentence-helper tags preserve the authored references.
pub(crate) fn describe_search_face_down_exile_shuffle_split_bargain_cast_else_hand(
    choose: &crate::effects::ChooseObjectsEffect,
    exile: &crate::effects::ExileEffect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
    bargain_gate: &crate::effects::ConditionalEffect,
    fallback_gate: &crate::effects::ConditionalEffect,
) -> Option<String> {
    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return unwrap_effect(tagged.effect.as_ref());
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return unwrap_effect(with_id.effect.as_ref());
        }
        effect
    }

    fn mana_value_limit(condition: &Condition) -> Option<(i32, &TagKey)> {
        let Condition::ValueComparison {
            left,
            operator,
            right,
        } = condition
        else {
            return None;
        };
        if !matches!(
            operator,
            crate::effect::ValueComparisonOperator::LessThanOrEqual
        ) {
            return None;
        }
        let Value::ManaValueOf(spec) = left else {
            return None;
        };
        let ChooseSpec::Tagged(tag) = spec.as_ref() else {
            return None;
        };
        let Value::Fixed(limit) = right else {
            return None;
        };
        Some((*limit, tag))
    }

    fn tag_is_linked_exiled_object(
        tag: &TagKey,
        choose: &crate::effects::ChooseObjectsEffect,
    ) -> bool {
        tag == &choose.tag
            || tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled")
    }

    if !choose.is_search
        || choose.count.max != Some(1)
        || choose_search_zones(choose) != Some(vec![Zone::Library])
        || !exile.face_down
        || !exile_uses_chosen_tag(&exile.spec, choose.tag.as_str())
        || shuffle.player != choose.chooser
        || !bargain_gate.if_false.is_empty()
    {
        return None;
    }
    let Condition::ThisSpellPaidLabel(label) = &bargain_gate.condition else {
        return None;
    };
    if !label.display_label().eq_ignore_ascii_case("bargain") {
        return None;
    }

    let [mana_gate_effect] = bargain_gate.if_true.as_slice() else {
        return None;
    };
    let mana_gate =
        unwrap_effect(mana_gate_effect).downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !mana_gate.if_false.is_empty() {
        return None;
    }
    let (limit, mana_value_tag) = mana_value_limit(&mana_gate.condition)?;
    if !tag_is_linked_exiled_object(mana_value_tag, choose) {
        return None;
    }

    let [may_cast_effect] = mana_gate.if_true.as_slice() else {
        return None;
    };
    let may_cast = unwrap_effect(may_cast_effect).downcast_ref::<crate::effects::MayEffect>()?;
    if may_cast
        .decider
        .as_ref()
        .is_some_and(|decider| decider != &PlayerFilter::You)
    {
        return None;
    }
    let [cast_effect] = may_cast.effects.as_slice() else {
        return None;
    };
    let cast = unwrap_effect(cast_effect).downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())?;
    if !tag_is_linked_exiled_object(&cast.tag, choose)
        || cast.player != PlayerFilter::You
        || cast.allow_land
        || !cast.without_paying_mana_cost
    {
        return None;
    }

    let Condition::Not(not_cast_condition) = &fallback_gate.condition else {
        return None;
    };
    let Condition::TaggedObjectMatchedLastKnown(fallback_tag, cast_filter) =
        not_cast_condition.as_ref()
    else {
        return None;
    };
    if !tag_is_linked_exiled_object(fallback_tag, choose)
        || cast_filter.union_surface.prior_effect_action()
            != Some(ironsmith_core::PriorEffectAction::Cast)
        || !fallback_gate.if_false.is_empty()
    {
        return None;
    }
    let [move_effect] = fallback_gate.if_true.as_slice() else {
        return None;
    };
    let move_to_hand =
        unwrap_effect(move_effect).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_hand.zone != Zone::Hand
        || !choose_spec_has_tagged_constraint(&move_to_hand.target, fallback_tag)
    {
        return None;
    }

    let search_clause = describe_search_choose_then_exile(choose, None, exile, Some(shuffle))?;
    Some(format!(
        "{search_clause}. If this spell was bargained, you may cast the exiled card without paying its mana cost if that spell's mana value is {limit} or less. Put it into your hand if it wasn't cast this way"
    ))
}

pub(crate) fn describe_search_choose_then_exile_and_cast(
    choose: &crate::effects::ChooseObjectsEffect,
    move_effect: &Effect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
    cast_effect: &Effect,
) -> Option<String> {
    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return tagged.effect.as_ref();
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return with_id.effect.as_ref();
        }
        effect
    }

    fn extract_cast_tagged(effect: &Effect) -> Option<&crate::effects::CastTaggedEffect> {
        let effect = unwrap_effect(effect);
        if let Some(cast_tagged) = effect.downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none()) {
            return Some(cast_tagged);
        }
        let may = effect.downcast_ref::<crate::effects::MayEffect>()?;
        if may.effects.len() != 1 {
            return None;
        }
        may.effects[0].downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
    }

    if !choose.is_search
        || choose.count.max != Some(1)
        || choose_search_zones(choose) != Some(vec![Zone::Library])
    {
        return None;
    }

    let move_to_zone = move_to_zone_surface_view(unwrap_effect(move_effect))?;
    if move_to_zone.zone != Zone::Exile
        || !matches!(
            move_to_zone.target.base(),
            ChooseSpec::Tagged(tag) if tag == &choose.tag
        )
        || shuffle.player != choose.chooser
    {
        return None;
    }

    let cast_tagged = extract_cast_tagged(cast_effect)?;
    let move_wrapper_tag = move_effect
        .downcast_ref::<crate::effects::TaggedEffect>()
        .map(|tagged| &tagged.tag);
    if cast_tagged.tag != choose.tag
        && cast_tagged.tag.as_str() != crate::tag::SOURCE_EXILED_TAG
        && !crate::cards::is_sentence_helper_tag(cast_tagged.tag.as_str(), "exiled")
        && move_wrapper_tag != Some(&cast_tagged.tag)
    {
        return None;
    }

    let search_origin = describe_search_origin_zones(choose)?;
    let color_count_selection = describe_search_color_count_selection(choose);
    let counts_sacrificed_creature = search_color_count_references_sacrifice_cost(choose);
    let selection = color_count_selection.unwrap_or_else(|| {
        let mut filter = choose.filter.clone();
        filter.zone = None;
        filter.owner = None;
        filter.controller = None;
        filter.color_count = None;
        describe_search_selection_with_cards(&filter.description())
    });
    let cast_clause = if cast_tagged.allow_land {
        "You may play the exiled card".to_string()
    } else if cast_tagged.without_paying_mana_cost {
        "You may cast the exiled card without paying its mana cost".to_string()
    } else {
        "You may cast the exiled card".to_string()
    };

    let search_clause = if counts_sacrificed_creature {
        format!(
            "Count the colors of the sacrificed creature, then search {search_origin} for {selection}"
        )
    } else {
        format!("Search {search_origin} for {selection}")
    };

    Some(format!(
        "{search_clause}. Exile that card, then shuffle. {cast_clause}"
    ))
}

/// Render a library search whose chosen card is cast directly before the
/// searched library is shuffled. Keeping this as one structural bundle lets
/// the shuffle refer back to the searched player instead of repeating the
/// original target expression.
pub(crate) fn describe_search_choose_then_cast_then_shuffle(
    choose: &crate::effects::ChooseObjectsEffect,
    cast_effect: &Effect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
) -> Option<String> {
    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return unwrap_effect(tagged.effect.as_ref());
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return unwrap_effect(with_id.effect.as_ref());
        }
        effect
    }

    fn extract_cast_tagged(effect: &Effect) -> Option<&crate::effects::CastTaggedEffect> {
        let effect = unwrap_effect(effect);
        if let Some(cast_tagged) = effect.downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none()) {
            return Some(cast_tagged);
        }
        let may = effect.downcast_ref::<crate::effects::MayEffect>()?;
        let [cast_effect] = may.effects.as_slice() else {
            return None;
        };
        unwrap_effect(cast_effect).downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
    }

    if !choose.is_search
        || choose.count.max != Some(1)
        || choose_search_zones(choose) != Some(vec![Zone::Library])
    {
        return None;
    }

    let search_owner = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    if !same_search_player_filter(&shuffle.player, search_owner) {
        return None;
    }

    let cast_tagged = extract_cast_tagged(cast_effect)?;
    if cast_tagged.tag != choose.tag
        || cast_tagged.player != PlayerFilter::You
        || cast_tagged.as_copy
        || cast_tagged.cost_reduction.is_some()
    {
        return None;
    }

    let search_origin = describe_search_origin_zones(choose)?;
    let mut filter = choose.filter.clone();
    filter.zone = None;
    filter.owner = None;
    filter.controller = None;
    let selection = describe_search_selection_with_cards(&filter.description());
    let action = if cast_tagged.allow_land {
        "play"
    } else {
        "cast"
    };
    let payment = if cast_tagged.without_paying_mana_cost {
        " without paying its mana cost"
    } else {
        ""
    };
    let shuffle_clause = if describe_player_filter(search_owner) == "you" {
        "Then shuffle"
    } else {
        "Then that player shuffles"
    };

    Some(format!(
        "Search {search_origin} for {selection}. You may {action} that card{payment}. {shuffle_clause}"
    ))
}

pub(crate) fn describe_choose_then_for_each_same_name_search_to_battlefield(
    choose: &crate::effects::ChooseObjectsEffect,
    for_each: &crate::effects::ForEachTaggedEffect,
    move_effect: &Effect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
) -> Option<String> {
    fn is_same_name_search(filter: &ObjectFilter) -> bool {
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
        })
    }

    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return tagged.effect.as_ref();
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return with_id.effect.as_ref();
        }
        effect
    }

    if choose.is_search || for_each.tag != choose.tag || for_each.effects.len() != 1 {
        return None;
    }

    let may = for_each.effects[0].downcast_ref::<crate::effects::MayEffect>()?;
    let [search_effect] = may.effects.as_slice() else {
        return None;
    };
    let search_choose = search_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if !search_choose.is_search
        || choose_search_zones(search_choose) != Some(vec![Zone::Library])
        || search_choose.count.max != Some(1)
        || !is_same_name_search(&search_choose.filter)
    {
        return None;
    }

    let move_to_zone =
        unwrap_effect(move_effect).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if !matches!(&move_to_zone.target, ChooseSpec::Tagged(tag) if tag == &search_choose.tag)
        || move_to_zone.zone != Zone::Battlefield
        || shuffle.player != search_choose.chooser
    {
        return None;
    }

    let chosen_sentence = format!("Choose {}", describe_choose_selection(choose));
    let mut chosen_kind = strip_leading_article(&choose.filter.description()).to_string();
    if let Some(rest) = chosen_kind.strip_prefix("other ") {
        chosen_kind = rest.to_string();
    }
    let chosen_kind = chosen_kind.trim().to_string();
    if chosen_kind.is_empty() {
        return None;
    }
    let chosen_plural = pluralize_noun_phrase(&chosen_kind);
    let search_origin = describe_search_origin_zones(search_choose)?;
    let actor = describe_player_filter(may.decider.as_ref().unwrap_or(&search_choose.chooser));
    let actor_clause = if actor == "you" {
        "you may".to_string()
    } else {
        format!("{} may", actor)
    };

    Some(format!(
        "{chosen_sentence}. For each of those {chosen_plural}, {actor_clause} search {search_origin} for a card with the same name as that {chosen_kind}. Put those cards onto the battlefield{}, then shuffle",
        if move_to_zone.enters_tapped {
            " tapped"
        } else {
            ""
        }
    ))
}

pub(super) fn describe_for_each_same_name_search_to_battlefield(
    for_each: &crate::effects::ForEachObject,
    move_effect: &Effect,
    shuffle: &crate::effects::ShuffleLibraryEffect,
) -> Option<String> {
    fn is_same_name_search(filter: &ObjectFilter) -> bool {
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
        })
    }

    fn unwrap_effect(effect: &Effect) -> &Effect {
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            return tagged.effect.as_ref();
        }
        if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return with_id.effect.as_ref();
        }
        effect
    }

    let [may_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let may = may_effect.downcast_ref::<crate::effects::MayEffect>()?;
    let [search_effect] = may.effects.as_slice() else {
        return None;
    };
    let search_choose = search_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if !search_choose.is_search
        || choose_search_zones(search_choose) != Some(vec![Zone::Library])
        || search_choose.count.max != Some(1)
        || !is_same_name_search(&search_choose.filter)
    {
        return None;
    }

    let move_to_zone =
        unwrap_effect(move_effect).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if !matches!(&move_to_zone.target, ChooseSpec::Tagged(tag) if tag == &search_choose.tag)
        || move_to_zone.zone != Zone::Battlefield
        || shuffle.player != search_choose.chooser
    {
        return None;
    }

    let iterated_subject = strip_leading_article(&for_each.filter.description()).to_string();
    let reference_phrase = for_each_subject_reference_phrase(&iterated_subject);

    let mut search_filter = search_choose.filter.clone();
    search_filter.zone = None;
    search_filter.tagged_constraints.retain(|constraint| {
        constraint.relation != crate::filter::TaggedOpbjectRelation::SameNameAsTagged
    });
    let search_subject = if search_filter == ObjectFilter::default() {
        "a card".to_string()
    } else {
        describe_search_selection_with_cards(&search_filter.description())
    };
    let search_origin = describe_search_origin_zones(search_choose)?;
    let actor = describe_player_filter(may.decider.as_ref().unwrap_or(&search_choose.chooser));
    let actor_clause = if actor == "you" {
        "you may".to_string()
    } else {
        format!("{actor} may")
    };
    let tapped_suffix = if move_to_zone.enters_tapped {
        " tapped"
    } else {
        ""
    };

    Some(format!(
        "For each {iterated_subject}, {actor_clause} search {search_origin} for {search_subject} with the same name as {reference_phrase}. Put those cards onto the battlefield{tapped_suffix}, then shuffle"
    ))
}

pub(crate) fn describe_search_sequence(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.effects.len() < 2 || sequence.effects.len() > 3 {
        return None;
    }
    let choose = sequence.effects[0].downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if let Some(actor_text) = with_searcher_voice(SearcherVoice::ThirdPerson, || {
        describe_search_sequence_imperative(sequence, choose)
    })
    .and_then(|text| search_text_with_declared_player_actor(choose, &text))
    {
        return Some(actor_text);
    }
    describe_search_sequence_imperative(sequence, choose)
}

/// "Target player searches their library for a basic land card, puts it onto
/// the battlefield tapped, then shuffles" (Fertilid): a search whose chooser
/// is a declared player searching their own zones names that player as the
/// actor instead of reading as the controller's imperative search.
/// `text` is the search rendered in the searcher's third-person voice; `None`
/// when the search has no declared player actor.
fn search_text_with_declared_player_actor(
    choose: &crate::effects::ChooseObjectsEffect,
    text: &str,
) -> Option<String> {
    let inner = match &choose.chooser {
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner) => inner,
        _ => return None,
    };
    let owner = choose.filter.owner.as_ref().unwrap_or(&choose.chooser);
    if !same_search_player_filter(owner, &choose.chooser) {
        return None;
    }
    let origin = describe_search_origin_zones(choose)?;
    let mut own_zones = choose.clone();
    own_zones.filter.owner = Some(PlayerFilter::AliasedTarget(inner.clone()));
    let own_origin = describe_search_origin_zones(&own_zones)?;
    let rest = text.strip_prefix(&format!("Search {origin}"))?;
    if rest.contains(". ") {
        return None;
    }
    Some(format!(
        "{} searches {own_origin}{rest}",
        capitalize_first(&describe_player_filter(&choose.chooser))
    ))
}

fn describe_search_sequence_imperative(
    sequence: &crate::effects::SequenceEffect,
    choose: &crate::effects::ChooseObjectsEffect,
) -> Option<String> {
    if let Some(put) = sequence.effects[1].downcast_ref::<crate::effects::PutOntoBattlefieldEffect>() {
        let shuffle = if sequence.effects.len() == 3 {
            Some(sequence.effects[2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()?)
        } else { None };
        return describe_search_choose_then_put(choose, put, shuffle);
    }
    if sequence.effects.len() == 3
        && let Some(with_id) = sequence.effects[1].downcast_ref::<crate::effects::WithIdEffect>()
        && let Some(for_each) = with_id
            .effect
            .downcast_ref::<crate::effects::ForEachTaggedEffect>()
        && let Some(if_effect) = sequence.effects[2].downcast_ref::<crate::effects::IfEffect>()
        && if_effect.condition == with_id.id
        && if_effect.predicate == EffectPredicate::SearchedLibrary
        && if_effect.else_.is_empty()
        && let [shuffle_effect] = if_effect.then.as_slice()
        && let Some(shuffle) = shuffle_effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
    {
        return describe_search_choose_for_each(choose, for_each, Some(shuffle), false);
    }
    if let Some(for_each) =
        sequence.effects[1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
    {
        let shuffle = if sequence.effects.len() == 3 {
            Some(sequence.effects[2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()?)
        } else {
            None
        };
        return describe_search_choose_for_each(choose, for_each, shuffle, false);
    }
    if sequence.effects.len() == 3
        && let Some(shuffle) =
            sequence.effects[1].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
        && let Some(for_each) =
            sequence.effects[2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
    {
        return describe_search_choose_for_each(choose, for_each, Some(shuffle), true);
    }
    None
}

pub(crate) fn describe_reveal_until_sequence(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.effects.len() != 3 {
        return None;
    }
    let choose = sequence.effects[0].downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let for_each = sequence.effects[1].downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let shuffle = sequence.effects[2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()?;

    if choose_primary_zone(choose) != Some(Zone::Library)
        || !choose.top_only
        || !choose.reveal
        || choose.is_search
    {
        return None;
    }
    if for_each.tag != choose.tag {
        return None;
    }
    if shuffle.player != choose.chooser {
        return None;
    }
    if for_each.effects.len() != 1 {
        return None;
    }
    let put = for_each.effects[0].downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()?;
    if !matches!(put.target, ChooseSpec::Iterated) || put.tapped {
        return None;
    }
    if put.controller != choose.chooser {
        return None;
    }

    let chooser = describe_player_filter(&choose.chooser);
    let library_owner = describe_possessive_player_filter(&choose.chooser);

    let shares_card_type_with_it = choose.filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::target::TaggedOpbjectRelation::SharesCardType
            && constraint.tag.as_str() == "__it__"
    });
    let selection = if shares_card_type_with_it {
        "a card that shares a card type with it".to_string()
    } else {
        strip_leading_article(&choose.filter.description()).to_string()
    };

    Some(format!(
        "{chooser} reveals cards from the top of {library_owner} library until they reveal {selection}, puts that card onto the battlefield, then shuffles"
    ))
}

pub(super) fn describe_choose_type_then_phase_out(
    choose: &crate::effects::ChooseCardTypeEffect,
    phase_out: &crate::effects::PhaseOutEffect,
) -> Option<String> {
    if choose.options.is_empty()
        || phase_out.duration != crate::effects::PhaseOutDuration::UntilNextUntap
        || phase_out.source_surface.is_some()
    {
        return None;
    }

    let ChooseSpec::All(phase_filter) = phase_out.spec.base() else {
        return None;
    };
    let mut expected_phase_filter = ObjectFilter::default()
        .in_zone(Zone::Battlefield)
        .nontoken();
    expected_phase_filter.chosen_card_type = true;
    expected_phase_filter.excluded_subtypes = phase_filter.excluded_subtypes.clone();
    if phase_filter != &expected_phase_filter {
        return None;
    }

    let options = choose
        .options
        .iter()
        .map(|card_type| {
            let noun = card_type.to_string().to_ascii_lowercase();
            if *card_type == CardType::Enchantment
                && phase_filter.excluded_subtypes.contains(&Subtype::Aura)
            {
                format!("non-Aura {noun}")
            } else {
                noun
            }
        })
        .collect::<Vec<_>>();
    let chooser = describe_player_filter(&choose.chooser);
    let verb = player_verb(&chooser, "choose", "chooses");
    let chooser = capitalize_first(&chooser);

    Some(format!(
        "{chooser} {verb} {}. All nontoken permanents of that type phase out",
        join_with_or(&options)
    ))
}

pub(in crate::compiled_text) fn describe_damaged_player_gain_control_then_rewards(
    control_effect: &Effect,
    reward_effect: &Effect,
) -> Option<String> {
    fn flatten_comma_then<'a>(effect: &'a Effect, flattened: &mut Vec<&'a Effect>) {
        let unwrapped = if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>()
        {
            &with_id.effect
        } else {
            effect
        };
        if let Some(sequence) = unwrapped.downcast_ref::<crate::effects::SequenceEffect>()
            && sequence.surface == ironsmith_core::SequenceSurface::CommaThen
        {
            for nested in &sequence.effects {
                flatten_comma_then(nested, flattened);
            }
        } else {
            flattened.push(effect);
        }
    }

    let with_id = control_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let apply = with_id
        .effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !matches!(apply.target, crate::continuous::EffectTarget::Source)
        || !matches!(apply.until, Until::Forever)
        || !apply.additional_modifications.is_empty()
        || apply.modification.is_some()
        || !matches!(
            apply.runtime_modifications.as_slice(),
            [
                crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(
                    PlayerFilter::DamagedPlayer
                )
            ]
        )
    {
        return None;
    }

    let if_effect = reward_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if if_effect.condition != with_id.id
        || if_effect.predicate != EffectPredicate::Happened
        || !if_effect.else_.is_empty()
    {
        return None;
    }

    let mut reward_effects = Vec::new();
    for effect in &if_effect.then {
        flatten_comma_then(effect, &mut reward_effects);
    }
    let [draw_effect, create_effect, lose_life_effect] = reward_effects.as_slice() else {
        return None;
    };
    let draw = draw_cards_view(draw_effect)?;
    if draw.player != PlayerFilter::You || !is_effect_count_reference(&draw.count, None) {
        return None;
    }
    let create = created_token_effect(create_effect)?;
    if create.controller != PlayerFilter::You
        || !create.enters_tapped
        || create.token.card.name.trim_end_matches(" Token") != "Treasure"
        || !is_effect_count_reference(&create.count, None)
    {
        return None;
    }
    let lose_life = lose_life_effect.downcast_ref::<crate::effects::LoseLifeEffect>()?;
    if lose_life.player != ChooseSpec::Player(PlayerFilter::You)
        || !is_effect_count_reference(&lose_life.amount, None)
    {
        return None;
    }

    Some(
        "that player gains control of this creature. If they do, you draw that many cards, create that many tapped Treasure tokens, then lose that much life"
            .to_string(),
    )
}

pub(super) fn describe_owned_exile_card_target(spec: &ChooseSpec) -> Option<String> {
    fn separate_origin(spec: &ChooseSpec) -> Option<(ChooseSpec, PlayerFilter)> {
        match spec {
            ChooseSpec::Object(filter) if filter.zone == Some(Zone::Exile) => {
                let owner = filter.owner.clone()?;
                if !matches!(owner, PlayerFilter::You | PlayerFilter::Opponent) {
                    return None;
                }
                let mut noun = filter.clone();
                noun.zone = None;
                noun.owner = None;
                noun.set_explicit_card_noun(true);
                Some((ChooseSpec::Object(noun), owner))
            }
            ChooseSpec::Target(inner) => {
                let (noun, owner) = separate_origin(inner)?;
                Some((ChooseSpec::Target(Box::new(noun)), owner))
            }
            ChooseSpec::WithCount(inner, count) => {
                let (noun, owner) = separate_origin(inner)?;
                Some((ChooseSpec::WithCount(Box::new(noun), *count), owner))
            }
            ChooseSpec::WithCountValue(inner, count, value) => {
                let (noun, owner) = separate_origin(inner)?;
                Some((
                    ChooseSpec::WithCountValue(Box::new(noun), *count, value.clone()),
                    owner,
                ))
            }
            ChooseSpec::SurfaceHinted { spec, hints } => {
                let (noun, owner) = separate_origin(spec)?;
                Some((noun.with_surface_hints(hints.clone()), owner))
            }
            _ => None,
        }
    }
    let (noun, owner) = separate_origin(spec)?;
    let ownership = if owner == PlayerFilter::You {
        "you own"
    } else if noun.count().is_single() {
        "an opponent owns"
    } else {
        "your opponents own"
    };
    Some(format!(
        "{} {ownership} from exile",
        describe_choose_spec(&noun)
    ))
}

pub(super) fn describe_simple_exiled_card_target(spec: &ChooseSpec) -> Option<String> {
    let ChooseSpec::Target(inner) = spec else {
        return None;
    };
    let ChooseSpec::Object(filter) = inner.as_ref() else {
        return None;
    };
    if filter.zone != Some(Zone::Exile)
        || filter.owner.is_some()
        || filter.controller.is_some()
        || !filter.card_types.is_empty()
        || !filter.subtypes.is_empty()
        || filter.colors.is_some()
        || filter.required_colors.is_some()
        || filter.sticker.is_some()
        || filter.source
        || !filter.tagged_constraints.is_empty()
    {
        return None;
    }

    let base = match filter.face_down {
        Some(false) => "face-up exiled card",
        Some(true) => "face-down exiled card",
        None => "exiled card",
    };
    Some(format!("target {base}"))
}

pub(super) fn describe_source_card_from_qualified_zone_target(spec: &ChooseSpec) -> Option<&'static str> {
    let ChooseSpec::Object(filter) = spec.base() else {
        return None;
    };
    if !filter.source { return None; }
    if matches!(filter.zone, Some(Zone::Graveyard | Zone::Hand)) {
        let mut remainder = filter.clone();
        remainder.zone = None;
        remainder.owner = None;
        if !remainder.is_source_only() { return None; }
    }
    match (filter.zone, &filter.owner) {
        (Some(Zone::Exile), _) => Some("this card from exile"),
        // "{4}: Put this card from your hand onto the battlefield" (Talon
        // Gates of Madara): an ability that functions from the hand.
        (Some(Zone::Hand), Some(PlayerFilter::You)) => Some("this card from your hand"),
        (Some(Zone::Graveyard), Some(PlayerFilter::You)) => Some("this card from your graveyard"),
        (Some(Zone::Graveyard), None) =>
            Some("this card from its owner's graveyard"),
        _ => None,
    }
}

pub(super) fn is_reflexive_choose_one_followup(
    if_effect: &crate::effects::IfEffect,
    then_text: &str,
) -> bool {
    if !matches!(if_effect.predicate, EffectPredicate::Happened) || !if_effect.else_.is_empty() {
        return false;
    }
    let [effect] = if_effect.then.as_slice() else {
        return false;
    };
    let Some(choose) = effect.downcast_ref::<crate::effects::ChooseModeEffect>() else {
        return false;
    };
    matches!(&choose.choose_count, Value::Fixed(1))
        && matches!(&choose.min_choose_count, Value::Fixed(1))
        && then_text
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("choose one")
}

pub(super) fn effect_moves_object_to_exile(effect: &Effect) -> bool {
    if effect
        .downcast_ref::<crate::effects::ExileEffect>()
        .is_some()
    {
        return true;
    }
    if effect
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
        .is_some_and(|move_to| move_to.zone == Zone::Exile)
    {
        return true;
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return effect_moves_object_to_exile(&tagged.effect);
    }
    false
}

pub(super) fn describe_correlated_created_token_fight(
    correlated: &crate::effects::ForEachObjectCorrelatedResultEffect,
) -> Option<String> {
    if correlated.source_binding_tag == correlated.result_binding_tag
        || correlated.source_binding_tag == correlated.result_tag
        || correlated.result_binding_tag == correlated.result_tag
        || correlated.filter.zone != Some(Zone::Battlefield)
        || correlated.filter.card_types.as_slice() != [CardType::Creature]
        || !matches!(
            correlated.filter.controller.as_ref(),
            Some(PlayerFilter::Opponent | PlayerFilter::NotYou)
        )
    {
        return None;
    }
    let [producer_effect] = correlated.producer_effects.as_slice() else {
        return None;
    };
    let producer = producer_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let create = producer
        .effect
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    if producer.tag != correlated.result_tag
        || create.count != Value::Fixed(1)
        || create.controller != PlayerFilter::You
        || create.controller_target.is_some()
        || !create.token.card.is_token
        || !create.token.card.card_types.contains(&CardType::Creature)
    {
        return None;
    }
    let [consumer_effect] = correlated.consumer_effects.as_slice() else {
        return None;
    };
    let fight = consumer_effect.downcast_ref::<crate::effects::FightEffect>()?;
    if !matches!(
        &fight.creature1,
        ChooseSpec::Tagged(tag) if tag == &correlated.result_binding_tag
    ) || !matches!(
        &fight.creature2,
        ChooseSpec::Tagged(tag) if tag == &correlated.source_binding_tag
    ) {
        return None;
    }

    let producer_loop = Effect::new(crate::effects::ForEachObject::new(
        correlated.filter.clone(),
        correlated.producer_effects.clone(),
    ));
    let producer_text = describe_effect(&producer_loop);
    let producer_text = producer_text.trim().trim_end_matches('.');
    if producer_text.is_empty() {
        return None;
    }
    Some(format!(
        "{producer_text}. Each of those tokens fights a different one of those creatures"
    ))
}

/// "For as long as they have a contract counter, when they lose the game,
/// for each artifact and creature they controlled, create a token that's a
/// copy of it." (Miss Highwater)
fn describe_lost_player_controlled_permanents_program(effect: &Effect) -> Option<String> {
    let gate = effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let [scheduled] = gate.if_true.as_slice() else {
        return None;
    };
    if !gate.if_false.is_empty() {
        return None;
    }
    let scheduled = scheduled.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    let (inner, surface) = match scheduled
        .trigger
        .downcast_ref::<crate::triggers::ConditionQualifiedTrigger>()
    {
        Some(qualified) => (&qualified.trigger, Some(qualified.surface.as_str())),
        None => (&scheduled.trigger, None),
    };
    inner.downcast_ref::<crate::triggers::PlayerLosesGameTrigger>()?;
    let [each] = scheduled.effects.flattened_default_effects() else {
        return None;
    };
    let each = each.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    if each.tag.as_str() != ironsmith_core::tag::LOST_PLAYER_CONTROLLED_PERMANENTS_TAG {
        return None;
    }
    let [matching] = each.effects.as_slice() else {
        return None;
    };
    let matching = matching.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let crate::effect::Condition::TaggedObjectMatchedLastKnown(_, filter) = &matching.condition
    else {
        return None;
    };
    if filter.card_types.is_empty() || !matching.if_false.is_empty() {
        return None;
    }
    let types = filter
        .card_types
        .iter()
        .map(|card_type| card_type.to_string().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" and ");
    let body = super::effect_lists::describe_effect_list(
        &matching.if_true,
    );
    let body = lowercase_first(body.trim().trim_end_matches('.'));
    let lead = surface
        .map(|surface| format!("{}, ", capitalize_first(surface)))
        .unwrap_or_default();
    let when = if lead.is_empty() { "When" } else { "when" };
    Some(format!(
        "{lead}{when} they lose the game, for each {types} they controlled, {body}"
    ))
}

pub(crate) fn describe_effect(effect: &Effect) -> String {
    // A later source line's grant to an earlier target names it ("the
    // creature you control gains indestructible", Outmuscle).
    if let Some(reference) = crate::compiled_text::effect_named_reference(effect) {
        return crate::compiled_text::with_named_reference(Some(reference), || {
            describe_effect_unscoped(effect)
        });
    }
    describe_effect_unscoped(effect)
}

fn describe_effect_unscoped(effect: &Effect) -> String {
    if let Some(text) = describe_lost_player_controlled_permanents_program(effect) {
        return text;
    }
    if let Some(note)=effect.downcast_ref::<ironsmith_core::NoteObjectNamesEffect>(){
        let subject=match note.object.base(){crate::target::ChooseSpec::Tagged(tag) if tag.as_str()=="triggering"=>"the triggering card's name",crate::target::ChooseSpec::Source=>"this permanent's name",_=>"the referenced object's name"};
        let owner=match note.for_object.base(){crate::target::ChooseSpec::Source=>"this permanent",_=>"the referenced permanent"};
        return format!("Note {subject} for {owner}");
    }
    if let Some(scope)=effect.downcast_ref::<crate::effects::cards::CardDefinitionScopeEffect>() {
        return describe_effect(&scope.effect);
    }
    // An authored ability word on a conditional instruction ("Fateful hour —
    // If you have 5 or less life, ...") prefixes the rendered instruction.
    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>()
        && let Some(crate::ability::PresentationLabel::AbilityWord(label)) =
            conditional.presentation_label.as_ref()
    {
        let unlabeled = Effect::new(conditional.clone().with_presentation_label(None));
        let rendered = describe_effect(&unlabeled);
        // A structural renderer may already print the same ability word.
        if rendered.trim_start().starts_with(&format!("{label} —")) {
            return rendered;
        }
        return format!("{label} — {}", capitalize_first(&rendered));
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
        note_damage_recipient(&damage.target);
    }
    note_declared_target(effect);
    // This tag records the selected card's original identity before a
    // characteristic-changing move. Render the authored name instruction,
    // rather than its synthetic target-only implementation.
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>()
        && tagged.tag.as_str() == "__noted_card_name__"
        && let Some(target) = tagged.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
        && target.chooser.is_none()
    {
        return format!("Note the name of {}", describe_choose_spec(&target.target));
    }
    if let Some(scope) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && let Some(condition) = scope
            .effect
            .downcast_ref::<crate::effects::ConditionalEffect>()
        && let crate::effect::Condition::SourceHasNoCounter(counter) = condition.condition
        && condition.surface == ironsmith_core::ConditionalSurface::LeadingIf
        && condition.if_false.is_empty()
        && let [action] = condition.if_true.as_slice()
        && let Some(destroy) = action.downcast_ref::<crate::effects::DestroyEffect>()
        && scope.source == destroy.spec
        && matches!(
            scope.source.source_reference_surface(),
            Some(
                crate::target::SourceReferenceSurface::FullName(_)
                    | crate::target::SourceReferenceSurface::ShortName(_)
            )
        )
    {
        return format!(
            "If it has no {} counters on it, {}",
            counter.description(),
            lowercase_first(&describe_effect(action))
        );
    }
    if let Some(text) = describe_effect_impl_keyword_repeat_process(effect) {
        return text;
    }
    if let Some(text) = describe_control_gated_create_then_attach_those(effect) {
        return text;
    }
    if let Some(text) = describe_may_put_chosen_hand_card_conditional_entry(effect) {
        return text;
    }
    with_effect_render_depth(|| describe_effect_impl(effect))
}

/// "Put a flying counter on any creature you control if a creature card in
/// your graveyard has flying. Repeat this process for first strike, ..., and
/// vigilance." (Kathril, Aspect Warper): one instruction performed once per
/// keyword, each repetition identical except for the keyword its counter and
/// its graveyard test name.
pub(crate) fn describe_effect_impl_keyword_repeat_process(effect: &Effect) -> Option<String> {
    let sequence = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::SequenceEffect>()?;
    if sequence.effects.len() < 3 || sequence.result_label.is_some() {
        return None;
    }
    // (condition with the keyword normalized away, placement with the
    // counter normalized away, keyword counter, conditional surface)
    let normalized = |child: &Effect| {
        let conditional = child.downcast_ref::<crate::effects::ConditionalEffect>()?;
        if !conditional.if_false.is_empty() || conditional.capture_condition_result {
            return None;
        }
        let [action] = conditional.if_true.as_slice() else {
            return None;
        };
        let put = action.downcast_ref::<crate::effects::PutCountersEffect>()?;
        if !matches!(
            put.counter_type,
            CounterType::Flying
                | CounterType::FirstStrike
                | CounterType::DoubleStrike
                | CounterType::Deathtouch
                | CounterType::Hexproof
                | CounterType::Indestructible
                | CounterType::Lifelink
                | CounterType::Menace
                | CounterType::Reach
                | CounterType::Trample
                | CounterType::Vigilance
                | CounterType::Haste
        ) {
            return None;
        }
        let Condition::PlayerControls { player, filter } = &conditional.condition else {
            return None;
        };
        if filter.static_abilities.len() != 1 {
            return None;
        }
        let mut filter = filter.clone();
        filter.static_abilities.clear();
        let mut put = put.clone();
        let counter = put.counter_type;
        put.counter_type = CounterType::PlusOnePlusOne;
        Some((player.clone(), filter, put, counter, conditional.surface))
    };
    let mut shared: Option<(
        PlayerFilter,
        ObjectFilter,
        crate::effects::PutCountersEffect,
        ironsmith_core::ConditionalSurface,
    )> = None;
    let mut keywords: Vec<String> = Vec::with_capacity(sequence.effects.len());
    for child in &sequence.effects {
        let (player, filter, put, counter, surface) = normalized(child)?;
        let key = (player, filter, put, surface);
        if shared.as_ref().is_some_and(|first| *first != key) {
            return None;
        }
        if shared.is_none() {
            shared = Some(key);
        }
        let keyword = describe_counter_type(counter);
        if keywords.contains(&keyword) {
            return None;
        }
        keywords.push(keyword);
    }
    let first = describe_effect(&sequence.effects[0]);
    let first = first.trim().trim_end_matches('.');
    if first.is_empty() || first.contains(". ") {
        return None;
    }
    Some(format!(
        "{}. Repeat this process for {}",
        capitalize_first(first),
        join_with_and(&keywords[1..])
    ))
}

/// "If you control Equipment named A, B, and C, create Kaldra, ... . Attach
/// those Equipment to it." (Helm of Kaldra): the attached set is exactly the
/// objects the leading control condition required.
fn describe_control_gated_create_then_attach_those(effect: &Effect) -> Option<String> {
    fn control_filters<'a>(condition: &'a Condition, out: &mut Vec<&'a ObjectFilter>) -> bool {
        match condition {
            Condition::And(left, right) => control_filters(left, out) && control_filters(right, out),
            Condition::PlayerControls {
                player: PlayerFilter::You,
                filter,
            } => {
                out.push(filter);
                true
            }
            _ => false,
        }
    }
    let conditional = effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if conditional.surface != ironsmith_core::ConditionalSurface::LeadingIf
        || !conditional.if_false.is_empty()
        || conditional.capture_condition_result
    {
        return None;
    }
    let [create_effect, attach_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let created = create_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    created
        .effect
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    let attach = attach_effect.downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if attach.individual_targets
        || !matches!(&attach.target, ChooseSpec::Tagged(tag) if *tag == created.tag)
    {
        return None;
    }
    let ChooseSpec::All(objects) = &attach.objects else {
        return None;
    };
    let mut required = Vec::new();
    if !control_filters(&conditional.condition, &mut required) || required.len() < 2 {
        return None;
    }
    if objects.any_of.len() != required.len()
        || !objects
            .any_of
            .iter()
            .zip(required.iter())
            .all(|(object, required)| object == *required)
    {
        return None;
    }
    let noun = match required[0].subtypes.as_slice() {
        [subtype] if required.iter().all(|filter| filter.subtypes == required[0].subtypes) => {
            subtype.to_string()
        }
        _ => return None,
    };
    if noun != "Equipment" {
        return None;
    }
    let mut gated_create = conditional.clone();
    gated_create.if_true.truncate(1);
    let text = with_effect_render_depth(|| describe_effect_impl(&Effect::new(gated_create)));
    let text = text.trim().trim_end_matches('.');
    if text.is_empty() {
        return None;
    }
    Some(format!("{text}. Attach those {noun} to it"))
}

pub(super) fn describe_counter_target_with_positive_cast_origin(
    counter: &crate::effects::CounterEffect,
) -> Option<String> {
    let ChooseSpec::Target(inner) = counter.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Object(filter) = inner.unhinted() else {
        return None;
    };
    if filter.stack_kind != Some(StackObjectKind::Spell) {
        return None;
    }
    let origin = describe_cast_spell_origin(filter)?;

    // A non-Stack zone on an explicit spell filter is executable cast-origin
    // provenance. Render the target noun in its live Stack domain, then append
    // that provenance rather than misdescribing it as a card currently in the
    // origin zone.
    let mut stack_filter = filter.clone();
    stack_filter.zone = Some(Zone::Stack);
    let target = describe_choose_spec(&ChooseSpec::target(ChooseSpec::Object(stack_filter)));
    if filter.cast_by.is_some() {
        Some(format!("{target} {origin}"))
    } else {
        Some(format!("{target} cast {origin}"))
    }
}

pub(super) fn describe_may_have_source_deal_damage_to_decider(
    may: &crate::effects::MayEffect,
) -> Option<String> {
    let decider = may.decider.as_ref()?;
    let who = match decider {
        PlayerFilter::Opponent => "any opponent",
        PlayerFilter::Any => "any player",
        _ => return None,
    };
    let [effect] = may.effects.as_slice() else {
        return None;
    };
    let damage = effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if damage.unpreventable || damage.source_is_combat {
        return None;
    }
    let ChooseSpec::Player(target_player) = &damage.target else {
        return None;
    };
    if target_player != decider {
        return None;
    }
    Some(format!(
        "{who} may have it deal {} damage to them",
        describe_value(&damage.amount)
    ))
}

pub(super) fn describe_may_have_source_deal_damage_condition(
    may: &crate::effects::MayEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    describe_may_have_source_deal_damage_to_decider(may)?;
    Some(match if_effect.predicate {
        EffectPredicate::DidNotHappen => "If no one does".to_string(),
        _ => "If a player does".to_string(),
    })
}

pub(super) fn describe_cards_in_hand_difference_conditional(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if !conditional.if_false.is_empty() || conditional.if_true.len() != 1 {
        return None;
    }
    let Condition::PlayerCardsInHandOrFewer { player, count } = &conditional.condition else {
        return None;
    };
    if *player != PlayerFilter::You {
        return None;
    }
    let draw = conditional.if_true[0].downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if draw.player != PlayerFilter::You
        || !draw.count.has_surface_hint(ValueSurfaceHint::Difference)
    {
        return None;
    }
    let threshold = count + 1;
    if threshold <= 0 {
        return None;
    }
    let count_text = number_word(threshold).unwrap_or_else(|| threshold.to_string());
    Some(format!(
        "If you have fewer than {count_text} cards in hand, draw cards equal to the difference"
    ))
}

pub(super) fn describe_unless_any_player_pays_search_prefix(
    unless_pays: &crate::effects::UnlessPaysEffect,
    payment_text: &str,
) -> Option<String> {
    if unless_pays.player != PlayerFilter::Any {
        return None;
    }
    let search_text = if let [effect] = unless_pays.effects.as_slice()
        && let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
    {
        describe_search_sequence(sequence)?
    } else {
        if unless_pays.effects.len() != 1 {
            return None;
        }
        let text = describe_effect_list(&unless_pays.effects);
        if !text.starts_with("Search ") {
            return None;
        }
        text
    };
    Some(format!(
        "Unless any player pays {payment_text}, {}",
        lowercase_first(&search_text)
    ))
}

pub(super) fn describe_unless_target_pays_lose_and_gain_prefix(
    unless_pays: &crate::effects::UnlessPaysEffect,
    payment_text: &str,
) -> Option<String> {
    if !matches!(unless_pays.player, PlayerFilter::Target(_)) {
        return None;
    }
    let [effect] = unless_pays.effects.as_slice() else {
        return None;
    };
    let sequence =
        unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::SequenceEffect>()?;
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated {
        return None;
    }
    let [lose_effect, gain_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let lose =
        unwrap_basic_tag_wrappers(lose_effect).downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let gain =
        unwrap_basic_tag_wrappers(gain_effect).downcast_ref::<crate::effects::GainLifeEffect>()?;
    if lose.amount != gain.amount
        || !matches!(
            lose.player.base(),
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        )
        || !matches!(gain.player.base(), ChooseSpec::Player(PlayerFilter::You))
    {
        return None;
    }

    let payer = describe_player_filter(&unless_pays.player);
    let pay_verb = player_verb(&payer, "pay", "pays");
    Some(format!(
        "Unless {payer} {pay_verb} {payment_text}, {}",
        lowercase_first(&describe_effect_list(&unless_pays.effects))
    ))
}

pub(super) fn describe_endure_mode(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() != 2
        || choose_mode.choose_count != Value::Fixed(1)
        || choose_mode.min_choose_count != Value::Fixed(1)
        || choose_mode.allow_repeated_modes
    {
        return None;
    }

    let mut counter_amount = None;
    let mut token_size = None;
    for mode in &choose_mode.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        if let Some(put) = effect.downcast_ref::<crate::effects::PutCountersEffect>() {
            if put.counter_type != CounterType::PlusOnePlusOne
                || !matches!(put.target.base(), ChooseSpec::Source)
                || put.target_count.is_some()
                || put.distributed
            {
                return None;
            }
            counter_amount = Some(put.amount.clone());
            continue;
        }
        if let Some(create) = effect.downcast_ref::<crate::effects::CreateTokenEffect>() {
            token_size = Some(endure_spirit_token_size(create)?);
            continue;
        }
        // "endures X": the Spirit is created and then set to X/X.
        if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
            && let [create_effect, set_pt_effect] = sequence.effects.as_slice()
            && let Some(created) = create_effect.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(create) = created
                .effect
                .downcast_ref::<crate::effects::CreateTokenEffect>()
            && endure_spirit_token_size(create).is_some()
            && let Some(set_pt) =
                set_pt_effect.downcast_ref::<crate::effects::SetBasePowerToughnessEffect>()
            && matches!(set_pt.target.base(), ChooseSpec::Tagged(tag) if tag == &created.tag)
            && set_pt.power == set_pt.toughness
            && set_pt.duration == Until::Forever
        {
            token_size = Some(set_pt.power.clone());
            continue;
        }
        return None;
    }

    let amount = counter_amount?;
    if token_size.as_ref() != Some(&amount) {
        return None;
    }
    // "it endures X, where X is the number of counters on this creature"
    // (Warden of the Grove).
    if !matches!(amount.unhinted(), Value::Fixed(_))
        && let Some(where_x) = describe_where_x_basis(&amount)
    {
        return Some(format!("it endures X, where X is {where_x}"));
    }
    Some(format!("it endures {}", describe_value(&amount)))
}

pub(super) fn describe_inline_pt_modifier_choice(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() != 2
        || choose_mode.choose_count != Value::Fixed(1)
        || choose_mode.min_choose_count != Value::Fixed(1)
        || choose_mode.allow_repeat
        || choose_mode.allow_repeated_modes
        || choose_mode.random
        || !choose_mode.common_prefix_effects.is_empty()
        || choose_mode.spree
        || !matches!(choose_mode.chooser.as_ref(), None | Some(PlayerFilter::You))
        || choose_mode_has_authored_mode_text(choose_mode)
    {
        return None;
    }

    if let ([left], [right]) = (
        choose_mode.modes[0].effects.as_slice(),
        choose_mode.modes[1].effects.as_slice(),
    ) && let (Some(left), Some(right)) = (
        left.downcast_ref::<crate::effects::SetBasePowerToughnessEffect>(),
        right.downcast_ref::<crate::effects::SetBasePowerToughnessEffect>(),
    ) && left.target == right.target
        && left.duration == right.duration
    {
        return Some(format!(
            "have {}'s base power and toughness become {}/{} or {}/{} {}",
            describe_choose_spec(&left.target),
            describe_value(&left.power),
            describe_value(&left.toughness),
            describe_value(&right.power),
            describe_value(&right.toughness),
            describe_until(&left.duration)
        ));
    }

    fn extract(
        mode: &crate::effect::EffectMode,
    ) -> Option<(&crate::effects::ApplyContinuousEffect, &Value, &Value, bool)> {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let apply = unwrap_basic_tag_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        if let Some(crate::continuous::Modification::SetPowerToughness {
            power,
            toughness,
            sublayer: crate::continuous::PtSublayer::Setting,
        }) = apply.modification.as_ref()
            && apply.additional_modifications.is_empty()
            && apply.runtime_modifications.is_empty()
        {
            return Some((apply, power, toughness, true));
        }
        let [
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power,
                toughness,
            },
        ] = apply.runtime_modifications.as_slice()
        else {
            return None;
        };
        Some((apply, power, toughness, false))
    }

    let (first, first_power, first_toughness, first_sets) = extract(&choose_mode.modes[0])?;
    let (second, second_power, second_toughness, second_sets) = extract(&choose_mode.modes[1])?;
    let mut first_shape = first.clone();
    let mut second_shape = second.clone();
    if first_sets != second_sets {
        return None;
    }
    if first_sets {
        first_shape.modification = None;
        second_shape.modification = None;
    }
    first_shape.runtime_modifications.clear();
    second_shape.runtime_modifications.clear();
    if first_shape != second_shape {
        return None;
    }

    let (target, plural) = describe_apply_continuous_target(first);
    if first_sets {
        let tail = describe_apply_continuous_tail(first)
            .map(|tail| format!(" {tail}"))
            .unwrap_or_default();
        return Some(format!(
            "have {target}'s base power and toughness become {}/{} or {}/{}{tail}",
            describe_value(first_power),
            describe_value(first_toughness),
            describe_value(second_power),
            describe_value(second_toughness)
        ));
    }
    let verb = if plural { "get" } else { "gets" };
    let first_pt = format!(
        "{}/{}",
        describe_signed_value(first_power),
        describe_signed_value(first_toughness)
    );
    let second_pt = format!(
        "{}/{}",
        describe_signed_value(second_power),
        describe_signed_value(second_toughness)
    );
    let tail = describe_apply_continuous_tail(first)
        .map(|tail| format!(" {tail}"))
        .unwrap_or_default();
    Some(format!("{target} {verb} {first_pt} or {second_pt}{tail}"))
}

/// "Search your library for a creature card, reveal it, put it into your
/// hand or graveyard, then shuffle." (Dina's Guidance): a resolution-time
/// choice between two instructions that differ in exactly one word reads as
/// the single instruction with an "A or B" alternative.
pub(crate) fn describe_single_word_alternative_modes(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    let [first, second] = choose_mode.modes.as_slice() else {
        return None;
    };
    if choose_mode.chooser != Some(PlayerFilter::You)
        || choose_mode.cast_chooser.is_some()
        || choose_mode.choose_count != Value::Fixed(1)
        || choose_mode.min_choose_count != Value::Fixed(1)
        || choose_mode.allow_repeat
        || choose_mode.random
        || choose_mode.spree
        || choose_mode.tiered
        || choose_mode.optional_choice
        || !choose_mode.common_prefix_effects.is_empty()
        || choose_mode.common_suffix_effect_count != 0
        || !choose_mode.mode_additional_mana_costs.is_empty()
    {
        return None;
    }
    let first_text = describe_effect_list(&first.effects);
    let second_text = describe_effect_list(&second.effects);
    let first_words = first_text.trim().trim_end_matches('.').split(' ').collect::<Vec<_>>();
    let second_words = second_text.trim().trim_end_matches('.').split(' ').collect::<Vec<_>>();
    if first_words.len() != second_words.len() || first_words.len() < 4 {
        return None;
    }
    let mut differing = first_words
        .iter()
        .zip(second_words.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b);
    let (index, (first_word, second_word)) = differing.next()?;
    if differing.next().is_some() {
        return None;
    }
    let split = |word: &str| {
        let core = word.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
        (core.to_string(), word[core.len()..].to_string())
    };
    let (first_core, first_tail) = split(*first_word);
    let (second_core, second_tail) = split(*second_word);
    if first_core.is_empty()
        || second_core.is_empty()
        || first_tail != second_tail
        || !first_core.chars().all(|c| c.is_ascii_alphabetic())
        || !second_core.chars().all(|c| c.is_ascii_alphabetic())
        || index == 0
    {
        return None;
    }
    let mut words = first_words
        .iter()
        .map(|word| word.to_string())
        .collect::<Vec<_>>();
    words[index] = format!("{first_core} or {second_core}{first_tail}");
    Some(words.join(" "))
}

pub(crate) fn describe_tap_or_untap_mode(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() != 2 {
        return None;
    }
    let is_choose_one = matches!(choose_mode.choose_count, Value::Fixed(1))
        && matches!(choose_mode.min_choose_count, Value::Fixed(1));
    if !is_choose_one {
        return None;
    }
    let mut shared_target: Option<String> = None;
    let mut tap_target: Option<String> = None;
    let mut untap_target: Option<String> = None;
    let mut tap_is_all = false;
    let mut untap_is_all = false;
    let mut saw_tap = false;
    let mut saw_untap = false;
    let modes_are_bare_tap_verbs = choose_mode.modes.iter().all(|mode| {
        matches!(
            mode.source_text.trim().to_ascii_lowercase().as_str(),
            "tap" | "untap"
        )
    });
    for mode in &choose_mode.modes {
        if mode.effects.len() != 1 {
            return None;
        }
        let effect = unwrap_basic_tag_wrappers(&mode.effects[0]);
        if let Some(tap) = effect.downcast_ref::<crate::effects::TapEffect>() {
            saw_tap = true;
            let candidate = describe_choose_spec(&tap.target);
            tap_target = Some(candidate.clone());
            tap_is_all = matches!(tap.target.base(), ChooseSpec::All(_));
            if let Some(existing) = &shared_target {
                if existing != &candidate {
                    shared_target = None;
                }
            } else {
                shared_target = Some(candidate);
            }
            continue;
        }
        if let Some(untap) = effect.downcast_ref::<crate::effects::UntapEffect>() {
            saw_untap = true;
            let candidate = describe_choose_spec(&untap.target);
            untap_target = Some(candidate.clone());
            untap_is_all = matches!(untap.target.base(), ChooseSpec::All(_));
            if let Some(existing) = &shared_target {
                if existing != &candidate {
                    shared_target = None;
                }
            } else {
                shared_target = Some(candidate);
            }
            continue;
        }
        return None;
    }
    if saw_tap && saw_untap {
        if modes_are_bare_tap_verbs && let Some(target) = shared_target {
            return Some(format!("Tap or untap {target}"));
        }
        if tap_is_all && untap_is_all {
            let tap_target = tap_target.unwrap_or_else(|| "all those permanents".to_string());
            let untap_target = untap_target.unwrap_or_else(|| "all those permanents".to_string());
            return Some(format!("Tap {tap_target}, or untap {untap_target}."));
        }
    }
    None
}

/// "Add {U} or {C}{U}" / "Add {B}{B} or {G}{G}": a choose-one between fixed
/// mana outputs for you reads as the printed alternative list.
pub(crate) fn describe_add_mana_choice_mode(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() < 2
        || choose_mode.choose_count != Value::Fixed(1)
        || choose_mode.min_choose_count != Value::Fixed(1)
        || choose_mode.allow_repeated_modes
        || choose_mode.random
        || !choose_mode.common_prefix_effects.is_empty()
    {
        return None;
    }
    // "Add X {G} or X {W}, where X is ..." (Brigid, Doun's Mind): each
    // alternative adds the same dynamic amount of one symbol.
    let scaled = choose_mode
        .modes
        .iter()
        .map(|mode| match mode.effects.as_slice() {
            [effect] => unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::AddScaledManaEffect>()
                .filter(|add| add.player == PlayerFilter::You && add.mana.len() == 1),
            _ => None,
        })
        .collect::<Option<Vec<_>>>();
    if let Some(scaled) = scaled
        && let Some(first) = scaled.first()
        && scaled.iter().all(|add| add.amount == first.amount)
        && let Some(where_x) = describe_where_x_basis(&first.amount)
    {
        let options = scaled
            .iter()
            .map(|add| format!("X {}", describe_mana_symbol(add.mana[0])))
            .collect::<Vec<_>>();
        return Some(format!("Add {}, where X is {where_x}", join_with_or(&options)));
    }
    let mut options = Vec::with_capacity(choose_mode.modes.len());
    let mut groups: Vec<&[crate::mana::ManaSymbol]> = Vec::with_capacity(choose_mode.modes.len());
    for mode in &choose_mode.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let add = unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::AddManaEffect>()?;
        if add.player != PlayerFilter::You || add.mana.is_empty() {
            return None;
        }
        groups.push(add.mana.as_slice());
        options.push(
            add.mana
                .iter()
                .copied()
                .map(describe_mana_symbol)
                .collect::<String>(),
        );
    }
    if let Some(per_color) = every_two_color_pair_mana_groups(&groups) {
        let amount = ironsmith_core::cardinal_word(per_color as u32)
            .unwrap_or_else(|| per_color.to_string());
        return Some(format!(
            "Add {amount} mana of any one color and {amount} mana of any other color"
        ));
    }
    Some(format!("Add {}", join_with_or(&options)))
}

/// The ten outputs "N of one color plus N of a different color" spell
/// "Add N mana of any one color and N mana of any other color".
fn every_two_color_pair_mana_groups(groups: &[&[crate::mana::ManaSymbol]]) -> Option<usize> {
    use crate::mana::ManaSymbol;
    const COLORS: [ManaSymbol; 5] = [
        ManaSymbol::White,
        ManaSymbol::Blue,
        ManaSymbol::Black,
        ManaSymbol::Red,
        ManaSymbol::Green,
    ];
    if groups.len() != 10 {
        return None;
    }
    let per_color = groups.first()?.len() / 2;
    if per_color == 0 {
        return None;
    }
    let mut seen = Vec::with_capacity(10);
    for group in groups {
        if group.len() != per_color * 2 {
            return None;
        }
        let counts = COLORS.map(|color| group.iter().filter(|symbol| **symbol == color).count());
        if counts.iter().sum::<usize>() != group.len()
            || counts.iter().filter(|count| **count == per_color).count() != 2
        {
            return None;
        }
        if seen.contains(&counts) {
            return None;
        }
        seen.push(counts);
    }
    Some(per_color)
}

pub(crate) fn describe_put_counter_choice_mode(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() < 2
        || choose_mode.choose_count != Value::Fixed(1)
        || choose_mode.min_choose_count != Value::Fixed(1)
        || choose_mode.allow_repeated_modes
    {
        return None;
    }

    let mut counter_names = Vec::new();
    let mut shared_structural_target: Option<String> = None;
    let mut shared_display_target: Option<String> = None;
    for mode in &choose_mode.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let put = unwrap_basic_tag_wrappers(effect)
            .downcast_ref::<crate::effects::PutCountersEffect>()?;
        if !matches!(put.amount, Value::Fixed(amount) if amount >= 1)
            || put
                .target_count
                .is_some_and(|count| count != ChoiceCount::exactly(1))
            || put.distributed
        {
            return None;
        }
        let structural_target = describe_choose_spec(&put.target);
        if let Some(existing) = &shared_structural_target {
            if existing != &structural_target {
                return None;
            }
        } else {
            shared_structural_target = Some(structural_target.clone());
        }
        // The mode's own words only stand in for a target the structural
        // description words differently; the same words keep the structural
        // spelling ("target Dinosaur").
        let display_target = put_counter_choice_mode_source_target(&mode.source_text)
            .filter(|source| !source.eq_ignore_ascii_case(&structural_target))
            .unwrap_or(structural_target);
        if let Some(existing) = &shared_display_target {
            if existing != &display_target {
                return None;
            }
        } else {
            shared_display_target = Some(display_target);
        }
        counter_names.push(describe_put_counter_phrase(&put.amount, put.counter_type));
    }

    let target = shared_display_target?;
    if counter_names.is_empty() {
        return None;
    }
    // Oracle repeats the noun per option ("a vigilance counter, a reach
    // counter, or a trample counter"), not the abbreviated "a vigilance,
    // reach, or trample counter".
    let options = counter_names;
    Some(format!(
        "Put your choice of {} on {target}",
        join_with_or(&options)
    ))
}

pub(super) fn put_counter_choice_mode_source_target(source_text: &str) -> Option<String> {
    let source = source_text.trim().trim_end_matches('.');
    let lower = source.to_ascii_lowercase();
    let (idx, marker) = [" counter on ", " counters on "]
        .into_iter()
        .find_map(|marker| lower.rfind(marker).map(|idx| (idx, marker)))?;
    let target = source.get(idx + marker.len()..)?.trim();
    (!target.is_empty()).then(|| lowercase_first(target))
}

pub(crate) fn describe_put_or_remove_counter_mode(
    choose_mode: &crate::effects::ChooseModeEffect,
) -> Option<String> {
    if choose_mode.modes.len() != 2 {
        return None;
    }
    let is_choose_one = matches!(choose_mode.choose_count, Value::Fixed(1))
        && matches!(choose_mode.min_choose_count, Value::Fixed(1));
    if !is_choose_one
        || choose_mode.min != Value::Fixed(1)
        || choose_mode.max != Value::Fixed(1)
        || choose_mode.allow_repeat
        || choose_mode.allow_repeated_modes
        || choose_mode.random
        || !choose_mode.common_prefix_effects.is_empty()
        || !matches!(choose_mode.chooser.as_ref(), None | Some(PlayerFilter::You | PlayerFilter::IteratedPlayer)
        )
        || choose_mode.mode_point_costs.iter().any(|cost| *cost != 1)
        || choose_mode.spree
        || choose_mode.tiered
        || !choose_mode.mode_additional_mana_costs.is_empty()
        || choose_mode.common_suffix_effect_count != 0
        || choose_mode.disallow_previously_chosen_modes
        || choose_mode.disallow_previously_chosen_modes_this_turn
        || choose_mode.distinct_player_targets_per_mode
        || choose_mode.conditional_mode_range.is_some()
        || choose_mode.presentation_label.is_some()
        || choose_mode.endure
        || choose_mode.cast_chooser.is_some()
        || choose_mode.optional_choice
    {
        return None;
    }

    let mut put_mode: Option<(&crate::effects::PutCountersEffect, String)> = None;
    let mut remove_mode: Option<(&crate::effects::RemoveCountersEffect, String)> = None;
    let mut remove_followup_mode: Option<crate::effects::ChooseModeEffect> = None;

    for mode in &choose_mode.modes {
        let description = describe_effect_list(&mode.effects);
        if mode.effects.len() == 1 {
            let effect = unwrap_basic_tag_wrappers(&mode.effects[0]);
            if let Some(put) = effect.downcast_ref::<crate::effects::PutCountersEffect>() {
                put_mode = Some((put, description));
                continue;
            }
            if let Some(remove) = effect.downcast_ref::<crate::effects::RemoveCountersEffect>() {
                remove_mode = Some((remove, description));
                continue;
            }
            return None;
        }

        if let [first, followup] = mode.effects.as_slice()
            && let Some(with_id) = first.downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(remove) = with_id
                .effect
                .downcast_ref::<crate::effects::RemoveCountersEffect>()
        {
            let followup_effects =
                if let Some(if_effect) = followup.downcast_ref::<crate::effects::IfEffect>()
                    && if_effect.condition == with_id.id
                    && matches!(if_effect.predicate, EffectPredicate::Happened)
                    && if_effect.else_.is_empty()
                    && !if_effect.per_player_result
                    && !if_effect.prior_result_replacement_surface
                {
                    Some(if_effect.then.as_slice())
                } else if let Some(reflexive) =
                    followup.downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                    && reflexive.condition == with_id.id
                    && matches!(reflexive.predicate, EffectPredicate::Happened)
                    && reflexive.choices.is_empty()
                    && reflexive.intervening_if.is_none()
                {
                    Some(reflexive.effects.as_slice())
                } else {
                    None
                };
            if let Some([followup_effect]) = followup_effects
                && let Some(followup_choose) =
                    followup_effect.downcast_ref::<crate::effects::ChooseModeEffect>()
            {
                remove_mode = Some((remove, describe_effect(first)));
                remove_followup_mode = Some(followup_choose.clone());
                continue;
            }
        }

        return None;
    }

    let (put_effect, put_description) = put_mode?;
    let (remove_effect, remove_description) = remove_mode?;
    if put_effect.maximum_total.is_some()
        || put_effect.completion_action.is_some()
        || put_effect.target_count.is_some()
        || put_effect.distributed
        || put_effect.required_recipient.is_some()
        || put_effect.counter_kind_from_trigger
        || !choose_specs_equivalent_ignoring_source_surface(&put_effect.target, &remove_effect.target)
    {
        return None;
    }

    let put_clause = put_description.trim().trim_end_matches('.');
    let remove_clause = lowercase_first(remove_description.trim().trim_end_matches('.'));
    if !put_clause.to_ascii_lowercase().starts_with("put ") || !remove_clause.starts_with("remove ")
    {
        return None;
    }

    if let Some(followup_choose) = remove_followup_mode {
        let followup_text = describe_effect(&Effect::new(followup_choose));
        let followup_clause = lowercase_first(followup_text.trim());
        let removed_counter =
            describe_put_counter_phrase(&remove_effect.count, remove_effect.counter_type);
        return Some(format!(
            "{put_clause} or {remove_clause}. When you remove {removed_counter} this way, {followup_clause}"
        ));
    }

    Some(format!("{put_clause} or {remove_clause}"))
}

/// Restating a selection limit replaces the original selection and its
/// follow-up, rather than executing both branches.
pub(crate) fn describe_conditional_choice_count_instead(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    let [changed, changed_followup] = conditional.if_true.as_slice() else { return None; };
    let [original, original_followup] = conditional.if_false.as_slice() else { return None; };
    let changed = structural_unwrap_render_wrappers(changed)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let original = structural_unwrap_render_wrappers(original)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if changed.count == original.count { return None; }
    let mut same_choice = changed.clone();
    same_choice.count = original.count;
    if same_choice != *original { return None; }
    // Effect equality is executor identity, not structural equality. Compare
    // the typed collection cast fields across the independently lowered arms.
    let changed_loop = structural_unwrap_render_wrappers(changed_followup)
        .downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let original_loop = structural_unwrap_render_wrappers(original_followup)
        .downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    if changed_loop.tag != changed.tag || original_loop.tag != original.tag
        || changed_loop.controller_at_last_blocked_by != original_loop.controller_at_last_blocked_by
    { return None; }
    let [changed_cast] = changed_loop.effects.as_slice() else { return None; };
    let [original_cast] = original_loop.effects.as_slice() else { return None; };
    let changed_cast = structural_unwrap_render_wrappers(changed_cast)
        .downcast_ref::<crate::effects::CastTaggedEffect>()?;
    let original_cast = structural_unwrap_render_wrappers(original_cast)
        .downcast_ref::<crate::effects::CastTaggedEffect>()?;
    if changed_cast != original_cast { return None; }
    Some(format!("{}. If {}, {} instead",
        describe_effect_list(&conditional.if_false),
        describe_condition(&conditional.condition),
        lowercase_first(&describe_effect_list(&conditional.if_true)),
    ))
}

pub(crate) fn describe_conditional_damage_instead(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if conditional.if_true.len() != 1 || conditional.if_false.len() != 1 {
        return None;
    }
    let true_damage = conditional.if_true[0].downcast_ref::<crate::effects::DealDamageEffect>()?;
    let false_damage =
        conditional.if_false[0].downcast_ref::<crate::effects::DealDamageEffect>()?;
    if true_damage.source_is_combat || false_damage.source_is_combat {
        return None;
    }
    if true_damage.target != false_damage.target {
        return None;
    }

    let base_amount = describe_value(&false_damage.amount);
    let instead_amount = describe_value(&true_damage.amount);
    let target = describe_choose_spec(&true_damage.target);
    let condition = describe_condition(&conditional.condition);
    Some(format!(
        "{} {base_amount} damage to {target}. {} deals {instead_amount} damage instead if {condition}",
        crate::compiled_text::render_effects::deal_lead(),
        crate::compiled_text::render_effects::self_deals_subject("It")
    ))
}

/// Compact two otherwise-identical token-creation branches when the true
/// branch changes only how the created tokens enter. This preserves the
/// executable resolution-time branch while recovering Oracle's shared
/// producer followed by an entry-condition sentence.
pub(crate) fn describe_conditional_token_entry_modification(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if conditional.surface != ironsmith_core::ConditionalSurface::LeadingIf
        || conditional.if_true.len() != 1
        || conditional.if_false.len() != 1
    {
        return None;
    }
    let true_create = created_token_effect(&conditional.if_true[0])?;
    let false_create = created_token_effect(&conditional.if_false[0])?;
    if !true_create.enters_tapped
        || !true_create.enters_attacking
        || false_create.enters_tapped
        || false_create.enters_attacking
    {
        return None;
    }

    if describe_create_token_blueprint(true_create) != describe_create_token_blueprint(false_create)
        || true_create.count != false_create.count
        || true_create.controller != false_create.controller
        || true_create.controller_target != false_create.controller_target
        || true_create.use_source_chosen_color != false_create.use_source_chosen_color
        || true_create.use_source_chosen_creature_type
            != false_create.use_source_chosen_creature_type
        || true_create.actor_surface_explicit != false_create.actor_surface_explicit
        || true_create.suppress_aura_attachment_choice
            != false_create.suppress_aura_attachment_choice
        || true_create.ability_presentation != false_create.ability_presentation
        || true_create.attack_target_mode != false_create.attack_target_mode
        || true_create.exile_at_end_of_combat != false_create.exile_at_end_of_combat
        || true_create.sacrifice_at_end_of_combat != false_create.sacrifice_at_end_of_combat
        || true_create.sacrifice_at_next_end_step != false_create.sacrifice_at_next_end_step
        || true_create.exile_at_next_end_step != false_create.exile_at_next_end_step
        || true_create.next_end_step_player != false_create.next_end_step_player
    {
        return None;
    }

    let producer = describe_effect(&conditional.if_false[0]);
    let producer = producer.trim().trim_end_matches('.');
    if producer.is_empty() || producer.contains(". ") {
        return None;
    }
    let (pronoun, verb) = if false_create.count == Value::Fixed(1) {
        ("it", "enters")
    } else {
        ("they", "enter")
    };
    let condition = if conditional.condition == crate::effect::Condition::YouControlCommander {
        "you control your commander".to_string()
    } else {
        describe_condition(&conditional.condition)
    };
    Some(format!(
        "{producer}. If {condition}, {pronoun} {verb} tapped and attacking"
    ))
}

#[cfg(test)]
mod conditional_token_entry_modification_tests {
    use super::*;

    fn create(
        token: crate::cards::CardDefinition,
        count: i32,
        enters_tapped: bool,
        enters_attacking: bool,
    ) -> Effect {
        let mut create = crate::effects::CreateTokenEffect::new(token, count, PlayerFilter::You);
        create.enters_tapped = enters_tapped;
        create.enters_attacking = enters_attacking;
        Effect::new(create)
    }

    #[test]
    fn refreshed_instead_shared_token_producer_renders_entry_condition_once() {
        let token = crate::cards::tokens::treasure_token_definition();
        let conditional = crate::effects::ConditionalEffect::new(
            crate::effect::Condition::YouControlCommander,
            vec![create(token.clone(), 3, true, true)],
            vec![create(token, 3, false, false)],
        );
        assert_eq!(
            describe_conditional_token_entry_modification(&conditional).as_deref(),
            Some(
                "Create three Treasure tokens. If you control your commander, they enter tapped and attacking"
            )
        );
    }

    #[test]
    fn refreshed_instead_changed_token_or_partial_entry_change_does_not_fold() {
        let token = crate::cards::tokens::treasure_token_definition();
        let changed_count = crate::effects::ConditionalEffect::new(
            crate::effect::Condition::YouControlCommander,
            vec![create(token.clone(), 2, true, true)],
            vec![create(token.clone(), 3, false, false)],
        );
        let only_tapped = crate::effects::ConditionalEffect::new(
            crate::effect::Condition::YouControlCommander,
            vec![create(token.clone(), 3, true, false)],
            vec![create(token, 3, false, false)],
        );
        assert!(describe_conditional_token_entry_modification(&changed_count).is_none());
        assert!(describe_conditional_token_entry_modification(&only_tapped).is_none());
    }
}

pub(crate) fn describe_conditional_choose_both_instead(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if conditional.if_true.len() != 1 || conditional.if_false.len() != 1 {
        return None;
    }
    let choose_true = conditional.if_true[0].downcast_ref::<crate::effects::ChooseModeEffect>()?;
    let choose_false =
        conditional.if_false[0].downcast_ref::<crate::effects::ChooseModeEffect>()?;

    if choose_true.modes.len() != choose_false.modes.len()
        || choose_true
            .modes
            .iter()
            .zip(choose_false.modes.iter())
            .any(|(left, right)| {
                describe_effect_list(&left.effects).trim()
                    != describe_effect_list(&right.effects).trim()
            })
    {
        return None;
    }

    // Pattern: "Choose one. If <condition>, [you may] choose <range> instead."
    if choose_false.choose_count != Value::Fixed(1)
        || choose_false.min_choose_count != choose_false.choose_count
    {
        return None;
    }

    let selection = match (&choose_true.min_choose_count, &choose_true.choose_count) {
        (Value::Fixed(1 | 2), Value::Fixed(2)) if choose_true.modes.len() == 2 => {
            "both".to_string()
        }
        (Value::Fixed(0), Value::Fixed(max))
            if usize::try_from(*max).ok() == Some(choose_true.modes.len()) =>
        {
            "any number".to_string()
        }
        (Value::Fixed(1), Value::Fixed(max))
            if usize::try_from(*max).ok() == Some(choose_true.modes.len()) =>
        {
            "one or more".to_string()
        }
        (Value::Fixed(1 | 2), Value::Fixed(2)) => "two".to_string(),
        (Value::Fixed(1), Value::Fixed(1)) => "one".to_string(),
        _ => return None,
    };

    let condition = describe_condition(&conditional.condition);
    // CR 603.3c: a triggered ability's modes are chosen as it is put on the
    // stack, so the cast-time qualifier only belongs to spells.
    let timing = if choose_both_condition_is_cast_time(&conditional.condition)
        && !RENDERING_TRIGGERED_RESOLUTION.with(std::cell::Cell::get)
    {
        " as you cast this spell"
    } else {
        ""
    };
    // "you may choose both/two instead" widens the range to one-or-two
    // (min below max); a bare "choose both instead" fixes min == max.
    // "any number" / "one or more" are already ranges.
    let permission = match (&choose_true.min_choose_count, &choose_true.choose_count) {
        (Value::Fixed(1), Value::Fixed(2)) => "you may ",
        _ => "",
    };
    let base = if choose_false.random {
        "Choose one at random"
    } else {
        "Choose one"
    };
    let mut out =
        format!("{base}. If {condition}{timing}, {permission}choose {selection} instead.");
    // Each mode is its own sentence (see the `ChooseModeEffect` renderer).
    let _modal_bullet = ironsmith_core::filter_model::SourceDamageSubjectScope::for_new_sentence();
    for mode in &choose_true.modes {
        let rendered = describe_effect_list(&mode.effects);
        let description = capitalize_first(&ensure_trailing_period(rendered.trim()));
        if description.trim().is_empty() {
            continue;
        }
        out.push('\n');
        out.push_str("• ");
        out.push_str(description.trim());
    }
    Some(out)
}

thread_local! {
    /// Set while a triggered ability's resolution text renders.
    pub(crate) static RENDERING_TRIGGERED_RESOLUTION: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Set while an ability that functions only while its source is exiled
    /// renders: "return it to the battlefield" moves the source from exile.
    pub(crate) static RENDERING_EXILE_FUNCTIONAL_ABILITY: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Noun for the players a grouped damage trigger's batch damaged
    /// (`DAMAGE_BATCH_PLAYERS_TAG`), from the rendering trigger's damaged
    /// player filter: "deal damage to your opponents" -> "opponent".
    pub(crate) static DAMAGE_BATCH_PLAYER_NOUN: std::cell::Cell<&'static str> =
        const { std::cell::Cell::new("player") };
}

/// Singular noun naming the players of a damage batch while a triggered
/// ability renders ("player" outside an opponent-restricted trigger).
pub(crate) fn damage_batch_player_noun() -> &'static str {
    DAMAGE_BATCH_PLAYER_NOUN.with(std::cell::Cell::get)
}

pub(super) fn choose_both_condition_is_cast_time(condition: &crate::effect::Condition) -> bool {
    match condition {
        crate::effect::Condition::YouControlCommander => true,
        crate::effect::Condition::PlayerControls { .. } => true,
        crate::effect::Condition::And(left, right) => {
            choose_both_condition_is_cast_time(left) && choose_both_condition_is_cast_time(right)
        }
        _ => false,
    }
}

pub(crate) fn describe_conditional_replacement_instead(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if !conditional.if_false.is_empty() || conditional.if_true.is_empty() {
        return None;
    }

    let condition = describe_condition(&conditional.condition);

    let true_branch = describe_effect_clause_list(&conditional.if_true)
        .unwrap_or_else(|| describe_effect_list(&conditional.if_true));
    let true_branch = true_branch.trim().trim_end_matches('.');
    let condition_lower = condition.to_ascii_lowercase();
    if (condition_lower == "you would proliferate"
        || condition_lower == "an opponent would proliferate"
        || condition_lower == "a player would proliferate")
        && true_branch.to_ascii_lowercase().starts_with("proliferate")
        && !true_branch.to_ascii_lowercase().contains(" instead")
    {
        let branch = if let Some(rest) = true_branch.strip_prefix("Proliferate") {
            format!("proliferate{rest}")
        } else {
            true_branch.to_string()
        };
        return Some(format!("If {condition}, {branch} instead"));
    }

    if true_branch.is_empty()
        || !true_branch.to_ascii_lowercase().starts_with("exile ")
        || true_branch.to_ascii_lowercase().contains(" instead")
    {
        return None;
    }

    if condition.contains(" would leave the battlefield")
        || condition.contains(" would be put into ")
        || condition.contains(" would go ")
    {
        return Some(format!("If {condition}, {true_branch} instead"));
    }

    if condition.eq_ignore_ascii_case("it matches permanent")
        && true_branch.eq_ignore_ascii_case("exile it")
    {
        return Some(
            "If it would leave the battlefield, exile it instead of putting it anywhere else"
                .to_string(),
        );
    }

    None
}

pub(super) fn describe_target_color_set_conditional_destroy(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    let crate::effect::Condition::Not(inner) = &conditional.condition else {
        return None;
    };
    if !matches!(
        inner.as_ref(),
        crate::effect::Condition::TargetObjectsHaveDifferentColorSets
    ) || !conditional.if_false.is_empty()
    {
        return None;
    }
    let [effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let effect = unwrap_basic_tag_wrappers(effect);

    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>() {
        let target = describe_choose_spec(&destroy.spec);
        let pronoun = if choose_spec_allows_multiple(&destroy.spec) {
            "They"
        } else {
            "It"
        };
        return Some(format!(
            "Destroy {target} unless either one is a color the other isn't. {pronoun} can't be regenerated"
        ));
    }
    let destroy = effect.downcast_ref::<crate::effects::DestroyEffect>()?;
    Some(format!(
        "Destroy {} unless either one is a color the other isn't",
        describe_choose_spec(&destroy.spec)
    ))
}

pub(super) fn unwrap_for_each_attachment_wrappers(effect: &Effect) -> &Effect {
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return unwrap_for_each_attachment_wrappers(&tag_all.effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return unwrap_for_each_attachment_wrappers(&tagged.effect);
    }
    effect
}

pub(super) fn tagged_create_token_effect(
    effect: &Effect,
) -> Option<(&TagKey, &crate::effects::CreateTokenEffect)> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return tagged_create_token_effect(&with_id.effect);
    }
    let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let create_token = unwrap_for_each_attachment_wrappers(&tagged.effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    Some((&tagged.tag, create_token))
}

pub(super) fn created_token_effect(effect: &Effect) -> Option<&crate::effects::CreateTokenEffect> {
    if let Some((_, create_token)) = tagged_create_token_effect(effect) {
        return Some(create_token);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return created_token_effect(&with_id.effect);
    }
    unwrap_for_each_attachment_wrappers(effect).downcast_ref::<crate::effects::CreateTokenEffect>()
}

pub(super) fn choose_spec_references_exact_tag(spec: &ChooseSpec, tag: &TagKey) -> bool {
    match spec {
        ChooseSpec::Tagged(candidate) => candidate == tag,
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            filter == &ObjectFilter::tagged(tag.clone())
        }
        ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _) => {
            choose_spec_references_exact_tag(inner, tag)
        }
        ChooseSpec::SurfaceHinted { spec, .. } => choose_spec_references_exact_tag(spec, tag),
        _ => false,
    }
}

pub(super) fn choose_spec_references_created_object(
    spec: &ChooseSpec,
    tag: Option<&TagKey>,
) -> bool {
    if let Some(tag) = tag {
        return choose_spec_references_exact_tag(spec, tag);
    }
    match spec {
        ChooseSpec::All(filter) | ChooseSpec::Object(filter) => {
            filter.card_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                })
        }
        ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _) => {
            choose_spec_references_created_object(inner, tag)
        }
        _ => false,
    }
}

/// Battlefield is the implicit zone for an iterated permanent noun in oracle
/// text ("For each land, ..."); count surfaces keep the explicit suffix.
pub(super) fn strip_battlefield_zone_suffix(filter_text: String) -> String {
    filter_text
        .strip_suffix(" on the battlefield")
        .map(str::to_string)
        .unwrap_or(filter_text)
}

pub(super) fn describe_for_each_object_filter_subject(filter: &ObjectFilter) -> String {
    let description = filter.quantified_description();
    let subject = strip_indefinite_article(&description).trim();
    // Battlefield is the implicit zone for an iterated permanent noun in
    // oracle text ("For each land, ..."), so the explicit zone suffix only
    // survives for other zones.
    let subject = subject
        .strip_suffix(" on the battlefield")
        .unwrap_or(subject);
    if let Some(rest) = subject.strip_prefix("opponent's ") {
        return format!("{rest} your opponents control");
    }
    subject.to_string()
}

pub(super) fn describe_for_each_optional_free_cast_any_number(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    // "You may play lands and cast spells from among cards exiled this way
    // without paying their mana costs." (Gix, Yawgmoth Praetor): each exiled
    // card, land or spell, may be played for free.
    if for_each.filter.zone == Some(Zone::Exile)
        && for_each.filter.owner.is_none()
        && for_each.filter.excluded_card_types.is_empty()
        && for_each.filter.card_types.is_empty()
        && for_each.filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str().starts_with("__")
                && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
        })
        && let [may_effect] = for_each.effects.as_slice()
        && let Some(may) = may_effect.downcast_ref::<crate::effects::MayEffect>()
        && matches!(may.decider, None | Some(PlayerFilter::You))
        && let [cast_effect] = may.effects.as_slice()
        && let Some(cast) = cast_effect
            .downcast_ref::<crate::effects::CastTaggedEffect>()
            .filter(|permission| permission.alternative_cost.is_none())
        && cast.tag.as_str() == "__it__"
        && cast.player == PlayerFilter::You
        && cast.allow_land
        && !cast.as_copy
        && cast.without_paying_mana_cost
        && cast.cost_reduction.is_none()
    {
        return Some(
            "you may play lands and cast spells from among cards exiled this way without paying their mana costs"
                .to_string(),
        );
    }
    // "You may cast any number of spells from among the nonland cards exiled
    // this way without paying their mana costs." (Etali, Primal Conqueror)
    let exiled_this_way = for_each.filter.zone == Some(Zone::Exile)
        && for_each.filter.owner.is_none()
        && for_each.filter.excluded_card_types == [CardType::Land]
        && for_each.filter.card_types.is_empty()
        && for_each.filter.tagged_constraints.iter().any(|constraint| {
            // The exiled set is a compiler-owned collection tag ("__it__" or
            // a sentence helper tag), never an authored name.
            constraint.tag.as_str().starts_with("__")
                && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
        });
    if !exiled_this_way
        && (for_each.filter.zone != Some(Zone::Hand)
            || for_each.filter.owner != Some(PlayerFilter::You)
            || !for_each.filter.tagged_constraints.is_empty())
    {
        return None;
    }
    let [may_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let may = may_effect.downcast_ref::<crate::effects::MayEffect>()?;
    if !matches!(may.decider, None | Some(PlayerFilter::You)) {
        return None;
    }
    let [cast_effect] = may.effects.as_slice() else {
        return None;
    };
    let cast = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())?;
    if cast.tag.as_str() != "__it__"
        || cast.player != PlayerFilter::You
        || cast.allow_land
        || cast.as_copy
        || !cast.without_paying_mana_cost
        || cast.cost_reduction.is_some()
    {
        return None;
    }

    if exiled_this_way {
        return Some(
            "you may cast any number of spells from among the nonland cards exiled this way without paying their mana costs"
                .to_string(),
        );
    }
    let spells = pluralize_cast_spell_description(&describe_cast_spell_filter(
        &for_each.filter,
        CastSpellFilterContext::Standalone,
    ));
    Some(format!(
        "you may cast any number of {spells} without paying their mana costs"
    ))
}

/// The iterated body "you may cast a copy of it without paying its mana
/// cost": one optional free copy-cast of the current object by you.
pub(super) fn is_optional_free_copy_cast_of_iterated(effects: &[Effect]) -> bool {
    let [may_effect] = effects else {
        return false;
    };
    let Some(may) = may_effect.downcast_ref::<crate::effects::MayEffect>() else {
        return false;
    };
    if !matches!(may.decider, None | Some(PlayerFilter::You)) {
        return false;
    }
    let [cast_effect] = may.effects.as_slice() else {
        return false;
    };
    cast_effect
        .downcast_ref::<crate::effects::CastTaggedEffect>()
        .is_some_and(|cast| {
            cast.alternative_cost.is_none()
                && cast.tag.as_str() == "__it__"
                && cast.player == PlayerFilter::You
                && cast.as_copy
                && !cast.allow_land
                && !cast.copy_named_definition
                && cast.without_paying_mana_cost
                && cast.cost_reduction.is_none()
                && cast.additional_mana_cost.is_none()
                && cast.alternative_payment.is_none()
        })
}

/// "Copy each card exiled with this enchantment. You may cast any number of
/// the copies without paying their mana costs." Each iterated object yields
/// one copy and one independent optional cast, i.e. any number of them.
pub(super) fn describe_for_each_optional_free_copy_cast(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    // "Then that player copies each instant or sorcery card exiled with this
    // enchantment. For each copy, the player may cast the copy without paying
    // its mana cost." (Eye of the Storm): the triggering player copies and
    // casts.
    if let [may_effect] = for_each.effects.as_slice()
        && let Some(may) = may_effect.downcast_ref::<crate::effects::MayEffect>()
        && may.decider == Some(PlayerFilter::IteratedPlayer)
        && let [cast_effect] = may.effects.as_slice()
        && let Some(cast) = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
        && cast.alternative_cost.is_none()
        && cast.tag.as_str() == "__it__"
        && cast.player == PlayerFilter::IteratedPlayer
        && cast.as_copy
        && !cast.allow_land
        && !cast.copy_named_definition
        && cast.without_paying_mana_cost
        && cast.cost_reduction.is_none()
        && cast.additional_mana_cost.is_none()
        && cast.alternative_payment.is_none()
    {
        let noun = describe_for_each_filter(&for_each.filter);
        if !noun.trim().is_empty() {
            return Some(format!(
                "Then that player copies each {noun}. For each copy, the player may cast the copy without paying its mana cost"
            ));
        }
    }
    if !is_optional_free_copy_cast_of_iterated(&for_each.effects) {
        return None;
    }
    let noun = describe_for_each_filter(&for_each.filter);
    if noun.trim().is_empty() {
        return None;
    }
    Some(format!(
        "Copy each {noun}. You may cast any number of the copies without paying their mana costs"
    ))
}

pub(super) fn describe_iterated_object_reference_noun(filter: &ObjectFilter) -> &'static str {
    if filter.card_types.contains(&CardType::Creature) {
        "creature"
    } else if filter.card_types.contains(&CardType::Land) {
        "land"
    } else if matches!(
        filter.zone,
        Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Exile | Zone::Command)
    ) {
        "card"
    } else if matches!(filter.zone, Some(Zone::Battlefield) | None) {
        "permanent"
    } else {
        "object"
    }
}

pub(super) fn describe_for_each_created_token_attachment(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    let [create_effect, attach_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let created_tag = tagged_create_token_effect(create_effect).map(|(tag, _)| tag);
    let create_token = created_token_effect(create_effect)?;
    let attach = unwrap_for_each_attachment_wrappers(attach_effect)
        .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if !matches!(attach.target, ChooseSpec::Iterated)
        || !choose_spec_references_created_object(&attach.objects, created_tag)
        || create_token.count != Value::Fixed(1)
        || !matches!(&create_token.controller, PlayerFilter::You)
        || create_token.controller_target.is_some()
        || create_token.enters_tapped
        || create_token.enters_attacking
        || create_token.exile_at_end_of_combat
        || create_token.sacrifice_at_end_of_combat
        || create_token.sacrifice_at_next_end_step
        || create_token.exile_at_next_end_step
    {
        return None;
    }

    let subject = describe_for_each_object_filter_subject(&for_each.filter);
    let token = with_indefinite_article(&describe_create_token_blueprint(create_token));
    let target_noun = describe_iterated_object_reference_noun(&for_each.filter);
    Some(format!(
        "For each {subject}, create {token} attached to that {target_noun}"
    ))
}

/// "For each other attacking creature you control, create a token that's a
/// copy of that Aura attached to that creature" (Three Dog): one token copy
/// per iterand, attached to that iterand as it is created.
pub(super) fn describe_for_each_created_token_copy_attachment(
    for_each: &crate::effects::ForEachObject,
) -> Option<String> {
    let [create_effect, attach_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let tagged = create_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let copy = tagged
        .effect
        .downcast_ref::<crate::effects::CreateTokenCopyEffect>()?;
    let attach = unwrap_for_each_attachment_wrappers(attach_effect)
        .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if !matches!(attach.target, ChooseSpec::Iterated)
        || !choose_spec_references_exact_tag(&attach.objects, &tagged.tag)
        || copy.count != Value::Fixed(1)
        || !matches!(&copy.controller, PlayerFilter::You)
        || !matches!(copy.target.base(), ChooseSpec::Tagged(_))
    {
        return None;
    }
    let created = describe_effect(create_effect);
    let created = created.trim().trim_end_matches('.');
    if created.contains(". ") || !created.to_ascii_lowercase().starts_with("create a token that's a copy of ") {
        return None;
    }
    let subject = describe_for_each_object_filter_subject(&for_each.filter);
    let target_noun = describe_iterated_object_reference_noun(&for_each.filter);
    Some(format!(
        "For each {subject}, {} attached to that {target_noun}",
        lowercase_first(created)
    ))
}

pub(super) fn describe_for_each_tagged_created_token_attachment(
    for_each: &crate::effects::ForEachTaggedEffect,
) -> Option<String> {
    let [create_effect, attach_effect] = for_each.effects.as_slice() else {
        return None;
    };
    let (created_tag, create_token) = tagged_create_token_effect(create_effect)?;
    let attach = unwrap_for_each_attachment_wrappers(attach_effect)
        .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if !matches!(attach.target, ChooseSpec::Iterated)
        || !choose_spec_references_exact_tag(&attach.objects, created_tag)
        || create_token.count != Value::Fixed(1)
        || !matches!(
            &create_token.controller,
            PlayerFilter::You | PlayerFilter::IteratedPlayer
        )
        || create_token.controller_target.is_some()
        || create_token.enters_tapped
        || create_token.enters_attacking
        || create_token.exile_at_end_of_combat
        || create_token.sacrifice_at_end_of_combat
        || create_token.sacrifice_at_next_end_step
        || create_token.exile_at_next_end_step
        || !create_token.token.card.subtypes.contains(&Subtype::Role)
    {
        return None;
    }

    let token = with_indefinite_article(&describe_create_token_blueprint(create_token));
    Some(format!(
        "For each of those creatures, create {token} attached to it"
    ))
}

pub(super) fn tagged_attach_with_id(
    effect: &Effect,
) -> Option<(
    &crate::effects::WithIdEffect,
    Option<&TagKey>,
    &crate::effects::AttachObjectsEffect,
)> {
    let with_id = effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    if let Some(tagged) = with_id
        .effect
        .downcast_ref::<crate::effects::TaggedEffect>()
    {
        let attach = tagged
            .effect
            .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
        return Some((with_id, Some(&tagged.tag), attach));
    }
    let attach = with_id
        .effect
        .downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    Some((with_id, None, attach))
}

pub(super) fn attachment_target_reference(target: &ChooseSpec) -> &'static str {
    let description = describe_choose_spec(target).to_ascii_lowercase();
    if description.contains("creature") {
        "that creature"
    } else if description.contains("artifact") {
        "that artifact"
    } else if description.contains("enchantment") {
        "that enchantment"
    } else if description.contains("land") {
        "that land"
    } else if description.contains("permanent") {
        "that permanent"
    } else {
        "it"
    }
}

pub(super) fn describe_attached_target_fight_effects(
    effects: &[Effect],
    attachment_target_tag: &TagKey,
    target_reference: &str,
) -> Option<String> {
    let visible_effects = effects
        .iter()
        .filter(|effect| {
            effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    let [fight_effect] = visible_effects.as_slice() else {
        return None;
    };
    let fight = fight_effect.downcast_ref::<crate::effects::FightEffect>()?;
    if !matches!(&fight.creature1, ChooseSpec::Tagged(tag) if tag == attachment_target_tag) {
        return None;
    }

    Some(format!(
        "{target_reference} fights {}",
        describe_choose_spec(&fight.creature2)
    ))
}

pub(super) fn describe_create_attached_token_then_reflexive_fight(
    create_effect: &Effect,
    attach_effect: &Effect,
    followup_effect: &Effect,
) -> Option<String> {
    let (created_tag, create_token) = tagged_create_token_effect(create_effect)?;
    let (with_id, attachment_target_tag, attach) = tagged_attach_with_id(attach_effect)?;
    let attachment_target_tag = attachment_target_tag?;
    let (condition, predicate, followup_effects) =
        if let Some(if_effect) = followup_effect.downcast_ref::<crate::effects::IfEffect>() {
            if !if_effect.else_.is_empty() {
                return None;
            }
            (
                if_effect.condition,
                &if_effect.predicate,
                if_effect.then.as_slice(),
            )
        } else if let Some(reflexive) =
            followup_effect.downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
        {
            (
                reflexive.condition,
                &reflexive.predicate,
                reflexive.effects.as_slice(),
            )
        } else {
            return None;
        };

    if condition != with_id.id
        || predicate != &EffectPredicate::Happened
        || !choose_spec_references_exact_tag(&attach.objects, created_tag)
        || create_token.count != Value::Fixed(1)
        || !matches!(&create_token.controller, PlayerFilter::You)
        || create_token.controller_target.is_some()
        || create_token.enters_tapped
        || create_token.enters_attacking
        || create_token.exile_at_end_of_combat
        || create_token.sacrifice_at_end_of_combat
        || create_token.sacrifice_at_next_end_step
        || create_token.exile_at_next_end_step
    {
        return None;
    }

    let target_reference = attachment_target_reference(&attach.target);
    let followup = describe_attached_target_fight_effects(
        followup_effects,
        attachment_target_tag,
        target_reference,
    )?;
    let token = with_indefinite_article(&describe_create_token_blueprint(create_token));
    Some(format!(
        "Create {token} attached to {}. When you do, {followup}",
        describe_choose_spec(&attach.target)
    ))
}

#[cfg(test)]
mod alternative_result_condition_tests {
    use super::*;
    use ironsmith_core::EffectId;

    fn render_linked_branches(setup: Effect, predicate: EffectPredicate) -> String {
        let setup = Effect::with_id(7, setup);
        let branch = Effect::if_then_else(
            crate::effect::EffectId(7),
            predicate,
            vec![Effect::draw(1)],
            vec![Effect::draw(2)],
        );
        let setup = setup
            .downcast_ref::<crate::effects::WithIdEffect>()
            .expect("typed setup wrapper");
        let branch = branch
            .downcast_ref::<crate::effects::IfEffect>()
            .expect("typed result branch");
        describe_with_id_if_clause(setup, branch).expect("linked branch should render")
    }

    fn render_sequential_linked_branches(setup: Effect) -> String {
        describe_effect_list(&[
            Effect::with_id(7, setup),
            Effect::if_then_else(
                crate::effect::EffectId(7),
                EffectPredicate::Happened,
                vec![Effect::draw(1)],
                vec![],
            ),
            Effect::if_then_else(
                crate::effect::EffectId(7),
                EffectPredicate::DidNotHappen,
                vec![Effect::draw(2)],
                vec![],
            ),
        ])
    }

    #[test]
    fn exact_may_and_coin_results_render_explicit_alternative_conditions() {
        assert_eq!(
            render_linked_branches(
                Effect::may_single(Effect::gain_life(1)),
                EffectPredicate::Chosen,
            ),
            "If you do, draw a card. If you don't, draw two cards"
        );
        assert_eq!(
            render_linked_branches(
                Effect::flip_coin(PlayerFilter::You),
                EffectPredicate::Happened,
            ),
            "If you win the flip, you draw a card. If you lose the flip, you draw two cards"
        );
    }

    #[test]
    fn singleton_sequence_optional_energy_payment_keeps_its_linked_result_surface() {
        let payment = Effect::new(crate::effects::SequenceEffect::new(vec![
            Effect::may_single(Effect::new(crate::effects::PayAnyEnergyEffect::new(
                ChooseSpec::Player(PlayerFilter::You),
                1,
            ))),
        ]));
        let rendered = describe_effect_list(&[
            Effect::with_id(7, payment),
            Effect::if_then(
                EffectId(7),
                EffectPredicate::Happened,
                vec![Effect::draw(1)],
            ),
        ]);

        assert_eq!(
            rendered,
            "You may pay one or more {E}. If you do, draw a card"
        );
    }

    #[test]
    fn optional_energy_result_requires_the_exact_effect_id() {
        let setup = Effect::with_id(
            7,
            Effect::new(crate::effects::SequenceEffect::new(vec![
                Effect::may_single(Effect::new(crate::effects::PayAnyEnergyEffect::new(
                    ChooseSpec::Player(PlayerFilter::You),
                    1,
                ))),
            ])),
        );
        let branch = Effect::if_then(
            EffectId(8),
            EffectPredicate::Happened,
            vec![Effect::draw(1)],
        );
        let setup = setup
            .downcast_ref::<crate::effects::WithIdEffect>()
            .expect("typed setup wrapper");
        let branch = branch
            .downcast_ref::<crate::effects::IfEffect>()
            .expect("typed result branch");

        assert_eq!(describe_with_id_if_clause(setup, branch), None);
    }

    #[test]
    fn unrelated_or_mismatched_result_pairs_keep_generic_otherwise() {
        let roll = render_linked_branches(
            Effect::roll_die(6, PlayerFilter::You),
            EffectPredicate::Value(Comparison::Equal(1)),
        );
        assert!(roll.contains(". Otherwise, "), "{roll}");

        let mismatched_coin = render_linked_branches(
            Effect::flip_coin(PlayerFilter::You),
            EffectPredicate::Chosen,
        );
        assert!(
            mismatched_coin.contains(". Otherwise, "),
            "{mismatched_coin}"
        );

        let mismatched_may = render_linked_branches(
            Effect::may_single(Effect::gain_life(1)),
            EffectPredicate::Value(Comparison::Equal(1)),
        );
        assert!(mismatched_may.contains(". Otherwise, "), "{mismatched_may}");

        let opponent_flip = render_linked_branches(
            Effect::flip_coin(PlayerFilter::Opponent),
            EffectPredicate::Happened,
        );
        assert!(opponent_flip.contains(". Otherwise, "), "{opponent_flip}");
    }

    #[test]
    fn sequential_explicit_alternatives_do_not_collapse_to_otherwise() {
        let coin = render_sequential_linked_branches(Effect::flip_coin(PlayerFilter::You));
        assert!(
            coin.contains("If you win the flip, you draw a card"),
            "{coin}"
        );
        assert!(
            coin.contains("If you lose the flip, you draw two cards"),
            "{coin}"
        );
        assert!(!coin.contains("Otherwise"), "{coin}");

        let may = render_sequential_linked_branches(Effect::may_single(Effect::gain_life(1)));
        assert!(may.contains("If you do, draw a card"), "{may}");
        assert!(may.contains("If you don't, draw two cards"), "{may}");
        assert!(!may.contains("Otherwise"), "{may}");
    }

    #[test]
    fn sequential_generic_result_pair_keeps_otherwise() {
        let roll = render_sequential_linked_branches(Effect::roll_die(6, PlayerFilter::You));
        assert!(roll.contains("Otherwise, you draw two cards"), "{roll}");
    }
}

/// "If ..., create three <token>. Otherwise, create one of those tokens": a
/// fallback branch creating the true branch's exact token by another count
/// refers back to that blueprint instead of restating it.
pub(crate) fn describe_same_token_fallback_branch(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    fn lone_create(effects: &[Effect]) -> Option<&crate::effects::CreateTokenEffect> {
        let [effect] = effects else {
            return None;
        };
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::CreateTokenEffect>()
    }
    let first = lone_create(&conditional.if_true)?;
    let fallback = lone_create(&conditional.if_false)?;
    if !crate::compiled_text::ast_render::same_token_creation_except_count(first, fallback) {
        return None;
    }
    let Value::Fixed(count) = fallback.count.unhinted() else {
        return None;
    };
    let count = number_word(*count).unwrap_or_else(|| count.to_string());
    Some(format!("create {count} of those tokens"))
}

/// "That player flips a coin. If they lose the flip, ..." A coin receipt
/// belongs to its flipper, so a consequence of another player's flip names
/// that player rather than "you".
pub(crate) fn describe_other_player_coin_flip_consequence(effects: &[Effect]) -> Option<String> {
    let effects = match effects.split_first() {
        Some((first, rest))
            if first
                .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
                .is_some() =>
        {
            rest
        }
        _ => effects,
    };
    let [flip_effect, consequence_effect] = effects else {
        return None;
    };
    let flip = repeat_branch_with_id(flip_effect)?;
    let coin = structural_unwrap_render_wrappers(&flip.effect)
        .downcast_ref::<crate::effects::FlipCoinEffect>()?;
    if coin.player == PlayerFilter::You {
        return None;
    }
    let conditional = structural_unwrap_render_wrappers(consequence_effect)
        .downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty() {
        return None;
    }
    let Condition::ValueComparison { left, operator, right } = &conditional.condition else {
        return None;
    };
    let condition = describe_coin_result_comparison_for(left, *operator, right, "they")?;
    let flip_text = describe_effect(flip_effect);
    let branch = describe_effect_list(&conditional.if_true);
    Some(format!(
        "{}. If {condition}, {}",
        capitalize_first(flip_text.trim().trim_end_matches('.')),
        lowercase_first(branch.trim().trim_end_matches('.'))
    ))
}

/// "Proliferate, then proliferate again": the second of two identical
/// sequential instructions repeats the first.
pub(crate) fn describe_repeated_comma_then_pair(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen {
        return None;
    }
    let [first, second] = sequence.effects.as_slice() else {
        return None;
    };
    // Effects compare by executor identity; two independently lowered
    // instructions are the same instruction when their structure matches.
    if format!("{first:?}") != format!("{second:?}") {
        return None;
    }
    let text = describe_effect(first);
    let text = text.trim().trim_end_matches('.');
    (!text.is_empty() && !text.contains(". "))
        .then(|| format!("{text}, then {} again", lowercase_first(text)))
}

/// "This creature and each other creature with the same name as it get +3/+3
/// until end of turn": a source pump and an identical pump of a filtered set
/// that excludes the source are one coordinated subject.
pub(crate) fn describe_source_and_other_set_identical_pump(effects: &[Effect]) -> Option<String> {
    let [first, second] = effects else {
        return None;
    };
    let source_pump = structural_unwrap_render_wrappers(first)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let set_pump = structural_unwrap_render_wrappers(second)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !matches!(source_pump.target_spec.as_ref(), Some(ChooseSpec::Source)) {
        return None;
    }
    let crate::continuous::EffectTarget::Filter(filter) = &set_pump.target else {
        return None;
    };
    if !filter.other
        || set_pump.target_spec.is_some()
        || source_pump.modification.is_some()
        || set_pump.modification.is_some()
        || !source_pump.additional_modifications.is_empty()
        || !set_pump.additional_modifications.is_empty()
        || source_pump.condition.is_some()
        || set_pump.condition.is_some()
        || source_pump.until != set_pump.until
        || source_pump.runtime_modifications.is_empty()
        || format!("{:?}", source_pump.runtime_modifications)
            != format!("{:?}", set_pump.runtime_modifications)
    {
        return None;
    }
    let source_text = describe_effect(first);
    let (subject, predicate) = source_text.trim().trim_end_matches('.').split_once(" gets ")?;
    let set = filter.quantified_description();
    let set = strip_indefinite_article(&set);
    let set = set
        .strip_suffix(" as this creature")
        .map(|head| format!("{head} as it"))
        .unwrap_or_else(|| set.to_string());
    Some(format!("{subject} and each {set} get {predicate}"))
}

/// "The next creature spell you cast this turn can be cast as though it had
/// flash. That spell can't be countered. ..." Later grants to the same next
/// spell refer back to it instead of restating the spell description.
pub(crate) fn describe_next_spell_grant_sequence(effects: &[Effect]) -> Option<String> {
    let grants = effects
        .iter()
        .map(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::GrantNextSpellAbilityEffect>()
        })
        .collect::<Option<Vec<_>>>()?;
    let [first, rest @ ..] = grants.as_slice() else {
        return None;
    };
    if first.repeat_for_turn || rest.iter().any(|grant|grant.repeat_for_turn) || rest.is_empty()
        || rest
            .iter()
            .any(|grant| grant.player != first.player || grant.filter != first.filter)
    {
        return None;
    }
    let mut sentences = vec![describe_effect(&effects[0]).trim().trim_end_matches('.').to_string()];
    for grant in rest {
        if matches!(
            grant.mode,
            ironsmith_core::NextSpellGrantMode::CastTiming
                | ironsmith_core::NextSpellGrantMode::PlayTiming
        ) {
            return None;
        }
        let granted = describe_inline_ability(&grant.ability);
        let granted = granted.trim().trim_end_matches('.');
        let referred = granted
            .strip_prefix("This spell ")
            .map(|rest| format!("That spell {rest}"))
            .or_else(|| {
                granted
                    .strip_prefix("This creature ")
                    .map(|rest| format!("That creature {rest}"))
            })?;
        sentences.push(referred);
    }
    Some(sentences.join(". "))
}

/// "Reveal the top five cards of your library and separate them into two
/// piles. An opponent chooses one of those piles. Put that pile into your
/// hand and the other into your graveyard." The partition is a chosen first
/// pile plus its tagged complement; the opponent's mode choice sends one pile
/// to each destination.
pub(crate) fn describe_binary_pile_opponent_partition(effects: &[Effect]) -> Option<String> {
    let [view_effect, first_effect, second_effect, opponent_effect, choice_effect, rest @ ..] =
        effects
    else {
        return None;
    };
    let view_tag = structural_unwrap_render_wrappers(view_effect)
        .downcast_ref::<crate::effects::LookAtTopCardsEffect>()
        .map(|look| look.tag.clone())
        .or_else(|| effect_outer_tag(view_effect).cloned())?;
    let first = structural_unwrap_render_wrappers(first_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let second = structural_unwrap_render_wrappers(second_effect)
        .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let opponent = structural_unwrap_render_wrappers(opponent_effect)
        .downcast_ref::<crate::effects::ChoosePlayerEffect>()?;
    let choice = repeat_branch_with_id(choice_effect)
        .map(|with_id| -> &Effect { &with_id.effect })
        .unwrap_or(choice_effect);
    let choice = structural_unwrap_render_wrappers(choice)
        .downcast_ref::<crate::effects::ChooseModeEffect>()?;
    let references = |filter: &ObjectFilter, tag: &crate::TagKey, relation| {
        filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.tag == *tag && constraint.relation == relation)
    };
    if first.chooser != PlayerFilter::You
        || !references(&first.filter, &view_tag, crate::filter::TaggedOpbjectRelation::IsTaggedObject)
        || !references(&second.filter, &view_tag, crate::filter::TaggedOpbjectRelation::IsTaggedObject)
        || !references(&second.filter, &first.tag, crate::filter::TaggedOpbjectRelation::IsNotTaggedObject)
        || opponent.chooser != PlayerFilter::You
        || opponent.filter != PlayerFilter::Opponent
        || choice.chooser != Some(PlayerFilter::TaggedPlayer(opponent.tag.clone()))
        || choice.modes.len() != 2
    {
        return None;
    }
    // Each mode sends the chosen pile to the hand and the other pile to the
    // graveyard, in both orders.
    let mode_destinations = choice
        .modes
        .iter()
        .map(|mode| {
            let [effect] = mode.effects.as_slice() else {
                return None;
            };
            let move_to_zone = structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
            Some(move_to_zone.tagged_destinations.clone())
        })
        .collect::<Option<Vec<_>>>()?;
    let expected = [
        vec![(first.tag.clone(), Zone::Hand), (second.tag.clone(), Zone::Graveyard)],
        vec![(second.tag.clone(), Zone::Hand), (first.tag.clone(), Zone::Graveyard)],
    ];
    if mode_destinations.as_slice() != expected.as_slice() {
        return None;
    }
    let view = describe_effect(view_effect);
    let view = view.trim().trim_end_matches('.');
    let mut text = format!(
        "{view} and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard"
    );
    if !rest.is_empty() {
        let tail = describe_effect_list(rest);
        let tail = tail.trim().trim_end_matches('.');
        if !tail.is_empty() {
            text.push_str(". ");
            text.push_str(&capitalize_first(tail));
        }
    }
    Some(text)
}

/// "When its power becomes 20 this way" (Inferno of the Star Mounts): a
/// reflexive trigger-time gate on the source's resulting power, with no
/// mirrored resolution check in the body.
pub(crate) fn reflexive_source_power_gate_opening(
    reflexive: &crate::effects::ReflexiveTriggerEffect,
) -> Option<String> {
    if reflexive.predicate != EffectPredicate::Happened
        || reflexive
            .effects
            .iter()
            .any(|effect| effect.downcast_ref::<crate::effects::ConditionalEffect>().is_some())
    {
        return None;
    }
    let Some(crate::effect::Condition::ValueComparison {
        left: crate::effect::Value::SourcePower,
        operator: ironsmith_core::ValueComparisonOperator::Equal,
        right: crate::effect::Value::Fixed(power),
    }) = &reflexive.intervening_if
    else {
        return None;
    };
    Some(format!("When its power becomes {power} this way"))
}

/// The coin flip a result gate reads. "If this permanent is on the
/// battlefield, flip a coin. If you win the flip, ..." (Frenetic Sliver):
/// the setup is a leading-if conditional whose only branch is the flip. It
/// captures no condition result, so its outcome is the flip's outcome.
pub(crate) fn result_setup_coin_flip(effect: &Effect) -> Option<&crate::effects::FlipCoinEffect> {
    if let Some(flip) = effect.downcast_ref::<crate::effects::FlipCoinEffect>() {
        return Some(flip);
    }
    let conditional = effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if conditional.capture_condition_result || !conditional.if_false.is_empty() {
        return None;
    }
    let [only] = conditional.if_true.as_slice() else {
        return None;
    };
    only.downcast_ref::<crate::effects::FlipCoinEffect>()
}

/// "If you win the flip, exile this permanent and return it to the
/// battlefield under its owner's control at the beginning of the next end
/// step." (Frenetic Sliver): one result-branch sentence whose exile of the
/// source and one-shot owner return at the next end step share the branch,
/// rather than sitting in separate source sentences.
fn describe_exile_and_return_at_next_end_step_branch(effects: &[Effect]) -> Option<String> {
    let [exile_effect, schedule_effect] = effects else {
        return None;
    };
    let exile = structural_unwrap_render_wrappers(exile_effect)
        .downcast_ref::<crate::effects::ExileEffect>()?;
    if !matches!(exile.spec.base(), ChooseSpec::Source) || exile.face_down {
        return None;
    }
    let schedule = structural_unwrap_render_wrappers(schedule_effect)
        .downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    if !schedule.one_shot
        || schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
        || schedule.intervening_if.is_some()
        || !schedule
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>()
            .is_some_and(|trigger| trigger.player == PlayerFilter::Any)
    {
        return None;
    }
    let [segment] = schedule.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [return_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let returned = structural_unwrap_render_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if returned.zone != Zone::Battlefield
        || returned.verb_surface != ironsmith_core::MoveToZoneVerbSurface::Return
        || returned.battlefield_controller != crate::effects::BattlefieldController::Owner
        || returned.enters_tapped
        || returned.enters_attacking
        || returned.enters_face_down
        || returned.enters_transformed
        || !returned.enters_with_counters.is_empty()
        || !matches!(
            returned.target.base(),
            ChooseSpec::Tagged(tag) if tag.as_str() == "__source_exiled__"
        )
    {
        return None;
    }
    let exile_text = describe_effect(exile_effect);
    let exile_text = exile_text.trim().trim_end_matches('.');
    if exile_text.is_empty() || exile_text.contains(". ") {
        return None;
    }
    Some(format!(
        "{exile_text} and return it to the battlefield under its owner's control at the beginning of the next end step"
    ))
}


/// "you may put a creature card from your hand onto the battlefield. If that
/// card is an enchantment card, it enters tapped and attacking." (Summoner's
/// Grimoire): the optional put chooses the hand card, then the chosen card's
/// characteristics select whether that same move enters tapped (and
/// attacking).
fn describe_may_put_chosen_hand_card_conditional_entry(effect: &Effect) -> Option<String> {
    let may = unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::MayEffect>()?;
    if !matches!(may.decider, None | Some(PlayerFilter::You))
        || may.pay_as_cost
        || may.payment_receipt.is_some()
    {
        return None;
    }
    let mut steps: Vec<&Effect> = Vec::new();
    for step in &may.effects {
        let step = unwrap_basic_tag_wrappers(step);
        if let Some(sequence) = step.downcast_ref::<crate::effects::SequenceEffect>() {
            steps.extend(sequence.effects.iter().map(unwrap_basic_tag_wrappers));
        } else {
            steps.push(step);
        }
    }
    let [choose, conditional] = steps.as_slice() else {
        return None;
    };
    let choose = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let conditional = conditional.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let crate::effect::Condition::TaggedObjectMatches(tag, quality) = &conditional.condition else {
        return None;
    };
    let in_hand = choose.zone == Some(Zone::Hand) || choose.filter.zone == Some(Zone::Hand);
    if *tag != choose.tag
        || !in_hand
        || !choose.additional_zones.is_empty()
        || choose.chooser != PlayerFilter::You
        || choose.filter.owner != Some(PlayerFilter::You)
        || choose.count.min != 1
        || choose.count.max != Some(1)
    {
        return None;
    }
    let [entered] = conditional.if_true.as_slice() else {
        return None;
    };
    let [plain] = conditional.if_false.as_slice() else {
        return None;
    };
    let entered =
        unwrap_basic_tag_wrappers(entered).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let plain =
        unwrap_basic_tag_wrappers(plain).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let moves_chosen = |moved: &crate::effects::MoveToZoneEffect| {
        moved.zone == Zone::Battlefield
            && matches!(moved.target.base(), ChooseSpec::Tagged(moved_tag) if *moved_tag == choose.tag)
    };
    if !moves_chosen(entered)
        || !moves_chosen(plain)
        || !entered.enters_tapped
        || plain.enters_tapped
        || plain.enters_attacking
    {
        return None;
    }
    let mut normalized = entered.clone();
    normalized.enters_tapped = false;
    normalized.enters_attacking = false;
    if format!("{normalized:?}") != format!("{plain:?}") {
        return None;
    }
    let mut noun = choose.filter.clone();
    noun.zone = None;
    noun.owner = None;
    let noun = noun.description();
    let noun = strip_leading_article(noun.trim());
    let mut quality = quality.clone();
    let antecedent = quality
        .demonstrative_antecedent_surface()
        .map_or("that card", |antecedent| antecedent.phrase());
    quality.set_demonstrative_antecedent_surface(None);
    quality.zone = None;
    let quality = quality.description();
    let quality = strip_leading_article(quality.trim());
    if noun.is_empty() || quality.is_empty() {
        return None;
    }
    let entry = if entered.enters_attacking { "tapped and attacking" } else { "tapped" };
    Some(format!(
        "You may put {} from your hand onto the battlefield. If {antecedent} is {}, it enters {entry}",
        with_indefinite_article(noun),
        with_indefinite_article(quality)
    ))
}
