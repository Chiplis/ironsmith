//! Miscellaneous static abilities.
//!
//! This module contains static abilities that don't fit neatly into other categories.

use crate::effects::CostCapability as _;
use super::{
    ChooseBasicLandTypeAsEntersSpec, ChooseCardNameAsEntersSpec, ChooseColorAsBecomesAttachedSpec,
    ChooseColorAsEntersSpec, ChooseCreatureTypeAsEntersSpec, ChooseLandTypeAsEntersSpec,
    ChooseNamedOptionAsEntersSpec, ChoosePlayerAsEntersSpec,
    ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec, ConditionalSpellKeywordKind,
    ConditionalSpellKeywordSpec, CountAsCardNamedForSpellEffectSpec, DieRollResultAdjustmentSpec,
    EnterAsCopyAsEntersSpec, GraveyardCountMetric, NoteLifeTotalAsEntersSpec,
    PowerToughnessChoiceOption, RevealFromHandAsEntersSpec, StaticAbility, StaticAbilityId,
    StaticAbilityKind, ThisSpellCastRestrictionKind, TriggerDuplicationSourceMatcher,
    TriggerDuplicationSpec, TriggerSuppressionSpec,
    text_utils::{capitalize_first, join_with_and, number_word_u32},
};
use crate::ability::{Ability, AbilityKind, LevelAbility};
use crate::color::Color;
use crate::effect::{Condition, Effect, EventValueSpec, Value};
use crate::events::cards::DiscardEvent;
use crate::events::cards::matchers::{
    WouldDiscardMatcher, WouldDrawCardMatcher, WouldDrawCardWhileLibraryEmptyMatcher,
};
use crate::events::cause::CauseType;
use crate::events::context::EventContext;
use crate::events::damage::DamageEvent;
use crate::events::damage::matchers::{
    DamageFromSelfCombatMatcher, DamageFromSelfMatcher, DamageFromSourceToObjectMatcher,
    DamageFromSourceToPlayerMatcher, DamageToObjectMatcher, DamageToOtherCreatureYouControlMatcher,
    DamageToPlayerOrObjectMatcher, DamageToSelfCombatMatcher, DamageToSelfConstraintMatcher,
    DamageToSelfFromSourceFilterMatcher, PreventableCombatDamageToObjectMatcher,
    PreventableNoncombatDamageToObjectMatcher,
};
use crate::events::permanents::matchers::AttachedPermanentWouldBeDestroyedMatcher;
use crate::events::traits::{
    EventKind, GameEventType, ReplacementMatcher, ReplacementPriority, downcast_event,
};
use crate::events::zones::matchers::{
    ThisWouldEnterBattlefieldMatcher, WouldDieDamagedByFilteredSourceThisTurnMatcher,
    WouldDieDamagedBySourceThisTurnMatcher, WouldEnterBattlefieldMatcher,
};
use crate::events::zones::{EnterBattlefieldEvent, ZoneChangeEvent};
use crate::filter::{ObjectFilterExt as _, PlayerFilterExt as _};
use crate::game_state::GameState;
use crate::grant::GrantSpec;
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::replacement::{
    EventModification, RedirectTarget, RedirectWhich, ReplacementAction, ReplacementEffect,
    ZoneReplacementSpec,
};
use crate::runtime_display::describe_value;
use crate::target::{
    ChooseSpec, ObjectFilter, PlayerFilter, TaggedObjectConstraint, TaggedOpbjectRelation,
};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;
use ironsmith_core::{DamagedBySource, TagKey, ValueSurfaceHint};

pub(crate) mod replacements_and_rules;
pub(crate) mod event_replacement_with_effects;
pub use event_replacement_with_effects::{EventReplacementWithEffects, ReplacedEventMatcher};
pub(crate) mod event_amount_replacement;
pub use event_amount_replacement::{AmountEventMatcher, EventAmountReplacement};
pub use replacements_and_rules::*;
pub(crate) use replacements_and_rules::DamageAmountReplacementMatcher;

/// Counters on this object survive zone changes except when the destination
/// is explicitly excluded by the ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountersRemainAcrossZoneChanges {
    pub excluded_destinations: Vec<Zone>,
    pub display: String,
}

impl CountersRemainAcrossZoneChanges {
    pub fn new(excluded_destinations: Vec<Zone>, display: impl Into<String>) -> Self {
        Self {
            excluded_destinations,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for CountersRemainAcrossZoneChanges {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CountersRemainAcrossZoneChanges
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CountersRemainAcrossZoneChanges", &self.display, self)
    }
}

#[cfg(test)]
mod tests;

fn card_type_word(card_type: crate::types::CardType) -> &'static str {
    card_type.name()
}

fn pluralize(word: &str) -> String {
    if word.ends_with('s') {
        word.to_string()
    } else {
        format!("{word}s")
    }
}

fn pluralize_filter_description(description: &str) -> String {
    let base = description
        .trim()
        .strip_prefix("a ")
        .or_else(|| description.trim().strip_prefix("an "))
        .unwrap_or_else(|| description.trim());
    for suffix in [
        " you control",
        " you own",
        " your team controls",
        " an opponent controls",
        " an opponent owns",
        " that player controls",
        " that player owns",
        " enchanted player controls",
        " enchanted player owns",
    ] {
        if let Some(head) = base.strip_suffix(suffix) {
            return format!("{}{}", pluralize(head.trim_end()), suffix);
        }
    }
    pluralize(base)
}

fn indefinite_article(text: &str) -> &'static str {
    let first = text
        .chars()
        .find(|ch| ch.is_ascii_alphabetic())
        .map(|ch| ch.to_ascii_lowercase());
    match first {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

fn enters_with_counters_where_x_value(count: &Value) -> Option<String> {
    let unhinted = count.unhinted();
    if matches!(unhinted, Value::Fixed(_) | Value::X) {
        return None;
    }

    let prefers_where_x = count.has_surface_hint(ValueSurfaceHint::WhereXIs)
        || matches!(
            unhinted,
            Value::TotalPower(_)
                | Value::TotalToughness(_)
                | Value::TotalManaValue(_)
                | Value::GreatestPower(_)
                | Value::GreatestToughness(_)
                | Value::GreatestManaValue(_)
                | Value::LeastPower(_)
                | Value::LeastToughness(_)
                | Value::LeastManaValue(_)
        );
    prefers_where_x.then(|| describe_value(count))
}

fn describe_enters_with_counters_equal_to_value(count: &Value) -> String {
    let value = describe_value(count);
    if let Some(rest) = value.strip_prefix("1 plus ") {
        format!("one plus {rest}")
    } else {
        value
    }
}

fn describe_matching_object_count_for_each_basis(value: &Value) -> Option<(i32, String)> {
    // "for each creature type among non-Borg creatures you already control"
    // (Jean-Luc, Mon Capitaine): the authored "already" stays on the counted
    // set's controller clause.
    if value.has_surface_hint(ValueSurfaceHint::AlreadyControlled) {
        let bare = value.unhinted();
        if let Value::CreatureTypesAmong(filter)
        | Value::CardTypesAmong(filter)
        | Value::Count(filter) = bare
            && filter.controller == Some(PlayerFilter::You)
        {
            // Render the controlled set as usual, then mark its controller
            // clause. Clearing the controller instead would describe an
            // uncontrolled battlefield set ("creatures on the battlefield").
            let (multiplier, basis) = describe_matching_object_count_for_each_basis(bare)?;
            if let Some(set) = basis.strip_suffix(" you control") {
                return Some((multiplier, format!("{set} you already control")));
            }
            return Some((multiplier, basis));
        }
    }
    match value.unhinted() {
        Value::CreatureTypesAmong(_)
        | Value::CardTypesAmong(_)
        | Value::BasicLandTypesAmong(_)
        | Value::PlaneswalkerTypesAmong(_) => {
            // These count distinct types, not objects. Preserve that unit
            // when rendering a structurally annotated "for each" value.
            let description = describe_value(value.unhinted());
            let basis = description.strip_prefix("the number of ")?;
            let (types, objects) = basis.split_once(" among ")?;
            Some((1, format!("{} among {objects}", types.strip_suffix('s')?)))
        }
        Value::Count(filter) => {
            let description = if is_revealed_this_way_count_filter(filter) {
                // `for each` takes a singular basis. The shared count
                // description is intentionally plural for "the number of
                // cards revealed this way", so specialize it here.
                "card revealed this way".to_string()
            } else {
                describe_enters_with_counters_count_filter(filter)
            };
            let description = match description.strip_prefix("another ") {
                Some(rest) => format!("other {rest}"),
                None => description
                    .strip_prefix("an ")
                    .or_else(|| description.strip_prefix("a "))
                    .unwrap_or(&description)
                    .to_string(),
            };
            Some((1, description))
        }
        Value::CountScaled(filter, multiplier) => {
            let (_, description) =
                describe_matching_object_count_for_each_basis(&Value::Count(filter.clone()))?;
            Some((*multiplier, description))
        }
        Value::Scaled(inner, multiplier) => {
            let (inner_multiplier, description) =
                describe_matching_object_count_for_each_basis(inner)?;
            Some((inner_multiplier.checked_mul(*multiplier)?, description))
        }
        Value::Add(left, right) => {
            let (left_multiplier, left_description) =
                describe_matching_object_count_for_each_basis(left)?;
            let (right_multiplier, right_description) =
                describe_matching_object_count_for_each_basis(right)?;
            (left_description == right_description).then(|| {
                (
                    left_multiplier.saturating_add(right_multiplier),
                    left_description,
                )
            })
        }
        _ => None,
    }
}

fn describe_enters_with_counters_for_each_value(count: &Value, counter: &str) -> Option<String> {
    fn repeated_add_term(value: &Value) -> Option<(&Value, i32)> {
        fn collect_terms<'a>(value: &'a Value, terms: &mut Vec<&'a Value>) {
            match value.unhinted() {
                Value::Add(left, right) => {
                    collect_terms(left, terms);
                    collect_terms(right, terms);
                }
                _ => terms.push(value),
            }
        }

        if !matches!(value.unhinted(), Value::Add(_, _)) {
            return None;
        }
        let mut terms = Vec::new();
        collect_terms(value, &mut terms);
        let first = *terms.first()?;
        if !terms.iter().all(|term| *term == first) {
            return None;
        }
        Some((first, i32::try_from(terms.len()).ok()?))
    }

    fn basis(value: &Value) -> Option<(i32, String)> {
        if let Some((term, multiplier)) = repeated_add_term(value) {
            let (inner_multiplier, description) = basis(term)?;
            return Some((inner_multiplier.checked_mul(multiplier)?, description));
        }
        if let Some(mana_basis) = describe_mana_source_spent_for_each_basis(value, "it") {
            return Some(mana_basis);
        }
        if let Some(history_basis) = describe_turn_history_for_each_basis(value) {
            return Some(history_basis);
        }
        if let Some(count_basis) = describe_matching_object_count_for_each_basis(value) {
            return Some(count_basis);
        }
        if value.has_surface_hint(ValueSurfaceHint::PermanentsSacrificedThisWay) {
            let kind = value.surface_hints().iter().find_map(|hint| match hint {
                ValueSurfaceHint::SacrificedObject(kind) => Some(*kind),
                _ => None,
            });
            let noun = kind
                .unwrap_or(ironsmith_core::SacrificedObjectKind::Permanent)
                .noun();
            return Some((1, format!("{noun} sacrificed this way")));
        }

        match value.unhinted() {
            Value::KickCount => Some((1, "time it was kicked".to_string())),
            Value::CommanderCastCount(PlayerFilter::You) => Some((
                1,
                "time you've cast your commander from the command zone this game".to_string(),
            )),
            Value::CommandersCastFromCommandZoneBy(PlayerFilter::You) => Some((
                1,
                "time you've cast a commander from the command zone this game".to_string(),
            )),
            Value::CommanderCastCountOf(_) => Some((
                1,
                "time it's been cast from the command zone this game".to_string(),
            )),
            Value::CreaturesDiedThisTurn => Some((1, "creature that died this turn".to_string())),
            // "for each {G}{G} spent to cast it" (Clay Champion): pairs of one
            // mana symbol, lowered as the symbol count divided rounded down.
            Value::DividedRoundedDown(inner, divisor) if *divisor > 0 => {
                let Value::ManaSymbolSpentToCastThisSpell { symbol, reference } = inner.unhinted()
                else {
                    return None;
                };
                let symbol_text = match symbol {
                    crate::mana::ManaSymbol::White => "{W}",
                    crate::mana::ManaSymbol::Blue => "{U}",
                    crate::mana::ManaSymbol::Black => "{B}",
                    crate::mana::ManaSymbol::Red => "{R}",
                    crate::mana::ManaSymbol::Green => "{G}",
                    crate::mana::ManaSymbol::Colorless => "{C}",
                    _ => return None,
                };
                Some((
                    1,
                    format!(
                        "{} spent to cast {}",
                        symbol_text.repeat(*divisor as usize),
                        reference.text()
                    ),
                ))
            }
            Value::ManaSpentToCastThisSpell => Some((1, "mana spent to cast it".to_string())),
            Value::CreaturesDiedThisTurnControlledBy(PlayerFilter::You) => {
                Some((1, "creature you controlled that died this turn".to_string()))
            }
            Value::ColorsOfManaSpentToCastThisSpell => {
                Some((1, "color of mana spent to cast it".to_string()))
            }
            Value::CountersOn(spec, counter_type) => {
                let object = match spec.unhinted() {
                    ChooseSpec::All(filter) => pluralize_filter_description(&filter.description()),
                    _ => return None,
                };
                let counter = counter_type
                    .as_ref()
                    .map(|counter_type| format!("{} counter", counter_type.description()))
                    .unwrap_or_else(|| "counter".to_string());
                Some((1, format!("{counter} on {object}")))
            }
            Value::Scaled(inner, multiplier) => {
                let (inner_multiplier, description) = basis(inner)?;
                Some((inner_multiplier.checked_mul(*multiplier)?, description))
            }
            _ => None,
        }
    }

    let (multiplier, basis) = basis(count)?;
    if multiplier <= 0 {
        return None;
    }
    let counter_phrase = if multiplier == 1 {
        format!("{} {counter} counter", counter_indefinite_article(counter))
    } else {
        let amount = u32::try_from(multiplier)
            .ok()
            .and_then(number_word_u32)
            .unwrap_or_else(|| multiplier.to_string());
        format!("{amount} {counter} counters")
    };
    Some(format!(
        "Enters with {counter_phrase} on it for each {basis}"
    ))
}

fn describe_fixed_plus_for_each_entry_counters(count: &Value, counter: &str) -> Option<String> {
    let Value::Add(left, right) = count.unhinted() else {
        return None;
    };
    let (fixed, per_basis) = match (left.unhinted(), right.unhinted()) {
        (Value::Fixed(fixed), _) if right.has_surface_hint(ValueSurfaceHint::ForEach) => {
            (*fixed, right.as_ref())
        }
        (_, Value::Fixed(fixed)) if left.has_surface_hint(ValueSurfaceHint::ForEach) => {
            (*fixed, left.as_ref())
        }
        _ => return None,
    };
    if fixed <= 0 {
        return None;
    }

    let per_basis = describe_enters_with_counters_for_each_value(per_basis, counter)?;
    let per_basis = per_basis.strip_prefix("Enters with ")?;
    let (per_counter, basis) = per_basis.split_once(" on it for each ")?;
    let additional = if let Some(counter) = per_counter
        .strip_prefix("a ")
        .or_else(|| per_counter.strip_prefix("an "))
    {
        format!("an additional {counter}")
    } else {
        let (amount, counter) = per_counter.split_once(' ')?;
        format!("{amount} additional {counter}")
    };
    let fixed = if fixed == 1 {
        format!("{} {counter} counter", counter_indefinite_article(counter))
    } else {
        let amount = u32::try_from(fixed)
            .ok()
            .and_then(number_word_u32)
            .unwrap_or_else(|| fixed.to_string());
        format!("{amount} {counter} counters")
    };
    Some(format!(
        "Enters with {fixed} on it plus {additional} on it for each {basis}"
    ))
}

fn describe_mana_source_spent_for_each_basis(
    value: &Value,
    object_pronoun: &str,
) -> Option<(i32, String)> {
    match value.unhinted() {
        Value::ManaFromSourceSpentToCastThisSpell {
            source_filter,
            include_source_noun,
            ..
        } => {
            let mut source = source_filter.description();
            if *include_source_noun {
                source.push_str(" source");
            } else if let Some(stripped) = source.strip_prefix("artifact ")
                && source_filter.subtypes.len() == 1
            {
                // A lone artifact subtype already implies the card type
                // ("artifact Treasure" → "Treasure").
                source = stripped.to_string();
            }
            // The filter description carries no article; oracle text wants one
            // ("an artifact source", "a Treasure").
            if !source.starts_with("a ") && !source.starts_with("an ") {
                let article = if source
                    .chars()
                    .next()
                    .is_some_and(|first| "aeiou".contains(first.to_ascii_lowercase()))
                {
                    "an"
                } else {
                    "a"
                };
                source = format!("{article} {source}");
            }
            Some((
                1,
                format!("mana from {source} spent to cast {object_pronoun}"),
            ))
        }
        Value::Scaled(inner, multiplier) => {
            let (inner_multiplier, description) =
                describe_mana_source_spent_for_each_basis(inner, object_pronoun)?;
            Some((inner_multiplier.checked_mul(*multiplier)?, description))
        }
        Value::Add(left, right) => {
            let (left_multiplier, left_description) =
                describe_mana_source_spent_for_each_basis(left, object_pronoun)?;
            let (right_multiplier, right_description) =
                describe_mana_source_spent_for_each_basis(right, object_pronoun)?;
            (left_description == right_description).then(|| {
                (
                    left_multiplier.saturating_add(right_multiplier),
                    left_description,
                )
            })
        }
        _ => None,
    }
}

fn describe_turn_history_for_each_filter(filter: &ObjectFilter, event: &str) -> Option<String> {
    let mut subject_filter = filter.clone();
    let controller = subject_filter.controller.take();
    subject_filter.zone = None;
    let description = subject_filter.description();
    let subject = description
        .strip_prefix("an ")
        .or_else(|| description.strip_prefix("a "))
        .unwrap_or(&description);
    let controller = match controller {
        Some(PlayerFilter::You) => " under your control",
        Some(PlayerFilter::Opponent) => " under an opponent's control",
        Some(PlayerFilter::Any) | None => "",
        _ => return None,
    };
    Some(format!("{subject} {event}{controller} this turn"))
}

fn describe_turn_history_for_each_basis(count: &Value) -> Option<(i32, String)> {
    if let Some(basis) = crate::runtime_display::describe_turn_history_for_each_basis(count) {
        return Some((1, basis));
    }

    fn collect_terms<'a>(value: &'a Value, terms: &mut Vec<&'a Value>) {
        match value.unhinted() {
            Value::Add(left, right) => {
                collect_terms(left, terms);
                collect_terms(right, terms);
            }
            term => terms.push(term),
        }
    }

    if matches!(count.unhinted(), Value::Add(_, _)) {
        let mut terms = Vec::new();
        collect_terms(count, &mut terms);
        let first = *terms.first()?;
        if !terms.iter().all(|term| *term == first) {
            return None;
        }
        let (_, basis) = describe_turn_history_for_each_basis(first)?;
        return Some((i32::try_from(terms.len()).ok()?, basis));
    }

    match count.unhinted() {
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::EnteredBattlefield(filter)) => {
            Some((
                1,
                describe_turn_history_for_each_filter(filter, "that entered the battlefield")?,
            ))
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::Died {
            filter,
            controller_surface,
        }) => {
            let mut subject_filter = filter.clone();
            let controller = subject_filter.controller.take();
            subject_filter.zone = None;
            let description = subject_filter.description();
            let subject = description
                .strip_prefix("an ")
                .or_else(|| description.strip_prefix("a "))
                .unwrap_or(&description);
            Some((
                1,
                crate::runtime_display::describe_death_history_subject(
                    subject,
                    controller.as_ref(),
                    *controller_surface,
                ),
            ))
        }
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersLostLife(player)) => {
            let subject = match player {
                PlayerFilter::Opponent => "opponent who lost life this turn",
                PlayerFilter::Any => "player who lost life this turn",
                _ => return None,
            };
            Some((1, subject.to_string()))
        }
        _ => None,
    }
}

