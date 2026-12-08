use super::*;
use crate::ability::{PresentationKeyword, PresentationLabel};
use crate::effect::SearchSelectionMode;
use crate::filter::StackObjectKind;
use ironsmith_core::{LibraryBottomOrder, PtValue, ValueSurfaceHint, ordinal_word};

/// Present the common move instruction without changing either executor's
/// result-object or last-known-information contract.
pub(in crate::compiled_text) fn move_to_zone_surface_view(
    effect: &Effect,
) -> Option<std::borrow::Cow<'_, crate::effects::MoveToZoneEffect>> {
    if let Some(movement) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) {
        return Some(std::borrow::Cow::Borrowed(movement));
    }
    let exile = effect.downcast_ref::<crate::effects::ExileEffect>()?;
    if exile.face_down {
        return None;
    }
    Some(std::borrow::Cow::Owned(
        crate::effects::MoveToZoneEffect::new(exile.spec.clone(), Zone::Exile, true),
    ))
}

thread_local! {
    /// Set while a library search renders as a non-final item of a comma
    /// instruction list ("search ..., put it into your hand, shuffle, then
    /// discard a card"): the list's single `then` belongs to its last item,
    /// so the search's own shuffle step is a bare list item.
    static SEARCH_SHUFFLE_CONTINUES_LIST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Render `render` with a library search's shuffle step continuing an
/// enclosing instruction list (see [`SEARCH_SHUFFLE_CONTINUES_LIST`]).
pub(in crate::compiled_text) fn with_search_shuffle_continuing_list<T>(
    render: impl FnOnce() -> T,
) -> T {
    let previous = SEARCH_SHUFFLE_CONTINUES_LIST.with(|cell| cell.replace(true));
    let rendered = render();
    SEARCH_SHUFFLE_CONTINUES_LIST.with(|cell| cell.set(previous));
    rendered
}

thread_local! {
    /// The tags of objects the ability body copies with a copy-spell
    /// instruction ("... choose one of them at random and copy it. You may
    /// cast the copy", Mysterious Stranger): a cast-the-copy permission for
    /// one of them names that copy instead of instructing a second copy.
    static COPIES_MADE_OF_TAGS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Collect the tags `CopySpellEffect`s anywhere inside `effect` copy.
pub(in crate::compiled_text) fn collect_copied_spell_tags(effect: &Effect, out: &mut Vec<String>) {
    if let Some(copy) = effect.downcast_ref::<crate::effects::CopySpellEffect>()
        && let ChooseSpec::Tagged(tag) = copy.target.base()
    {
        out.push(tag.as_str().to_string());
    }
    effect.visit_child_effects(&mut |child| collect_copied_spell_tags(child, out));
}

/// Render `render` knowing the body copies the objects tagged `tags` (see
/// [`COPIES_MADE_OF_TAGS`]).
pub(in crate::compiled_text) fn with_copies_made_of_tags<T>(
    tags: Vec<String>,
    render: impl FnOnce() -> T,
) -> T {
    let previous = COPIES_MADE_OF_TAGS.with(|cell| cell.replace(tags));
    let rendered = render();
    COPIES_MADE_OF_TAGS.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

/// Whether the body already copies the object tagged `tag`.
pub(in crate::compiled_text) fn copy_already_made_of_tag(tag: &str) -> bool {
    COPIES_MADE_OF_TAGS.with(|cell| cell.borrow().iter().any(|copied| copied == tag))
}

thread_local! {
    /// The verb a player's choice reads as when the very next instruction
    /// has the chooser act on exactly the chosen objects ("that player taps
    /// an untapped artifact ... for each fade counter", Tangle Wire): the
    /// choose-then-act program is one instruction. Consumed by the choice
    /// renderer that adopts it.
    static CHOICE_ACTION_VERB: std::cell::Cell<Option<(&'static str, &'static str)>> =
        const { std::cell::Cell::new(None) };
}

/// Render `render` with the next player choice reading as the action verb
/// `(plural, singular)` (see [`CHOICE_ACTION_VERB`]). Returns whether a
/// choice renderer adopted the verb.
pub(in crate::compiled_text) fn with_choice_action_verb<T>(
    verb: (&'static str, &'static str),
    render: impl FnOnce() -> T,
) -> (T, bool) {
    let previous = CHOICE_ACTION_VERB.with(|cell| cell.replace(Some(verb)));
    let rendered = render();
    let adopted = CHOICE_ACTION_VERB.with(|cell| cell.replace(previous)).is_none();
    (rendered, adopted)
}

/// Consume the verb set by [`with_choice_action_verb`].
pub(in crate::compiled_text) fn take_choice_action_verb() -> Option<(&'static str, &'static str)> {
    CHOICE_ACTION_VERB.with(std::cell::Cell::take)
}

thread_local! {
    /// The subject an optional instruction's decider reads as, when the
    /// instruction before it chose that player ("another player of your
    /// choice may ..."). Consumed by the first decider that renders.
    static MAY_DECIDER_SUBJECT: std::cell::RefCell<Option<&'static str>> =
        const { std::cell::RefCell::new(None) };
}

/// Render `render` with the next optional instruction's decider reading as
/// `subject` (see [`MAY_DECIDER_SUBJECT`]).
pub(in crate::compiled_text) fn with_may_decider_subject<T>(
    subject: &'static str,
    render: impl FnOnce() -> T,
) -> T {
    let previous = MAY_DECIDER_SUBJECT.with(|cell| cell.replace(Some(subject)));
    let rendered = render();
    MAY_DECIDER_SUBJECT.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

/// Consume the decider subject set by [`with_may_decider_subject`].
pub(in crate::compiled_text) fn take_may_decider_subject() -> Option<&'static str> {
    MAY_DECIDER_SUBJECT.with(|cell| cell.borrow_mut().take())
}

thread_local! {
    /// Set while an instruction renders right after a clause that named the
    /// same library ("Shuffle your library, then exile the top four
    /// cards"): the library needs no second mention.
    static LIBRARY_NAMED_BY_PRIOR_CLAUSE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Render `render` with the acted-on library already named by the previous
/// clause (see [`LIBRARY_NAMED_BY_PRIOR_CLAUSE`]).
pub(in crate::compiled_text) fn with_library_named_by_prior_clause<T>(
    render: impl FnOnce() -> T,
) -> T {
    let previous = LIBRARY_NAMED_BY_PRIOR_CLAUSE.with(|cell| cell.replace(true));
    let rendered = render();
    LIBRARY_NAMED_BY_PRIOR_CLAUSE.with(|cell| cell.set(previous));
    rendered
}

/// See [`LIBRARY_NAMED_BY_PRIOR_CLAUSE`].
pub(in crate::compiled_text) fn library_named_by_prior_clause() -> bool {
    LIBRARY_NAMED_BY_PRIOR_CLAUSE.with(std::cell::Cell::get)
}

thread_local! {
    /// Set while an ability body renders whose instructions search your
    /// library (see [`effects_search_your_library`]): its separate closing
    /// shuffle reads "Then shuffle." without naming the zone again.
    static YOUR_LIBRARY_SEARCHED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Render an ability body knowing whether it searches your library.
pub(in crate::compiled_text) fn with_your_library_searched<T>(
    searched: bool,
    render: impl FnOnce() -> T,
) -> T {
    let previous = YOUR_LIBRARY_SEARCHED.with(|cell| cell.replace(searched));
    let rendered = render();
    YOUR_LIBRARY_SEARCHED.with(|cell| cell.set(previous));
    rendered
}

/// See [`YOUR_LIBRARY_SEARCHED`].
pub(in crate::compiled_text) fn your_library_searched() -> bool {
    YOUR_LIBRARY_SEARCHED.with(std::cell::Cell::get)
}

/// The connective before a library search's shuffle step.
pub(in crate::compiled_text) fn search_shuffle_connective() -> &'static str {
    if SEARCH_SHUFFLE_CONTINUES_LIST.with(std::cell::Cell::get) {
        ""
    } else {
        "then "
    }
}

#[path = "render_effects/abilities_and_costs.rs"]
mod abilities_and_costs;
#[path = "render_effects/chain_copy.rs"]
mod chain_copy;
#[path = "render_effects/clause_and_ability_surfaces.rs"]
mod clause_and_ability_surfaces;
#[path = "render_effects/continuous_and_choices.rs"]
mod continuous_and_choices;
#[path = "render_effects/costs_and_triggers.rs"]
mod costs_and_triggers;
#[path = "render_effects/effect_lists.rs"]
mod effect_lists;
#[path = "render_effects/emblem_surfaces.rs"]
mod emblem_surfaces;
#[path = "render_effects/looked_partition.rs"]
mod looked_partition;
#[path = "render_effects/looked_top_bottom.rs"]
mod looked_top_bottom;
#[path = "render_effects/observation_conditionals.rs"]
mod observation_conditionals;
#[path = "render_effects/player_and_zone_effects.rs"]
mod player_and_zone_effects;
#[path = "render_effects/quantified_player_actions.rs"]
mod quantified_player_actions;
#[path = "render_effects/returned_object_type_setting.rs"]
mod returned_object_type_setting;
#[path = "render_effects/roll_result_surfaces.rs"]
mod roll_result_surfaces;
#[path = "render_effects/search_reveal_and_sacrifice.rs"]
mod search_reveal_and_sacrifice;
#[path = "render_effects/sequences_and_votes.rs"]
mod sequences_and_votes;
#[path = "render_effects/single_effects_early.rs"]
mod single_effects_early;
#[path = "render_effects/single_effects_late.rs"]
mod single_effects_late;
#[path = "render_effects/structural_bundles.rs"]
mod structural_bundles;

pub(super) use abilities_and_costs::*;
pub(super) use chain_copy::*;
pub(crate) use clause_and_ability_surfaces::triggered_search_devotion_color;
pub(super) use clause_and_ability_surfaces::*;
pub(super) use continuous_and_choices::*;
pub(crate) use costs_and_triggers::*;
pub(super) use effect_lists::*;

/// Match a created token and its exact rounded-size damage across segments.
pub(in crate::compiled_text) fn describe_rounded_token_damage_program(
    effects: &[Effect],
) -> Option<String> {
    effect_lists::describe_rounded_token_damage(effects)
}
/// Cross-segment shapes whose later instruction refers to what an earlier
/// segment established (targets chosen, an extra turn created).
pub(in crate::compiled_text) fn describe_cross_segment_reference_program(
    effects: &[Effect],
) -> Option<String> {
    let refs = effects.iter().collect::<Vec<_>>();
    continuous_and_choices::describe_target_opponent_create_tokens_with_count(&refs)
        .or_else(|| effect_lists::describe_extra_turn_bound_end_step(effects))
}
pub(in crate::compiled_text) fn describe_least_count_equalization_program(
    effects: &[Effect],
) -> Option<String> {
    effect_lists::describe_least_count_equalization(effects)
}
pub(super) use effect_lists::{
    describe_face_down_pile_then_manifest, describe_face_down_pile_then_restack,
    rendered_action_target, target_specs_select_same_objects,
};
pub(super) use emblem_surfaces::*;
pub(super) use looked_partition::*;
pub(super) use looked_top_bottom::*;
pub(super) use observation_conditionals::*;
pub(crate) use player_and_zone_effects::*;
pub(super) use quantified_player_actions::*;
pub(super) use returned_object_type_setting::*;
pub(super) use roll_result_surfaces::*;
pub(super) use search_reveal_and_sacrifice::*;
pub(super) use sequences_and_votes::*;
pub(crate) use single_effects_early::*;
pub(super) use single_effects_late::*;
pub(super) use structural_bundles::*;

pub use sequences_and_votes::compile_effect_list;

fn describe_counted_consult_stop(count: &Value, selection: &str) -> String {
    let plural_selection = pluralize_noun_phrase(strip_leading_article(selection));
    let is_prior_object_count = matches!(
        count.unhinted(),
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query)
            if matches!(
                query.metric,
                crate::effect::EffectMetric::Count
                    | crate::effect::EffectMetric::ChosenCount
                    | crate::effect::EffectMetric::AffectedCount
            )
    );
    if is_prior_object_count {
        format!(
            "a number of {plural_selection} equal to {}",
            describe_value(count)
        )
    } else {
        format!("{} {plural_selection}", describe_value(count))
    }
}

#[cfg(test)]
#[path = "render_effects/tests/mod.rs"]
mod tests;
