use super::*;

pub fn compile_choose_objects_with_subject(
    subject: LoweredSubject,
    filter: ObjectFilter,
    count: ChoiceCount,
    count_value: Option<Value>,
    tag: TagKey,
    zone: Zone,
) -> (Vec<Effect>, Vec<ChooseSpec>) {
    let chooser = subject.as_chooser();
    let mut choose_effect = crate::effects::ChooseObjectsEffect::new(filter, count, chooser, tag)
        .with_count_value_opt(count_value)
        .in_zone(zone);
    if zone == Zone::Graveyard && choose_effect.filter.match_captured_public_destination {
        // The producer's completed public destinations determine eligibility.
        choose_effect.zone = None;
        choose_effect.filter.zone = None;
    }
    // A random choice from a target player's graveyard still targets that
    // player at announcement. The chosen card itself is not a target.
    let owner_target = zone == Zone::Graveyard && count.random
        && matches!(choose_effect.filter.owner, Some(PlayerFilter::Target(_)));
    let (mut prelude, owner_choices) = if owner_target {
        target_context_prelude_for_filter(&choose_effect.filter)
    } else {
        (Vec::new(), Vec::new())
    };
    let effects = subject.prepend_target_prelude_if_needed(Effect::new(choose_effect));
    let choices = subject.into_choices();
    if choices.is_empty() && !owner_choices.is_empty() {
        prelude.extend(effects);
        return (prelude, owner_choices);
    }
    (effects, choices)
}

pub fn compile_choose_objects_across_zones_with_subject(
    subject: LoweredSubject,
    filter: ObjectFilter,
    count: ChoiceCount,
    count_value: Option<Value>,
    tag: TagKey,
    zones: Vec<Zone>,
    search_mode: Option<crate::effect::SearchSelectionMode>,
    default_search: bool,
    optional_search_zones: bool,
) -> (Vec<Effect>, Vec<ChooseSpec>) {
    let chooser = subject.as_chooser();
    let mut choose_effect = crate::effects::ChooseObjectsEffect::new(filter, count, chooser, tag)
        .with_count_value_opt(count_value)
        .in_zones(zones);
    if choose_effect.filter.match_captured_public_destination
        && choose_effect.zone == Some(Zone::Graveyard) && choose_effect.additional_zones.is_empty()
    {
        choose_effect.zone = None;
        choose_effect.filter.zone = None;
    }
    choose_effect.optional_search_zones = optional_search_zones;
    if let Some(search_mode) = search_mode {
        choose_effect = match search_mode {
            crate::effect::SearchSelectionMode::Exact => choose_effect.as_search(),
            crate::effect::SearchSelectionMode::Optional => choose_effect.as_optional_search(),
            crate::effect::SearchSelectionMode::AllMatching => {
                choose_effect.as_all_matching_search()
            }
        };
    } else if default_search {
        choose_effect = choose_effect.as_search();
    }
    let effects = subject.prepend_target_prelude_if_needed(Effect::new(choose_effect));
    (effects, subject.into_choices())
}

pub fn compile_choose_player_with_subject(
    subject: LoweredSubject,
    filter: PlayerFilter,
    tag: TagKey,
    random: bool,
    excluded_tags: Vec<TagKey>,
    accumulate_into: Option<TagKey>,
) -> (Vec<Effect>, Vec<ChooseSpec>) {
    let chooser = subject.as_chooser();
    let mut choose_effect =
        crate::effects::ChoosePlayerEffect::new(chooser, filter, tag).excluding_tags(excluded_tags);
    if let Some(accumulated) = accumulate_into {
        choose_effect = choose_effect.accumulating_into(accumulated);
    }
    if random {
        choose_effect = choose_effect.at_random();
    }
    // CR 702.174a: the gift recipient is chosen while the spell is cast
    // (as an optional cost) and every later "the chosen player" reference
    // reads it at resolution, so the choice must be remembered on the spell
    // rather than living only in the cost payment's transient tags.
    if choose_effect.tag.as_str() == crate::tag::CompilerReferenceTag::GiftedPlayer.as_str() {
        choose_effect = choose_effect.remember_as_chosen_player();
    }
    let effects = subject.prepend_target_prelude_if_needed(Effect::new(choose_effect));
    (effects, subject.into_choices())
}