fn describe_filtered_enters_with_counters_subject(filter: &ObjectFilter) -> String {
    let description = filter.description();
    if let Some(rest) = description.strip_prefix("another ") {
        if filter.has_plural_object_noun_surface() {
            return format!("Other {}", pluralize_filter_description(rest));
        }
        // Oracle uses the distributive singular: "Each other creature you
        // control of the chosen type enters with ...".
        return format!("Each other {rest}");
    }
    if filter.nontoken || filter.token {
        return capitalize_first(&pluralize_filter_description(&description));
    }
    // "Faeries you control enter with ..." (Jean-Luc, Mon Capitaine): an
    // authored plural subject keeps its plural ("enter ... on them").
    if filter.has_plural_object_noun_surface()
        && let Some(rest) = description
            .strip_prefix("an ")
            .or_else(|| description.strip_prefix("a "))
    {
        return capitalize_first(&pluralize_filter_description(rest));
    }
    if let Some(rest) = description
        .strip_prefix("an ")
        .or_else(|| description.strip_prefix("a "))
    {
        return format!("Each {rest}");
    }
    if description.starts_with("each ")
        || description.starts_with("this ")
        || description.starts_with("that ")
    {
        return capitalize_first(&description);
    }
    capitalize_first(&pluralize_filter_description(&description))
}

fn describe_filtered_enters_with_counters_for_each_clause(
    count: &Value,
    counter: &str,
    object_pronoun: &str,
) -> Option<String> {
    let (multiplier, basis) = describe_mana_source_spent_for_each_basis(count, object_pronoun)
        .or_else(|| describe_turn_history_for_each_basis(count))
        .or_else(|| describe_matching_object_count_for_each_basis(count))?;
    if multiplier <= 0 {
        return None;
    }
    if multiplier == 1 {
        return Some(format!(
            "with an additional {counter} counter on {object_pronoun} for each {basis}"
        ));
    }
    let amount = u32::try_from(multiplier)
        .ok()
        .and_then(number_word_u32)
        .unwrap_or_else(|| multiplier.to_string());
    Some(format!(
        "with {amount} additional {counter} counters on {object_pronoun} for each {basis}"
    ))
}

fn is_revealed_this_way_count_filter(filter: &ObjectFilter) -> bool {
    let mut bare = filter.clone();
    bare.tagged_constraints.clear();
    bare == ObjectFilter::default()
        && filter.tagged_constraints.len() == 1
        && filter.tagged_constraints.iter().any(|constraint| {
            (constraint.tag.as_str() == "__public_revealed"
                || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed"))
                && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
        })
}

fn describe_enters_with_counters_count_filter(filter: &ObjectFilter) -> String {
    if is_revealed_this_way_count_filter(filter) {
        "cards revealed this way".to_string()
    } else {
        filter.description()
    }
}

fn counter_indefinite_article(counter: &str) -> &'static str {
    match counter.chars().next().map(|ch| ch.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

fn describe_discard_filter_card_phrase(filter: &ObjectFilter) -> String {
    let mut phrase = filter.description().trim().to_string();
    if phrase.is_empty() {
        return "a card".to_string();
    }

    let lower = phrase.to_ascii_lowercase();
    let has_determiner = lower.starts_with("a ")
        || lower.starts_with("an ")
        || lower.starts_with("the ")
        || lower.starts_with("target ")
        || lower.starts_with("another ")
        || lower.starts_with("any ")
        || lower.starts_with("each ");
    if !has_determiner {
        phrase = format!("{} {}", indefinite_article(&phrase), phrase);
    }

    let lower = phrase.to_ascii_lowercase();
    if !lower.contains(" card") && !lower.ends_with("card") {
        phrase.push_str(" card");
    }
    phrase
}

fn describe_redirect_zone_phrase(zone: Zone) -> &'static str {
    match zone {
        Zone::Graveyard => "its owner's graveyard",
        Zone::Hand => "its owner's hand",
        Zone::Library => "its owner's library",
        Zone::Battlefield => "the battlefield",
        Zone::Stack => "the stack",
        Zone::Exile => "exile",
        Zone::Command => "the command zone",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside the game",
    }
}

/// Daybound keyword static ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Daybound;

#[derive(Debug, Clone, PartialEq)]
pub struct DieRollResultAdjustment {
    player: PlayerFilter,
    life_cost: u32,
    mana_cost: Option<crate::mana::ManaCost>,
    amount: u32,
    reroll: bool,
    once_each_turn: bool,
    display: String,
    source_counter_cost: Option<crate::object::CounterType>,
    exchange_with_source_base_pt: bool,
    sides: Option<u32>,
}

impl DieRollResultAdjustment {
    /// Pay the adjustment by removing one counter of this kind from the source.
    pub fn with_source_counter_cost(mut self, counter_type: crate::object::CounterType) -> Self {
        self.source_counter_cost = Some(counter_type);
        self
    }

    /// Swap one result of each qualifying roll with the source's base power
    /// or base toughness instead of adjusting it.
    pub fn with_exchange_with_source_base_pt(mut self, sides: Option<u32>) -> Self {
        self.exchange_with_source_base_pt = true;
        self.sides = sides;
        self
    }

    pub fn new(
        player: PlayerFilter,
        life_cost: u32,
        amount: u32,
        once_each_turn: bool,
        display: impl Into<String>,
    ) -> Self {
        Self {
            player,
            life_cost,
            mana_cost: None,
            amount,
            reroll: false,
            once_each_turn,
            display: display.into(),
            source_counter_cost: None,
            exchange_with_source_base_pt: false,
            sides: None,
        }
    }

    pub fn reroll(
        player: PlayerFilter,
        mana_cost: crate::mana::ManaCost,
        once_each_turn: bool,
        display: impl Into<String>,
    ) -> Self {
        Self {
            player,
            life_cost: 0,
            mana_cost: Some(mana_cost),
            amount: 0,
            reroll: true,
            once_each_turn,
            display: display.into(),
            source_counter_cost: None,
            exchange_with_source_base_pt: false,
            sides: None,
        }
    }
}

impl StaticAbilityKind for DieRollResultAdjustment {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DieRollResultAdjustment
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("DieRollResultAdjustment", &self.display, self)
    }

    fn die_roll_result_adjustment_spec(&self) -> Option<DieRollResultAdjustmentSpec> {
        Some(DieRollResultAdjustmentSpec {
            player: self.player.clone(),
            life_cost: self.life_cost,
            mana_cost: self.mana_cost.clone(),
            amount: self.amount,
            reroll: self.reroll,
            once_each_turn: self.once_each_turn,
            source_counter_cost: self.source_counter_cost,
            exchange_with_source_base_pt: self.exchange_with_source_base_pt,
            sides: self.sides,
        })
    }
}

impl StaticAbilityKind for Daybound {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Daybound
    }

    fn display(&self) -> String {
        "Daybound".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// Nightbound keyword static ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Nightbound;

impl StaticAbilityKind for Nightbound {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Nightbound
    }

    fn display(&self) -> String {
        "Nightbound".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// Starts the day/night designation as day if it is unset as this enters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DayNightStartsDayAsEnters;

impl StaticAbilityKind for DayNightStartsDayAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DayNightStartsDayAsEnters
    }

    fn display(&self) -> String {
        "If it's neither day nor night, it becomes day as this creature enters".to_string()
    }
}

/// A morph cost whose choice step only names the objects the next cost
/// returns ("Morph—Return a Bird you control to its owner's hand"): the
/// choice and the return read as the one return cost.
fn morph_cost_display(cost: &crate::cost::TotalCost) -> String {
    let Some(costs) = cost.as_all() else {
        return cost.display();
    };
    let mut parts = Vec::new();
    let mut idx = 0;
    while idx < costs.len() {
        let choose = costs[idx]
            .effect_ref()
            .and_then(|effect| effect.downcast_ref::<crate::effects::ChooseObjectsEffect>());
        let returned = costs
            .get(idx + 1)
            .and_then(|cost| cost.effect_ref())
            .and_then(|effect| effect.downcast_ref::<crate::effects::ReturnToHandEffect>());
        if let (Some(choose), Some(returned)) = (choose, returned)
            && let crate::target::ChooseSpec::Object(filter) = returned.spec.base()
            && filter
                .tagged_constraints
                .iter()
                .any(|constraint| constraint.tag == choose.tag)
        {
            let mut merged = returned.clone();
            merged.spec = crate::target::ChooseSpec::Object(choose.filter.clone())
                .with_count(choose.count.clone());
            if let Some(text) = merged.cost_description() {
                parts.push(text);
                idx += 2;
                continue;
            }
        }
        let text = costs[idx].display();
        if !text.trim().is_empty() {
            parts.push(text);
        }
        idx += 1;
    }
    if parts.is_empty() {
        "Free".to_string()
    } else {
        parts.join(", ")
    }
}

/// Morph keyword ability (turn face up by paying morph cost as a special action).
#[derive(Debug, Clone, PartialEq)]
pub struct Morph {
    pub cost: crate::cost::TotalCost,
}

impl Morph {
    pub fn new(cost: crate::cost::TotalCost) -> Self {
        Self { cost }
    }
}

impl StaticAbilityKind for Morph {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Morph
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            // A non-mana morph cost prints after an em dash (CR 702.37a).
            let cost = morph_cost_display(&self.cost);
            return if self.cost.as_all().is_some_and(|costs| costs.iter().any(|cost| cost.is_mana_cost())) {
                format!("Morph {cost}")
            } else {
                format!("Morph\u{2014}{cost}")
            };
        }
        format!("Morph {}", self.cost.display())
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> {
        Some(&self.cost)
    }
}

/// An explicitly defined face-down casting/turn-up ability. Its behavior
/// uses the same overlay and special action without a native keyword ID.
#[derive(Debug, Clone, PartialEq)]
pub struct DefinedFaceDown {
    pub cost: crate::cost::TotalCost,
    pub ward: bool,
    pub counter: bool,
    pub text: String,
}
impl StaticAbilityKind for DefinedFaceDown {
    fn id(&self) -> StaticAbilityId { StaticAbilityId::KeywordMarker }
    fn display(&self) -> String {
        // An audit reads the face-down keyword its canonical model names.
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            let keyword = if self.ward { "Disguise" } else if self.counter { "Megamorph" } else { "Morph" };
            return format!("{keyword} {}", self.cost.display());
        }
        self.text.clone()
    }
    fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> { Some(&self.cost) }
    fn defined_face_down_ward(&self) -> Option<bool> { Some(self.ward) }
    fn turn_face_up_adds_counter(&self) -> bool { self.counter }
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        let mut model = if self.ward { super::CompiledStaticAbility::disguise(self.cost.clone()) }
            else if self.counter { super::CompiledStaticAbility::megamorph(self.cost.clone()) }
            else { super::CompiledStaticAbility::morph(self.cost.clone()) };
        model.id = None; model.label = self.text.clone(); Some(model)
    }
}

/// Disguise keyword ability (turn face up by paying disguise cost as a special action).
#[derive(Debug, Clone, PartialEq)]
pub struct Disguise {
    pub cost: crate::cost::TotalCost,
}

impl Disguise {
    pub fn new(cost: crate::cost::TotalCost) -> Self {
        Self { cost }
    }
}

impl StaticAbilityKind for Disguise {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Disguise
    }

    fn display(&self) -> String {
        format!("Disguise {}", self.cost.display())
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> {
        Some(&self.cost)
    }

    fn is_disguise(&self) -> bool {
        true
    }
}

/// Megamorph keyword ability (turn face up by paying megamorph cost as a special action).
#[derive(Debug, Clone, PartialEq)]
pub struct Megamorph {
    pub cost: crate::cost::TotalCost,
}

impl Megamorph {
    pub fn new(cost: crate::cost::TotalCost) -> Self {
        Self { cost }
    }
}

impl StaticAbilityKind for Megamorph {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Megamorph
    }

    fn display(&self) -> String {
        format!("Megamorph {}", self.cost.display())
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> {
        Some(&self.cost)
    }

    fn is_megamorph(&self) -> bool {
        true
    }
}

/// Doesn't untap during your untap step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DoesntUntap;

impl StaticAbilityKind for DoesntUntap {
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> {
        static MODEL: std::sync::LazyLock<super::CompiledStaticAbility> =
            std::sync::LazyLock::new(|| super::CompiledStaticAbility {
                id: Some(StaticAbilityId::DoesntUntap),
                label: "Doesn't untap during your untap step".to_owned(),
                payload: ironsmith_core::StaticAbilityPayload::None,
            });
        Some(&MODEL)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DoesntUntap
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::numbered(
            "doesn't untap during your untap step",
            "don't untap during your untap step",
        ))
    }

    fn affects_untap(&self) -> bool {
        true
    }
}

/// "Untap all [matching permanents] during each other player's untap step."
#[derive(Debug, Clone, PartialEq)]
pub struct UntapDuringEachOtherPlayersUntapStep {
    pub filter: ObjectFilter,
    pub display: String,
    /// "during each opponent's untap step": opponents' untap steps only.
    pub opponents_only: bool,
}

impl UntapDuringEachOtherPlayersUntapStep {
    pub fn new(filter: ObjectFilter, display: String) -> Self {
        Self { filter, display, opponents_only: false }
    }
}

impl StaticAbilityKind for UntapDuringEachOtherPlayersUntapStep {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::UntapDuringEachOtherPlayersUntapStep
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("UntapDuringEachOtherPlayersUntapStep", &self.display, self)
    }

    fn untap_during_each_other_players_untap_step_filter(&self) -> Option<&ObjectFilter> {
        Some(&self.filter)
    }

    fn untap_during_other_players_untap_step_opponents_only(&self) -> bool {
        self.opponents_only
    }
}

/// "Players can't untap more than one land during their untap steps."
/// (Winter Orb): each affected player untaps at most `max` permanents matching
/// `filter` during their untap step and chooses which ones.
#[derive(Debug, Clone, PartialEq)]
pub struct UntapStepLimit {
    pub player: PlayerFilter,
    pub filter: ObjectFilter,
    pub max: u32,
    pub display: String,
}

impl StaticAbilityKind for UntapStepLimit {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::UntapStepLimit
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("UntapStepLimit", &self.display, self)
    }

    fn untap_step_limit(&self) -> Option<(&PlayerFilter, &ObjectFilter, u32)> {
        Some((&self.player, &self.filter, self.max))
    }
}

/// "Each player chooses artifact, creature, or land during their untap step.
/// That player can untap only permanents of the chosen type this step."
/// (Storage Matrix): the untapping player chooses one of `card_types`.
#[derive(Debug, Clone, PartialEq)]
pub struct UntapStepChosenCardTypeOnly {
    pub player: PlayerFilter,
    pub card_types: Vec<crate::types::CardType>,
    pub display: String,
}

impl StaticAbilityKind for UntapStepChosenCardTypeOnly {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::UntapStepChosenCardTypeOnly
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("UntapStepChosenCardTypeOnly", &self.display, self)
    }

    fn untap_step_chosen_card_types(
        &self,
    ) -> Option<(&PlayerFilter, &[crate::types::CardType])> {
        Some((&self.player, &self.card_types))
    }
}

/// Flagbearer: opponents casting spells or activating abilities must choose
/// at least one Flagbearer on the battlefield as a target if able. Enforced
/// where their target requirements are specialized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsMustTargetFlagbearers;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpponentsMustTargetSubtype(pub crate::types::Subtype);

impl StaticAbilityKind for OpponentsMustTargetSubtype {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsMustTargetFlagbearers
    }
    fn display(&self) -> String {
        OpponentsMustTargetFlagbearers
            .display()
            .replace("Flagbearer", &self.0.display_name())
    }
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        let mut model = super::CompiledStaticAbility::opponents_must_target_flagbearers();
        model.payload = ironsmith_core::StaticAbilityPayload::OpponentsMustTargetSubtype(self.0);
        Some(model)
    }
}

impl StaticAbilityKind for OpponentsMustTargetFlagbearers {
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        Some(super::CompiledStaticAbility::opponents_must_target_flagbearers())
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsMustTargetFlagbearers
    }

    fn display(&self) -> String {
        "While an opponent is choosing targets as part of casting a spell they control or activating an ability they control, that player must choose at least one Flagbearer on the battlefield if able".to_string()
    }
}

/// "Prevent all damage that would be dealt to you."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageToYou;

impl StaticAbilityKind for PreventAllDamageToYou {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageToYou
    }

    fn display(&self) -> String {
        "Prevent all damage that would be dealt to you".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::damage::matchers::PreventableDamageToPlayerMatcher {
                player_filter: PlayerFilter::You,
            },
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "[You] have protection from [quality]" (CR 702.16b/c/e/j for players).
/// One ability carries all three consequences: the player can't be targeted
/// by matching sources, damage from them is prevented, and Auras with the
/// quality can't enchant the player (registered in `player_protections`,
/// read by `GameState::player_has_protection_from_object`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerProtectionFrom {
    pub player: PlayerFilter,
    pub source_filter: crate::target::ObjectFilter,
    pub display: String,
}

impl StaticAbilityKind for PlayerProtectionFrom {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayerProtectionFrom
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("PlayerProtectionFrom", &self.display, self)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let filter_ctx = game.filter_context_for(controller, Some(source));
        let protected: Vec<PlayerId> = game
            .players
            .iter()
            .filter(|player| player.is_in_game() && self.player.matches_player(player.id, &filter_ctx))
            .map(|player| player.id)
            .collect();
        // "You have protection from the chosen card type" (Serra's Emissary):
        // the choice is this ability's source's (CR 702.16a), not the
        // targeting spell's, so bind it before the targeting check sees it.
        let bound_filter =
            crate::static_abilities::bind_chosen_filter_qualities(&self.source_filter, game, source);
        let target_filter = bound_filter.as_ref().unwrap_or(&self.source_filter);
        for player in protected {
            let tracker = &mut game.effect_store.cant_effects;
            tracker
                .cant_target_players_from
                .push(crate::game_state::PlayerCantBeTargetedFrom {
                    player,
                    source_filter: target_filter.clone(),
                    controller,
                });
            tracker
                .player_protections
                .push(crate::game_state::PlayerProtectionFrom {
                    player,
                    source_filter: self.source_filter.clone(),
                    protection_source: source,
                    controller,
                });
        }
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageFromSourceToPlayerMatcher::new(self.source_filter.clone(), self.player.clone()),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "If an opponent would search a library, that player searches the top four
/// cards of that library instead." (Aven Mindcensor)
#[derive(Debug, Clone, PartialEq)]
pub struct SearchLimitedToTopCards {
    pub searcher: PlayerFilter,
    pub count: u32,
    pub display: String,
}

impl StaticAbilityKind for SearchLimitedToTopCards {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SearchLimitedToTopCards
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("SearchLimitedToTopCards", &self.display, self)
    }

    fn search_top_card_limit(&self) -> Option<(&PlayerFilter, u32)> {
        Some((&self.searcher, self.count))
    }
}

/// "Creatures you control can boast twice during each of your turns rather than once."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoastTwiceEachTurn;

impl StaticAbilityKind for BoastTwiceEachTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::BoastTwiceEachTurn
    }

    fn display(&self) -> String {
        "Creatures you control can boast twice during each of your turns rather than once"
            .to_string()
    }
}

/// "You may activate the loyalty abilities of planeswalkers you control twice
/// each turn rather than only once." (Oath of Teferi; CR 606.3)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoyaltyAbilitiesTwiceEachTurn;

impl StaticAbilityKind for LoyaltyAbilitiesTwiceEachTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LoyaltyAbilitiesTwiceEachTurn
    }

    fn display(&self) -> String {
        "You may activate the loyalty abilities of planeswalkers you control twice each turn rather than only once"
            .to_string()
    }
}

/// "You may pay {0} rather than pay the equip cost of the first equip ability
/// you activate each turn." (Bruenor Battlehammer, Forge Anew, etc.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstEquipCostAlternative {
    pub display_text: String,
}

impl FirstEquipCostAlternative {
    pub fn new(display_text: impl Into<String>) -> Self {
        Self {
            display_text: display_text.into(),
        }
    }
}

impl StaticAbilityKind for FirstEquipCostAlternative {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::FirstEquipCostAlternative
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }
}

/// "You may pay {0} rather than pay the echo cost for permanents you
/// control." (Thick-Skinned Goblin). The payment itself reads the compiled
/// model's filter and price when an echo trigger resolves (CR 118.9,
/// 702.30a); this leaf carries the identity and display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EchoCostAlternative {
    pub display_text: String,
}

impl EchoCostAlternative {
    pub fn new(display_text: impl Into<String>) -> Self {
        Self {
            display_text: display_text.into(),
        }
    }
}

impl StaticAbilityKind for EchoCostAlternative {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EchoCostAlternative
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }
}

/// "You may activate equip abilities any time you could cast an instant."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EquipAbilitiesAnyTime;

impl StaticAbilityKind for EquipAbilitiesAnyTime {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EquipAbilitiesAnyTime
    }

    fn display(&self) -> String {
        "You may activate equip abilities any time you could cast an instant".to_string()
    }
}

/// "During your turn, as long as you haven't activated an exhaust ability this turn,
/// you may activate exhaust abilities as though they haven't been activated."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExhaustAbilitiesAsThoughUnactivatedThisTurn;

impl StaticAbilityKind for ExhaustAbilitiesAsThoughUnactivatedThisTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ExhaustAbilitiesAsThoughUnactivatedThisTurn
    }

    fn display(&self) -> String {
        "During your turn, as long as you haven't activated an exhaust ability this turn, you may activate exhaust abilities as though they haven't been activated".to_string()
    }
}

/// "While voting, you may vote an additional time."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VoteAdditionalTimeWhileVoting;

impl StaticAbilityKind for VoteAdditionalTimeWhileVoting {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::VoteAdditionalTimeWhileVoting
    }

    fn display(&self) -> String {
        "While voting, you may vote an additional time.".to_string()
    }

    fn optional_additional_votes_while_voting(&self) -> u32 {
        1
    }
}

/// "Equipped creature has all abilities of ability stickers on this
/// Equipment." (Pin Collection): the attached object gains, in layer 6, the
/// abilities carried by the ability stickers on this source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttachedHasSourceAbilityStickerAbilities;

impl StaticAbilityKind for AttachedHasSourceAbilityStickerAbilities {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedHasSourceAbilityStickerAbilities
    }

    fn display(&self) -> String {
        "Equipped creature has all abilities of ability stickers on this Equipment.".to_string()
    }

    fn generate_effects(
        &self,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
        game: &crate::game_state::GameState,
    ) -> Vec<crate::continuous::ContinuousEffect> {
        game.ability_sticker_abilities_on_object(source)
            .into_iter()
            .map(|ability| {
                crate::continuous::ContinuousEffect::new(
                    source,
                    controller,
                    crate::continuous::EffectTarget::AttachedTo(source),
                    crate::continuous::Modification::AddAbilityGeneric(ability),
                )
                .with_source_type(crate::continuous::EffectSourceType::StaticAbility)
            })
            .collect()
    }
}

/// "This creature has all abilities of ability stickers on other permanents
/// you own and cards in your graveyard." (Clandestine Chameleon): in layer 6
/// the source gains the abilities carried by the ability stickers on every
/// object matching the filter, wherever those objects are.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceHasAbilityStickerAbilitiesOf {
    pub filter: crate::target::ObjectFilter,
    pub display: String,
}

impl StaticAbilityKind for SourceHasAbilityStickerAbilitiesOf {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SourceHasAbilityStickerAbilitiesOf
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("SourceHasAbilityStickerAbilitiesOf", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
        game: &crate::game_state::GameState,
    ) -> Vec<crate::continuous::ContinuousEffect> {
        let filter_ctx = game.filter_context_for(controller, Some(source));
        let mut candidates: Vec<crate::ids::ObjectId> = game.battlefield.iter().copied().collect();
        for player in &game.players {
            candidates.extend(player.graveyard.iter().copied());
            candidates.extend(player.hand.iter().copied());
            candidates.extend(player.library.iter().copied());
        }
        candidates.extend(game.exile.iter().copied());
        candidates
            .into_iter()
            .filter(|id| *id != source)
            .filter(|id| {
                game.object(*id)
                    .is_some_and(|object| self.filter.matches(object, &filter_ctx, game))
            })
            .flat_map(|id| game.ability_sticker_abilities_on_object(id))
            .map(|ability| {
                crate::continuous::ContinuousEffect::new(
                    source,
                    controller,
                    crate::continuous::EffectTarget::Specific(source),
                    crate::continuous::Modification::AddAbilityGeneric(ability),
                )
                .with_source_type(crate::continuous::EffectSourceType::StaticAbility)
            })
            .collect()
    }
}

/// "Equipped creature ... has all names of nonlegendary creature cards in
/// addition to its name." (Spy Kit): no continuous effect; every name check
/// of the object this source is attached to also matches the name of each
/// nonlegendary creature card (see `filter::subject_names_include`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttachedHasAllNonlegendaryCreatureCardNames;

impl StaticAbilityKind for AttachedHasAllNonlegendaryCreatureCardNames {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedHasAllNonlegendaryCreatureCardNames
    }

    fn display(&self) -> String {
        "Equipped creature has all names of nonlegendary creature cards in addition to its name."
            .to_string()
    }
}

/// "As this Equipment becomes attached to a creature, choose a creature card
/// name and a creature type." (Psychic Paper): each attachment records a new
/// name and creature type on this source; later choices replace earlier ones.
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseCreatureCardNameAndTypeAsBecomesAttached {
    pub display: String,
}

impl StaticAbilityKind for ChooseCreatureCardNameAndTypeAsBecomesAttached {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseCreatureCardNameAndTypeAsBecomesAttached
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "As this Equipment becomes attached to a creature, choose a creature card name and a creature type".to_string();
        }
        self.display.clone()
    }

    fn creature_card_name_and_type_choice_as_becomes_attached(&self) -> bool {
        true
    }
}

/// "As this Equipment becomes attached to a creature, choose an exiled
/// creature card used to craft this Equipment." (Dinosaur Headdress): each
/// attachment records one of this source's craft materials (CR 702.167c) as
/// its chosen object; later choices replace earlier ones ("last chosen").
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseCraftMaterialAsBecomesAttached {
    pub display: String,
}

impl StaticAbilityKind for ChooseCraftMaterialAsBecomesAttached {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseCraftMaterialAsBecomesAttached
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "As this Equipment becomes attached to a creature, choose an exiled card used to craft this".to_string();
        }
        self.display.clone()
    }

    fn craft_material_choice_as_becomes_attached(&self) -> bool {
        true
    }
}

/// "Equipped creature's name and creature type are the last chosen name and
/// creature type." (Psychic Paper): the attached object takes this source's
/// last chosen name (layer 3) and has exactly the last chosen creature type
/// (layer 4; its other subtypes remain). No choice yet means no change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttachedHasSourceChosenNameAndCreatureType;

impl StaticAbilityKind for AttachedHasSourceChosenNameAndCreatureType {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedHasSourceChosenNameAndCreatureType
    }

    fn display(&self) -> String {
        "Equipped creature's name and creature type are the last chosen name and creature type"
            .to_string()
    }

    fn generate_effects(
        &self,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
        game: &crate::game_state::GameState,
    ) -> Vec<crate::continuous::ContinuousEffect> {
        let effect = |modification| {
            crate::continuous::ContinuousEffect::new(
                source,
                controller,
                crate::continuous::EffectTarget::AttachedTo(source),
                modification,
            )
            .with_source_type(crate::continuous::EffectSourceType::StaticAbility)
        };
        let mut effects = Vec::new();
        if let Some(name) = game.chosen_named_option(source) {
            effects.push(effect(crate::continuous::Modification::SetName(name.to_string())));
        }
        if let Some(subtype) = game.chosen_creature_type(source) {
            effects.push(effect(
                crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                    crate::types::SubtypeFamily::Creature,
                ),
            ));
            effects.push(effect(crate::continuous::Modification::AddSubtypes(vec![subtype])));
        }
        effects
    }
}

/// "If an opponent would face a villainous choice, they face that choice an
/// additional time." (The Valeyard)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsFaceVillainousChoiceAdditionalTime;

impl StaticAbilityKind for OpponentsFaceVillainousChoiceAdditionalTime {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsFaceVillainousChoiceAdditionalTime
    }

    fn display(&self) -> String {
        "If an opponent would face a villainous choice, they face that choice an additional time."
            .to_string()
    }

    fn additional_villainous_choices_for_opponents(&self) -> u32 {
        1
    }
}

/// "You may activate the loyalty abilities of Urza twice each turn rather than
/// only once." (Urza, Planeswalker; CR 606.3): raises the source's own
/// once-per-turn loyalty cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceLoyaltyAbilitiesTwiceEachTurn;

impl StaticAbilityKind for SourceLoyaltyAbilitiesTwiceEachTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SourceLoyaltyAbilitiesTwiceEachTurn
    }

    fn display(&self) -> String {
        format!("You may activate the loyalty abilities of {this_perm} twice each turn rather than only once", this_perm = ironsmith_core::filter_model::this_perm())
            .to_string()
    }
}

/// "This creature attacks a player you noted for cards named <name> each
/// combat if able." (Cogwork Tracker): one attack requirement toward each
/// player its controller noted while drafting cards of that name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MustAttackDraftNotedPlayers {
    pub card_name: String,
}

/// Prefix and suffix of [`MustAttackDraftNotedPlayers`]'s display, which
/// carries its noted card family's name.
pub(crate) const MUST_ATTACK_DRAFT_NOTED_PREFIX: &str =
    "This creature attacks a player you noted for cards named ";
pub(crate) const MUST_ATTACK_DRAFT_NOTED_SUFFIX: &str = " each combat if able";

impl StaticAbilityKind for MustAttackDraftNotedPlayers {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MustAttackDraftNotedPlayers
    }

    fn must_attack_draft_noted_card_name(&self) -> Option<String> {
        Some(self.card_name.clone())
    }

    fn display(&self) -> String {
        format!(
            "{MUST_ATTACK_DRAFT_NOTED_PREFIX}{}{MUST_ATTACK_DRAFT_NOTED_SUFFIX}",
            self.card_name
        )
    }
}

/// "You may discard this card any time you could cast an instant." (Circling
/// Vultures): its owner may discard it from hand as a special action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MayDiscardSourceAnyTimeYouCouldCastInstant;

impl StaticAbilityKind for MayDiscardSourceAnyTimeYouCouldCastInstant {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MayDiscardSourceAnyTimeYouCouldCastInstant
    }

    fn display(&self) -> String {
        "You may discard this card any time you could cast an instant".to_string()
    }
}

/// "You may plot nonland cards from the top of your library." (Fblthp, Lost
/// on the Range): its controller may plot the top card of their library
/// (CR 702.170a) when that card is nonland and has plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MayPlotNonlandCardsFromTopOfLibrary;

impl StaticAbilityKind for MayPlotNonlandCardsFromTopOfLibrary {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MayPlotNonlandCardsFromTopOfLibrary
    }

    fn display(&self) -> String {
        "You may plot nonland cards from the top of your library".to_string()
    }
}

/// "Each power-up ability of permanents you control can be activated an
/// additional time." (Wonder Man, Hollywood Hero): each such permanent raises
/// the once-per-object power-up cap by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerUpAbilitiesAdditionalTime;

impl StaticAbilityKind for PowerUpAbilitiesAdditionalTime {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PowerUpAbilitiesAdditionalTime
    }

    fn display(&self) -> String {
        "Each power-up ability of permanents you control can be activated an additional time"
            .to_string()
    }
}

/// "Can't be blocked unless all creatures defending player controls block it."
/// (Tromokratis): the minimum number of blockers is every creature the
/// defending player controls, so one that can't or doesn't block leaves this
/// creature unblockable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeBlockedUnlessAllDefendingCreaturesBlock;

impl StaticAbilityKind for CantBeBlockedUnlessAllDefendingCreaturesBlock {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedUnlessAllDefendingCreaturesBlock
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::numbered(
            "can't be blocked unless all creatures defending player controls block it",
            "can't be blocked unless all creatures defending player controls block them",
        ))
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// "Each opponent must attack you or a planeswalker you control with at least
/// one creature each combat if able." (Trove of Temptation): a requirement on
/// the whole attack declaration (CR 508.1d), scored by the declaration
/// validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsAttackYouWithAtLeastOneCreature;

impl StaticAbilityKind for OpponentsAttackYouWithAtLeastOneCreature {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsAttackYouWithAtLeastOneCreature
    }

    fn display(&self) -> String {
        "Each opponent must attack you or a planeswalker you control with at least one creature each combat if able"
            .to_string()
    }
}

/// "Each opponent must attack with at least one creature each combat if
/// able." (Seeker of Slaanesh): a requirement on the whole attack
/// declaration (CR 508.1d) that any attacking creature obeys, scored by the
/// declaration validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsAttackWithAtLeastOneCreature;

impl StaticAbilityKind for OpponentsAttackWithAtLeastOneCreature {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsAttackWithAtLeastOneCreature
    }

    fn display(&self) -> String {
        "Each opponent must attack with at least one creature each combat if able".to_string()
    }
}

/// "A player losing unspent mana causes that player to lose that much life."
/// (Yurlok of Scorch Thrash): checked where unspent mana is lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoseLifeForUnspentMana;

impl StaticAbilityKind for LoseLifeForUnspentMana {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LoseLifeForUnspentMana
    }

    fn display(&self) -> String {
        "A player losing unspent mana causes that player to lose that much life.".to_string()
    }
}

/// "While voting, you get an additional vote."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VoteAdditionalVoteWhileVoting;

impl StaticAbilityKind for VoteAdditionalVoteWhileVoting {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::VoteAdditionalVoteWhileVoting
    }

    fn display(&self) -> String {
        "While voting, you get an additional vote.".to_string()
    }

    fn additional_votes_while_voting(&self) -> u32 {
        1
    }
}

/// "Reveal the first card you draw each turn/on each of your turns."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevealFirstCardYouDrawEachTurn {
    pub optional: bool,
    pub your_turns_only: bool,
    pub linked_reveal_pair: Option<ironsmith_core::LinkedExilePair>,
}

impl RevealFirstCardYouDrawEachTurn {
    pub fn new(optional: bool, your_turns_only: bool) -> Self {
        Self {
            optional,
            your_turns_only,
            linked_reveal_pair: None,
        }
    }
}

impl StaticAbilityKind for RevealFirstCardYouDrawEachTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RevealFirstCardYouDrawEachTurn
    }

    fn display(&self) -> String {
        match (self.optional, self.your_turns_only) {
            (false, false) => "Reveal the first card you draw each turn.".to_string(),
            (false, true) => "Reveal the first card you draw on each of your turns.".to_string(),
            (true, false) => {
                "You may reveal the first card you draw each turn as you draw it.".to_string()
            }
            (true, true) => {
                "You may reveal the first card you draw on each of your turns as you draw it."
                    .to_string()
            }
        }
    }

    fn reveal_drawn_card_spec(&self) -> Option<crate::static_abilities::RevealDrawnCardSpec> {
        Some(crate::static_abilities::RevealDrawnCardSpec {
            player: None,
            card_number: 1,
            optional: self.optional,
            your_turns_only: self.your_turns_only,
            linked_reveal_pair: self.linked_reveal_pair,
        })
    }
}

/// "Effects from spells named N count this as a card named M."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountAsCardNamedForSpellEffect {
    pub spell_name: String,
    pub counted_name: String,
}

impl CountAsCardNamedForSpellEffect {
    pub fn new(spell_name: String, counted_name: String) -> Self {
        Self {
            spell_name,
            counted_name,
        }
    }
}

impl StaticAbilityKind for CountAsCardNamedForSpellEffect {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CountAsCardNamedForSpellEffect
    }

    fn display(&self) -> String {
        format!(
            "If this card is in a graveyard, effects from spells named {} count it as a card named {}.",
            self.spell_name, self.counted_name
        )
    }

    fn count_as_card_named_for_spell_effect_spec(
        &self,
    ) -> Option<CountAsCardNamedForSpellEffectSpec> {
        Some(CountAsCardNamedForSpellEffectSpec {
            spell_name: self.spell_name.clone(),
            counted_name: self.counted_name.clone(),
        })
    }
}

/// "If you would begin your turn while this artifact is tapped, you may skip
/// that turn instead. If you do, untap this artifact." (Time Vault).
///
/// CR 614.10: the replacement applies before the turn begins, so it is not a
/// resolution-time effect. The turn runner offers it to the source's
/// controller after the previous turn's cleanup, before the next turn is
/// selected (see `TurnRunner` and `GameState::turn_begin_skip_offer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MaySkipTurnWhileSourceTappedThenUntap;

impl StaticAbilityKind for MaySkipTurnWhileSourceTappedThenUntap {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MaySkipTurnWhileSourceTappedThenUntap
    }

    fn display(&self) -> String {
        "If you would begin your turn while this artifact is tapped, you may skip that turn instead. If you do, untap this artifact.".to_string()
    }
}

/// "You may choose not to untap ... during your untap step."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MayChooseNotToUntapDuringUntapStep {
    pub subject: String,
}

impl MayChooseNotToUntapDuringUntapStep {
    pub fn new(subject: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
        }
    }
}

impl StaticAbilityKind for MayChooseNotToUntapDuringUntapStep {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MayChooseNotToUntapDuringUntapStep
    }

    fn display(&self) -> String {
        format!(
            "You may choose not to untap {} during your untap step",
            self.subject
        )
    }
}

/// Enters the battlefield prepared (SOS: the Prepared designation).
///
/// Entering prepared is not a replacement of any entry characteristic, so this
/// carries no replacement effect; battlefield entry applies the designation
/// once the permanent is actually there and its prepare spell copy can exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersPrepared;

impl StaticAbilityKind for EntersPrepared {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersPrepared
    }

    fn display(&self) -> String {
        "This enters prepared".to_string()
    }
}

/// Select the controller before this permanent enters the battlefield.
#[derive(Debug, Clone, PartialEq)]
pub struct EntersUnderChosenControl(pub crate::target::PlayerFilter);

impl StaticAbilityKind for EntersUnderChosenControl {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersUnderChosenControl
    }
    fn display(&self) -> String {
        format!(
            "This enters under the control of {} of your choice",
            self.0.description()
        )
    }
    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(
            ReplacementEffect::with_matcher(
                source,
                controller,
                ThisWouldEnterBattlefieldMatcher,
                ReplacementAction::EnterUnderChosenControl {
                    players: self.0.clone(),
                },
            )
            .with_priority_override(ReplacementPriority::ControlChanging),
        )
    }
}

/// Enters the battlefield tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTapped;

impl StaticAbilityKind for EntersTapped {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTapped
    }

    fn display(&self) -> String {
        "This enters tapped".to_string()
    }

    fn enters_tapped(&self) -> bool {
        true
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterBattlefieldMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "This enters tapped unless you control two or more other lands."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTappedUnlessControlTwoOrMoreOtherLands;

impl StaticAbilityKind for EntersTappedUnlessControlTwoOrMoreOtherLands {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessControlTwoOrMoreOtherLands
    }

    fn display(&self) -> String {
        "This enters tapped unless you control two or more other lands".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessControlTwoOrMoreOtherLandsMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "This enters tapped unless you control two or fewer other lands."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTappedUnlessControlTwoOrFewerOtherLands;

impl StaticAbilityKind for EntersTappedUnlessControlTwoOrFewerOtherLands {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessControlTwoOrFewerOtherLands
    }

    fn display(&self) -> String {
        "This enters tapped unless you control two or fewer other lands".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessControlTwoOrFewerOtherLandsMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "This enters tapped unless you control two or more basic lands."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTappedUnlessControlTwoOrMoreBasicLands;

impl StaticAbilityKind for EntersTappedUnlessControlTwoOrMoreBasicLands {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessControlTwoOrMoreBasicLands
    }

    fn display(&self) -> String {
        "This enters tapped unless you control two or more basic lands".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessControlTwoOrMoreBasicLandsMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "This enters tapped unless a player has 13 or less life."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTappedUnlessAPlayerHas13OrLessLife;

impl StaticAbilityKind for EntersTappedUnlessAPlayerHas13OrLessLife {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessAPlayerHas13OrLessLife
    }

    fn display(&self) -> String {
        "This enters tapped unless a player has 13 or less life".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessAPlayerHas13OrLessLifeMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "This enters tapped unless you have two or more opponents."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntersTappedUnlessTwoOrMoreOpponents;

impl StaticAbilityKind for EntersTappedUnlessTwoOrMoreOpponents {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessTwoOrMoreOpponents
    }

    fn display(&self) -> String {
        "This enters tapped unless you have two or more opponents".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessTwoOrMoreOpponentsMatcher,
            ReplacementAction::EnterTapped,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterTappedUnlessControlTwoOrMoreOtherLandsMatcher;

impl ReplacementMatcher for ThisWouldEnterTappedUnlessControlTwoOrMoreOtherLandsMatcher {

    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }

    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let land_count = ctx
            .game
            .battlefield
            .iter()
            .filter_map(|&id| ctx.game.object(id))
            .filter(|obj| !ctx.game.is_phased_out(obj.id) && ctx.game.controller_of(obj) == ctx.controller && ctx.game.object_has_card_type(obj.id, crate::types::CardType::Land))
            .count();
        land_count < 2
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter tapped unless you control two or more other lands".to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterTappedUnlessControlTwoOrFewerOtherLandsMatcher;

impl ReplacementMatcher for ThisWouldEnterTappedUnlessControlTwoOrFewerOtherLandsMatcher {

    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }

    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let land_count = ctx
            .game
            .battlefield
            .iter()
            .filter_map(|&id| ctx.game.object(id))
            .filter(|obj| !ctx.game.is_phased_out(obj.id) && ctx.game.controller_of(obj) == ctx.controller && ctx.game.object_has_card_type(obj.id, crate::types::CardType::Land))
            .count();
        land_count > 2
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter tapped unless you control two or fewer other lands".to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterTappedUnlessControlTwoOrMoreBasicLandsMatcher;

impl ReplacementMatcher for ThisWouldEnterTappedUnlessControlTwoOrMoreBasicLandsMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let basic_land_count = ctx
            .game
            .battlefield
            .iter()
            .filter_map(|&id| ctx.game.object(id))
            .filter(|obj| {
                ctx.game.controller_of(obj) == ctx.controller
                    && ctx.game.object_has_card_type(obj.id, crate::types::CardType::Land)
                    && !ctx.game.is_phased_out(obj.id)
                    && ctx.game.current_has_supertype(obj.id, crate::types::Supertype::Basic)
            })
            .count();
        basic_land_count < 2
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter tapped unless you control two or more basic lands".to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterTappedUnlessAPlayerHas13OrLessLifeMatcher;

impl ReplacementMatcher for ThisWouldEnterTappedUnlessAPlayerHas13OrLessLifeMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        !ctx.game
            .players
            .iter()
            .any(|player| {
                player.is_in_game()
                    && ctx.game.player_is_within_source_range(ctx.controller, player.id, ctx.source)
                    && ctx.game.effect_store.entry_life_totals.as_ref()
                        .and_then(|totals| totals.get(&player.id).copied())
                        .unwrap_or_else(|| player.life_for_rules()) <= 13
            })
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter tapped unless a player has 13 or less life".to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterTappedUnlessTwoOrMoreOpponentsMatcher;

impl ReplacementMatcher for ThisWouldEnterTappedUnlessTwoOrMoreOpponentsMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let opponents = ctx
            .game
            .opponents_in_source_range(ctx.controller, ctx.source)
            .count();
        opponents < 2
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter tapped unless you have two or more opponents".to_string()
    }
}

/// "This enters tapped unless <condition>."
///
/// This is a generic ETB replacement that evaluates a `Condition` at the moment
/// the object would enter the battlefield.
#[derive(Debug, Clone, PartialEq)]
pub struct EntersTappedUnlessCondition {
    pub condition: Condition,
    pub display: String,
    /// Authored as "enters tapped if <negated condition>" (presentation only).
    pub if_not_surface: bool,
}

impl EntersTappedUnlessCondition {
    pub fn new(condition: Condition, display: String) -> Self {
        Self { condition, display, if_not_surface: false }
    }

    pub fn with_if_not_surface(mut self, if_not_surface: bool) -> Self {
        self.if_not_surface = if_not_surface;
        self
    }
}

impl StaticAbilityKind for EntersTappedUnlessCondition {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EntersTappedUnlessCondition
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() && self.if_not_surface {
            return format!(
                "{cap_this_perm} enters tapped if {}",
                ironsmith_core::semantic_audit::audited_condition(
                    "EntersTappedUnlessCondition",
                    &Condition::Not(Box::new(self.condition.clone()))
                )
            , cap_this_perm = ironsmith_core::filter_model::cap_this_perm());
        }
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!(
                "{cap_this_perm} enters tapped unless {}",
                ironsmith_core::semantic_audit::audited_condition(
                    "EntersTappedUnlessCondition",
                    &self.condition
                )
            , cap_this_perm = ironsmith_core::filter_model::cap_this_perm());
        }
        self.display.clone()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        // "You may reveal a <quality> card from your hand. If you don't / This
        // enters tapped unless you revealed one or <other condition>": the
        // player decides whether to reveal (CR 701.20), so the hand part is
        // an interactive reveal rather than a silent look at the hand. It is
        // also the only reading every peer can follow when hand cards are
        // hidden (see `game_state::hidden_hand_choices`).
        if let Some((filter, rest)) = split_hand_reveal_condition(&self.condition) {
            // The compiler represents Behold as two matching subtype filters.
            // Unlike an ordinary reveal land, controlling the permanent gives
            // the player another choice, not an automatic exemption.
            let behold = match (&rest, filter.subtypes.as_slice()) {
                (Some(Condition::YouControl(controlled)), [subtype])
                    if !filter.has_explicit_card_noun()
                        && filter == crate::filter::ObjectFilter::default().with_subtype(*subtype)
                        && *controlled == filter.clone().in_zone(crate::zone::Zone::Battlefield) =>
                {
                    Some(*subtype)
                }
                _ => None,
            };
            let action = ReplacementAction::InteractiveRevealCardOrEnterTapped { filter, behold };
            let rest = rest.filter(|_| behold.is_none());
            return Some(match rest {
                None => ReplacementEffect::with_matcher(
                    source,
                    controller,
                    crate::events::zones::matchers::ThisWouldEnterBattlefieldMatcher,
                    action,
                ),
                Some(rest) => ReplacementEffect::with_matcher(
                    source,
                    controller,
                    ThisWouldEnterTappedUnlessConditionMatcher {
                        condition: rest,
                        display: self.display.clone(),
                    },
                    action,
                ),
            });
        }
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterTappedUnlessConditionMatcher {
                condition: self.condition.clone(),
                display: self.display.clone(),
            },
            ReplacementAction::EnterTapped,
        ))
    }

    fn enters_tapped(&self) -> bool {
        // Conditionally enters tapped; replacement determines final state.
        false
    }
}

/// Split "you have a <quality> card in hand [or <rest>]" into the reveal
/// filter and the remaining condition.
fn split_hand_reveal_condition(
    condition: &Condition,
) -> Option<(crate::filter::ObjectFilter, Option<Condition>)> {
    match condition {
        Condition::YouHaveCardInHandMatching(filter) => Some((filter.clone(), None)),
        Condition::Or(left, right) => match (left.as_ref(), right.as_ref()) {
            (Condition::YouHaveCardInHandMatching(filter), rest)
            | (rest, Condition::YouHaveCardInHandMatching(filter)) => {
                Some((filter.clone(), Some(rest.clone())))
            }
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ThisWouldEnterTappedUnlessConditionMatcher {
    condition: Condition,
    display: String,
}

impl ReplacementMatcher for ThisWouldEnterTappedUnlessConditionMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let Some(source) = ctx.source else {
            return false;
        };
        let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
            controller: ctx.controller,
            source,
            defending_player: None,
            attacking_player: None,
            filter_source: None,
            iterated_player: None,
            triggering_event: None,
            trigger_identity: None,
            ability_index: None,
            options: Default::default(),
        };

        // Replacement applies when the "unless" condition is false.
        !crate::condition_eval::evaluate_condition_external(ctx.game, &self.condition, &eval_ctx)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        format!("When this would enter tapped unless {}", self.display)
    }
}

fn matches_this_would_enter_battlefield(
    event: &dyn crate::events::traits::GameEventType,
    ctx: &crate::events::EventContext,
) -> bool {
    let object_id = match event.event_kind() {
        EventKind::ZoneChange => {
            let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
                return false;
            };
            if zone_change.to != Zone::Battlefield {
                return false;
            }
            let Some(&object_id) = zone_change.objects.first() else {
                return false;
            };
            object_id
        }
        EventKind::EnterBattlefield => {
            let Some(etb) = downcast_event::<EnterBattlefieldEvent>(event) else {
                return false;
            };
            etb.object
        }
        _ => return false,
    };

    ctx.source == Some(object_id)
}

/// Bloodthirst N.
///
/// If an opponent was dealt damage this turn, this creature enters
/// the battlefield with N +1/+1 counters on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bloodthirst {
    pub amount: u32,
}

impl Bloodthirst {
    pub const fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for Bloodthirst {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Bloodthirst
    }

    fn display(&self) -> String {
        format!("Bloodthirst {}", self.amount)
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterWithBloodthirstMatcher,
            ReplacementAction::EnterWithCounters {
                counter_kinds_from: None,
                counter_type: CounterType::PlusOnePlusOne,
                count: Value::Fixed(ironsmith_core::quantity::clamp_i32_from_u32(self.amount)),
                count_condition: None,
                otherwise_count: None,
                added_subtypes: Vec::new(),
                added_abilities: Vec::new(),
            },
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ThisWouldEnterWithBloodthirstMatcher;

impl ReplacementMatcher for ThisWouldEnterWithBloodthirstMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        ctx.game.opponents_in_source_range(ctx.controller, ctx.source).any(|player| {
            ctx
                    .game
                    .turn_store
                    .turn_history
                    .player_was_dealt_damage_this_turn(player.id)
        })
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this would enter with bloodthirst counters".to_string()
    }
}

/// Tribute N.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tribute {
    pub amount: u32,
}

impl Tribute {
    pub const fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for Tribute {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Tribute
    }

    fn display(&self) -> String {
        format!("Tribute {}", self.amount)
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterBattlefieldMatcher,
            ReplacementAction::Tribute {
                counter_type: CounterType::PlusOnePlusOne,
                count: self.amount,
                paid_label: "Tribute".to_string(),
            },
        ))
    }
}

/// A rule-derived entry ability. It retains a complete typed model and uses
/// ordinary replacement discovery/application, just like printed entry abilities.
#[derive(Debug, Clone)]
pub struct IntrinsicStartingCounters {
    rule: ironsmith_core::IntrinsicStartingCounter,
    model: super::CompiledStaticAbility,
}
impl IntrinsicStartingCounters {
    pub fn new(rule: ironsmith_core::IntrinsicStartingCounter) -> Self {
        Self { rule, model: super::CompiledStaticAbility::intrinsic_starting_counters(rule) }
    }
}
impl StaticAbilityKind for IntrinsicStartingCounters {
    fn id(&self) -> StaticAbilityId { StaticAbilityId::EnterWithCounters }
    fn display(&self) -> String { self.model.label.clone() }
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> { Some(&self.model) }
    fn intrinsic_starting_counter_rule(&self) -> Option<ironsmith_core::IntrinsicStartingCounter> { Some(self.rule) }
    fn generate_replacement_effect(&self, source: ObjectId, controller: PlayerId) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(source, controller, ThisWouldEnterBattlefieldMatcher,
            ReplacementAction::EnterWithIntrinsicStartingCounters(self.rule)))
    }
}

/// Enters the battlefield with counters.
#[derive(Debug, Clone, PartialEq)]
pub struct EntersWithCounters {
    pub counter_type: CounterType,
    pub count: Value,
}

impl EntersWithCounters {
    pub fn new(counter_type: CounterType, count: Value) -> Self {
        Self {
            counter_type,
            count,
        }
    }
}

impl StaticAbilityKind for EntersWithCounters {
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        Some(super::CompiledStaticAbility::enters_with_counters_value(
            self.counter_type,
            self.count.clone(),
        ))
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterWithCounters
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        let described = super::describe_static_condition(&condition);
        let condition_display = described
            .strip_prefix("as long as ")
            .or_else(|| described.strip_prefix("if "))
            .unwrap_or(&described)
            .to_string();
        Some(StaticAbility::new(EntersWithCountersIfCondition::new(
            self.counter_type,
            self.count.clone(),
            condition,
            condition_display,
        )))
    }

    fn prefers_card_name_subject(&self) -> bool {
        self.count
            .has_surface_hint(ValueSurfaceHint::SourceNameSubject)
    }

    fn display(&self) -> String {
        let counter = self.counter_type.description().into_owned();
        if self
            .count
            .has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter)
        {
            let count = self
                .count
                .clone()
                .without_surface_hint(ValueSurfaceHint::AdditionalEntryCounter);
            if let Value::Fixed(value) = count {
                if value == 1 {
                    return format!(
                        "Enters with an additional {counter} counter on it"
                    );
                }
                let rendered = u32::try_from(value)
                    .ok()
                    .and_then(number_word_u32)
                    .unwrap_or_else(|| value.to_string());
                return format!(
                    "Enters with {rendered} additional {counter} counters on it"
                );
            }
        }
        if let Some(fixed_plus_for_each) =
            describe_fixed_plus_for_each_entry_counters(&self.count, &counter)
        {
            return fixed_plus_for_each;
        }
        if let Some(where_x_value) = enters_with_counters_where_x_value(&self.count) {
            return format!(
                "Enters with X {counter} counters on it, where X is {where_x_value}"
            );
        }
        if self.count.has_surface_hint(ValueSurfaceHint::EqualTo) {
            return format!(
                "Enters with a number of {counter} counters on it equal to {}",
                describe_enters_with_counters_equal_to_value(&self.count)
            );
        }
        if self.count.has_surface_hint(ValueSurfaceHint::ForEach)
            && let Some(text) = describe_enters_with_counters_for_each_value(&self.count, &counter)
        {
            return text;
        }

        match &self.count {
            Value::Fixed(v) => {
                if *v == 1 {
                    let article = match counter.chars().next().map(|ch| ch.to_ascii_lowercase()) {
                        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
                        _ => "a",
                    };
                    format!("Enters with {article} {counter} counter on it")
                } else {
                    let rendered = u32::try_from(*v)
                        .ok()
                        .and_then(number_word_u32)
                        .unwrap_or_else(|| v.to_string());
                    format!("Enters with {rendered} {counter} counters on it")
                }
            }
            Value::X => {
                format!("Enters with X {counter} counters on it")
            }
            Value::ColorsOfManaSpentToCastThisSpell => {
                format!(
                    "Enters with a {counter} counter on it for each color of mana spent to cast it"
                )
            }
            Value::ManaSpentToCastThisSpell => {
                format!(
                    "Enters with a number of {counter} counters on it equal to the amount of mana spent to cast it"
                )
            }
            Value::Count(filter) => {
                if is_revealed_this_way_count_filter(filter) {
                    let article = counter_indefinite_article(&counter);
                    return format!(
                        "Enters with {article} {counter} counter on it for each card revealed this way"
                    );
                }
                let count_filter = describe_enters_with_counters_count_filter(filter);
                format!(
                    "Enters with X {counter} counters on it, where X is the number of {}",
                    count_filter
                )
            }
            Value::CountScaled(filter, scale) => {
                if *scale == 1 && is_revealed_this_way_count_filter(filter) {
                    let article = counter_indefinite_article(&counter);
                    return format!(
                        "Enters with {article} {counter} counter on it for each card revealed this way"
                    );
                }
                let count_filter = describe_enters_with_counters_count_filter(filter);
                if *scale == 1 {
                    format!(
                        "Enters with X {counter} counters on it, where X is the number of {}",
                        count_filter
                    )
                } else {
                    format!(
                        "Enters with X {counter} counters on it, where X is {} times the number of {}",
                        scale, count_filter
                    )
                }
            }
            _ => format!(
                "Enters with {} {counter} counters on it",
                describe_value(&self.count)
            ),
        }
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterBattlefieldMatcher,
            ReplacementAction::EnterWithCounters {
                counter_type: self.counter_type,
                counter_kinds_from: None,
                count: self.count.clone(),
                count_condition: None,
                otherwise_count: None,
                added_subtypes: Vec::new(),
                added_abilities: Vec::new(),
            },
        ))
    }
}

/// Enters the battlefield with the controller's choice of one counter type.
#[derive(Debug, Clone, PartialEq)]
pub struct EntersWithCounterChoice {
    pub counter_types: Vec<CounterType>,
    pub count: Value,
    /// How many different kinds the controller chooses ("your choice of two
    /// different counters on it from among ...", Grimdancer).
    pub kinds: u32,
    /// Applies only when this entry condition holds ("escapes with your
    /// choice of ...", Tizerus Charger).
    pub condition: Option<(Condition, String)>,
}

impl EntersWithCounterChoice {
    pub fn new(counter_types: Vec<CounterType>, count: Value) -> Self {
        Self {
            counter_types,
            count,
            kinds: 1,
            condition: None,
        }
    }

    pub fn with_kinds(mut self, kinds: u32) -> Self {
        self.kinds = kinds.max(1);
        self
    }

    pub fn with_condition(mut self, condition: Condition, display: String) -> Self {
        self.condition = Some((condition, display.trim().to_string()));
        self
    }
}

impl StaticAbilityKind for EntersWithCounterChoice {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterWithCounters
    }

    fn display(&self) -> String {
        let counter_choices = self
            .counter_types
            .iter()
            .map(|counter_type| {
                let counter = counter_type.description();
                let article = match counter.chars().next().map(|ch| ch.to_ascii_lowercase()) {
                    Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
                    _ => "a",
                };
                format!("{article} {counter} counter")
            })
            .collect::<Vec<_>>();
        let choices = match counter_choices.as_slice() {
            [] => "a counter".to_string(),
            [single] => single.clone(),
            [first, second] => format!("{first} or {second}"),
            // "your choice of a +1/+1, first strike, or vigilance counter"
            // (Denry Klin): three or more kinds share one article and noun.
            _ => {
                let names = self
                    .counter_types
                    .iter()
                    .map(|counter_type| counter_type.description().to_string())
                    .collect::<Vec<_>>();
                let (last, head) = names.split_last().expect("three or more kinds");
                let article = match names[0].chars().next().map(|ch| ch.to_ascii_lowercase()) {
                    Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
                    _ => "a",
                };
                format!("{article} {}, or {last} counter", head.join(", "))
            }
        };
        let count_prefix = match &self.count {
            Value::Fixed(1) => String::new(),
            value => format!("{} ", describe_value(value)),
        };
        if self.kinds > 1 {
            let kinds = match self.kinds {
                2 => "two".to_string(),
                3 => "three".to_string(),
                n => n.to_string(),
            };
            let names = self
                .counter_types
                .iter()
                .map(|counter_type| counter_type.description().to_string())
                .collect::<Vec<_>>();
            let among = match names.as_slice() {
                [] => String::new(),
                [single] => single.clone(),
                [first, second] => format!("{first} and {second}"),
                [head @ .., last] => format!("{}, and {last}", head.join(", ")),
            };
            return format!(
                "Enters with your choice of {kinds} different counters on it from among {among}"
            );
        }
        match &self.condition {
            Some((Condition::ThisSpellEscaped, _)) => {
                format!("Escapes with your choice of {count_prefix}{choices} on it")
            }
            Some((_, display)) if !display.is_empty() => format!(
                "Enters with your choice of {count_prefix}{choices} on it if {display}"
            ),
            _ => format!("Enters with your choice of {count_prefix}{choices} on it"),
        }
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        let action = ReplacementAction::EnterWithCounterChoice {
            counter_types: self.counter_types.clone(),
            count: self.count.clone(),
            kinds: self.kinds,
        };
        if let Some((condition, condition_display)) = &self.condition {
            return Some(ReplacementEffect::with_matcher(
                source,
                controller,
                ThisWouldEnterWithCountersIfConditionMatcher {
                    condition: condition.clone(),
                    condition_display: condition_display.clone(),
                },
                action,
            ));
        }
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterBattlefieldMatcher,
            action,
        ))
    }
}

/// Enters the battlefield with counters if a condition is true.
#[derive(Debug, Clone, PartialEq)]
pub struct EntersWithCountersIfCondition {
    pub counter_type: CounterType,
    pub count: Value,
    pub condition: Condition,
    pub condition_display: String,
    pub added_abilities: Vec<Ability>,
}

impl EntersWithCountersIfCondition {
    pub fn new(
        counter_type: CounterType,
        count: Value,
        condition: Condition,
        condition_display: String,
    ) -> Self {
        Self::new_with_abilities(
            counter_type,
            count,
            condition,
            condition_display,
            Vec::new(),
        )
    }

    pub fn new_with_abilities(
        counter_type: CounterType,
        count: Value,
        condition: Condition,
        condition_display: String,
        added_abilities: Vec<Ability>,
    ) -> Self {
        Self {
            counter_type,
            count,
            condition,
            condition_display: condition_display.trim().to_string(),
            added_abilities,
        }
    }
}

impl StaticAbilityKind for EntersWithCountersIfCondition {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterWithCountersIfCondition
    }

    fn display(&self) -> String {
        let mut base = EntersWithCounters::new(self.counter_type, self.count.clone()).display();
        if self.condition == Condition::ThisSpellEscaped
            && self.added_abilities.is_empty()
            && let Some(rest) = base.strip_prefix("Enters with ")
        {
            return format!("Escapes with {rest}");
        }
        if !self.added_abilities.is_empty() {
            let ability_text = self
                .added_abilities
                .iter()
                .filter_map(entered_ability_display)
                .collect::<Vec<_>>()
                .join(" and ");
            if !ability_text.is_empty() {
                let addition = format!(" and with {ability_text}");
                if let Some((head, where_clause)) = base.split_once(", where X is ") {
                    base = format!("{head}{addition}, where X is {where_clause}");
                } else {
                    base.push_str(&addition);
                }
            }
        }
        let condition = self.condition_display.trim();
        if condition.is_empty() {
            base
        } else {
            format!("{base} if {condition}")
        }
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ThisWouldEnterWithCountersIfConditionMatcher {
                condition: self.condition.clone(),
                condition_display: self.condition_display.clone(),
            },
            ReplacementAction::EnterWithCounters {
                counter_type: self.counter_type,
                counter_kinds_from: None,
                count: self.count.clone(),
                count_condition: None,
                otherwise_count: None,
                added_subtypes: Vec::new(),
                added_abilities: self.added_abilities.clone(),
            },
        ))
    }
}

fn entered_ability_display(ability: &Ability) -> Option<String> {
    match &ability.kind {
        AbilityKind::Static(static_ability) => Some(static_ability.display().to_ascii_lowercase()),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ThisWouldEnterWithCountersIfConditionMatcher {
    condition: Condition,
    condition_display: String,
}

impl ReplacementMatcher for ThisWouldEnterWithCountersIfConditionMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange | crate::events::EventKind::EnterBattlefield)
    }


    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn crate::events::traits::GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if !matches_this_would_enter_battlefield(event, ctx) {
            return false;
        }

        let Some(source) = ctx.source else {
            return false;
        };
        let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
            controller: ctx.controller,
            source,
            defending_player: None,
            attacking_player: None,
            filter_source: None,
            iterated_player: None,
            triggering_event: None,
            trigger_identity: None,
            ability_index: None,
            options: Default::default(),
        };

        crate::condition_eval::evaluate_condition_external(ctx.game, &self.condition, &eval_ctx)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        let condition = self.condition_display.trim();
        if condition.is_empty() {
            "When this would enter with counters".to_string()
        } else {
            format!("When this would enter with counters if {condition}")
        }
    }
}

/// If this would be put into a graveyard from anywhere, reveal it and shuffle
/// it into its owner's library instead (Darksteel Colossus, Nexus of Fate).
///
/// The replaced event keeps its provenance (a discarded or milled card is
/// still discarded/milled); the card moves to its owner's library, is
/// revealed, and that library is shuffled through the canonical shuffle path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShuffleIntoLibraryFromGraveyard;

impl StaticAbilityKind for ShuffleIntoLibraryFromGraveyard {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ShuffleIntoLibraryFromGraveyard
    }

    fn display(&self) -> String {
        "If this would be put into a graveyard from anywhere, reveal this and shuffle it into its owner's library instead".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(self_shuffle_into_library_replacement(
            source,
            controller,
            crate::zone::Zone::Graveyard,
            true,
        ))
    }
}

/// "If this would be put into <zone> from anywhere, [reveal this and]
/// shuffle it into its owner's library instead": the source moves to its
/// owner's library instead, is optionally revealed, and that library is
/// shuffled through the canonical shuffle path.
pub(crate) fn self_shuffle_into_library_replacement(
    source: ObjectId,
    controller: PlayerId,
    to_zone: crate::zone::Zone,
    reveal: bool,
) -> ReplacementEffect {
    let tag = crate::tag::TagKey::from(crate::tag::ZONE_REPLACEMENT_OBJECT_TAG);
    let mut effects = Vec::new();
    if reveal {
        effects.push(crate::effect::Effect::new(crate::effects::RevealTaggedEffect::new(
            tag.clone(),
        )));
    }
    effects.push(crate::effect::Effect::new(crate::effects::ShuffleLibraryEffect::new(
        crate::target::PlayerFilter::OwnerOf(ironsmith_core::ObjectRef::Tagged(tag)),
    )));
    let mut effect =
        ZoneReplacementSpec::new(ObjectFilter::specific(source), crate::zone::Zone::Library)
            .to_zone(to_zone)
            .build(source, controller);
    effect.replacement = ReplacementAction::MoveToZoneThen {
        zone: crate::zone::Zone::Library,
        effects,
    };
    effect
}

/// The rules text of [`self_shuffle_into_library_replacement`].
pub(crate) fn self_shuffle_into_library_display(to_zone: crate::zone::Zone, reveal: bool) -> String {
    let zone = match to_zone {
        crate::zone::Zone::Graveyard => "a graveyard",
        crate::zone::Zone::Exile => "exile",
        crate::zone::Zone::Hand => "a hand",
        crate::zone::Zone::Battlefield => "the battlefield",
        crate::zone::Zone::Library => "a library",
        crate::zone::Zone::Stack => "the stack",
        crate::zone::Zone::Command => "the command zone",
        #[allow(unreachable_patterns)]
        _ => "another zone",
    };
    let reveal = if reveal { "reveal this and " } else { "" };
    format!("If this would be put into {zone} from anywhere, {reveal}shuffle it into its owner's library instead")
}

/// All permanents enter the battlefield tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AllPermanentsEnterTapped;

impl StaticAbilityKind for AllPermanentsEnterTapped {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AllPermanentsEnterTapped
    }

    fn display(&self) -> String {
        "Permanents enter tapped".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            WouldEnterBattlefieldMatcher::any(),
            ReplacementAction::EnterTapped,
        ))
    }
}

/// Generic static mana-spend permission.
#[derive(Debug, Clone, PartialEq)]
pub struct ManaSpendPermissionAbility {
    pub permission: crate::effect::ManaSpendPermission,
    pub display: String,
}

impl ManaSpendPermissionAbility {
    pub fn new(permission: crate::effect::ManaSpendPermission, display: String) -> Self {
        Self {
            permission,
            display,
        }
    }
}

impl StaticAbilityKind for ManaSpendPermissionAbility {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ManaSpendPermission
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ManaSpendPermissionAbility", &self.display, self)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        game.effect_store.mana_spend_effects.permissions.push(
            crate::game_state::ActiveManaSpendPermission {
                play_permission_identities: None,
                permission: self.permission.clone(),
                controller,
                source: crate::game_state::ManaSpendPermissionSource::StaticAbilityOf {
                    source_id: source,
                },
            },
        );
    }
}

/// "Damage isn't removed from this creature during cleanup steps."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageNotRemovedDuringCleanup;

impl StaticAbilityKind for DamageNotRemovedDuringCleanup {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DamageNotRemovedDuringCleanup
    }

    fn display(&self) -> String {
        "Damage isn't removed from this creature during cleanup steps.".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, _controller: PlayerId) {
        game.keep_damage_marked(source);
    }
}

/// "As this enters, choose a color other than [color]."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseColorAsEnters {
    pub excluded: Option<Color>,
    pub display: String,
    /// Number of different colors chosen ("choose two colors").
    pub count: u32,
}

impl ChooseColorAsEnters {
    pub fn new(excluded: Option<Color>, display: String) -> Self {
        Self {
            excluded,
            display,
            count: 1,
        }
    }

    pub fn with_count(mut self, count: u32) -> Self {
        self.count = count.max(1);
        self
    }
}

impl StaticAbilityKind for ChooseColorAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseColorAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ChooseColorAsEnters", &self.display, self)
    }

    fn color_choice_as_enters(&self) -> Option<ChooseColorAsEntersSpec> {
        Some(ChooseColorAsEntersSpec {
            excluded: self.excluded,
            count: self.count,
        })
    }
}

/// "As this becomes attached, choose a color."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseColorAsBecomesAttached {
    pub display: String,
}

impl ChooseColorAsBecomesAttached {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for ChooseColorAsBecomesAttached {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseColorAsBecomesAttached
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "As this Equipment becomes attached to a creature, choose a color".to_string();
        }
        self.display.clone()
    }

    fn color_choice_as_becomes_attached(&self) -> Option<ChooseColorAsBecomesAttachedSpec> {
        Some(ChooseColorAsBecomesAttachedSpec)
    }
}

/// "As this enters, choose a player."
#[derive(Debug, Clone, PartialEq)]
pub struct ChoosePlayerAsEnters {
    pub filter: crate::target::PlayerFilter,
    pub display: String,
    /// Number of different players chosen ("choose two players").
    pub count: u32,
}

impl ChoosePlayerAsEnters {
    pub fn new(filter: crate::target::PlayerFilter, display: String) -> Self {
        Self {
            filter,
            display,
            count: 1,
        }
    }
}

impl StaticAbilityKind for ChoosePlayerAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChoosePlayerAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ChoosePlayerAsEnters", &self.display, self)
    }

    fn player_choice_as_enters(&self) -> Option<ChoosePlayerAsEntersSpec> {
        Some(ChoosePlayerAsEntersSpec {
            filter: self.filter.clone(),
            count: self.count,
        })
    }
}

/// "As this enters, note your life total."
#[derive(Debug, Clone, PartialEq)]
pub struct NoteLifeTotalAsEnters {
    pub display: String,
}

impl NoteLifeTotalAsEnters {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for NoteLifeTotalAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::NoteLifeTotalAsEnters
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("As {this_perm} enters, note your life total", this_perm = ironsmith_core::filter_model::this_perm()).to_string();
        }
        self.display.clone()
    }

    fn life_total_note_as_enters(&self) -> Option<NoteLifeTotalAsEntersSpec> {
        Some(NoteLifeTotalAsEntersSpec)
    }
}

/// "As this enters, discard your hand."
#[derive(Debug, Clone, PartialEq)]
pub struct DiscardHandAsEnters {
    pub display: String,
}

impl DiscardHandAsEnters {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for DiscardHandAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DiscardHandAsEnters
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("As {this_perm} enters, discard your hand", this_perm = ironsmith_core::filter_model::this_perm()).to_string();
        }
        self.display.clone()
    }
}

/// "As this enters, you may reveal cards from your hand."
#[derive(Debug, Clone, PartialEq)]
pub struct RevealFromHandAsEnters {
    pub filter: ObjectFilter,
    pub count: crate::ChoiceCount,
    pub optional: bool,
    pub display: String,
}

impl RevealFromHandAsEnters {
    pub fn new(
        filter: ObjectFilter,
        count: crate::ChoiceCount,
        optional: bool,
        display: String,
    ) -> Self {
        Self {
            filter,
            count,
            optional,
            display,
        }
    }
}

impl StaticAbilityKind for RevealFromHandAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RevealFromHandAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("RevealFromHandAsEnters", &self.display, self)
    }

    fn reveal_from_hand_as_enters(&self) -> Option<RevealFromHandAsEntersSpec> {
        Some(RevealFromHandAsEntersSpec {
            filter: self.filter.clone(),
            count: self.count,
            optional: self.optional,
        })
    }
}

/// "As this enters, choose a card name."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseCardNameAsEnters {
    pub display: String,
    pub reveal_opponents_hands: bool,
    pub require_nonland_from_revealed_opponents: bool,
    pub opponent_also_chooses: bool,
    pub exclude_basic_land_names: bool,
}

impl ChooseCardNameAsEnters {
    pub fn new(display: String) -> Self {
        Self::with_spec(display, ChooseCardNameAsEntersSpec::default())
    }

    pub fn with_spec(display: String, spec: ChooseCardNameAsEntersSpec) -> Self {
        Self {
            display,
            reveal_opponents_hands: spec.reveal_opponents_hands,
            require_nonland_from_revealed_opponents: spec.require_nonland_from_revealed_opponents,
            opponent_also_chooses: spec.opponent_also_chooses,
            exclude_basic_land_names: spec.exclude_basic_land_names,
        }
    }
}

impl StaticAbilityKind for ChooseCardNameAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseCardNameAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ChooseCardNameAsEnters", &self.display, self)
    }

    fn card_name_choice_as_enters(&self) -> Option<ChooseCardNameAsEntersSpec> {
        Some(ChooseCardNameAsEntersSpec {
            reveal_opponents_hands: self.reveal_opponents_hands,
            require_nonland_from_revealed_opponents: self.require_nonland_from_revealed_opponents,
            opponent_also_chooses: self.opponent_also_chooses,
            exclude_basic_land_names: self.exclude_basic_land_names,
        })
    }
}

/// "As this Aura enters, choose a basic land type."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseBasicLandTypeAsEnters {
    pub display: String,
}

impl ChooseBasicLandTypeAsEnters {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for ChooseBasicLandTypeAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseBasicLandTypeAsEnters
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("As {this_perm} enters, choose a basic land type", this_perm = ironsmith_core::filter_model::this_perm()).to_string();
        }
        self.display.clone()
    }

    fn basic_land_type_choice_as_enters(&self) -> Option<ChooseBasicLandTypeAsEntersSpec> {
        Some(ChooseBasicLandTypeAsEntersSpec)
    }
}

/// "As this enters, choose a land type."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseLandTypeAsEnters {
    pub display: String,
}

impl ChooseLandTypeAsEnters {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for ChooseLandTypeAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseLandTypeAsEnters
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("As {this_perm} enters, choose a land type", this_perm = ironsmith_core::filter_model::this_perm()).to_string();
        }
        self.display.clone()
    }

    fn land_type_choice_as_enters(&self) -> Option<ChooseLandTypeAsEntersSpec> {
        Some(ChooseLandTypeAsEntersSpec)
    }
}

/// "As this enters, choose a creature type."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseCreatureTypeAsEnters {
    pub display: String,
}

impl ChooseCreatureTypeAsEnters {
    pub fn new(display: String) -> Self {
        Self { display }
    }
}

impl StaticAbilityKind for ChooseCreatureTypeAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseCreatureTypeAsEnters
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("As {this_perm} enters, choose a creature type", this_perm = ironsmith_core::filter_model::this_perm()).to_string();
        }
        self.display.clone()
    }

    fn creature_type_choice_as_enters(&self) -> Option<ChooseCreatureTypeAsEntersSpec> {
        Some(ChooseCreatureTypeAsEntersSpec)
    }
}

/// "As this enters, choose <A> or <B>."
#[derive(Debug, Clone, PartialEq)]
pub struct ChooseNamedOptionAsEnters {
    pub options: Vec<String>,
    pub display: String,
    pub at_random: bool,
    /// Every player chooses; see [`ChooseNamedOptionAsEntersSpec::each_player`].
    pub each_player: bool,
}

impl ChooseNamedOptionAsEnters {
    pub fn new(options: Vec<String>, display: String) -> Self {
        Self {
            options,
            display,
            at_random: false,
            each_player: false,
        }
    }

    /// "each player chooses <A> or <B>": every player chooses.
    pub fn each_player(mut self) -> Self {
        self.each_player = true;
        self
    }

    /// "choose 2, 3, or 4 at random": the game picks the option.
    pub fn at_random(mut self) -> Self {
        self.at_random = true;
        self
    }
}

impl StaticAbilityKind for ChooseNamedOptionAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChooseNamedOptionAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ChooseNamedOptionAsEnters", &self.display, self)
    }

    fn named_option_choice_as_enters(&self) -> Option<ChooseNamedOptionAsEntersSpec> {
        Some(ChooseNamedOptionAsEntersSpec {
            options: self.options.clone(),
            at_random: self.at_random,
            each_player: self.each_player,
        })
    }
}

/// "As this enters or is turned face up, choose a power/toughness."
#[derive(Debug, Clone, PartialEq)]
pub struct ChoosePowerToughnessAsEntersOrTurnsFaceUp {
    pub options: Vec<PowerToughnessChoiceOption>,
    pub display: String,
}

impl ChoosePowerToughnessAsEntersOrTurnsFaceUp {
    pub fn new(options: Vec<(i32, i32)>, display: String) -> Self {
        let options = options
            .into_iter()
            .map(|(power, toughness)| PowerToughnessChoiceOption::new(power, toughness))
            .collect();
        Self { options, display }
    }

    pub fn new_with_options(options: Vec<PowerToughnessChoiceOption>, display: String) -> Self {
        Self { options, display }
    }
}

impl StaticAbilityKind for ChoosePowerToughnessAsEntersOrTurnsFaceUp {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ChoosePowerToughnessAsEntersOrTurnsFaceUp
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ChoosePowerToughnessAsEntersOrTurnsFaceUp", &self.display, self)
    }

    fn power_toughness_choice_as_enters_or_turns_face_up(
        &self,
    ) -> Option<ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec> {
        Some(ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec {
            options: self.options.clone(),
            at_random: false,
        })
    }
}

/// "You may have this enter tapped as a copy of ..."
#[derive(Debug, Clone, PartialEq)]
pub struct EnterAsCopyAsEnters {
    pub spec: EnterAsCopyAsEntersSpec,
    pub display: String,
}

impl EnterAsCopyAsEnters {
    pub fn new(spec: EnterAsCopyAsEntersSpec, display: String) -> Self {
        Self { spec, display }
    }
}

impl StaticAbilityKind for EnterAsCopyAsEnters {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterAsCopyAsEnters
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("EnterAsCopyAsEnters", &self.display, self)
    }

    fn enter_as_copy_as_enters(&self) -> Option<&EnterAsCopyAsEntersSpec> {
        Some(&self.spec)
    }
}

/// "All damage that would be dealt to you and other permanents you control is dealt to this creature instead."
#[derive(Debug, Clone, PartialEq)]
pub struct RedirectDamageToSource {
    pub player_filter: PlayerFilter,
    pub object_filter: ObjectFilter,
    pub display: String,
}

impl RedirectDamageToSource {
    pub fn new(player_filter: PlayerFilter, object_filter: ObjectFilter, display: String) -> Self {
        Self {
            player_filter,
            object_filter,
            display,
        }
    }
}

impl StaticAbilityKind for RedirectDamageToSource {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RedirectDamageToSource
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("All damage that would be dealt to {} and {} is dealt to {this_perm} instead", ironsmith_core::semantic_audit::humanize_variant(&self.player_filter), self.object_filter.description(), this_perm = ironsmith_core::filter_model::this_perm());
        }
        self.display.clone()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToPlayerOrObjectMatcher::new(
                self.player_filter.clone(),
                self.object_filter.clone(),
            ),
            ReplacementAction::Redirect {
                // `ToSource` denotes the incoming damage event's source.
                // This replacement instead names the permanent bearing the
                // static ability, captured when its replacement is generated.
                target: RedirectTarget::ToObject(source),
                which: RedirectWhich::First,
            },
        ))
    }
}

/// "Prevent all damage that would be dealt to and dealt by this permanent."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageDealtToAndByThisPermanent;

impl StaticAbilityKind for PreventAllDamageDealtToAndByThisPermanent {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageDealtToAndByThisPermanent
    }

    fn display(&self) -> String {
        format!("Prevent all damage that would be dealt to and dealt by {this_perm}.", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
    }

    fn recipient_reading(&self, recipient: &str, _singular: bool) -> Option<super::RecipientReading> {
        Some(super::RecipientReading {
            sentence: format!(
                "Prevent all damage that would be dealt to and dealt by {}",
                super::RecipientReading::mid_sentence(recipient)
            ),
            subject_led: false,
        })
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToOrFromSelfMatcher::new(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all damage that would be dealt by this permanent."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageDealtByThisPermanent;

impl StaticAbilityKind for PreventAllDamageDealtByThisPermanent {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageDealtByThisPermanent
    }

    fn display(&self) -> String {
        format!("Prevent all damage that would be dealt by {this_perm}.", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageFromSelfMatcher::new(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all combat damage that would be dealt by this permanent."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllCombatDamageDealtByThisPermanent;

impl StaticAbilityKind for PreventAllCombatDamageDealtByThisPermanent {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllCombatDamageDealtByThisPermanent
    }

    fn display(&self) -> String {
        format!("Prevent all combat damage that would be dealt by {this_perm}.", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageFromSelfCombatMatcher::new(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all damage that would be dealt to creatures."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageDealtToCreatures;

impl StaticAbilityKind for PreventAllDamageDealtToCreatures {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageDealtToCreatures
    }

    fn display(&self) -> String {
        "Prevent all damage that would be dealt to creatures.".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToObjectMatcher::to_creature(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all combat damage that would be dealt to this creature."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllCombatDamageToSelf;

impl StaticAbilityKind for PreventAllCombatDamageToSelf {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllCombatDamageToSelf
    }

    fn display(&self) -> String {
        "Prevent all combat damage that would be dealt to this creature.".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToSelfCombatMatcher::new(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all combat damage that would be dealt to [matching permanents]."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventAllCombatDamageToPermanentsMatching {
    pub filter: ObjectFilter,
}

impl PreventAllCombatDamageToPermanentsMatching {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for PreventAllCombatDamageToPermanentsMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllCombatDamageToPermanentsMatching
    }

    fn display(&self) -> String {
        format!(
            "Prevent all combat damage that would be dealt to {}.",
            pluralize_filter_description(&self.filter.description())
        )
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            PreventableCombatDamageToObjectMatcher::new(self.filter.clone()),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all combat damage that would be dealt to and dealt by
/// [matching permanents]." (Ghostly Possession)
#[derive(Debug, Clone, PartialEq)]
pub struct PreventAllCombatDamageToAndByPermanentsMatching {
    pub filter: ObjectFilter,
}

impl PreventAllCombatDamageToAndByPermanentsMatching {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for PreventAllCombatDamageToAndByPermanentsMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllCombatDamageToAndByPermanentsMatching
    }

    fn display(&self) -> String {
        let description = self.filter.description();
        // A class of permanents reads in the plural ("creatures you
        // control"); a definite one keeps its noun ("enchanted creature").
        let subject = if description.starts_with("a ") || description.starts_with("an ") {
            pluralize_filter_description(&description)
        } else {
            description
        };
        format!("Prevent all combat damage that would be dealt to and dealt by {subject}.")
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            PreventableCombatDamageToOrByObjectMatcher {
                to: PreventableCombatDamageToObjectMatcher::new(self.filter.clone()),
                by: crate::events::damage::matchers::DamageFromSourceMatcher::new(self.filter.clone()),
            },
            ReplacementAction::PreventDamage,
        ))
    }
}

/// Preventable combat damage dealt to, or dealt by, a matching object.
#[derive(Debug, Clone)]
struct PreventableCombatDamageToOrByObjectMatcher {
    to: PreventableCombatDamageToObjectMatcher,
    by: crate::events::damage::matchers::DamageFromSourceMatcher,
}

impl ReplacementMatcher for PreventableCombatDamageToOrByObjectMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::Damage)
    }

    fn ignores_event_amount(&self) -> bool {
        self.to.ignores_event_amount() && self.by.ignores_event_amount()
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if self.to.matches_prepared_event(event, ctx) {
            return true;
        }
        let Some(damage) = downcast_event::<DamageEvent>(event) else {
            return false;
        };
        damage.is_combat && !damage.is_unpreventable && self.by.matches_prepared_event(event, ctx)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When preventable combat damage would be dealt to or by a matching permanent".to_string()
    }
}

/// "Prevent all noncombat damage that would be dealt to [matching permanents]."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventAllNoncombatDamageToPermanentsMatching {
    pub filter: ObjectFilter,
}

impl PreventAllNoncombatDamageToPermanentsMatching {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for PreventAllNoncombatDamageToPermanentsMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllNoncombatDamageToPermanentsMatching
    }

    fn display(&self) -> String {
        // The permanent this source is attached to is one object
        // ("equipped creature"), not a class to pluralize.
        let attached_host = self
            .filter
            .with_attached_object
            .as_deref()
            .is_some_and(|attached| attached.source);
        let recipient = if attached_host {
            self.filter.description()
        } else {
            pluralize_filter_description(&self.filter.description())
        };
        format!("Prevent all noncombat damage that would be dealt to {recipient}.")
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            PreventableNoncombatDamageToObjectMatcher::new(self.filter.clone()),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all damage that would be dealt to attacking creatures you control."
/// (Iroas, God of Victory)
#[derive(Debug, Clone, PartialEq)]
pub struct PreventAllDamageToPermanentsMatching {
    pub filter: ObjectFilter,
}

impl PreventAllDamageToPermanentsMatching {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for PreventAllDamageToPermanentsMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageToPermanentsMatching
    }

    fn display(&self) -> String {
        format!(
            "Prevent all damage that would be dealt to {}.",
            pluralize_filter_description(&self.filter.description())
        )
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            PreventableAnyDamageToObjectMatcher {
                combat: PreventableCombatDamageToObjectMatcher::new(self.filter.clone()),
                noncombat: PreventableNoncombatDamageToObjectMatcher::new(self.filter.clone()),
            },
            ReplacementAction::PreventDamage,
        ))
    }
}

/// Combat or noncombat damage that could be prevented, dealt to a matching object.
#[derive(Debug, Clone)]
struct PreventableAnyDamageToObjectMatcher {
    combat: PreventableCombatDamageToObjectMatcher,
    noncombat: PreventableNoncombatDamageToObjectMatcher,
}

impl ReplacementMatcher for PreventableAnyDamageToObjectMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::Damage)
    }

    fn ignores_event_amount(&self) -> bool {
        self.combat.ignores_event_amount() && self.noncombat.ignores_event_amount()
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        self.combat.matches_prepared_event(event, ctx) || self.noncombat.matches_prepared_event(event, ctx)
    }

    fn display(&self) -> String {
        "When preventable damage would be dealt to a matching permanent".to_string()
    }
}

/// "Prevent all damage that would be dealt to this creature."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageToSelf;

impl StaticAbilityKind for PreventAllDamageToSelf {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageToSelf
    }

    fn display(&self) -> String {
        "Prevent all damage that would be dealt to this creature.".to_string()
    }

    fn recipient_reading(&self, recipient: &str, _singular: bool) -> Option<super::RecipientReading> {
        Some(super::RecipientReading {
            sentence: format!(
                "Prevent all damage that would be dealt to {}",
                super::RecipientReading::mid_sentence(recipient)
            ),
            subject_led: false,
        })
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToSelfMatcher::new(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "Prevent all damage that would be dealt to this creature by creatures."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreventAllDamageToSelfByCreatures;

impl StaticAbilityKind for PreventAllDamageToSelfByCreatures {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageToSelfByCreatures
    }

    fn display(&self) -> String {
        "Prevent all damage that would be dealt to this creature by creatures.".to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToSelfFromSourceFilterMatcher::from_creature(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// Prevent damage to this permanent from sources matching a typed filter and
/// optional combat relation.
#[derive(Debug, Clone, PartialEq)]
pub struct PreventAllDamageToSelfFromSourcesMatching {
    pub spec: ironsmith_core::PreventAllDamageToSelfFromSourcesMatchingSpec,
}

impl PreventAllDamageToSelfFromSourcesMatching {
    pub fn new(spec: ironsmith_core::PreventAllDamageToSelfFromSourcesMatchingSpec) -> Self {
        Self { spec }
    }
}

impl StaticAbilityKind for PreventAllDamageToSelfFromSourcesMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllDamageToSelfFromSourcesMatching
    }

    fn display(&self) -> String {
        self.spec.display.clone()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToSelfFromSourceFilterMatcher::with_constraints(
                self.spec.source_filter.clone(),
                self.spec.combat_only,
                self.spec.source_relation,
            ),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// "If a matching source would deal damage to you, prevent N of that damage."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventDamageToYouFromSourceFilter {
    pub amount: u32,
    pub source_filter: ObjectFilter,
    pub display: String,
}

impl PreventDamageToYouFromSourceFilter {
    pub fn new(amount: u32, source_filter: ObjectFilter, display: impl Into<String>) -> Self {
        Self {
            amount,
            source_filter,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for PreventDamageToYouFromSourceFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventDamageToYouFromSourceFilter
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("PreventDamageToYouFromSourceFilter", &self.display, self)
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageFromSourceToPlayerMatcher::to_you(self.source_filter.clone()),
            ReplacementAction::PreventDamageAmount(self.amount),
        ))
    }
}

/// "If damage would be dealt to this creature, prevent that damage.
/// Remove N <counter> counter(s) from this creature."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventDamageToSelfRemoveCounter {
    pub counter_type: CounterType,
    pub amount: Value,
    pub follow_up: Option<ironsmith_core::CounterRemovalFollowUp>,
    pub one_damage_per_counter: bool,
    pub surface: ironsmith_core::CounterRemovalPreventionSurface,
}

impl PreventDamageToSelfRemoveCounter {
    pub fn new(counter_type: CounterType, amount: impl Into<Value>) -> Self {
        Self::new_with_follow_up(counter_type, amount, None)
    }

    pub fn new_with_follow_up(
        counter_type: CounterType,
        amount: impl Into<Value>,
        follow_up: Option<ironsmith_core::CounterRemovalFollowUp>,
    ) -> Self {
        Self {
            counter_type,
            amount: amount.into(),
            follow_up,
            one_damage_per_counter: false,
            surface: ironsmith_core::CounterRemovalPreventionSurface::Conjoined,
        }
    }

    pub fn new_one_damage_per_counter(counter_type: CounterType) -> Self {
        Self {
            counter_type,
            amount: Value::EventValue(EventValueSpec::Amount),
            follow_up: None,
            one_damage_per_counter: true,
            surface: ironsmith_core::CounterRemovalPreventionSurface::Conjoined,
        }
    }

    pub fn with_surface(
        mut self,
        surface: ironsmith_core::CounterRemovalPreventionSurface,
    ) -> Self {
        self.surface = surface;
        self
    }
}

impl StaticAbilityKind for PreventDamageToSelfRemoveCounter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventDamageToSelfRemoveCounter
    }

    fn display(&self) -> String {
        let counter = self.counter_type.description().into_owned();
        let (amount_word, suffix) = match &self.amount {
            Value::Fixed(amount) => {
                let rendered = u32::try_from(*amount)
                    .ok()
                    .and_then(number_word_u32)
                    .unwrap_or_else(|| amount.to_string());
                (rendered, if *amount == 1 { "" } else { "s" })
            }
            Value::EventValue(EventValueSpec::Amount) => ("that many".to_string(), "s"),
            amount => (describe_value(amount), "s"),
        };
        // "..., prevent that damage, remove that many +1/+1 counters from it,
        // then give each player a rad counter for each +1/+1 counter removed
        // this way" (Bloatfly Swarm): the follow-up closes one serial sentence.
        if let Some(ironsmith_core::CounterRemovalFollowUp::EachPlayerGetsCounters {
            counter_type: gained_type,
            counters_per_removed,
        }) = self.follow_up
        {
            let gained = gained_type.description();
            let gained_amount = if counters_per_removed == 1 {
                "a".to_string()
            } else {
                number_word_u32(counters_per_removed)
                    .unwrap_or_else(|| counters_per_removed.to_string())
            };
            let gained_plural = if counters_per_removed == 1 { "" } else { "s" };
            let amount_word = if matches!(&self.amount, Value::Fixed(1)) {
                "a"
            } else {
                amount_word.as_str()
            };
            return format!(
                "If damage would be dealt to this creature, prevent that damage, remove {amount_word} {counter} counter{suffix} from it, then give each player {gained_amount} {gained} counter{gained_plural} for each {counter} counter removed this way."
            );
        }
        let mut display = match self.surface {
            // A single counter reads with the article: "remove a +1/+1
            // counter from it" (Unbreathing Horde, Oathsworn Knight).
            ironsmith_core::CounterRemovalPreventionSurface::Conjoined => format!(
                "If damage would be dealt to this creature, prevent that damage and remove {} {counter} counter{suffix} from it.",
                if matches!(&self.amount, Value::Fixed(1)) { "a" } else { amount_word.as_str() }
            ),
            ironsmith_core::CounterRemovalPreventionSurface::SeparateSentences => {
                let amount_word = if matches!(&self.amount, Value::Fixed(1)) {
                    "a"
                } else {
                    amount_word.as_str()
                };
                format!(
                    "If damage would be dealt to this creature, prevent that damage. Remove {amount_word} {counter} counter{suffix} from this creature."
                )
            }
        };
        if let Some(ironsmith_core::CounterRemovalFollowUp::EachPlayerGetsCounters {
            counter_type,
            counters_per_removed,
        }) = self.follow_up
        {
            let gained = counter_type.description();
            let amount = number_word_u32(counters_per_removed)
                .unwrap_or_else(|| counters_per_removed.to_string());
            let article_or_amount = if counters_per_removed == 1 {
                "a".to_string()
            } else {
                amount
            };
            let plural = if counters_per_removed == 1 { "" } else { "s" };
            display.push_str(&format!(
                " Then give each player {article_or_amount} {gained} counter{plural} for each {counter} counter removed this way."
            ));
        }
        display
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        if self.one_damage_per_counter {
            return Some(ReplacementEffect::with_matcher(
                source,
                controller,
                crate::events::DamageToSelfMatcher::new(),
                ReplacementAction::PreventDamageByRemovingSourceCounters {
                    counter_type: self.counter_type,
                },
            ));
        }
        let mut effects = vec![Effect::remove_counters(
            self.counter_type,
            self.amount.clone(),
            ChooseSpec::Source,
        )];
        if let Some(ironsmith_core::CounterRemovalFollowUp::EachPlayerGetsCounters {
            counter_type,
            counters_per_removed,
        }) = self.follow_up
        {
            const REMOVED_COUNTER_COUNT_EFFECT_ID: u32 = 0;
            let remove_effect = effects.remove(0);
            effects.push(Effect::with_id(
                REMOVED_COUNTER_COUNT_EFFECT_ID,
                remove_effect,
            ));
            let removed_count =
                Value::EffectValue(crate::effect::EffectId(REMOVED_COUNTER_COUNT_EFFECT_ID));
            let count = if counters_per_removed == 1 {
                removed_count
            } else {
                Value::Scaled(Box::new(removed_count), ironsmith_core::quantity::clamp_i32_from_u32(counters_per_removed))
            };
            effects.push(Effect::for_players(
                crate::target::PlayerFilter::Any,
                vec![Effect::new(crate::effects::PlayerCountersEffect::new(
                    counter_type,
                    count,
                    crate::target::PlayerFilter::IteratedPlayer,
                ))],
            ));
        }
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToSelfMatcher::new(),
            ReplacementAction::PreventDamageThenFromProposedAmount(effects),
        ))
    }
}

/// "If damage would be dealt to this creature, put that many +1/+1 counters on it instead."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventDamageToSelfPutCountersInstead {
    pub counter_type: CounterType,
    pub display: String,
}

impl PreventDamageToSelfPutCountersInstead {
    pub fn new(counter_type: CounterType, display: impl Into<String>) -> Self {
        Self {
            counter_type,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for PreventDamageToSelfPutCountersInstead {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventDamageToSelfPutCountersInstead
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("PreventDamageToSelfPutCountersInstead", &self.display, self)
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToSelfMatcher::new(),
            ReplacementAction::Instead(vec![Effect::put_counters_on_source(
                self.counter_type,
                Value::EventValue(EventValueSpec::Amount),
            )]),
        ))
    }
}

/// "If damage would be dealt to this creature, instead that damage is dealt,
/// but all other damage already dealt to it is healed." The same damage event
/// proceeds unchanged after the recipient's marked damage is removed.
#[derive(Debug, Clone, PartialEq)]
pub struct HealDamageBeforeDamageToSelf {
    pub display: String,
}

impl HealDamageBeforeDamageToSelf {
    pub fn new(display: impl Into<String>) -> Self {
        Self {
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for HealDamageBeforeDamageToSelf {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::HealDamageBeforeDamageToSelf
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("HealDamageBeforeDamageToSelf", &self.display, self)
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToSelfMatcher::new(),
            ReplacementAction::HealRecipientThenProceed,
        ))
    }
}

/// Constrained self-damage replacement that turns prevented damage into counters.
#[derive(Debug, Clone, PartialEq)]
pub struct PreventConstrainedDamageToSelfPutCountersInstead {
    pub counter_type: CounterType,
    pub display: String,
    pub source_filter: Option<ObjectFilter>,
    pub combat_only: Option<bool>,
}

impl PreventConstrainedDamageToSelfPutCountersInstead {
    pub fn new(
        counter_type: CounterType,
        display: impl Into<String>,
        source_filter: Option<ObjectFilter>,
        combat_only: Option<bool>,
    ) -> Self {
        Self {
            counter_type,
            display: display.into(),
            source_filter,
            combat_only,
        }
    }
}

impl StaticAbilityKind for PreventConstrainedDamageToSelfPutCountersInstead {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventConstrainedDamageToSelfPutCountersInstead
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("PreventConstrainedDamageToSelfPutCountersInstead", &self.display, self)
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        let matcher = match (&self.source_filter, self.combat_only) {
            (Some(filter), Some(true)) => {
                DamageToSelfConstraintMatcher::combat_from_source_filter(filter.clone())
            }
            (Some(filter), _) => DamageToSelfConstraintMatcher::from_source_filter(filter.clone()),
            (None, Some(false)) => DamageToSelfConstraintMatcher::noncombat(),
            _ => DamageToSelfConstraintMatcher::new(),
        };
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            matcher,
            ReplacementAction::PreventDamageThen(vec![Effect::put_counters_on_source(
                self.counter_type,
                Value::EventValue(EventValueSpec::Amount),
            )]),
        ))
    }
}

/// "If matching damage would be dealt to a matching creature, put counters on it instead."
#[derive(Debug, Clone, PartialEq)]
pub struct ReplaceDamageWithCountersInstead {
    pub counter_type: CounterType,
    pub display: String,
    pub source_filter: ObjectFilter,
    pub target_filter: ObjectFilter,
    pub combat_only: Option<bool>,
}

impl ReplaceDamageWithCountersInstead {
    pub fn new(
        counter_type: CounterType,
        source_filter: ObjectFilter,
        target_filter: ObjectFilter,
        combat_only: Option<bool>,
        display: impl Into<String>,
    ) -> Self {
        Self {
            counter_type,
            display: display.into(),
            source_filter,
            target_filter,
            combat_only,
        }
    }
}

impl StaticAbilityKind for ReplaceDamageWithCountersInstead {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ReplaceDamageWithCountersInstead
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ReplaceDamageWithCountersInstead", &self.display, self)
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageFromSourceToObjectMatcher::new(
                self.source_filter.clone(),
                self.target_filter.clone(),
            )
            .with_combat_only(self.combat_only),
            ReplacementAction::Instead(vec![Effect::put_counters(
                self.counter_type,
                Value::EventValue(EventValueSpec::Amount),
                ChooseSpec::AnyTarget,
            )]),
        ))
    }
}

/// "If damage would be dealt to another creature you control, prevent that damage..."
#[derive(Debug, Clone, PartialEq)]
pub struct PreventDamageToOtherCreatureYouControlPutCountersInstead {
    pub counter_type: CounterType,
    pub display: String,
}

impl PreventDamageToOtherCreatureYouControlPutCountersInstead {
    pub fn new(counter_type: CounterType, display: impl Into<String>) -> Self {
        Self {
            counter_type,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for PreventDamageToOtherCreatureYouControlPutCountersInstead {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventDamageToOtherCreatureYouControlPutCountersInstead
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("If damage would be dealt to another creature you control, prevent that damage. Put a {} counter on that creature for each 1 damage prevented this way", self.counter_type.description());
        }
        self.display.clone()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToOtherCreatureYouControlMatcher::new(),
            ReplacementAction::PreventDamageThen(vec![Effect::put_counters(
                self.counter_type,
                Value::EventValue(EventValueSpec::Amount),
                ChooseSpec::AnyTarget,
            )]),
        ))
    }
}

/// "Prevent all noncombat damage that would be dealt to other creatures you control."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreventAllNoncombatDamageToOtherCreaturesYouControl;

impl StaticAbilityKind for PreventAllNoncombatDamageToOtherCreaturesYouControl {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PreventAllNoncombatDamageToOtherCreaturesYouControl
    }

    fn display(&self) -> String {
        "Prevent all noncombat damage that would be dealt to other creatures you control."
            .to_string()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            DamageToOtherCreatureYouControlMatcher::noncombat_only(),
            ReplacementAction::PreventDamage,
        ))
    }
}

/// Umbra armor.
///
/// If the permanent this Aura is attached to would be destroyed, instead
/// remove all damage marked on that permanent and destroy this Aura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UmbraArmor;

impl StaticAbilityKind for UmbraArmor {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::UmbraArmor
    }

    fn display(&self) -> String {
        "Umbra armor".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            AttachedPermanentWouldBeDestroyedMatcher::new(source),
            ReplacementAction::Instead(vec![Effect::new(crate::effects::UmbraArmorEffect::new(
                source,
            ))]),
        ))
    }
}

/// Permanents matching a filter enter the battlefield tapped.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterTappedForFilter {
    pub filter: ObjectFilter,
    pub condition: Option<crate::ConditionExpr>,
}

impl EnterTappedForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

fn render_conditioned_entry_rule(text: String, condition: Option<&crate::ConditionExpr>) -> String {
    let Some(condition) = condition else {
        return text;
    };
    let condition = super::describe_static_condition(condition);
    if let Some(rest) = condition.strip_prefix("as long as ") {
        let mut chars = text.chars();
        let lowered = match chars.next() {
            Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
            None => String::new(),
        };
        return format!("As long as {rest}, {lowered}");
    }
    format!("{text} {condition}")
}

impl StaticAbilityKind for EnterTappedForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterTappedForFilter
    }

    fn display(&self) -> String {
        let filter = &self.filter;
        // "Each creature without mana value of the chosen quality enters
        // tapped" (Ashling's Prerogative): an authored "each" keeps the
        // singular subject, so trailing qualifiers are never pluralized.
        if filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Each) {
            let (subject, _) = super::continuous::grant_subject_with_set_quantifier(
                filter,
                filter.set_quantifier_surface(),
            );
            return render_conditioned_entry_rule(
                format!("{subject} enters tapped"),
                self.condition.as_ref(),
            );
        }
        if let Some(surface) = filter.played_by_opponent_surface()
            && filter.controller == Some(PlayerFilter::Opponent)
        {
            let mut subject_filter = filter.clone();
            subject_filter.controller = None;
            subject_filter.zone = None;
            let subject = if !subject_filter.card_types.is_empty()
                && subject_filter.all_card_types.is_empty()
                && subject_filter.subtypes.is_empty()
                && subject_filter.supertypes.is_empty()
                && subject_filter.excluded_card_types.is_empty()
                && subject_filter.excluded_subtypes.is_empty()
                && subject_filter.excluded_supertypes.is_empty()
            {
                join_with_and(
                    &subject_filter
                        .card_types
                        .iter()
                        .map(|card_type| pluralize(card_type_word(*card_type)))
                        .collect::<Vec<_>>(),
                )
            } else {
                pluralize_filter_description(&subject_filter.description())
            };
            return render_conditioned_entry_rule(
                format!(
                    "{} played by {} enter tapped",
                    capitalize_first(&subject),
                    surface.description()
                ),
                self.condition.as_ref(),
            );
        }

        let is_nonbasic_land_set = {
            let mut normalized = filter.clone();
            normalized.zone = None;
            let mut expected = ObjectFilter::default();
            expected.card_types.push(crate::types::CardType::Land);
            expected
                .excluded_supertypes
                .push(crate::types::Supertype::Basic);
            normalized == expected
        };
        if is_nonbasic_land_set {
            return render_conditioned_entry_rule(
                "Nonbasic lands enter tapped".to_string(),
                self.condition.as_ref(),
            );
        }

        let is_simple_type_list = !filter.card_types.is_empty()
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
            && filter.controller.is_none()
            && filter.owner.is_none()
            && matches!(filter.zone, None | Some(Zone::Battlefield))
            && filter.tagged_constraints.is_empty()
            && filter.targets_object.is_none()
            && filter.targets_player.is_none()
            && filter.ability_markers.is_empty()
            && filter.excluded_ability_markers.is_empty()
            && !filter.noncommander;

        let has_all_permanent_types = {
            let required = [
                crate::types::CardType::Artifact,
                crate::types::CardType::Creature,
                crate::types::CardType::Enchantment,
                crate::types::CardType::Land,
                crate::types::CardType::Planeswalker,
                crate::types::CardType::Battle,
            ];
            filter.card_types.len() == required.len()
                && required
                    .iter()
                    .all(|card_type| filter.card_types.contains(card_type))
        };

        if is_simple_type_list && has_all_permanent_types {
            let subject = if filter.other {
                "Other permanents"
            } else {
                "Permanents"
            };
            return render_conditioned_entry_rule(
                format!("{subject} enter tapped"),
                self.condition.as_ref(),
            );
        }

        if is_simple_type_list && filter.card_types.len() >= 2 {
            let words = filter
                .card_types
                .iter()
                .map(|card_type| pluralize(card_type_word(*card_type)))
                .collect::<Vec<_>>();
            let list = join_with_and(&words);
            return render_conditioned_entry_rule(
                format!("{} enter tapped", capitalize_first(&list)),
                self.condition.as_ref(),
            );
        }

        // The filter names a set of permanents ("Creatures enchanted player
        // controls enter tapped"), so the plural verb takes a plural subject.
        render_conditioned_entry_rule(
            format!(
                "{} enter tapped",
                pluralize_filter_description(&self.filter.description())
            ),
            self.condition.as_ref(),
        )
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ConditionalWouldEnterBattlefieldMatcher {
                enter_matcher: WouldEnterBattlefieldMatcher::new(self.filter.clone()),
                condition: self.condition.clone(),
            },
            ReplacementAction::EnterTapped,
        ))
    }
}

/// "If a creature you control would enter while you control an attacking
/// creature, instead it enters tapped and attacking." (Kira Nerys,
/// Firebrand): the entry is only marked; the permanent enters tapped and, once
/// it has entered, its controller chooses what it attacks (CR 508.4). It was
/// never declared as an attacker. The condition is checked as the
/// replacement applies.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterTappedAndAttackingForFilter {
    pub filter: ObjectFilter,
    pub condition: Option<crate::ConditionExpr>,
}

impl EnterTappedAndAttackingForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl StaticAbilityKind for EnterTappedAndAttackingForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterTappedAndAttackingForFilter
    }

    fn display(&self) -> String {
        let subject = self.filter.description();
        let subject = if subject.starts_with("a ") || subject.starts_with("an ") {
            subject
        } else if subject.starts_with(['a', 'e', 'i', 'o', 'u']) {
            format!("an {subject}")
        } else {
            format!("a {subject}")
        };
        let condition = self.condition.as_ref().map(|condition| {
            let text = super::describe_static_condition(condition);
            let text = text
                .strip_prefix("as long as ")
                .map(str::to_string)
                .unwrap_or(text);
            format!(" while {text}")
        });
        format!(
            "If {subject} would enter{}, instead it enters tapped and attacking",
            condition.unwrap_or_default()
        )
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ConditionalWouldEnterBattlefieldMatcher {
                enter_matcher: WouldEnterBattlefieldMatcher::new(self.filter.clone()),
                condition: self.condition.clone(),
            },
            ReplacementAction::EnterTappedAndAttacking,
        ))
    }
}

/// Permanents matching a filter enter the battlefield untapped.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterUntappedForFilter {
    pub filter: ObjectFilter,
    pub condition: Option<crate::ConditionExpr>,
}

impl EnterUntappedForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl StaticAbilityKind for EnterUntappedForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterUntappedForFilter
    }

    fn display(&self) -> String {
        let filter = &self.filter;
        let is_simple_lands_you_control = filter.card_types == vec![crate::types::CardType::Land]
            && filter.controller == Some(PlayerFilter::You)
            && matches!(filter.zone, None | Some(Zone::Battlefield))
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
            && filter.owner.is_none()
            && filter.tagged_constraints.is_empty()
            && filter.targets_object.is_none()
            && filter.targets_player.is_none()
            && filter.ability_markers.is_empty()
            && filter.excluded_ability_markers.is_empty()
            && !filter.noncommander;
        if is_simple_lands_you_control {
            return render_conditioned_entry_rule(
                "Lands you control enter untapped".to_string(),
                self.condition.as_ref(),
            );
        }

        let has_all_permanent_types = {
            let required = [
                crate::types::CardType::Artifact,
                crate::types::CardType::Creature,
                crate::types::CardType::Enchantment,
                crate::types::CardType::Land,
                crate::types::CardType::Planeswalker,
                crate::types::CardType::Battle,
            ];
            filter.card_types.len() == required.len()
                && required
                    .iter()
                    .all(|card_type| filter.card_types.contains(card_type))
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
                && filter.controller.is_none()
                && filter.owner.is_none()
        };
        let text = if has_all_permanent_types && filter.other {
            "Other permanents enter untapped".to_string()
        } else if has_all_permanent_types {
            "Permanents enter untapped".to_string()
        } else {
            format!(
                "{} enter untapped",
                capitalize_first(&self.filter.description())
            )
        };
        render_conditioned_entry_rule(text, self.condition.as_ref())
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ConditionalWouldEnterBattlefieldMatcher {
                enter_matcher: WouldEnterBattlefieldMatcher::new(self.filter.clone()),
                condition: self.condition.clone(),
            },
            ReplacementAction::EnterUntapped,
        ))
    }
}

/// Permanents matching a filter enter the battlefield with counters.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterWithCountersForFilter {
    pub filter: ObjectFilter,
    pub counter_type: CounterType,
    pub counter_kinds_from: Option<ChooseSpec>,
    pub count: Value,
    pub count_condition: Option<crate::ConditionExpr>,
    pub otherwise_count: Option<Value>,
    pub added_subtypes: Vec<Subtype>,
    pub condition: Option<crate::ConditionExpr>,
}

impl EnterWithCountersForFilter {
    pub fn new(filter: ObjectFilter, counter_type: CounterType, count: Value) -> Self {
        Self {
            filter,
            counter_type,
            counter_kinds_from: None,
            count,
            count_condition: None,
            otherwise_count: None,
            added_subtypes: Vec::new(),
            condition: None,
        }
    }

    pub fn with_counter_kinds_from(mut self, source: ChooseSpec) -> Self {
        self.counter_kinds_from = Some(source);
        self
    }

    pub fn with_count_if_otherwise(
        mut self,
        condition: crate::ConditionExpr,
        otherwise_count: Value,
    ) -> Self {
        self.count_condition = Some(condition);
        self.otherwise_count = Some(otherwise_count);
        self
    }

    pub fn with_added_subtypes(mut self, subtypes: Vec<Subtype>) -> Self {
        self.added_subtypes = subtypes;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

fn spell_cast_snow_mana_enters_with_counter_display(
    ability: &EnterWithCountersForFilter,
) -> Option<String> {
    if !matches!(
        ability.condition,
        Some(Condition::SnowManaOfAnySpellColorSpentToCastThisSpell)
    ) || ability.counter_type != CounterType::PlusOnePlusOne
        || ability.count != Value::Fixed(1)
        || !ability.added_subtypes.is_empty()
    {
        return None;
    }

    let mut expected_filter = ObjectFilter::default();
    expected_filter.zone = Some(Zone::Battlefield);
    expected_filter.controller = Some(PlayerFilter::You);
    expected_filter.card_types = vec![CardType::Creature];
    if ability.filter != expected_filter {
        return None;
    }

    Some(
        "Whenever you cast a creature spell, if {S} of any of that spell's colors was spent to cast it, that creature enters with an additional +1/+1 counter on it"
            .to_string(),
    )
}

fn describe_entering_object_value_condition(condition: &Condition) -> Option<String> {
    let Condition::ValueComparison {
        left,
        operator,
        right,
    } = condition
    else {
        return None;
    };
    let subject = match left.unhinted() {
        Value::ManaValueOf(spec) if matches!(spec.base(), ChooseSpec::Source) => "its mana value",
        Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Source) => "its power",
        Value::ToughnessOf(spec) if matches!(spec.base(), ChooseSpec::Source) => "its toughness",
        _ => return None,
    };
    let right = describe_value(right);
    let comparison = match operator {
        crate::effect::ValueComparisonOperator::GreaterThan => {
            format!("is greater than {right}")
        }
        crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
            format!("is {right} or greater")
        }
        crate::effect::ValueComparisonOperator::Equal => format!("is {right}"),
        crate::effect::ValueComparisonOperator::LessThan => format!("is less than {right}"),
        crate::effect::ValueComparisonOperator::LessThanOrEqual => {
            format!("is {right} or less")
        }
        crate::effect::ValueComparisonOperator::NotEqual => format!("isn't {right}"),
    };
    Some(format!("{subject} {comparison}"))
}

impl StaticAbilityKind for EnterWithCountersForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterWithCountersForFilter
    }

    fn display(&self) -> String {
        if let Some(text) = spell_cast_snow_mana_enters_with_counter_display(self) {
            return text;
        }

        let subject = describe_filtered_enters_with_counters_subject(&self.filter);
        // A filter naming the one object a trigger refers to ("that
        // creature enters with ... on it", Torgal) is singular too.
        let names_referenced_object = self.filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == "__it__"
                && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
        });
        let singular_subject = names_referenced_object
            || matches!(
                subject.split_whitespace().next(),
                Some("A" | "An" | "This" | "That" | "Each")
            );
        let (enters, object_pronoun) = if singular_subject {
            ("enters", "it")
        } else {
            ("enter", "them")
        };

        let counter = self.counter_type.description().into_owned();
        let counter_clause_for = |count: &Value| {
            if self.counter_kinds_from.is_some() {
                return match count.unhinted() {
                    Value::Fixed(1) => format!("with a counter of that kind on {object_pronoun}"),
                    Value::Fixed(n) => format!("with {n} counters of that kind on {object_pronoun}"),
                    _ => format!("with a number of counters of that kind on {object_pronoun} equal to {}", describe_value(count)),
                };
            }
            if count.has_surface_hint(ValueSurfaceHint::ForEach)
                && let Some(for_each_clause) =
                    describe_filtered_enters_with_counters_for_each_clause(
                        count,
                        &counter,
                        object_pronoun,
                    )
            {
                for_each_clause
            } else if let Some(where_x_value) = enters_with_counters_where_x_value(count) {
                format!(
                    "with X additional {counter} counters on {object_pronoun}, where X is {where_x_value}"
                )
            } else {
                match count.unhinted() {
                    Value::Fixed(1) => {
                        format!("with an additional {counter} counter on {object_pronoun}")
                    }
                    Value::Fixed(v) => {
                        let rendered = u32::try_from(*v)
                            .ok()
                            .and_then(number_word_u32)
                            .unwrap_or_else(|| v.to_string());
                        format!("with {rendered} additional {counter} counters on {object_pronoun}")
                    }
                    value => format!(
                        "with a number of additional {counter} counters on {object_pronoun} equal to {}",
                        describe_value(value)
                    ),
                }
            }
        };
        let counter_clause = counter_clause_for(&self.count);

        let subtype_clause = if self.added_subtypes.is_empty() {
            String::new()
        } else {
            let subtype_words = self
                .added_subtypes
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>();
            let article = subtype_words
                .first()
                .map(|word| {
                    if matches!(
                        word.chars().next().map(|ch| ch.to_ascii_lowercase()),
                        Some('a' | 'e' | 'i' | 'o' | 'u')
                    ) {
                        "an"
                    } else {
                        "a"
                    }
                })
                .unwrap_or("a");
            format!(
                " and as {article} {} in addition to its other types",
                subtype_words.join(" ")
            )
        };

        let mut text = format!("{subject} {enters} {counter_clause}{subtype_clause}");
        if let (Some(count_condition), Some(otherwise_count)) =
            (&self.count_condition, &self.otherwise_count)
        {
            let condition = describe_entering_object_value_condition(count_condition)
                .unwrap_or_else(|| {
                    let described = super::describe_static_condition(count_condition);
                    described
                        .strip_prefix("as long as ")
                        .unwrap_or(&described)
                        .to_string()
                });
            let otherwise_subject = if singular_subject { "it" } else { "they" };
            text = format!(
                "{text} if {condition}. Otherwise, {otherwise_subject} {enters} {}",
                counter_clause_for(otherwise_count)
            );
        }
        if let Some(source) = &self.counter_kinds_from {
            let source = match source.source_reference_surface() {
                Some(crate::target::SourceReferenceSurface::FullName(name)
                    | crate::target::SourceReferenceSurface::ShortName(name)
                    | crate::target::SourceReferenceSurface::ThisPermanentType(name)) => name.clone(),
                None => match source.base() {
                    ChooseSpec::Source => ironsmith_core::filter_model::this_perm().to_string(),
                    ChooseSpec::All(filter) => pluralize_filter_description(&filter.description()),
                    ChooseSpec::Object(filter) => filter.description(),
                    _ => "that object".to_string(),
                },
            };
            let mut chars = text.chars();
            let body = chars.next().map(|first| format!("{}{}", first.to_ascii_lowercase(), chars.as_str())).unwrap_or_default();
            text = format!("For each kind of counter on {source}, {body}");
        }
        let Some(condition) = &self.condition else {
            return text;
        };
        let condition = super::describe_static_condition(condition);
        if let Some(rest) = condition.strip_prefix("as long as ") {
            let mut chars = text.chars();
            let lowered = match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
                None => String::new(),
            };
            return format!("As long as {rest}, {lowered}");
        }
        format!("{text} {condition}")
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            ConditionalWouldEnterBattlefieldMatcher {
                enter_matcher: WouldEnterBattlefieldMatcher::new(self.filter.clone()),
                condition: self.condition.clone(),
            },
            ReplacementAction::EnterWithCounters {
                counter_type: self.counter_type,
                counter_kinds_from: self.counter_kinds_from.clone(),
                count: self.count.clone(),
                count_condition: self.count_condition.clone(),
                otherwise_count: self.otherwise_count.clone(),
                added_subtypes: self.added_subtypes.clone(),
                added_abilities: Vec::new(),
            },
        ))
    }
}

#[derive(Debug, Clone)]
struct ConditionalWouldEnterBattlefieldMatcher {
    enter_matcher: WouldEnterBattlefieldMatcher,
    condition: Option<crate::ConditionExpr>,
}

impl ConditionalWouldEnterBattlefieldMatcher {
    fn condition_matches(
        &self,
        event: &dyn GameEventType,
        ctx: &crate::events::context::EventContext<'_>,
    ) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };
        let Some(source) = condition_source_for_enter_with_counter_filter(condition, event, ctx)
        else {
            return false;
        };
        let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
            controller: ctx.controller,
            source,
            defending_player: None,
            attacking_player: None,
            filter_source: Some(source),
            iterated_player: None,
            triggering_event: None,
            trigger_identity: None,
            ability_index: None,
            options: Default::default(),
        };
        crate::condition_eval::evaluate_condition_external(ctx.game, condition, &eval_ctx)
    }
}

impl ReplacementMatcher for ConditionalWouldEnterBattlefieldMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        self.enter_matcher.may_match_event_kind(kind)
    }

    fn applies_from_entering_source(&self) -> bool {
        self.enter_matcher.applies_from_entering_source()
    }

    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        self.enter_matcher.matches_prepared_event(event, ctx) && self.condition_matches(event, ctx)
    }

    fn priority(&self) -> ReplacementPriority {
        self.enter_matcher.priority()
    }

    fn display(&self) -> String {
        self.enter_matcher.display()
    }
}

fn enter_with_counter_filter_condition_uses_entering_object(condition: &Condition) -> bool {
    match condition {
        Condition::ManaSpentToCastThisSpellAtLeast { .. }
        | Condition::ColoredManaSpentToCastThisSpellAtLeast(_)
        | Condition::SnowManaOfAnySpellColorSpentToCastThisSpell
        | Condition::SameColorManaSpentToCastThisSpellAtLeast(_)
        | Condition::ColorsOfManaSpentToCastThisSpellOrMore(_) => true,
        Condition::Not(inner) => enter_with_counter_filter_condition_uses_entering_object(inner),
        Condition::And(left, right) | Condition::Or(left, right) => {
            enter_with_counter_filter_condition_uses_entering_object(left)
                || enter_with_counter_filter_condition_uses_entering_object(right)
        }
        _ => false,
    }
}

fn entering_object_from_event(event: &dyn GameEventType) -> Option<ObjectId> {
    match event.event_kind() {
        EventKind::ZoneChange => {
            let zone_change = downcast_event::<ZoneChangeEvent>(event)?;
            (zone_change.to == crate::zone::Zone::Battlefield)
                .then(|| zone_change.objects.first().copied())
                .flatten()
        }
        EventKind::EnterBattlefield => {
            downcast_event::<EnterBattlefieldEvent>(event).map(|enter_event| enter_event.object)
        }
        _ => None,
    }
}

fn condition_source_for_enter_with_counter_filter(
    condition: &Condition,
    event: &dyn GameEventType,
    ctx: &crate::events::context::EventContext<'_>,
) -> Option<ObjectId> {
    if enter_with_counter_filter_condition_uses_entering_object(condition) {
        entering_object_from_event(event)
    } else {
        ctx.source
    }
}

/// Permanents matching a filter enter with permanent characteristic changes.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterWithCharacteristicsForFilter {
    pub face_down: bool,
    pub filter: ObjectFilter,
    pub added_card_types: Vec<CardType>,
    pub added_subtypes: Vec<Subtype>,
    pub power: i32,
    pub toughness: i32,
}

impl EnterWithCharacteristicsForFilter {
    pub fn face_down(filter:ObjectFilter)->Self { Self{face_down:true,filter,added_card_types:Vec::new(),added_subtypes:Vec::new(),power:2,toughness:2} }
    pub fn new(
        filter: ObjectFilter,
        added_card_types: Vec<CardType>,
        added_subtypes: Vec<Subtype>,
        power: i32,
        toughness: i32,
    ) -> Self {
        Self {
            face_down:false,
            filter,
            added_card_types,
            added_subtypes,
            power,
            toughness,
        }
    }
}

impl StaticAbilityKind for EnterWithCharacteristicsForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EnterWithCharacteristicsForFilter
    }

    fn display(&self) -> String {
        let subject = self.filter.description();
        if self.face_down { return format!("{subject} enter face-down"); }
        let plural = !subject.starts_with("a ")
            && !subject.starts_with("an ")
            && !subject.starts_with("this ")
            && !subject.starts_with("that ");
        let (enter_verb, subject_pronoun, become_verb, article, possessive_pronoun) = if plural {
            ("enter", "they", "become", "", "their")
        } else {
            ("enters", "it", "becomes", "a ", "its")
        };

        let mut type_words = self
            .added_subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>();
        let card_type_count = self.added_card_types.len();
        for card_type in &self.added_card_types {
            let mut word = card_type_word(*card_type).to_string();
            if plural && card_type_count == 1 {
                word = pluralize(&word);
            }
            type_words.push(word);
        }
        let type_phrase = type_words.join(" ");

        format!(
            "As {subject} {enter_verb}, {subject_pronoun} {become_verb} {article}{}/{} {type_phrase} in addition to {possessive_pronoun} other types",
            self.power, self.toughness
        )
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            WouldEnterBattlefieldMatcher::new(self.filter.clone()),
            ReplacementAction::EnterWithCharacteristics {
                face_down:self.face_down,
                added_card_types: self.added_card_types.clone(),
                added_subtypes: self.added_subtypes.clone(),
                set_base_power_toughness: (!self.face_down).then_some((self.power, self.toughness)),
            },
        ))
    }
}

/// Players can't cycle cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayersCantCycle;

impl StaticAbilityKind for PlayersCantCycle {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersCantCycle
    }

    fn display(&self) -> String {
        "Players can't cycle cards".to_string()
    }
}

/// "You are the starting player. If multiple players would be the starting
/// player, one of those players is chosen at random." (Power Play, CR 103.1c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YouAreTheStartingPlayer;

impl StaticAbilityKind for YouAreTheStartingPlayer {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::YouAreTheStartingPlayer
    }

    fn display(&self) -> String {
        "You are the starting player. If multiple players would be the starting player, one of those players is chosen at random".to_string()
    }
}

/// Start the game with an additional amount of life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartingLifeBonus {
    pub amount: i32,
}

impl StartingLifeBonus {
    pub fn new(amount: i32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for StartingLifeBonus {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::StartingLifeBonus
    }

    fn display(&self) -> String {
        format!("You start the game with an additional {} life", self.amount)
    }
}

/// "Buyback costs cost {N} less" (Memory Crystal, CR 702.27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuybackCostReduction {
    pub amount: u32,
}

impl BuybackCostReduction {
    pub fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for BuybackCostReduction {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::BuybackCostReduction
    }

    fn display(&self) -> String {
        format!("Buyback costs cost {{{}}} less", self.amount)
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn buyback_cost_reduction_amount(&self) -> Option<u32> {
        Some(self.amount)
    }
}

/// Players skip their upkeep steps.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayersSkipUpkeep {
    pub player: PlayerFilter,
    pub condition: Option<crate::ConditionExpr>,
}

impl PlayersSkipUpkeep {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }

    fn condition_matches(&self, game: &GameState, source: ObjectId, controller: PlayerId) -> bool {
        self.condition.as_ref().is_none_or(|condition| {
            super::static_condition_is_active(condition, game, source, controller)
        })
    }
}

impl StaticAbilityKind for PlayersSkipUpkeep {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersSkipUpkeep
    }

    fn display(&self) -> String {
        let base = match self.player {
            PlayerFilter::You => "Skip your upkeep step".to_string(),
            PlayerFilter::Opponent => "Each opponent skips their upkeep step".to_string(),
            PlayerFilter::Any => "Players skip their upkeep steps".to_string(),
            _ => "Matching players skip their upkeep steps".to_string(),
        };
        if let Some(condition) = &self.condition {
            if matches!(self.player, PlayerFilter::You)
                && let crate::ConditionExpr::PlayerCardsInHandOrFewer {
                    player: PlayerFilter::You,
                    count: 0,
                } = condition
            {
                return "Hellbent — Skip your upkeep step if you have no cards in hand".to_string();
            }
            let condition = super::describe_static_condition(condition);
            format!("{base} {condition}")
        } else {
            base
        }
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn skips_upkeep_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.condition_matches(game, source, controller)
            && self
                .player
                .matches_player(player, &game.filter_context_for(controller, Some(source)))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawDuringEachOpponentsDrawStep;

impl StaticAbilityKind for DrawDuringEachOpponentsDrawStep {
    fn id(&self) -> StaticAbilityId { StaticAbilityId::DrawDuringEachOpponentsDrawStep }
    fn display(&self) -> String { "You draw a card during each opponent's draw step".to_string() }
}

/// The matching player skips each draw step while this ability is active.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSkipsDrawStep {
    pub player: PlayerFilter,
}

impl PlayerSkipsDrawStep {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

impl StaticAbilityKind for PlayerSkipsDrawStep {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayerSkipsDrawStep
    }

    fn display(&self) -> String {
        match self.player {
            PlayerFilter::You => "Skip your draw step".to_string(),
            PlayerFilter::Opponent => "Each opponent skips their draw step".to_string(),
            PlayerFilter::Any => "Players skip their draw steps".to_string(),
            _ => "Matching players skip their draw steps".to_string(),
        }
    }

    fn skips_draw_step_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.player
            .matches_player(player, &game.filter_context_for(controller, Some(source)))
    }
}

/// CR 502: the matching player skips each of their untap steps while this
/// ability is active (Stasis).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayersSkipUntapStep {
    pub player: PlayerFilter,
}

impl PlayersSkipUntapStep {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

impl StaticAbilityKind for PlayersSkipUntapStep {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersSkipUntapStep
    }

    fn display(&self) -> String {
        match self.player {
            PlayerFilter::You => "Skip your untap step".to_string(),
            PlayerFilter::Any => "Players skip their untap steps".to_string(),
            _ => "Matching players skip their untap steps".to_string(),
        }
    }

    fn skips_untap_step_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.player
            .matches_player(player, &game.filter_context_for(controller, Some(source)))
    }
}

/// The matching player skips extra turns they would begin while this source
/// remains active on the battlefield.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayersSkipExtraTurns {
    pub player: PlayerFilter,
}

impl PlayersSkipExtraTurns {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

impl StaticAbilityKind for PlayersSkipExtraTurns {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersSkipExtraTurns
    }

    fn display(&self) -> String {
        match self.player {
            PlayerFilter::Opponent => "If an opponent would begin an extra turn, that player skips that turn instead".to_string(),
            PlayerFilter::You => {
                "If you would begin an extra turn, skip that turn instead".to_string()
            }
            PlayerFilter::Any => "If a player would begin an extra turn, that player skips that turn instead".to_string(),
            _ => "If a matching player would begin an extra turn, that player skips that turn instead".to_string(),
        }
    }

    fn skips_extra_turn_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.player
            .matches_player(player, &game.filter_context_for(controller, Some(source)))
    }
}

/// The legend rule doesn't apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LegendRuleDoesntApply;

impl StaticAbilityKind for LegendRuleDoesntApply {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LegendRuleDoesntApply
    }

    fn display(&self) -> String {
        "The legend rule doesn't apply".to_string()
    }
}

/// The legend rule doesn't apply to permanents the source's controller controls.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRuleDoesntApplyToController {
    pub filter: crate::target::ObjectFilter,
}

impl LegendRuleDoesntApplyToController {
    pub fn new(filter: crate::target::ObjectFilter) -> Self {
        Self { filter }
    }
}

impl Default for LegendRuleDoesntApplyToController {
    fn default() -> Self {
        Self::new(crate::target::ObjectFilter::permanent())
    }
}

impl StaticAbilityKind for LegendRuleDoesntApplyToController {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LegendRuleDoesntApplyToController
    }

    fn display(&self) -> String {
        let noun = if self.filter.token {
            if self.filter.card_types == [crate::types::CardType::Creature] {
                "creature tokens".to_string()
            } else {
                "tokens".to_string()
            }
        } else if let ([], [subtype]) = (
            self.filter.card_types.as_slice(),
            self.filter.subtypes.as_slice(),
        ) {
            // "doesn't apply to Spiders you control" (Spider-Verse).
            format!("{subtype}s")
        } else if self.filter.card_types == [crate::types::CardType::Creature] {
            "creatures".to_string()
        } else {
            "permanents".to_string()
        };
        format!("The \"legend rule\" doesn't apply to {noun} you control")
    }

    fn legend_rule_exemption_filter(&self) -> Option<&crate::target::ObjectFilter> {
        Some(&self.filter)
    }
}

/// The legend rule doesn't apply to permanents matching `filter`, whoever
/// controls them ("The legend rule doesn't apply to Spiders").
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRuleDoesntApplyToMatching {
    pub filter: crate::target::ObjectFilter,
    pub display: String,
}

impl StaticAbilityKind for LegendRuleDoesntApplyToMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LegendRuleDoesntApplyToMatching
    }

    fn display(&self) -> String {
        self.display.clone()
    }

    fn legend_rule_exemption_filter(&self) -> Option<&crate::target::ObjectFilter> {
        Some(&self.filter)
    }
}

/// The legend rule doesn't apply to tokens the source's controller controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LegendRuleDoesntApplyToControllerTokens;

impl StaticAbilityKind for LegendRuleDoesntApplyToControllerTokens {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LegendRuleDoesntApplyToControllerTokens
    }

    fn display(&self) -> String {
        "The \"legend rule\" doesn't apply to tokens you control".to_string()
    }
}

/// Creatures entering don't cause abilities to trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CreaturesEnteringDontCauseAbilitiesToTrigger;

impl StaticAbilityKind for CreaturesEnteringDontCauseAbilitiesToTrigger {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CreaturesEnteringDontCauseAbilitiesToTrigger
    }

    fn display(&self) -> String {
        "Creatures entering don't cause abilities to trigger.".to_string()
    }

    fn trigger_suppression_spec(&self) -> Option<TriggerSuppressionSpec> {
        Some(TriggerSuppressionSpec {
            source_filter: None,
            event_matcher: Some(crate::triggers::Trigger::enters_battlefield(
                ObjectFilter::creature(),
                None,
            )),
            ward_only: false,
        })
    }
}

/// "If a triggered ability of another creature you control of the chosen type triggers,
/// it triggers an additional time."
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateMatchingTriggeredAbilities {
    pub source_filter: Option<ObjectFilter>,
    pub event_matcher: Option<crate::triggers::Trigger>,
    pub copies: usize,
    pub display: String,
}

impl DuplicateMatchingTriggeredAbilities {
    pub fn new(
        source_filter: Option<ObjectFilter>,
        event_matcher: Option<crate::triggers::Trigger>,
        copies: usize,
        display: String,
    ) -> Self {
        Self {
            source_filter,
            event_matcher,
            copies,
            display,
        }
    }
}

impl StaticAbilityKind for DuplicateMatchingTriggeredAbilities {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DuplicateMatchingTriggeredAbilities
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("DuplicateMatchingTriggeredAbilities", &self.display, self)
    }

    fn trigger_duplication_spec(&self) -> Option<TriggerDuplicationSpec> {
        Some(TriggerDuplicationSpec {
            source_filter: self.source_filter.clone(),
            event_matcher: self.event_matcher.clone(),
            source_matcher: TriggerDuplicationSourceMatcher::ObjectAbility,
            copies: self.copies,
        })
    }
}

/// "Room abilities of dungeons you own trigger an additional time."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DungeonRoomTriggerDuplication {
    pub display: String,
}

impl DungeonRoomTriggerDuplication {
    pub fn new(display: impl Into<String>) -> Self {
        Self {
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for DungeonRoomTriggerDuplication {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DungeonRoomTriggerDuplication
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return "Room abilities of dungeons you own trigger an additional time".to_string();
        }
        self.display.clone()
    }

    fn trigger_duplication_spec(&self) -> Option<TriggerDuplicationSpec> {
        Some(TriggerDuplicationSpec {
            source_filter: None,
            event_matcher: None,
            source_matcher:
                TriggerDuplicationSourceMatcher::DungeonRoomAbilityOwnedByStaticController,
            copies: 1,
        })
    }
}

/// CR 702.16n: "This effect doesn't remove this Aura." / "This effect doesn't
/// remove Auras." on an Aura that grants protection. Consumed by the
/// state-based action that removes Auras from protected permanents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectionDoesntRemoveAuras {
    pub all_auras: bool,
    pub display: String,
}

impl ProtectionDoesntRemoveAuras {
    pub fn new(all_auras: bool, display: impl Into<String>) -> Self {
        Self {
            all_auras,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for ProtectionDoesntRemoveAuras {
    fn id(&self) -> StaticAbilityId {
        if self.all_auras {
            StaticAbilityId::ProtectionDoesntRemoveAuras
        } else {
            StaticAbilityId::ProtectionDoesntRemoveThisAura
        }
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!("This effect doesn't remove {}", if self.all_auras { "Auras" } else { "this Aura" });
        }
        self.display.clone()
    }
}

/// "If [matching event] would cause [matching source] to trigger, it doesn't."
#[derive(Debug, Clone, PartialEq)]
pub struct SuppressMatchingTriggeredAbilities {
    pub source_filter: Option<ObjectFilter>,
    pub event_matcher: Option<crate::triggers::Trigger>,
    /// Suppresses only ward triggers of the matching sources.
    pub ward_only: bool,
    pub display: String,
}

impl SuppressMatchingTriggeredAbilities {
    pub fn new(
        source_filter: Option<ObjectFilter>,
        event_matcher: Option<crate::triggers::Trigger>,
        display: String,
    ) -> Self {
        Self {
            source_filter,
            event_matcher,
            ward_only: false,
            display,
        }
    }
}

impl StaticAbilityKind for SuppressMatchingTriggeredAbilities {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SuppressMatchingTriggeredAbilities
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("SuppressMatchingTriggeredAbilities", &self.display, self)
    }

    fn trigger_suppression_spec(&self) -> Option<TriggerSuppressionSpec> {
        Some(TriggerSuppressionSpec {
            source_filter: self.source_filter.clone(),
            event_matcher: self.event_matcher.clone(),
            ward_only: self.ward_only,
        })
    }
}

/// A prevention shield whose additional effects receive the matching damage event.
#[derive(Debug, Clone, PartialEq)]
pub struct DamagePreventionWithFollowUp {
    pub source_filter: ObjectFilter,
    pub target_filter: ObjectFilter,
    pub combat_only: Option<bool>,
    pub effects: Vec<Effect>,
}

impl StaticAbilityKind for DamagePreventionWithFollowUp {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DamagePreventionWithFollowUp
    }

    fn display(&self) -> String {
        "Damage prevention with follow-up".into()
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<ReplacementEffect> {
        Some(ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageFromSourceToObjectMatcher::new(
                self.source_filter.clone(),
                self.target_filter.clone(),
            )
            .with_combat_only(self.combat_only),
            // Additional effects happen even when the damage cannot be prevented.
            ReplacementAction::PreventDamageThen(self.effects.clone()),
        ))
    }
}

/// A live controller-scoped exception to the zero-loyalty state-based action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaneswalkersYouControlDontDieAtZeroLoyalty;

impl StaticAbilityKind for PlaneswalkersYouControlDontDieAtZeroLoyalty {
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> {
        static MODEL: std::sync::LazyLock<super::CompiledStaticAbility> =
            std::sync::LazyLock::new(
                super::CompiledStaticAbility::planeswalkers_you_control_dont_die_at_zero_loyalty,
            );
        Some(&MODEL)
    }
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlaneswalkersYouControlDontDieAtZeroLoyalty
    }
    fn display(&self) -> String {
        "Planeswalkers you control aren't put into their owners' graveyards for having 0 loyalty".into()
    }
}

mod named_action_replacement;
pub use named_action_replacement::{NamedActionReplacement, NamedActionFirstThenOtherMode};

mod copy_source_selection_replacement;
pub use copy_source_selection_replacement::CopySourceSelectionReplacement;
mod card_creation_selection_replacement;
pub use card_creation_selection_replacement::CardCreationSelectionReplacement;
