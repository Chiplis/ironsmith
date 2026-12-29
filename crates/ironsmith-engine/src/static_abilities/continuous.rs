//! Effect-generating static abilities.
//!
//! These abilities generate continuous effects that modify other objects
//! through the layer system.

use super::{
    StaticAbility, StaticAbilityId, StaticAbilityKind,
    text_utils::{capitalize_first, join_with_and, number_word_u32},
};
use crate::ability::{Ability, AbilityKind};
use crate::continuous::{
    ContinuousEffect, EffectSourceType, EffectTarget, Modification, PtSublayer,
};
use crate::effect::{Comparison, Value};
use crate::filter::ObjectFilterExt as _;
use crate::filter::{
    PlayerFilterExt, TaggedConstraintSubject, TaggedOpbjectRelation, describe_player_filter,
};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::target::{ChooseSpec, ObjectFilter, ObjectRef, PlayerFilter, SourceReferenceSurface};
use crate::types::{CardType, Subtype, SubtypeFamily, Supertype};
use crate::zone::Zone;

mod base_toughness;
mod grants;

pub use base_toughness::*;
pub use grants::*;

#[cfg(test)]
mod tests;

fn attached_subject(filter: &ObjectFilter) -> Option<String> {
    if filter.controller.is_some() || filter.owner.is_some() || filter.other {
        return None;
    }
    let attachment = filter.tagged_constraints.iter().find_map(|constraint| {
        if constraint.relation != TaggedOpbjectRelation::IsTaggedObject {
            return None;
        }
        match constraint.tag.as_str() {
            "enchanted" => Some("enchanted"),
            "equipped" => Some("equipped"),
            "fortified" => Some("fortified"),
            _ => None,
        }
    })?;

    let noun = if filter.card_types.len() == 1 {
        filter.card_types[0].name().to_string()
    } else if attachment == "enchanted" {
        // An Aura names its object by the kind it can enchant.
        ironsmith_core::filter_model::enchanted_object_noun()
            .unwrap_or_else(|| "permanent".to_string())
    } else {
        "permanent".to_string()
    };
    Some(format!("{attachment} {noun}"))
}

fn effect_target_for_filter(source: ObjectId, filter: &ObjectFilter) -> EffectTarget {
    if attached_subject(filter).is_some() {
        EffectTarget::AttachedTo(source)
    } else {
        EffectTarget::Filter(filter.clone())
    }
}

fn filter_for_attached_subject_match(filter: &ObjectFilter) -> ObjectFilter {
    let mut stripped = filter.clone();
    if attached_subject(filter).is_some() {
        stripped.tagged_constraints.retain(|constraint| {
            constraint.relation != TaggedOpbjectRelation::IsTaggedObject
                || !matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
        });
    }
    stripped
}

fn color_list(colors: crate::color::ColorSet) -> Vec<String> {
    let mut list = Vec::new();
    if colors.contains(crate::color::Color::White) {
        list.push("white".to_string());
    }
    if colors.contains(crate::color::Color::Blue) {
        list.push("blue".to_string());
    }
    if colors.contains(crate::color::Color::Black) {
        list.push("black".to_string());
    }
    if colors.contains(crate::color::Color::Red) {
        list.push("red".to_string());
    }
    if colors.contains(crate::color::Color::Green) {
        list.push("green".to_string());
    }
    list
}

fn is_all_colors(colors: crate::color::ColorSet) -> bool {
    let all_colors: crate::color::ColorSet = crate::color::Color::ALL.into_iter().collect();
    colors == all_colors
}

fn is_exactly_nonbasic_land_types(subtypes: &[Subtype]) -> bool {
    // "every nonbasic land type" (Planar Nexus) names the official CR 205.3i
    // list; custom-set vocabulary (Satrapy) is not part of it.
    let nonbasic = Subtype::nonbasic_land_types()
        .iter()
        .filter(|subtype| !subtype.is_custom_vocabulary());
    subtypes.len() == nonbasic.clone().count() && nonbasic.into_iter().all(|subtype| subtypes.contains(subtype))
}

fn is_exactly_basic_land_types(subtypes: &[Subtype]) -> bool {
    subtypes.len() == 5
        && [
            Subtype::Plains,
            Subtype::Island,
            Subtype::Swamp,
            Subtype::Mountain,
            Subtype::Forest,
        ]
        .iter()
        .all(|subtype| subtypes.contains(subtype))
}

fn lowercase_first_ascii(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

fn capitalize_first_ascii(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn object_ability_is_static_keyword(ability: &Ability) -> bool {
    matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.is_keyword())
}

fn object_ability_keyword_label(ability: &Ability) -> Option<String> {
    match &ability.kind {
        AbilityKind::Triggered(triggered) => match triggered.presentation_label.as_ref()? {
            crate::ability::PresentationLabel::Keyword(keyword) => {
                Some(keyword.display().to_ascii_lowercase())
            }
            _ => None,
        },
        _ => None,
    }
}

fn explicit_granted_keyword_label(display: &str) -> Option<String> {
    let label = display.trim().trim_end_matches('.');
    let lower = label.to_ascii_lowercase();
    if lower == "scavenge. the scavenge cost is equal to its mana cost" {
        // This two-sentence surface is one structured granted keyword. Keep
        // it unquoted while preserving the authored sentence capitalization.
        return Some(label.to_string());
    }
    // A bare triggered-keyword name is granted as the keyword, never quoted
    // ("has melee, trample, and haste").
    if matches!(
        lower.as_str(),
        "storm"
            | "gravestorm"
            | "melee"
            | "exalted"
            | "battle cry"
            | "myriad"
            | "dethrone"
            | "evolve"
            | "extort"
            | "training"
            | "mentor"
            | "exploit"
    ) {
        return Some(lower);
    }
    let amount = lower.strip_prefix("afflict ")?;
    amount
        .chars()
        .all(|ch| ch.is_ascii_digit())
        .then_some(lower)
}

fn capitalize_excluded_subtype_terms(filter: &ObjectFilter, mut text: String) -> String {
    for subtype in &filter.excluded_subtypes {
        let canonical = subtype.to_string();
        text = text.replace(
            &format!("non-{}", canonical.to_ascii_lowercase()),
            &format!("non-{canonical}"),
        );
    }
    text
}

fn subject_text(filter: &ObjectFilter) -> String {
    capitalize_excluded_subtype_terms(
        filter,
        attached_subject(filter).unwrap_or_else(|| filter.description()),
    )
}

fn shared_head_characteristic_modifier(filter: &ObjectFilter) -> Option<String> {
    if !filter.any_of.is_empty() {
        return None;
    }

    let modifier = match (filter.supertypes.as_slice(), filter.subtypes.as_slice()) {
        ([supertype], []) => supertype.to_string(),
        ([], [subtype]) => subtype.to_string(),
        _ => return None,
    };
    let mut remainder = filter.clone();
    remainder.supertypes.clear();
    remainder.subtypes.clear();
    (remainder == ObjectFilter::default()).then_some(modifier)
}

/// Render an elided coordinated characteristic head from its typed filter.
///
/// For example, `snow and Zombie creatures you control` is represented as a
/// shared outer creature/controller filter plus `Snow` and `Zombie` union
/// arms. Keeping the shared noun outside the arms is what makes both runtime
/// alternatives creatures; this helper only restores the authored elision.
fn shared_head_characteristic_anthem_subject(filter: &ObjectFilter) -> Option<String> {
    if !filter.has_conjunctive_set_surface()
        || filter.any_of.len() < 2
        || filter.card_types.len() != 1
        || !filter.all_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || !filter.supertypes.is_empty()
    {
        return None;
    }

    let modifiers = filter
        .any_of
        .iter()
        .map(shared_head_characteristic_modifier)
        .collect::<Option<Vec<_>>>()?;
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.set_conjunctive_set_surface(false);
    let mut subject = pluralized_subject_text(&outer);
    let shared_noun = pluralize_subject_clause(filter.card_types[0].name());
    if !subject.contains(&shared_noun) {
        return None;
    }
    let replacement = format!("{} {shared_noun}", join_with_and(&modifiers));
    subject = subject.replacen(&shared_noun, &replacement, 1);
    Some(subject)
}

fn strip_plural_subject_article(subject: &str) -> &str {
    for article in ["a ", "an "] {
        if let Some(rest) = subject.strip_prefix(article) {
            let first_word = rest.split_whitespace().next().unwrap_or_default();
            if !first_word.ends_with("'s") {
                return rest;
            }
        }
    }
    subject
}

fn split_subject_suffix(subject: &str) -> (&str, &str) {
    const SUFFIXES: &[&str] = &[
        " you control",
        " you don't control",
        " your team controls",
        " that player controls",
        " that player or that object's controller controls",
        " you own",
        " you don't own",
        " an opponent owns",
        " a player owns",
        " the active player owns",
        " the player who cast this spell owns",
        " that player owns",
        " a teammate owns",
        " defending player owns",
        " an attacking player owns",
        " the damaged player owns",
        " target player owns",
        " target opponent owns",
        " that object's controller owns",
        " that object's owner owns",
    ];
    for suffix in SUFFIXES {
        if let Some(base) = subject.strip_suffix(suffix) {
            return (base, suffix);
        }
    }
    const CLAUSE_MARKERS: &[&str] = &[
        " in ",
        " with ",
        " without ",
        " that ",
        " from ",
        " named ",
        " of ",
    ];
    let lower = subject.to_ascii_lowercase();
    if let Some(split_at) = CLAUSE_MARKERS
        .iter()
        .filter_map(|marker| lower.find(marker))
        .min()
    {
        return (&subject[..split_at], &subject[split_at..]);
    }
    (subject, "")
}

pub(crate) fn pluralized_subject_text(filter: &ObjectFilter) -> String {
    pluralized_filter_text(filter, true)
}

/// The plural noun a number counts ("two or more Equipment"): the numeral
/// already quantifies the set, so an unscoped noun never takes "All".
pub(crate) fn pluralized_counted_noun_text(filter: &ObjectFilter) -> String {
    pluralized_filter_text(filter, false)
}

fn pluralized_filter_text(filter: &ObjectFilter, quantify_unscoped: bool) -> String {
    if let Some(subject) = shared_head_characteristic_anthem_subject(filter) {
        return subject;
    }
    if filter.card_types.as_slice() == [crate::types::CardType::Creature]
        && filter.any_of.len() == 2
    {
        let selectors = filter
            .any_of
            .iter()
            .map(|branch| {
                let mut plain = branch.clone();
                let noun = if plain.token && plain.subtypes.is_empty() {
                    plain.token = false;
                    "tokens".to_string()
                } else if !plain.token && plain.subtypes.len() == 1 {
                    let noun = pluralize_subject_clause(&plain.subtypes[0].to_string());
                    plain.subtypes.clear();
                    noun
                } else {
                    return None;
                };
                (plain == ObjectFilter::default()).then_some(noun)
            })
            .collect::<Option<Vec<_>>>();
        if let Some(selectors) = selectors {
            let mut base = filter.clone();
            base.any_of.clear();
            base.set_relative_characteristic_list_surface(false);
            let connective = match filter.union_surface.connective() {
                crate::filter::ObjectFilterUnionConnective::AndOr => "and/or",
                crate::filter::ObjectFilterUnionConnective::Or => "or",
            };
            return format!(
                "{} that are {} {connective} {}",
                pluralized_subject_text(&base),
                selectors[0],
                selectors[1]
            );
        }
    }
    // Coordinated relative characteristic lists put the grammatical head
    // before the final selector ("a creature you control that's a Zombie
    // and/or token").  The local fallback pluralizer normally pluralizes the
    // rightmost noun, which leaves that head singular.  Reuse the compiled
    // text pluralizer for this authored surface; it understands both the
    // relative-clause agreement and each coordinated selector.
    if filter.has_relative_characteristic_list_surface() {
        return crate::runtime_display::pluralize_noun_phrase_for_trigger(&subject_text(filter));
    }
    if filter.has_relative_attachment_state_surface() && filter.any_of.len() == 2 {
        let mut base_filter = None;
        let mut attachments = Vec::new();
        for branch in &filter.any_of {
            let mut branch_base = branch.clone();
            // "with an Aura attached to it" / "with an Equipment attached to
            // it" is the same attachment state as the tag form.
            let attached_adjective = branch_base.with_attached_object.as_deref().and_then(|attached| {
                let mut rest = attached.clone();
                rest.zone = None;
                let adjective = match rest.subtypes.as_slice() {
                    [crate::types::Subtype::Aura] => "enchanted",
                    [crate::types::Subtype::Equipment] => "equipped",
                    _ => return None,
                };
                rest.subtypes.clear();
                rest.card_types.clear();
                (rest == crate::filter::ObjectFilter::default()).then_some(adjective)
            });
            if let Some(adjective) = attached_adjective {
                branch_base.with_attached_object = None;
                attachments.push(adjective.to_string());
            } else {
                let Some(index) = branch_base
                    .tagged_constraints
                    .iter()
                    .position(|constraint| {
                        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                            && matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
                    })
                else {
                    attachments.clear();
                    break;
                };
                attachments.push(
                    branch_base
                        .tagged_constraints
                        .remove(index)
                        .tag
                        .as_str()
                        .to_string(),
                );
            }
            if base_filter
                .as_ref()
                .is_some_and(|base| base != &branch_base)
            {
                attachments.clear();
                break;
            }
            base_filter = Some(branch_base);
        }
        if attachments.len() == 2
            && attachments[0] != attachments[1]
            && let Some(mut base) = base_filter
        {
            base.set_relative_attachment_state_surface(false);
            return format!(
                "{} that are {} or {}",
                pluralized_subject_text(&base),
                attachments[0],
                attachments[1]
            );
        }
    }
    if filter.has_relative_attachment_state_surface()
        && let Some(attachment) = &filter.with_attached_object
    {
        let mut base = filter.clone();
        base.with_attached_object = None;
        base.set_relative_attachment_state_surface(false);
        // "Creatures you control that are equipped" (Hexgold Hoverwings): an
        // attached Equipment (or Fortification) is the "equipped" state, not
        // an enchantment.
        let mut bare_attachment = attachment.as_ref().clone();
        bare_attachment.union_surface = Default::default();
        for (subtype, state) in [
            (crate::types::Subtype::Equipment, "equipped"),
            (crate::types::Subtype::Fortification, "fortified"),
            // CR 303.4e: an object with an Aura attached is "enchanted".
            (crate::types::Subtype::Aura, "enchanted"),
        ] {
            let mut probe = ObjectFilter::default();
            probe.subtypes = vec![subtype];
            if bare_attachment == probe {
                return format!("{} that are {state}", pluralized_subject_text(&base));
            }
        }
        return format!(
            "{} that are enchanted by {}",
            pluralized_subject_text(&base),
            pluralize_subject_clause(&attachment.description())
        );
    }
    let mut subject = subject_text(filter);
    if filter.has_relative_attachment_state_surface()
        && let Some(attachment) = filter.tagged_constraints.iter().find_map(|constraint| {
            (constraint.relation == TaggedOpbjectRelation::IsTaggedObject)
                .then_some(constraint.tag.as_str())
                .filter(|tag| matches!(*tag, "enchanted" | "equipped" | "fortified"))
        })
    {
        let without_article = strip_plural_subject_article(&subject);
        if let Some(base) = without_article.strip_prefix(&format!("{attachment} ")) {
            return format!("{} that are {attachment}", pluralize_subject_clause(base));
        }
    }
    if subject.starts_with("another ") {
        subject = subject.replacen("another ", "other ", 1);
    }
    if filter.has_conjunctive_set_surface()
        && let Some(serial) = pluralize_serial_subject_list(&subject)
    {
        return serial;
    }
    if let Some((base, tail)) = subject.split_once(" blocking or blocked by ") {
        return format!(
            "{} blocking or blocked by {}",
            pluralize_noun_phrase(base),
            tail
        );
    }
    let should_preserve_singular = (subject.starts_with("enchanted ")
        || subject.starts_with("equipped "))
        && filter.controller.is_none()
        && filter.owner.is_none()
        && !filter.other;
    if should_preserve_singular || subject.starts_with("this ") || subject.starts_with("that ") {
        return subject;
    }

    // Strip indefinite articles from object nouns, including each side of a
    // compound filter such as "artifact or enchantment you control".
    let subject = strip_plural_subject_article(&subject).to_string();

    let (base, suffix) = split_subject_suffix(&subject);
    if !base.is_empty() {
        // Oracle quantifies unscoped grants: "All creatures have protection
        // from black", never bare "Creatures have ...".
        let prefix_all = quantify_unscoped
            && suffix.is_empty()
            && !base.contains(" or ")
            && !base.contains(" and ")
            && !base.contains(' ')
            && base
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic());
        let subject = pluralize_subject_clause(&subject);
        return if prefix_all {
            format!("All {subject}")
        } else {
            subject
        };
    }

    subject
}

fn pluralize_serial_subject_list(subject: &str) -> Option<String> {
    let subject = strip_plural_subject_article(subject.trim());
    let (base, suffix) = split_subject_suffix(subject);
    let (separator, connective) = if base.contains(", and ") {
        (", and ", "and")
    } else if base.contains(", or ") {
        (", or ", "or")
    } else {
        return None;
    };
    let normalized = base.replace(separator, ", ");
    let parts = normalized
        .split(", ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(pluralize_noun_phrase)
        .collect::<Vec<_>>();
    if parts.len() < 3 {
        return None;
    }
    let joined = format!(
        "{}, {connective} {}",
        parts[..parts.len() - 1].join(", "),
        parts.last()?
    );
    Some(format!("{joined}{suffix}"))
}

fn exact_one_condition_antecedent_subject(
    filter: &ObjectFilter,
    condition: Option<&crate::ConditionExpr>,
) -> Option<String> {
    let Some(crate::ConditionExpr::CountComparison {
        count: AnthemCountExpression::MatchingFilter(counted_filter),
        comparison: Comparison::Equal(1),
        ..
    }) = condition
    else {
        return None;
    };
    if filter != counted_filter {
        return None;
    }
    let [card_type] = filter.card_types.as_slice() else {
        return None;
    };
    Some(format!("that {}", card_type.name()))
}

fn subtype_creature_anthem_subject(filter: &ObjectFilter) -> Option<String> {
    if filter.zone != Some(Zone::Battlefield)
        || filter.controller != Some(PlayerFilter::You)
        || filter.owner.is_some()
        || filter.card_types != [CardType::Creature]
        || !filter.all_card_types.is_empty()
        || filter.subtypes.len() < 2
        || filter.type_or_subtype_union
        || !filter.excluded_card_types.is_empty()
        || !filter.excluded_subtypes.is_empty()
    {
        return None;
    }

    let subtype_text = filter
        .subtypes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" or ");
    let article = indefinite_article_for(&subtype_text);
    let other = if filter.other { "other " } else { "" };
    Some(format!(
        "Each {other}creature you control that's {article} {subtype_text}"
    ))
}

fn pluralize_subject_clause(subject: &str) -> String {
    let subject = strip_plural_subject_article(subject.trim());
    let (qualified_base, qualified_suffix) = split_subject_suffix(subject);
    if !qualified_suffix.is_empty()
        && (qualified_suffix.contains(" or ") || qualified_suffix.contains(" and "))
    {
        return format!(
            "{}{}",
            pluralize_subject_clause(qualified_base),
            qualified_suffix
        );
    }
    if let Some((head, tail)) = subject.split_once(" or ") {
        return format!(
            "{} or {}",
            pluralize_subject_clause(head),
            pluralize_subject_clause(tail)
        );
    }
    if let Some((head, tail)) = subject.split_once(" and ") {
        return format!(
            "{} and {}",
            pluralize_subject_clause(head),
            pluralize_subject_clause(tail)
        );
    }

    let (base, suffix) = split_subject_suffix(subject);
    if base.is_empty() {
        subject.to_string()
    } else {
        // The relative clause's verb agrees with the plural head
        // ("creatures that share a color with equipped creature").
        let suffix = match suffix.strip_prefix(" that shares ") {
            Some(rest) => std::borrow::Cow::Owned(format!(" that share {rest}")),
            None => std::borrow::Cow::Borrowed(suffix),
        };
        format!("{}{}", pluralize_noun_phrase(base), suffix)
    }
}

fn simple_pluralize(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    if lower == "plains" || lower == "urzas" {
        return word.to_string();
    }
    if lower == "elf" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Elves".to_string()
        } else {
            "elves".to_string()
        };
    }
    if lower == "dwarf" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Dwarves".to_string()
        } else {
            "dwarves".to_string()
        };
    }
    if lower == "wolf" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Wolves".to_string()
        } else {
            "wolves".to_string()
        };
    }
    if lower == "werewolf" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Werewolves".to_string()
        } else {
            "werewolves".to_string()
        };
    }
    if matches!(
        lower.as_str(),
        "myr" | "merfolk" | "equipment" | "fish" | "samurai"
    ) {
        return word.to_string();
    }
    if lower == "ox" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Oxen".to_string()
        } else {
            "oxen".to_string()
        };
    }
    if lower == "mouse" {
        return if word
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            "Mice".to_string()
        } else {
            "mice".to_string()
        };
    }
    if lower.ends_with('s')
        || lower.ends_with('x')
        || lower.ends_with('z')
        || lower.ends_with("ch")
        || lower.ends_with("sh")
    {
        format!("{word}es")
    } else if lower.ends_with('y')
        && lower.len() > 1
        && !matches!(
            lower.chars().nth(lower.len() - 2),
            Some('a' | 'e' | 'i' | 'o' | 'u')
        )
    {
        format!("{}ies", &word[..word.len() - 1])
    } else if matches!(lower.as_str(), "hero" | "potato" | "tomato") {
        // English -o plurals are irregular (Heroes, but Rhinos); enumerate
        // the -es cases that appear as game nouns.
        format!("{word}es")
    } else {
        format!("{word}s")
    }
}

fn pluralize_noun_phrase(phrase: &str) -> String {
    if let Some(rest) = phrase.strip_prefix("another ") {
        return format!("other {}", pluralize_noun_phrase(rest));
    }

    const NOUNS: &[(&str, &str)] = &[
        ("permanent", "permanents"),
        ("creature", "creatures"),
        ("artifact", "artifacts"),
        ("enchantment", "enchantments"),
        ("land", "lands"),
        ("planeswalker", "planeswalkers"),
        ("battle", "battles"),
        ("spell", "spells"),
        ("card", "cards"),
        ("token", "tokens"),
        ("ability", "abilities"),
        ("source", "sources"),
    ];

    let lower = phrase.to_ascii_lowercase();
    // `ObjectFilter::description` may already expose a plural coordinated
    // set (for example, "lands you control and land cards you own ...").
    // Track both singular and plural noun matches so this helper stays
    // idempotent instead of producing "landses" or "lands cards".
    let mut best_match: Option<(usize, usize, Option<&'static str>)> = None;
    for &(singular, plural) in NOUNS {
        for (noun, replacement) in [(singular, Some(plural)), (plural, None)] {
            let mut search_start = 0;
            while let Some(relative_pos) = lower[search_start..].find(noun) {
                let pos = search_start + relative_pos;
                let before_ok = pos == 0 || phrase.as_bytes()[pos - 1] == b' ';
                let after_pos = pos + noun.len();
                let after_ok = after_pos >= phrase.len()
                    || phrase.as_bytes()[after_pos] == b' '
                    || phrase.as_bytes()[after_pos] == b'.';
                if before_ok
                    && after_ok
                    && best_match
                        .as_ref()
                        .is_none_or(|(best_pos, _, _)| pos >= *best_pos)
                {
                    best_match = Some((pos, noun.len(), replacement));
                }
                search_start = after_pos;
            }
        }
    }

    if let Some((pos, noun_len, replacement)) = best_match {
        let Some(plural) = replacement else {
            return phrase.to_string();
        };
        let suffix_start = pos + noun_len;
        return format!("{}{}{}", &phrase[..pos], plural, &phrase[suffix_start..]);
    }

    pluralize_terminal_word(phrase)
}

fn indefinite_article_for(word: &str) -> &'static str {
    match word.chars().next().map(|ch| ch.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

pub(super) fn with_indefinite_article_unless_present(text: String) -> String {
    if text.starts_with("a ")
        || text.starts_with("an ")
        || text.starts_with("the ")
        || text.starts_with("your ")
        || text.starts_with("their ")
        || text.starts_with("this ")
        || text.starts_with("that ")
    {
        text
    } else {
        format!("{} {text}", indefinite_article_for(&text))
    }
}

fn pluralize_terminal_word(phrase: &str) -> String {
    if let Some((head, tail)) = phrase.rsplit_once(' ') {
        if head.trim().is_empty() {
            simple_pluralize(tail)
        } else {
            format!("{head} {}", simple_pluralize(tail))
        }
    } else {
        simple_pluralize(phrase)
    }
}

fn grant_subject_text(filter: &ObjectFilter) -> String {
    if let Some(subject) = spell_grant_subject_text(filter) {
        return subject;
    }
    pluralized_subject_text(filter)
}

pub fn grant_subject_with_set_quantifier(
    filter: &ObjectFilter,
    surface: Option<ironsmith_core::SetQuantifierSurface>,
) -> (String, bool) {
    let (subject, singular) = match surface {
        Some(ironsmith_core::SetQuantifierSurface::Each) => {
            let mut subject = if let Some(spell_subject) = spell_grant_subject_text(filter) {
                if let Some(index) = spell_subject.find("spells") {
                    format!(
                        "{}spell{}",
                        &spell_subject[..index],
                        &spell_subject[index + "spells".len()..]
                    )
                } else {
                    spell_subject
                }
            } else {
                strip_article(filter.description())
            };
            if subject.starts_with("another ") {
                subject = subject.replacen("another ", "other ", 1);
            }
            (format!("Each {}", lowercase_first_ascii(&subject)), true)
        }
        Some(ironsmith_core::SetQuantifierSurface::All) => {
            let subject = lowercase_first_ascii(&grant_subject_text(filter));
            // Unscoped generic filters already describe themselves with an
            // implicit "All" (for example, `creature` -> "All creatures").
            // The authored set quantifier owns that surface here, so avoid
            // stacking the two sources into "All all creatures".
            let subject = subject.strip_prefix("all ").unwrap_or(&subject);
            (format!("All {subject}"), false)
        }
        Some(ironsmith_core::SetQuantifierSurface::They) => ("They".to_string(), false),
        Some(ironsmith_core::SetQuantifierSurface::Those) => (
            format!(
                "Those {}",
                lowercase_first_ascii(&pluralized_subject_text(filter))
            ),
            false,
        ),
        None => (
            grant_subject_text(filter),
            filter.first_spell_cast_each_turn,
        ),
    };
    (capitalize_excluded_subtype_terms(filter, subject), singular)
}

fn describe_filter_comparison(cmp: &crate::filter::Comparison) -> String {
    crate::filter::describe_comparison(cmp)
}

/// "Creature and planeswalker spells you cast" can lower with the shared
/// spell fields (caster, stack kind, mana-cost requirement) repeated on each
/// coordinated card-type arm instead of on the head. Move identical shared
/// fields to the head so the coordinated spell reader applies.
fn hoist_shared_coordinated_spell_fields(filter: &ObjectFilter) -> Option<ObjectFilter> {
    let mut shared: Option<ObjectFilter> = None;
    let mut branches = Vec::new();
    for branch in &filter.any_of {
        let [card_type] = branch.card_types.as_slice() else {
            return None;
        };
        let mut rest = branch.clone();
        rest.card_types.clear();
        if rest.stack_kind != Some(crate::filter::StackObjectKind::Spell) || rest.cast_by.is_none() {
            return None;
        }
        match &shared {
            Some(existing) if *existing != rest => return None,
            Some(_) => {}
            None => shared = Some(rest),
        }
        branches.push(ObjectFilter::default().with_type(*card_type));
    }
    let shared = shared?;
    let mut probe = shared.clone();
    probe.cast_by = None;
    probe.stack_kind = None;
    probe.has_mana_cost = false;
    probe.zone = None;
    if probe != ObjectFilter::default() {
        return None;
    }
    let mut hoisted = filter.clone();
    hoisted.cast_by = shared.cast_by.clone();
    hoisted.stack_kind = shared.stack_kind;
    hoisted.has_mana_cost = shared.has_mana_cost;
    hoisted.any_of = branches;
    Some(hoisted)
}

fn spell_grant_subject_text(filter: &ObjectFilter) -> Option<String> {
    if filter.has_conjunctive_set_surface()
        && filter.stack_kind.is_none()
        && filter.cast_by.is_none()
        && filter.any_of.len() >= 2
        && let Some(hoisted) = hoist_shared_coordinated_spell_fields(filter)
    {
        return spell_grant_subject_text(&hoisted);
    }
    let is_spell_subject = matches!(
        filter.stack_kind,
        Some(crate::filter::StackObjectKind::Spell)
    ) || filter.has_mana_cost
        && (filter.cast_by.is_some()
            || matches!(
                filter.zone,
                Some(
                    Zone::Stack
                        | Zone::Hand
                        | Zone::Graveyard
                        | Zone::Exile
                        | Zone::Library
                        | Zone::Command
                )
            ));
    if !is_spell_subject {
        return None;
    }

    let coordinated_card_types = filter
        .has_conjunctive_set_surface()
        .then(|| {
            filter
                .any_of
                .iter()
                .map(|branch| {
                    let [card_type] = branch.card_types.as_slice() else {
                        return None;
                    };
                    (branch == &ObjectFilter::default().with_type(*card_type)).then_some(*card_type)
                })
                .collect::<Option<Vec<_>>>()
        })
        .flatten()
        .filter(|card_types| card_types.len() >= 2);

    // A spell's controller is independent of who cast it (most visibly for
    // spell copies). Preserve the generic description for arbitrary
    // controller-qualified stack filters, but let the exact coordinated
    // card-type shape below keep its shared noun: "instant and sorcery
    // spells you control", not "instants and sorcery spells you control".
    let coordinated_controller_scope =
        matches!(filter.zone, Some(Zone::Stack)) && filter.controller.is_some();
    if coordinated_controller_scope {
        let mut base = filter.clone();
        base.controller = None;
        base.any_of.clear();
        base.set_conjunctive_set_surface(false);
        // The spell noun already carries this semantic distinction; it does
        // not add another surface qualifier to the coordinated type head.
        base.has_mana_cost = false;
        // A color on the outer filter qualifies the shared spell head, not
        // either coordinated card-type arm independently. The specialized
        // path below renders that color before `instant and sorcery spells`;
        // do not force it through the generic arm-by-arm pluralizer.
        base.colors = None;
        if coordinated_card_types.is_none()
            || filter.cast_by.is_some()
            || base != ObjectFilter::spell()
        {
            return Some(pluralized_subject_text(filter));
        }
    }

    let mut qualifiers = Vec::new();
    if filter.nontoken {
        qualifiers.push("nontoken".to_string());
    }
    if filter.colorless {
        qualifiers.push("colorless".to_string());
    }
    if filter.multicolored {
        qualifiers.push("multicolored".to_string());
    }
    if filter.monocolored {
        qualifiers.push("monocolored".to_string());
    }
    if let Some(colors) = filter.colors {
        qualifiers.push(join_with_and(&color_list(colors)));
    }
    if filter.historic {
        qualifiers.push("historic".to_string());
    }
    if filter.nonhistoric {
        qualifiers.push("nonhistoric".to_string());
    }
    if filter.is_commander {
        qualifiers.push("commander".to_string());
    }
    // "Legendary creature spells you cast have convoke." (We Ride at Dawn)
    for supertype in &filter.supertypes {
        qualifiers.push(supertype.name().to_ascii_lowercase());
    }
    for card_type in &filter.excluded_card_types {
        qualifiers.push(format!("non{}", card_type.name().to_ascii_lowercase()));
    }
    for supertype in &filter.excluded_supertypes {
        qualifiers.push(format!("non{}", supertype.name().to_ascii_lowercase()));
    }
    if !filter.subtypes.is_empty() {
        qualifiers.push(join_with_and(
            &filter
                .subtypes
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>(),
        ));
    }
    // "Artifact creature spells you cast have affinity for artifacts."
    // (Mycosynth Golem): every listed type at once.
    if !filter.all_card_types.is_empty() {
        qualifiers.push(
            filter
                .all_card_types
                .iter()
                .map(|card_type| card_type.name().to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    if let Some(card_types) = coordinated_card_types.as_ref() {
        qualifiers.push(join_with_and(
            &card_types
                .iter()
                .map(|card_type| card_type.name().to_ascii_lowercase())
                .collect::<Vec<_>>(),
        ));
    } else if !filter.card_types.is_empty() {
        qualifiers.push(join_with_and(
            &filter
                .card_types
                .iter()
                .map(|card_type| card_type.name().to_ascii_lowercase())
                .collect::<Vec<_>>(),
        ));
    }

    let mut subject = if filter.first_spell_cast_each_turn {
        if qualifiers.is_empty() {
            "the first spell".to_string()
        } else {
            format!("the first {} spell", qualifiers.join(" "))
        }
    } else if qualifiers.is_empty() {
        "spells".to_string()
    } else {
        format!("{} spells", qualifiers.join(" "))
    };

    if let Some(cast_by) = &filter.cast_by {
        match cast_by {
            crate::target::PlayerFilter::You => subject.push_str(" you cast"),
            crate::target::PlayerFilter::Opponent => subject.push_str(" your opponents cast"),
            other => subject.push_str(&format!(" cast by {}", other.description())),
        }
    }
    if coordinated_controller_scope {
        let controller = describe_player_filter(
            filter
                .controller
                .as_ref()
                .expect("controller scope checked above"),
        );
        subject.push(' ');
        subject.push_str(&controller);
        subject.push(' ');
        subject.push_str(if controller == "you" {
            "control"
        } else {
            "controls"
        });
    }

    let zone_suffix = match filter.zone {
        Some(Zone::Hand) => Some(match filter.owner.as_ref() {
            Some(crate::target::PlayerFilter::You) => "from your hand".to_string(),
            Some(owner) => format!("from {} hand", owner.description()),
            None => "from your hand".to_string(),
        }),
        Some(Zone::Graveyard) => Some(match filter.owner.as_ref() {
            Some(crate::target::PlayerFilter::You) => "from your graveyard".to_string(),
            Some(owner) => format!("from {} graveyard", owner.description()),
            None => "from a graveyard".to_string(),
        }),
        Some(Zone::Exile) => Some(match filter.owner.as_ref() {
            Some(crate::target::PlayerFilter::You) => "from exile you own".to_string(),
            Some(owner) => format!("from exile {}", owner.description()),
            None => "from exile".to_string(),
        }),
        Some(Zone::Library) => Some(match filter.owner.as_ref() {
            Some(crate::target::PlayerFilter::You) => "from your library".to_string(),
            Some(owner) => format!("from {} library", owner.description()),
            None => "from a library".to_string(),
        }),
        Some(Zone::Command) => Some("from the command zone".to_string()),
        _ => None,
    };
    if let Some(zone_suffix) = zone_suffix {
        subject.push(' ');
        subject.push_str(&zone_suffix);
    }

    if filter.first_spell_cast_each_turn {
        subject.push_str(" each turn");
    }

    if let Some(source_filter) = &filter.mana_from_source_spent_to_cast {
        subject.push_str(" that mana from ");
        subject.push_str(&with_indefinite_article_unless_present(
            source_filter.description(),
        ));
        subject.push_str(" was spent to cast");
    }

    if let Some(power) = &filter.power {
        subject.push_str(" with power ");
        subject.push_str(&describe_filter_comparison(power));
    }
    if let Some(toughness) = &filter.toughness {
        subject.push_str(" with toughness ");
        subject.push_str(&describe_filter_comparison(toughness));
    }
    if let Some(mana_value) = &filter.mana_value {
        subject.push_str(" with mana value ");
        subject.push_str(&describe_filter_comparison(mana_value));
    }

    Some(subject)
}

fn subject_verb_and_possessive(subject: &str) -> (&'static str, &'static str) {
    let singular = subject.starts_with("enchanted ")
        || subject.starts_with("equipped ")
        || subject.starts_with("this ")
        || subject.starts_with("that ")
        || subject.starts_with("Each ");
    if singular {
        ("is", "its")
    } else {
        ("are", "their")
    }
}

/// Anthem effect: "Creatures you control get +N/+M"
pub use ironsmith_core::{AnthemCountExpression, AnthemValue};

trait AnthemValueRuntimeExt {
    fn evaluate(&self, game: &GameState, source: ObjectId, controller: PlayerId) -> i32;
}

impl AnthemValueRuntimeExt for AnthemValue {
    fn evaluate(&self, game: &GameState, source: ObjectId, controller: PlayerId) -> i32 {
        match self {
            Self::Fixed(value) => *value,
            Self::Dynamic(value) => crate::continuous::resolve_value_direct(
                value,
                game.objects_map(),
                &[],
                &game.battlefield,
                game.commander_objects(),
                source,
                controller,
                game,
            ),
            Self::PerCount { multiplier, count } => {
                let resolved = resolve_anthem_count_expression(count, game, source, controller);
                if matches!(
                    count,
                    AnthemCountExpression::UnspentMana { .. }
                        | AnthemCountExpression::TotalUnspentMana(_)
                        | AnthemCountExpression::PlayerCounters(_, _)
                ) {
                    // Game quantities saturate at the signed P/T range.
                    i32::try_from(i128::from(*multiplier).saturating_mul(i128::from(resolved)))
                        .unwrap_or(if (*multiplier < 0) == (resolved < 0) {
                            i32::MAX
                        } else {
                            i32::MIN
                        })
                } else {
                    multiplier.saturating_mul(resolved)
                }
            }
            Self::CappedPerCount {
                multiplier,
                count,
                maximum,
            } => {
                let resolved = resolve_anthem_count_expression(count, game, source, controller);
                if matches!(
                    count,
                    AnthemCountExpression::UnspentMana { .. }
                        | AnthemCountExpression::TotalUnspentMana(_)
                        | AnthemCountExpression::PlayerCounters(_, _)
                ) {
                    let exact = i128::from(*multiplier)
                        .saturating_mul(i128::from(resolved))
                        .min(i128::from(*maximum));
                    ironsmith_core::quantity::clamp_i32(
                        ironsmith_core::quantity::clamp_i64_from_i128(exact),
                    )
                } else {
                    multiplier.saturating_mul(resolved).min(*maximum)
                }
            }
        }
    }
}

fn anthem_value_as_layer_value(value: &AnthemValue) -> Option<Value> {
    match value {
        AnthemValue::Fixed(value) => Some(Value::Fixed(*value)),
        // CR 107.1b. A modifier written as -X/-X with X equal to
        // life total uses zero for a negative X. Preserve the signed
        // arithmetic of unrelated expressions and P/T setting effects.
        AnthemValue::Dynamic(value) if matches!(value.unhinted(),
            Value::Scaled(inner, multiplier) if *multiplier < 0
                && matches!(inner.unhinted(), Value::LifeTotal(_))) =>
        {
            Some(Value::Min(Box::new(value.clone()), Box::new(Value::Fixed(0))))
        }
        // Linked cards supply their current characteristics in exile (CR
        // 607.2a). Static discovery has no layer frame for the donor yet.
        AnthemValue::Dynamic(value) if matches!(value.unhinted(),
            Value::PowerOf(spec) | Value::ToughnessOf(spec)
            if matches!(spec.unhinted(), crate::target::ChooseSpec::Tagged(tag)
                if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)) => Some(value.clone()),
        AnthemValue::Dynamic(value)
            if ironsmith_core::anthem_model::supports_controller_state_anthem_value(value)
                || ironsmith_core::anthem_model::supports_scoped_reference_anthem_value(value)
                || ironsmith_core::anthem_model::supports_recipient_relative_anthem_value(value) =>
        {
            Some(value.clone())
        }
        // Legacy object-/resolution-relative Dynamic values retain their
        // original discovery path until their source/affected context is
        // explicitly supported by the layer adapter.
        AnthemValue::Dynamic(_) => None,
        // Counts relative to the recipient need the recipient's layer-2
        // controller. Evaluating them during static discovery instead can
        // recursively rediscover this very anthem through a graveyard read.
        AnthemValue::PerCount {
            multiplier,
            count: AnthemCountExpression::MatchingFilter(filter),
        }
        | AnthemValue::CappedPerCount {
            multiplier,
            count: AnthemCountExpression::MatchingFilter(filter),
            ..
        } => {
            let scaled = if *multiplier == 1 {
                Value::Count(filter.clone())
            } else {
                Value::CountScaled(filter.clone(), *multiplier)
            };
            Some(match value {
                AnthemValue::CappedPerCount { maximum, .. } => {
                    Value::Min(Box::new(scaled), Box::new(Value::Fixed(*maximum)))
                }
                _ => scaled,
            })
        }
        // The recipient's cost includes layer-1 copy effects before its
        // power and toughness are modified in layer 7c (CR 613.1, 707.2).
        AnthemValue::PerCount {
            multiplier,
            count: AnthemCountExpression::ManaSymbolsOfColorInAffectedCost(color),
        }
        | AnthemValue::CappedPerCount {
            multiplier,
            count: AnthemCountExpression::ManaSymbolsOfColorInAffectedCost(color),
            ..
        } => {
            let symbols = Value::ManaSymbolsInManaCostOf {
                spec: Box::new(crate::target::ChooseSpec::Iterated),
                color: *color,
            };
            let scaled = if *multiplier == 1 {
                symbols
            } else {
                Value::Scaled(Box::new(symbols), *multiplier)
            };
            Some(match value {
                AnthemValue::CappedPerCount { maximum, .. } => {
                    Value::Min(Box::new(scaled), Box::new(Value::Fixed(*maximum)))
                }
                _ => scaled,
            })
        }
        // Compare mana costs after layer 1 has applied copy effects (CR 613.1a).
        AnthemValue::PerCount {
            multiplier,
            count: AnthemCountExpression::GreatestManaValueAmong(filter),
        } => {
            let value = Value::GreatestManaValue(filter.clone());
            Some(if *multiplier == 1 { value } else { Value::Scaled(Box::new(value), *multiplier) })
        }
        AnthemValue::PerCount { .. } => None,
        AnthemValue::CappedPerCount { .. } => None,
    }
}

fn creature_type_scale(value: &AnthemValue) -> Option<crate::continuous::TypeCountScale> {
    let (multiplier, maximum) = match value {
        AnthemValue::Fixed(0) => (0, None),
        AnthemValue::PerCount {
            multiplier,
            count: AnthemCountExpression::CreatureTypesAmong(filter),
        } if filter == &ObjectFilter::source() => (*multiplier, None),
        AnthemValue::CappedPerCount {
            multiplier,
            count: AnthemCountExpression::CreatureTypesAmong(filter),
            maximum,
        } if filter == &ObjectFilter::source() => (*multiplier, Some(*maximum)),
        _ => return None,
    };
    Some(crate::continuous::TypeCountScale {
        multiplier,
        maximum,
    })
}

fn color_count_multiplier(value: &AnthemValue) -> Option<i32> {
    match value {
        AnthemValue::Fixed(0) => Some(0),
        AnthemValue::PerCount {
            multiplier,
            count: AnthemCountExpression::ColorsOfAffected,
        } => Some(*multiplier),
        _ => None,
    }
}

fn strip_article(text: String) -> String {
    if let Some(rest) = text.strip_prefix("a ") {
        return rest.to_string();
    }
    if let Some(rest) = text.strip_prefix("an ") {
        return rest.to_string();
    }
    text
}

/// Bare battlefield filters need an explicit zone when they are used as a
/// count subject. Controller, owner, combat, and attachment predicates already
/// make the battlefield provenance clear.
fn anthem_count_filter_needs_battlefield_surface(filter: &ObjectFilter, subject: &str) -> bool {
    filter.zone == Some(Zone::Battlefield)
        // An attachment is on the battlefield by definition ("each Aura
        // attached to this creature").
        && filter.attached_to_object.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && !subject.contains(" in ")
        && !subject.contains(" on ")
        && !filter.attacking
        && !filter.nonattacking
        && !filter.blocking
        && !filter.nonblocking
        && !filter.blocked
        && !filter.unblocked
        && !filter.didnt_enter_battlefield_this_turn
        && !filter.entered_battlefield_this_turn
        && filter.entered_battlefield_controller.is_none()
        && !filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject)
}

fn describe_anthem_for_each_matching_filter(filter: &ObjectFilter) -> String {
    let mut subject = strip_article(filter.description());
    if let Some(rest) = subject.strip_prefix("another ") {
        subject = format!("other {rest}");
    }
    if anthem_count_filter_needs_battlefield_surface(filter, &subject) {
        subject.push_str(" on the battlefield");
    }
    subject
}

fn describe_source_reference_surface(surface: &SourceReferenceSurface) -> String {
    surface.display_text()
}

fn sticker_action_count_noun(action: crate::events::KeywordActionKind) -> &'static str {
    match action {
        crate::events::KeywordActionKind::NameSticker => "name sticker",
        crate::events::KeywordActionKind::ArtSticker => "art sticker",
        crate::events::KeywordActionKind::AbilitySticker => "ability sticker",
        crate::events::KeywordActionKind::PowerToughnessSticker => "power and toughness sticker",
        _ => "sticker",
    }
}

fn describe_sticker_count_subject(
    action: crate::events::KeywordActionKind,
    surface: Option<&SourceReferenceSurface>,
    min_name_letters: Option<u32>,
    max_name_letters: Option<u32>,
) -> String {
    let source_text = surface
        .map(describe_source_reference_surface)
        .unwrap_or_else(|| ironsmith_core::filter_model::this_perm().to_string());
    let mut text = format!("{} on {source_text}", sticker_action_count_noun(action));
    if let Some(min_letters) = min_name_letters {
        let min_letters_text =
            number_word_u32(min_letters).unwrap_or_else(|| min_letters.to_string());
        text.push_str(&format!(" with {min_letters_text} or more letters"));
    }
    if let Some(max_letters) = max_name_letters {
        let max_letters_text =
            number_word_u32(max_letters).unwrap_or_else(|| max_letters.to_string());
        text.push_str(&format!(" with {} or fewer letters", max_letters_text));
    }
    text
}

fn counter_source_location(expr: &AnthemCountExpression) -> Option<(CounterType, String)> {
    match expr {
        AnthemCountExpression::CountersOnSource(counter_type) => {
            Some((*counter_type, ironsmith_core::filter_model::this_perm().to_string()))
        }
        AnthemCountExpression::CountersOnSourceWithSurface {
            counter_type,
            surface,
        } => Some((*counter_type, describe_source_reference_surface(surface))),
        AnthemCountExpression::CountersOnSourceWithPronoun { counter_type, .. } => {
            Some((*counter_type, ironsmith_core::filter_model::this_perm().to_string()))
        }
        AnthemCountExpression::CountersOnAffected(counter_type) => {
            Some((*counter_type, "it".to_string()))
        }
        _ => None,
    }
}

fn matching_counter_source_location(
    left: &AnthemCountExpression,
    right: &AnthemCountExpression,
) -> Option<(CounterType, String)> {
    let (left_counter, left_location) = counter_source_location(left)?;
    let (right_counter, right_location) = counter_source_location(right)?;
    (left_counter == right_counter && left_location == right_location)
        .then_some((left_counter, left_location))
}

fn describe_player_counter_anthem_subject(
    player: &PlayerFilter,
    counter_type: CounterType,
    plural: bool,
) -> String {
    let holder = match player {
        PlayerFilter::You => "you have".to_string(),
        PlayerFilter::Opponent => "your opponents have".to_string(),
        PlayerFilter::Any => "all players have".to_string(),
        other => format!("{} has", other.description()),
    };
    let noun = if plural { "counters" } else { "counter" };
    format!("{} {noun} {holder}", counter_type.description())
}

fn describe_anthem_count_expression(expr: &AnthemCountExpression) -> String {
    match expr {
        AnthemCountExpression::MatchingFilter(filter) => {
            let mut subject = pluralized_subject_text(filter);
            if filter.owner.is_none()
                && !filter.single_graveyard
                && filter.zone == Some(Zone::Graveyard)
            {
                subject = subject.replace(" in a graveyard", " in all graveyards");
                subject = subject.replace(" in graveyard", " in all graveyards");
                if !subject.contains("graveyard") {
                    subject.push_str(" in all graveyards");
                }
            }
            if anthem_count_filter_needs_battlefield_surface(filter, &subject) {
                subject.push_str(" on the battlefield");
            }
            subject
        }
        AnthemCountExpression::GraveyardsWithAtLeastCards { minimum_cards } => {
            let count =
                number_word_u32(*minimum_cards).unwrap_or_else(|| minimum_cards.to_string());
            format!("graveyards with {count} or more cards in them")
        }
        AnthemCountExpression::GreatestManaValueAmong(filter) => {
            format!(
                "the greatest mana value among {}",
                pluralized_subject_text(filter)
            )
        }
        AnthemCountExpression::AttachedToSource(filter) => {
            format!(
                "{} attached to this creature",
                strip_article(filter.description())
            )
        }
        AnthemCountExpression::AttachedToAffected(filter) => {
            format!("{} attached to it", strip_article(filter.description()))
        }
        AnthemCountExpression::ColorsOfAffected => "color it has".to_string(),
        AnthemCountExpression::PlayersLostGame => "player who has lost the game".to_string(),
        AnthemCountExpression::ManaSymbolsOfColorInAffectedCost(color) => {
            format!("{} mana symbol in its mana cost", color.name())
        }
        AnthemCountExpression::BushidoOfAffected => "point of bushido it has".to_string(),
        AnthemCountExpression::CompletedDungeons => "dungeon you've completed".to_string(),
        AnthemCountExpression::DifferentlyNamedCompletedDungeons => "differently named dungeon you've completed".to_string(),
        AnthemCountExpression::SourcePower => "point of this creature's power".to_string(),
        AnthemCountExpression::AffectedAttackedThisTurn => {
            "time it has attacked this turn".to_string()
        }
        AnthemCountExpression::CountersOnSource(counter_type) => {
            format!("{} counter on {this_perm}", counter_type.description(), this_perm = ironsmith_core::filter_model::this_perm())
        }
        AnthemCountExpression::CountersOnSourceWithSurface {
            counter_type,
            surface,
        } => {
            format!(
                "{} counter on {}",
                counter_type.description(),
                describe_source_reference_surface(surface)
            )
        }
        AnthemCountExpression::CountersOnSourceWithPronoun { counter_type, .. } => {
            format!("{} counter on {this_perm}", counter_type.description(), this_perm = ironsmith_core::filter_model::this_perm())
        }
        AnthemCountExpression::StickersOnSource {
            action,
            surface,
            min_name_letters,
            max_name_letters,
        } => describe_sticker_count_subject(
            *action,
            surface.as_ref(),
            *min_name_letters,
            *max_name_letters,
        ),
        AnthemCountExpression::CountersOnAffected(counter_type) => {
            format!("{} counter on it", counter_type.description())
        }
        AnthemCountExpression::CountersAmong(filter, counter_type) => format!(
            "{} counter on {}",
            counter_type.description(),
            pluralized_subject_text(filter)
        ),
        AnthemCountExpression::DistinctCounterTypesAmong(filter) => format!(
            "different kind of counter among {}",
            pluralized_subject_text(filter)
        ),
        AnthemCountExpression::BasicLandTypesAmong(_) => {
            "basic land type among lands you control".to_string()
        }
        AnthemCountExpression::CreatureTypesAmong(filter) if filter == &ObjectFilter::source() => {
            "creature type it has".to_string()
        }
        AnthemCountExpression::CreatureTypesAmong(filter) => {
            format!("creature type among {}", pluralized_subject_text(filter))
        }
        AnthemCountExpression::BlockingSource => "creature blocking it".to_string(),
        AnthemCountExpression::CommanderCastCount(player) => match player {
            crate::target::PlayerFilter::You => {
                "times you've cast your commander from the command zone this game".to_string()
            }
            crate::target::PlayerFilter::Opponent => {
                "times an opponent has cast their commander from the command zone this game"
                    .to_string()
            }
            crate::target::PlayerFilter::Any => {
                "times a player has cast their commander from the command zone this game"
                    .to_string()
            }
            other => format!(
                "times {} has cast their commander from the command zone this game",
                other.description()
            ),
        },
        AnthemCountExpression::PlayerSpeed(player) => match player {
            crate::target::PlayerFilter::You => "your speed".to_string(),
            crate::target::PlayerFilter::Opponent => "an opponent's speed".to_string(),
            crate::target::PlayerFilter::Any => "a player's speed".to_string(),
            _ => "that player's speed".to_string(),
        },
        AnthemCountExpression::PlayerCounters(player, counter_type) => {
            describe_player_counter_anthem_subject(player, *counter_type, false)
        }
        AnthemCountExpression::TotalUnspentMana(player) => {
            format!("the unspent mana {} have", player.description())
        }
        AnthemCountExpression::UnspentMana { player, symbol } => {
            format!(
                "{} unspent {} mana",
                player.description(),
                mana_symbol_word(*symbol)
            )
        }
    }
}

fn describe_anthem_for_each_count_expression(expr: &AnthemCountExpression) -> Option<String> {
    if let AnthemCountExpression::MatchingFilter(filter) = expr
        && filter.zone == Some(Zone::Hand)
        && matches!(filter.owner.as_ref(), Some(PlayerFilter::You))
    {
        return Some("card in your hand".to_string());
    }

    if let AnthemCountExpression::MatchingFilter(filter) = expr
        && filter.zone == Some(Zone::Exile)
        && matches!(filter.owner.as_ref(), Some(PlayerFilter::Opponent))
    {
        let mut card_filter = filter.clone();
        card_filter.zone = None;
        card_filter.owner = None;
        card_filter.set_explicit_card_noun(true);
        return Some(format!(
            "{} your opponents own in exile",
            strip_article(card_filter.description())
        ));
    }

    if let AnthemCountExpression::MatchingFilter(filter) = expr
        && filter.zone == Some(Zone::Hand)
        && matches!(
            filter.owner.as_ref(),
            Some(PlayerFilter::ControllerOf(ObjectRef::Target))
        )
    {
        return Some("card in its controller's hand".to_string());
    }

    if let AnthemCountExpression::MatchingFilter(filter) = expr
        && filter.has_conjunctive_set_surface()
        && filter.any_of.len() >= 2
    {
        // Conjunctive count domains are additive sets, not alternatives:
        // "for each card in your hand and each foretold card you own in
        // exile." Keep shared owner/controller scope on each typed branch
        // while restoring the repeated distributive quantifier.
        let mut shared_scope = filter.clone();
        shared_scope.any_of.clear();
        shared_scope.set_conjunctive_set_surface(false);
        let supported_scope = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            controller: filter.controller.clone(),
            owner: filter.owner.clone(),
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        if shared_scope == supported_scope {
            let parts = filter
                .any_of
                .iter()
                .map(|branch| {
                    let mut described = branch.clone();
                    if described.controller.is_none() {
                        described.controller = filter.controller.clone();
                    }
                    if described.owner.is_none() {
                        described.owner = filter.owner.clone();
                    }
                    // Each arm is quantified ("for each other Assassin you
                    // control and each Assassin card ...").
                    strip_article(described.quantified_description())
                })
                .collect::<Vec<_>>();
            let mut iter = parts.into_iter();
            let first = iter.next()?;
            let rest = iter
                .map(|part| format!("each {part}"))
                .collect::<Vec<_>>()
                .join(" and ");
            if !rest.is_empty() {
                return Some(format!("{first} and {rest}"));
            }
        }
    }

    if let AnthemCountExpression::MatchingFilter(filter) = expr
        && !filter.any_of.is_empty()
        && filter
            .any_of
            .iter()
            .any(|branch| branch.zone == Some(Zone::Graveyard))
    {
        let parts: Vec<String> = filter
            .any_of
            .iter()
            .map(|branch| {
                let mut text = strip_article(branch.description());
                if let Some(rest) = text.strip_prefix("another ") {
                    text = format!("other {rest}");
                }
                text
            })
            .collect();
        let mut iter = parts.into_iter();
        let first = iter.next()?;
        let rest = iter
            .map(|part| format!("each {part}"))
            .collect::<Vec<_>>()
            .join(" and ");
        if rest.is_empty() {
            return Some(first);
        }
        return Some(format!("{first} and {rest}"));
    }

    match expr {
        AnthemCountExpression::MatchingFilter(filter) if filter.zone == Some(Zone::Battlefield) => {
            Some(describe_anthem_for_each_matching_filter(filter))
        }
        // "for each creature you control with base power or toughness 1"
        // (Sword of the Squeak): an alternative union whose every branch
        // counts battlefield objects reads as one battlefield noun phrase.
        AnthemCountExpression::MatchingFilter(filter)
            if filter.zone.is_none()
                && filter.any_of.len() >= 2
                && !filter.has_conjunctive_set_surface()
                && filter
                    .any_of
                    .iter()
                    .all(|branch| branch.zone == Some(Zone::Battlefield)) =>
        {
            Some(describe_anthem_for_each_matching_filter(filter))
        }
        AnthemCountExpression::GraveyardsWithAtLeastCards { minimum_cards } => {
            let count =
                number_word_u32(*minimum_cards).unwrap_or_else(|| minimum_cards.to_string());
            Some(format!("graveyard with {count} or more cards in it"))
        }
        AnthemCountExpression::MatchingFilter(filter)
            if filter.zone == Some(Zone::Graveyard)
                && filter.name.is_some()
                && !filter.single_graveyard =>
        {
            let name = filter.name.as_deref().expect("checked above");
            Some(format!("card named {name} in each graveyard"))
        }
        AnthemCountExpression::AttachedToAffected(filter) => Some(format!(
            "{} attached to it",
            strip_article(filter.description())
        )),
        AnthemCountExpression::AttachedToSource(filter) => Some(format!(
            "{} attached to it",
            strip_article(filter.description())
        )),
        AnthemCountExpression::ColorsOfAffected => Some("of its colors".to_string()),
        AnthemCountExpression::PlayersLostGame => {
            Some("player who has lost the game".to_string())
        }
        AnthemCountExpression::ManaSymbolsOfColorInAffectedCost(color) => Some(format!(
            "{} mana symbol in its mana cost",
            color.name()
        )),
        AnthemCountExpression::BushidoOfAffected => Some("point of bushido it has".to_string()),
        AnthemCountExpression::CompletedDungeons => Some("dungeon you've completed".to_string()),
        AnthemCountExpression::DifferentlyNamedCompletedDungeons => Some("differently named dungeon you've completed".to_string()),
        AnthemCountExpression::SourcePower => {
            Some("point of this creature's power".to_string())
        }
        AnthemCountExpression::AffectedAttackedThisTurn => {
            Some("time it has attacked this turn".to_string())
        }
        AnthemCountExpression::CountersOnSource(counter_type) => {
            Some(format!("{} counter on it", counter_type.description()))
        }
        AnthemCountExpression::CountersOnSourceWithSurface {
            counter_type,
            surface,
        } => Some(format!(
            "{} counter on {}",
            counter_type.description(),
            describe_source_reference_surface(surface)
        )),
        AnthemCountExpression::CountersOnSourceWithPronoun {
            counter_type,
            pronoun,
        } => Some(format!(
            "{} counter on {}",
            counter_type.description(),
            pronoun.object_pronoun()
        )),
        AnthemCountExpression::StickersOnSource {
            action,
            surface,
            min_name_letters,
            max_name_letters,
        } => Some(describe_sticker_count_subject(
            *action,
            surface.as_ref(),
            *min_name_letters,
            *max_name_letters,
        )),
        AnthemCountExpression::CountersOnAffected(counter_type) => {
            Some(format!("{} counter on it", counter_type.description()))
        }
        AnthemCountExpression::CountersAmong(filter, counter_type) => Some(format!(
            "{} counter on {}",
            counter_type.description(),
            pluralized_subject_text(filter)
        )),
        AnthemCountExpression::DistinctCounterTypesAmong(filter) => Some(format!(
            "different kind of counter among {}",
            pluralized_subject_text(filter)
        )),
        AnthemCountExpression::BasicLandTypesAmong(_) => {
            Some("basic land type among lands you control".to_string())
        }
        AnthemCountExpression::CreatureTypesAmong(filter) if filter == &ObjectFilter::source() => {
            Some("of its creature types".to_string())
        }
        AnthemCountExpression::CreatureTypesAmong(filter) => Some(format!(
            "creature type among {}",
            pluralized_subject_text(filter)
        )),
        AnthemCountExpression::BlockingSource => Some("creature blocking it".to_string()),
        AnthemCountExpression::CommanderCastCount(player) => Some(match player {
            crate::target::PlayerFilter::You => {
                "time you've cast your commander from the command zone this game".to_string()
            }
            crate::target::PlayerFilter::Opponent => {
                "time an opponent has cast their commander from the command zone this game"
                    .to_string()
            }
            crate::target::PlayerFilter::Any => {
                "time a player has cast their commander from the command zone this game".to_string()
            }
            other => format!(
                "time {} has cast their commander from the command zone this game",
                other.description()
            ),
        }),
        AnthemCountExpression::PlayerCounters(player, counter_type) => {
            Some(describe_player_counter_anthem_subject(player, *counter_type, false))
        }
        AnthemCountExpression::TotalUnspentMana(player) => {
            Some(format!("unspent mana {} have", player.description()))
        }
        AnthemCountExpression::UnspentMana { player, symbol } => Some(format!(
            "unspent {} mana {} have",
            mana_symbol_word(*symbol),
            player.description()
        )),
        _ => None,
    }
}

/// "for each" subject for counts the primary helper leaves unhandled but which
/// still read naturally with a "for each" surface — currently cards matched in a
/// graveyard (e.g. "for each Lesson card in your graveyard"). Only consulted when
/// the original oracle text did not use a "where X is" clause.
fn describe_anthem_for_each_graveyard_count_expression(
    expr: &AnthemCountExpression,
) -> Option<String> {
    match expr {
        AnthemCountExpression::MatchingFilter(filter) if filter.zone == Some(Zone::Graveyard) => {
            Some(strip_article(filter.description()))
        }
        _ => None,
    }
}

fn describe_anthem_where_x_count_expression(expr: &AnthemCountExpression) -> String {
    match expr {
        AnthemCountExpression::PlayerCounters(player, counter_type) => format!(
            "the number of {}",
            describe_player_counter_anthem_subject(player, *counter_type, true),
        ),
        AnthemCountExpression::GreatestManaValueAmong(filter) => {
            format!(
                "the greatest mana value among {}",
                pluralized_subject_text(filter)
            )
        }
        AnthemCountExpression::BlockingSource => "the number of creatures blocking it".to_string(),
        _ => format!("the number of {}", describe_anthem_count_expression(expr)),
    }
}

fn mana_symbol_word(symbol: crate::mana::ManaSymbol) -> &'static str {
    match symbol {
        crate::mana::ManaSymbol::White => "white",
        crate::mana::ManaSymbol::Blue => "blue",
        crate::mana::ManaSymbol::Black => "black",
        crate::mana::ManaSymbol::Red => "red",
        crate::mana::ManaSymbol::Green => "green",
        crate::mana::ManaSymbol::Colorless => "colorless",
        _ => "mana",
    }
}

/// "two or more Equipment attached to the object this is attached to": the
/// executable reading of an attachment-count gate, used when retained prose
/// may not stand in for it.
pub(crate) fn describe_attachment_count_structurally(
    attachment: &ObjectFilter,
    host: &ironsmith_core::AttachmentConditionHost,
    comparison: &Comparison,
) -> String {
    // "this creature is enchanted by exactly two Auras" (Timber Paladin).
    if matches!(host, ironsmith_core::AttachmentConditionHost::Source)
        && attachment.subtypes == [crate::types::Subtype::Aura]
        && attachment.card_types.is_empty()
        && attachment.controller.is_none()
    {
        let quantity = match comparison {
            Comparison::Equal(n @ 1..) => Some((format!("exactly {}", number_word_u32(*n as u32).unwrap_or_else(|| n.to_string())), *n != 1)),
            Comparison::GreaterThanOrEqual(n @ 1..) => Some((format!("{} or more", number_word_u32(*n as u32).unwrap_or_else(|| n.to_string())), true)),
            _ => None,
        };
        if let Some((quantity, plural)) = quantity {
            return format!(
                "{this_perm} is enchanted by {quantity} {}",
                if plural { "Auras" } else { "Aura" }
            , this_perm = ironsmith_core::filter_model::this_perm());
        }
    }
    let host = match host {
        ironsmith_core::AttachmentConditionHost::Source => ironsmith_core::filter_model::this_perm().to_string(),
        ironsmith_core::AttachmentConditionHost::SourceAttachedObject => {
            "the object this is attached to".to_string()
        }
        ironsmith_core::AttachmentConditionHost::Matching(filter) => {
            format!("a {}", filter.description())
        }
    };
    // "two or more Equipment are attached to it" (Raiyuu's Equipment
    // doublers): a threshold reads in words.
    if let Comparison::GreaterThanOrEqual(n @ 2..) = comparison
        && let Some(word) = number_word_u32(*n as u32)
    {
        return format!(
            "{word} or more {} are attached to {host}",
            pluralized_counted_noun_text(attachment)
        );
    }
    // "as long as an Equipment named Bride's Gown is attached to a creature
    // you control", "another Aura is attached to enchanted creature".
    if let Comparison::GreaterThanOrEqual(1) = comparison {
        let described = attachment.description();
        let described = if described.starts_with("another ") {
            described
        } else {
            with_indefinite_article_unless_present(described)
        };
        return format!("{described} is attached to {host}");
    }
    format!(
        "there are {} {} attached to {host}",
        comparison_display(comparison),
        pluralized_subject_text(attachment)
    )
}

fn comparison_display(cmp: &Comparison) -> String {
    match cmp {
        Comparison::GreaterThan(n) => format!("more than {n}"),
        Comparison::GreaterThanOrEqual(n) => format!("{n} or more"),
        Comparison::Equal(n) => n.to_string(),
        Comparison::LessThan(n) => format!("less than {n}"),
        Comparison::LessThanOrEqual(0) => "no".to_string(),
        Comparison::LessThanOrEqual(n) => format!("{n} or less"),
        Comparison::NotEqual(n) => format!("not {n}"),
        Comparison::OneOf(values) => values
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(" or "),
        Comparison::BetweenInclusive(min, max) => format!("{min} to {max}"),
    }
}

fn describe_static_condition_value(value: &Value) -> String {
    match value {
        Value::Fixed(n) => number_word_u32(*n as u32).unwrap_or_else(|| n.to_string()),
        Value::Add(left, right)
            if matches!(left.as_ref(), Value::Devotion { .. })
                && matches!(right.as_ref(), Value::Devotion { .. }) =>
        {
            let (
                Value::Devotion {
                    player: left_player,
                    color: left_color,
                },
                Value::Devotion {
                    player: right_player,
                    color: right_color,
                },
            ) = (left.as_ref(), right.as_ref())
            else {
                unreachable!();
            };
            if left_player == right_player {
                return format!(
                    "{} devotion to {} and {}",
                    describe_static_possessive_player(left_player),
                    left_color.name(),
                    right_color.name()
                );
            }
            format!(
                "{} plus {}",
                describe_static_condition_value(left),
                describe_static_condition_value(right)
            )
        }
        Value::DevotionToColors { player, colors } => format!(
            "{} devotion to {}",
            describe_static_possessive_player(player),
            crate::color::Color::ALL.into_iter().filter(|color| colors.contains(*color))
                .map(|color| color.name()).collect::<Vec<_>>().join(" and "),
        ),
        Value::Devotion { player, color } => {
            format!(
                "{} devotion to {}",
                describe_static_possessive_player(player),
                color.name()
            )
        }
        Value::Add(left, right) => format!(
            "{} plus {}",
            describe_static_condition_value(left),
            describe_static_condition_value(right)
        ),
        Value::UnlockedDoorsAmong(filter) => {
            format!(
                "the number of unlocked doors among {}",
                filter.description()
            )
        }
        other => crate::runtime_display::describe_value(other),
    }
}

/// Printed forms of value thresholds whose quantity has no standalone noun
/// phrase: "there are five or more mana values among cards in your
/// graveyard", "you control a permanent of each color", "you've surveilled
/// this turn", "your life total is at least 10 greater than your starting
/// life total".
fn describe_static_value_threshold_condition(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator as Op;
    match (left, operator, right) {
        // "this permanent has five or more counters on it" (Hero of
        // Bretagard): an any-kind counter total on the source.
        (Value::CountersOn(spec, None), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 1 && matches!(spec.base(), ChooseSpec::Source) =>
        {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!("{this_perm} has {count_text} or more counters on it", this_perm = ironsmith_core::filter_model::this_perm()))
        }
        (Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::CreaturesAttackedWith {
            player, filter, this_combat: false, attacked: None,
        }), Op::GreaterThanOrEqual, Value::Fixed(count)) if *count > 0 => {
            let mut objects = filter.clone();
            objects.zone = None;
            Some(format!("{} attacked with {} or more {} this turn",
                describe_static_player(player), number_word_u32(*count as u32).unwrap_or_else(|| count.to_string()),
                pluralized_subject_text(&objects)))
        }
        // "you have more cards in hand than each opponent": compared with the
        // opponent holding the most cards.
        (Value::CardsInHand(player), Op::GreaterThan, Value::MaxCardsInHand(PlayerFilter::Opponent)) => {
            let subject = describe_static_player(player);
            let verb = if subject == "you" { "have" } else { "has" };
            Some(format!("{subject} {verb} more cards in hand than each opponent"))
        }
        // "no opponent controls a white or blue creature" (Skittish Kavu).
        (Value::Count(filter), Op::Equal, Value::Fixed(0))
            if filter.zone == Some(Zone::Battlefield)
                && filter.controller == Some(crate::target::PlayerFilter::Opponent) =>
        {
            let mut objects = filter.clone();
            objects.zone = None;
            objects.controller = None;
            Some(format!(
                "no opponent controls {}",
                with_indefinite_article_unless_present(objects.description())
            ))
        }
        // "a creature has a -1/-1 counter on it" (Tenacious Hunter).
        (Value::Count(filter), Op::GreaterThanOrEqual, Value::Fixed(1))
            if filter.zone == Some(Zone::Battlefield)
                && filter.controller.is_none()
                && filter.card_types == [crate::types::CardType::Creature]
                && filter.subtypes.is_empty()
                && matches!(
                    filter.with_counter,
                    Some(crate::filter::CounterConstraint::Typed(_))
                ) =>
        {
            let Some(crate::filter::CounterConstraint::Typed(counter_type)) = &filter.with_counter
            else {
                return None;
            };
            let counter = format!("{} counter", counter_type.description());
            Some(format!(
                "a creature has {} on it",
                with_indefinite_article_unless_present(counter)
            ))
        }
        (
            Value::CountPlayersWithPoisonCountersAtLeast(crate::target::PlayerFilter::Opponent, 1),
            Op::GreaterThanOrEqual,
            Value::Fixed(1),
        ) => Some("an opponent is poisoned".to_string()),
        // "As long as you've put one or more +1/+1 counters on a creature
        // this turn" (Sigardian Paladin, Beast, Erudite Aerialist).
        (
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::CountersPutOn {
                source_controller: Some(PlayerFilter::You),
                counter_type: Some(counter_type),
                filter,
            }),
            Op::GreaterThanOrEqual,
            Value::Fixed(count),
        ) if *count >= 1 => {
            let mut objects = filter.clone();
            objects.zone = None;
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "you've put {count_text} or more {} counters on {} this turn",
                counter_type.description(),
                with_indefinite_article_unless_present(objects.description())
            ))
        }
        // "as long as two or more creatures died under your control this
        // turn" (Gimli, Mournful Avenger).
        (Value::CreaturesDiedThisTurnControlledBy(PlayerFilter::You), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 2 =>
        {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!("{count_text} or more creatures died under your control this turn"))
        }
        // "as long as you've lost life this turn" (Essence Channeler) /
        // "as long as an opponent lost life this turn".
        (Value::LifeLostThisTurn(PlayerFilter::You), Op::GreaterThanOrEqual, Value::Fixed(1)) => {
            Some("you've lost life this turn".to_string())
        }
        (Value::LifeLostThisTurn(PlayerFilter::Opponent), Op::GreaterThanOrEqual, Value::Fixed(1)) => {
            Some("an opponent lost life this turn".to_string())
        }
        // "as long as an opponent was dealt noncombat damage this turn"
        // (Whiplash Wordsmith).
        (
            Value::NoncombatDamageDealtToPlayersThisTurn(PlayerFilter::Opponent),
            Op::GreaterThanOrEqual,
            Value::Fixed(1),
        ) => Some("an opponent was dealt noncombat damage this turn".to_string()),
        // "as long as you have six or more unspent mana" (Ozai).
        (Value::UnspentMana(PlayerFilter::You), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 1 =>
        {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!("you have {count_text} or more unspent mana"))
        }
        (Value::DistinctManaValues(filter), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 1 =>
        {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "there are {count_text} or more mana values among {}",
                pluralized_subject_text(filter)
            ))
        }
        (Value::UnlockedDoorsAmong(filter), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 1 =>
        {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "there are {count_text} or more unlocked doors among {}",
                pluralized_subject_text(filter)
            ))
        }
        (Value::ColorsAmong(filter), Op::GreaterThanOrEqual, Value::Fixed(count))
            if *count >= 1 =>
        {
            // CR 105.1: five colors means one of each.
            if *count == 5
                && let Some(player) = &filter.controller
            {
                let mut objects = filter.clone();
                objects.controller = None;
                objects.zone = None;
                let noun = if objects == ObjectFilter::default() {
                    "permanent".to_string()
                } else {
                    strip_article(objects.description())
                };
                let subject = describe_static_player(player);
                let verb = if subject == "you" { "control" } else { "controls" };
                return Some(format!("{subject} {verb} a {noun} of each color"));
            }
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "there are {count_text} or more colors among {}",
                pluralized_subject_text(filter)
            ))
        }
        // "as long as any player controls a black permanent".
        (Value::Count(filter), Op::GreaterThanOrEqual, Value::Fixed(1))
            if filter.zone == Some(crate::zone::Zone::Battlefield) =>
        {
            let mut objects = filter.clone();
            objects.zone = None;
            let subject = match objects.controller.take() {
                None => "any player controls".to_string(),
                Some(PlayerFilter::You) => "you control".to_string(),
                Some(PlayerFilter::Opponent) => "an opponent controls".to_string(),
                Some(_) => return None,
            };
            let object = if objects == ObjectFilter::default() {
                "permanent".to_string()
            } else {
                strip_article(objects.description())
            };
            let article = if object.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            Some(format!("{subject} {article} {object}"))
        }
        (Value::TurnHistoryCount(query), Op::GreaterThanOrEqual, Value::Fixed(1)) => {
            describe_static_turn_history_presence(query)
        }
        (Value::LifeTotal(player), Op::GreaterThan, Value::StartingLifeTotal(other))
            if player == other =>
        {
            let possessive = describe_static_possessive_player(player);
            Some(format!(
                "{possessive} life total is greater than {possessive} starting life total"
            ))
        }
        (Value::LifeTotal(player), Op::GreaterThanOrEqual, Value::Add(base, offset)) => {
            let (Value::StartingLifeTotal(other), Value::Fixed(amount)) =
                (base.as_ref(), offset.as_ref())
            else {
                return None;
            };
            if player != other || *amount <= 0 {
                return None;
            }
            let possessive = describe_static_possessive_player(player);
            Some(format!(
                "{possessive} life total is at least {amount} greater than {possessive} starting life total"
            ))
        }
        _ => None,
    }
}

/// "you've surveilled this turn": a turn-history count read as presence.
fn describe_static_turn_history_presence(
    query: &ironsmith_core::TurnHistoryCount,
) -> Option<String> {
    use ironsmith_core::TurnHistoryCount as History;
    let subject_have = |player: &crate::target::PlayerFilter| match player {
        crate::target::PlayerFilter::You => "you've".to_string(),
        other => format!("{} has", describe_static_player(other)),
    };
    match query {
        History::KeywordActionsPerformed { player, actions } if !actions.is_empty() => {
            let verbs = actions
                .iter()
                .map(|action| match action {
                    crate::events::KeywordActionKind::Scry => Some("scried"),
                    crate::events::KeywordActionKind::Surveil => Some("surveilled"),
                    crate::events::KeywordActionKind::Explore => Some("explored"),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            Some(format!(
                "{} {} this turn",
                subject_have(player),
                verbs.join(" or ")
            ))
        }
        History::Sacrificed { player, filter } => {
            let object = filter.description();
            let object = if ["a ", "an ", "another ", "one "]
                .iter()
                .any(|prefix| object.starts_with(prefix))
            {
                object
            } else if object.starts_with(['a', 'e', 'i', 'o', 'u']) {
                format!("an {object}")
            } else {
                format!("a {object}")
            };
            // "as long as you sacrificed a permanent this turn" (Goblin
            // Blast-Runner) keeps its authored simple past.
            let subject = if filter.has_simple_past_history_surface()
                && *player == crate::target::PlayerFilter::You
            {
                "you".to_string()
            } else {
                subject_have(player)
            };
            Some(format!("{subject} sacrificed {object} this turn"))
        }
        History::CardsDrawn(player) => {
            Some(format!("{} drawn a card this turn", subject_have(player)))
        }
        History::Cycled(player) => {
            Some(format!("{} cycled a card this turn", subject_have(player)))
        }
        History::Descended(player) => {
            Some(format!("{} descended this turn", subject_have(player)))
        }
        // "a creature not named Ebondeath, Dracolich died this turn".
        History::Died { filter, .. } => {
            let mut object = filter.clone();
            object.zone = None;
            let object = object.description();
            let object = if ["a ", "an ", "another ", "one "]
                .iter()
                .any(|prefix| object.starts_with(prefix))
            {
                object
            } else if object.starts_with(['a', 'e', 'i', 'o', 'u']) {
                format!("an {object}")
            } else {
                format!("a {object}")
            };
            Some(format!("{object} died this turn"))
        }
        _ => None,
    }
}

fn describe_attached_subject_static_condition(
    condition: &crate::ConditionExpr,
    subject: &str,
) -> Option<String> {
    let attached_subject = matches!(
        subject,
        "enchanted artifact"
            | "enchanted creature"
            | "enchanted land"
            | "enchanted permanent"
            | "equipped creature"
            | "fortified land"
    );
    let (filter, negative, use_pronoun) = match condition {
        crate::ConditionExpr::AttachedToSourceMatches(filter) => (filter, false, false),
        crate::ConditionExpr::TargetMatches(filter) if attached_subject => (filter, false, true),
        crate::ConditionExpr::Not(inner) => match inner.as_ref() {
            crate::ConditionExpr::AttachedToSourceMatches(filter) => (filter, true, false),
            crate::ConditionExpr::TargetMatches(filter) if attached_subject => (filter, true, true),
            _ => return None,
        },
        _ => return None,
    };
    // The condition names the object the source is attached to, which is
    // not the anthem's affected set ("as long as enchanted land is a basic
    // Mountain, Goblin creatures get +0/+2").
    let attached_noun;
    // An Aura names its object by the kind it can enchant.
    let enchantable_noun = ironsmith_core::filter_model::enchanted_object_noun();
    // An Equipment's object is the equipped creature, a Fortification's the
    // fortified land (CR 301.5, 301.6).
    let attacher_subject = match ironsmith_core::filter_model::source_self_reference("") {
        "this Equipment" => Some("equipped creature"),
        "this Fortification" => Some("fortified land"),
        _ => None,
    };
    let subject = if use_pronoun {
        "it"
    } else if !attached_subject && let Some(attacher_subject) = attacher_subject {
        attacher_subject
    } else if !attached_subject {
        let noun = if filter.card_types.contains(&crate::types::CardType::Creature) {
            "creature"
        } else if filter.card_types.contains(&crate::types::CardType::Land)
            || filter.subtypes.iter().any(|subtype| subtype.is_land_subtype())
        {
            "land"
        } else if filter.card_types.contains(&crate::types::CardType::Artifact) {
            "artifact"
        } else {
            enchantable_noun.as_deref().unwrap_or("permanent")
        };
        attached_noun = format!("enchanted {noun}");
        attached_noun.as_str()
    } else {
        subject
    };
    let verb = if negative {
        "isn't"
    } else if use_pronoun {
        "'s"
    } else {
        "is"
    };
    if let Some(face_down) = filter.face_down {
        let mut bare = filter.clone();
        bare.face_down = None;
        bare.union_surface = Default::default();
        if bare == ObjectFilter::default() {
            let separator = if use_pronoun && !negative { "" } else { " " };
            return Some(format!(
                "as long as {subject}{separator}{verb} face {}",
                if face_down { "down" } else { "up" },
            ));
        }
    }
    // A bare color (or supertype) is an adjective predicate in oracle ("as
    // long as enchanted creature is white"), not a classified noun.
    if let Some(colors) = filter.colors {
        let mut bare = filter.clone();
        bare.colors = None;
        if bare == ObjectFilter::default() {
            let color_words = crate::color::Color::ALL
                .into_iter()
                .filter(|color| colors.contains(*color))
                .map(|color| color.name().to_ascii_lowercase())
                .collect::<Vec<_>>();
            if !color_words.is_empty() {
                let separator = if use_pronoun && !negative { "" } else { " " };
                return Some(format!(
                    "as long as {subject}{separator}{verb} {}",
                    color_words.join(" and ")
                ));
            }
        }
    }
    if let [supertype] = filter.supertypes.as_slice() {
        let mut bare = filter.clone();
        bare.supertypes.clear();
        if bare == ObjectFilter::default() {
            let separator = if use_pronoun && !negative { "" } else { " " };
            return Some(format!(
                "as long as {subject}{separator}{verb} {}",
                supertype.name().to_ascii_lowercase()
            ));
        }
    }
    // "as long as it's attacking" (Tahngarth's Rage): the combat state alone
    // is a participle predicate, not a classified noun.
    if filter.attacking {
        let mut bare = filter.clone();
        bare.attacking = false;
        if bare == ObjectFilter::default() {
            let separator = if use_pronoun && !negative { "" } else { " " };
            return Some(format!("as long as {subject}{separator}{verb} attacking"));
        }
    }
    let descriptor = strip_article(filter.description());
    let article = indefinite_article_for(&descriptor);
    let separator = if use_pronoun && !negative { "" } else { " " };
    Some(format!(
        "as long as {subject}{separator}{verb} {article} {descriptor}"
    ))
}

fn flatten_static_condition_and(
    condition: &crate::ConditionExpr,
    out: &mut Vec<crate::ConditionExpr>,
) {
    match condition {
        crate::ConditionExpr::And(left, right) => {
            flatten_static_condition_and(left, out);
            flatten_static_condition_and(right, out);
        }
        _ => out.push(condition.clone()),
    }
}

/// "you control a permanent of each color" (Spirit of Resistance): one
/// permanent you control of each single color, for all five colors, with
/// every other characteristic shared.
fn describe_static_permanent_of_each_color_condition(
    clauses: &[crate::ConditionExpr],
) -> Option<String> {
    let [
        crate::ConditionExpr::PlayerControls { player: PlayerFilter::You, filter: first },
        ..,
    ] = clauses
    else {
        return None;
    };
    let mut shared = first.clone();
    shared.colors = None;
    if shared.zone != Some(crate::zone::Zone::Battlefield)
        || !shared.card_types.is_empty()
        || !shared.subtypes.is_empty()
    {
        return None;
    }
    let mut seen = crate::color::ColorSet::new();
    for clause in clauses {
        let crate::ConditionExpr::PlayerControls { player: PlayerFilter::You, filter } = clause
        else {
            return None;
        };
        let colors = filter.colors?;
        if colors.count() != 1 || seen.contains_all(colors) {
            return None;
        }
        let mut rest = filter.clone();
        rest.colors = None;
        if rest != shared {
            return None;
        }
        seen = seen.union(colors);
    }
    (clauses.len() == 5 && seen.count() == 5)
        .then(|| "you control a permanent of each color".to_string())
}

/// "black is the most common color among all permanents or is tied for most
/// common": at least one permanent of that color, and no fewer of it than of
/// each other color.
fn describe_static_most_common_color_condition(
    clauses: &[crate::ConditionExpr],
) -> Option<String> {
    use crate::effect::ValueComparisonOperator as Op;
    let single_color = |filter: &ObjectFilter| {
        let colors = filter.colors?;
        let mut rest = filter.clone();
        rest.colors = None;
        let color = crate::color::Color::ALL
            .into_iter()
            .find(|color| colors == crate::color::ColorSet::from_color(*color))?;
        Some((color, rest))
    };
    let [presence, comparisons @ ..] = clauses else {
        return None;
    };
    let crate::ConditionExpr::ValueComparison {
        left: Value::Count(filter),
        operator: Op::GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = presence
    else {
        return None;
    };
    let (color, base) = single_color(filter)?;
    if comparisons.len() != crate::color::Color::ALL.len() - 1 {
        return None;
    }
    let mut others = Vec::new();
    for clause in comparisons {
        let crate::ConditionExpr::ValueComparison {
            left: Value::Count(left),
            operator: Op::GreaterThanOrEqual,
            right: Value::Count(right),
        } = clause
        else {
            return None;
        };
        if left != filter {
            return None;
        }
        let (other, other_base) = single_color(right)?;
        if other == color || other_base != base || others.contains(&other) {
            return None;
        }
        others.push(other);
    }
    let noun = if base.card_types.is_empty() && base.subtypes.is_empty() {
        "permanents".to_string()
    } else {
        pluralized_subject_text(&base)
    };
    Some(format!(
        "{} is the most common color among all {noun} or is tied for most common",
        color.name()
    ))
}

fn describe_source_keyword_condition(filter: &ObjectFilter) -> Option<String> {
    if filter.static_abilities.len() + filter.ability_markers.len() != 1 {
        return None;
    }
    let mut unqualified = filter.clone();
    unqualified.static_abilities.clear();
    unqualified.ability_markers.clear();
    if unqualified != ObjectFilter::default() {
        return None;
    }
    let description = filter.description();
    let keyword = description.strip_prefix("permanent with ")?;
    (!keyword.is_empty()).then(|| format!("as long as it has {keyword}"))
}

/// Inverse of the battlefield-population lowering for "<color> is the most
/// common color among all permanents or is tied for most common": a presence
/// floor for that color conjoined with one `>=` comparison per other color.
fn most_common_permanent_color_condition(condition: &crate::ConditionExpr) -> Option<crate::color::Color> {
    use crate::color::{Color, ColorSet};
    use crate::effect::ValueComparisonOperator::GreaterThanOrEqual;
    fn conjuncts<'a>(condition: &'a crate::ConditionExpr, out: &mut Vec<&'a crate::ConditionExpr>) {
        match condition {
            crate::ConditionExpr::And(left, right) => {
                conjuncts(left, out);
                conjuncts(right, out);
            }
            other => out.push(other),
        }
    }
    let mut terms = Vec::new();
    conjuncts(condition, &mut terms);
    if terms.len() != Color::ALL.len() {
        return None;
    }
    let color_count = |color: Color| ObjectFilter::permanent().with_colors(ColorSet::from(color));
    let crate::ConditionExpr::ValueComparison {
        left: Value::Count(present),
        operator: GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = terms[0]
    else {
        return None;
    };
    let color = Color::ALL
        .into_iter()
        .find(|color| *present == color_count(*color))?;
    let mut others = Color::ALL.into_iter().filter(|other| *other != color);
    terms[1..]
        .iter()
        .all(|term| {
            matches!(
                term,
                crate::ConditionExpr::ValueComparison {
                    left: Value::Count(left),
                    operator: GreaterThanOrEqual,
                    right: Value::Count(right),
                } if *left == color_count(color)
                    && others.next().is_some_and(|other| *right == color_count(other))
            )
        })
        .then_some(color)
}

/// One zero count per color over the same population lacking that color:
/// the population shares some color.
fn subjects_all_share_a_color_condition(condition: &crate::ConditionExpr) -> bool {
    fn disjuncts<'a>(condition: &'a crate::ConditionExpr, out: &mut Vec<&'a crate::ConditionExpr>) {
        match condition {
            crate::ConditionExpr::Or(left, right) => {
                disjuncts(left, out);
                disjuncts(right, out);
            }
            other => out.push(other),
        }
    }
    let mut parts = Vec::new();
    disjuncts(condition, &mut parts);
    if parts.len() != crate::color::Color::ALL.len() {
        return false;
    }
    let mut base: Option<ObjectFilter> = None;
    let mut seen = crate::color::ColorSet::new();
    for part in parts {
        let crate::ConditionExpr::CountComparison {
            count: AnthemCountExpression::MatchingFilter(filter),
            comparison: Comparison::Equal(0),
            ..
        } = part
        else {
            return false;
        };
        let lacking = crate::color::Color::ALL
            .into_iter()
            .filter(|color| filter.excluded_colors.contains(*color))
            .collect::<Vec<_>>();
        let [color] = lacking.as_slice() else {
            return false;
        };
        let mut rest = filter.clone();
        rest.excluded_colors = crate::color::ColorSet::new();
        if base.get_or_insert_with(|| rest.clone()) != &rest {
            return false;
        }
        seen = seen.union(crate::color::ColorSet::from(*color));
    }
    crate::color::Color::ALL
        .into_iter()
        .all(|color| seen.contains(color))
}

pub(super) fn describe_static_condition(condition: &crate::ConditionExpr) -> String {
    if let Some(color) = most_common_permanent_color_condition(condition) {
        return format!(
            "as long as {} is the most common color among all permanents or is tied for most common",
            color.name()
        );
    }
    if source_is_attacking_alone_condition(condition) {
        return "as long as this creature is attacking alone".to_string();
    }
    if let Some(described) = describe_attached_subject_static_condition(
        condition,
        &format!("the permanent {this_src} is attached to", this_src = ironsmith_core::filter_model::this_src()),
    ) {
        return described;
    }
    match condition {
        // "if this creature was cast this turn" (Rock Jockey): the source
        // was cast and entered this turn.
        crate::ConditionExpr::And(left, right)
            if matches!(
                (left.as_ref(), right.as_ref()),
                (
                    crate::ConditionExpr::TurnHistory(
                        ironsmith_core::TurnHistoryCondition::SourceWasCast { .. }
                    ),
                    crate::ConditionExpr::TurnHistory(
                        ironsmith_core::TurnHistoryCondition::SourceEnteredBattlefieldThisTurn { .. }
                    ),
                )
            ) =>
        {
            let crate::ConditionExpr::TurnHistory(
                ironsmith_core::TurnHistoryCondition::SourceWasCast { surface },
            ) = left.as_ref()
            else {
                unreachable!()
            };
            let subject = match surface {
                crate::target::SourceReferenceSurface::ThisPermanentType(noun)
                    if !noun.starts_with("this ") =>
                {
                    format!("this {noun}")
                }
                other => other.display_text(),
            };
            format!("as long as {subject} was cast this turn")
        }
        crate::ConditionExpr::And(_, _) => {
            let mut clauses = Vec::new();
            flatten_static_condition_and(condition, &mut clauses);
            if let Some(described) = describe_static_most_common_color_condition(&clauses) {
                return format!("as long as {described}");
            }
            if let Some(described) = describe_static_permanent_of_each_color_condition(&clauses) {
                return format!("as long as {described}");
            }
            // "As long as Kosei is enchanted, equipped, and has a counter on
            // it": a conjunction of states of the source shares one subject.
            let source_states = clauses
                .iter()
                .map(|clause| match clause {
                    crate::ConditionExpr::SourceIsEnchanted => Some("is enchanted"),
                    crate::ConditionExpr::SourceIsEquipped => Some("is equipped"),
                    crate::ConditionExpr::ValueComparison {
                        left: crate::effect::Value::CountersOn(spec, None),
                        operator:
                            crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                        right: crate::effect::Value::Fixed(1),
                    } if matches!(spec.base(), ChooseSpec::Source) => {
                        Some("has a counter on it")
                    }
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            if let Some(states) = source_states
                && states.len() >= 2
                && states.iter().any(|state| state.starts_with("is "))
            {
                let mut parts = states
                    .iter()
                    .enumerate()
                    .map(|(index, state)| {
                        // Consecutive "is" states share the copula:
                        // "is enchanted, equipped, and has ...".
                        if index > 0
                            && state.starts_with("is ")
                            && states[index - 1].starts_with("is ")
                        {
                            state.trim_start_matches("is ").to_string()
                        } else {
                            (*state).to_string()
                        }
                    })
                    .collect::<Vec<_>>();
                let joined = if parts.len() == 2 {
                    parts.join(" and ")
                } else {
                    let last = parts.pop().unwrap_or_default();
                    format!("{}, and {last}", parts.join(", "))
                };
                return format!("as long as this creature {joined}");
            }
            let described = clauses
                .iter()
                .map(describe_static_condition)
                .collect::<Vec<_>>();
            if described
                .iter()
                .all(|clause| clause.starts_with("as long as "))
            {
                let joined = described
                    .iter()
                    .map(|clause| clause.trim_start_matches("as long as "))
                    .collect::<Vec<_>>()
                    .join(" and ");
                return format!("as long as {joined}");
            }
            described.join(" and ")
        }
        crate::ConditionExpr::ThisSpellWasKicked => "as long as this spell was kicked".to_string(),
        crate::ConditionExpr::XValueAtLeast(amount) => {
            format!("as long as X is {amount} or more")
        }
        crate::ConditionExpr::YourTurn => "as long as it's your turn".to_string(),
        // "gets +0/+2 as long as it's not attacking" (Arcades Sabboth): the
        // per-object condition tests the affected object's combat/tap state.
        crate::ConditionExpr::TargetMatches(filter)
            if affected_object_state_word(filter).is_some() =>
        {
            format!(
                "as long as it's {}",
                affected_object_state_word(filter).unwrap_or_default()
            )
        }
        crate::ConditionExpr::Not(inner)
            if matches!(inner.as_ref(), crate::ConditionExpr::TargetMatches(filter)
                if affected_object_state_word(filter).is_some()) =>
        {
            let crate::ConditionExpr::TargetMatches(filter) = inner.as_ref() else {
                unreachable!()
            };
            format!(
                "as long as it's not {}",
                affected_object_state_word(filter).unwrap_or_default()
            )
        }
        // "gets +3/+3 as long as it's not attacking or blocking" (The
        // Muckslinger Gang): a negated disjunction of two affected-object
        // states shares one negated copula.
        crate::ConditionExpr::Not(inner) if affected_object_state_disjunction(inner).is_some() => {
            let (left, right) = affected_object_state_disjunction(inner).unwrap_or_default();
            format!("as long as it's not {left} or {right}")
        }
        crate::ConditionExpr::CurrentTurnIsExtra => "during extra turns".to_string(),
        crate::ConditionExpr::Not(inner)
            if matches!(inner.as_ref(), crate::ConditionExpr::YourTurn) =>
        {
            "during turns other than yours".to_string()
        }
        crate::ConditionExpr::SourceMatches(filter) => describe_source_keyword_condition(filter)
            .unwrap_or_else(|| {
                format!(
                    "as long as {}",
                    crate::runtime_display::describe_condition(condition)
                )
            }),
        crate::ConditionExpr::AttachmentCount {
            attachment,
            host,
            comparison,
            display,
        } => match ironsmith_core::semantic_audit::authored(Some(display)) {
            Some(display) => format!("as long as {display}"),
            None => format!(
                "as long as {}",
                describe_attachment_count_structurally(attachment, host, comparison)
            ),
        },
        crate::ConditionExpr::SourceIsEquipped => {
            "as long as this creature is equipped".to_string()
        }
        crate::ConditionExpr::SourceIsEnchanted => {
            "as long as this creature is enchanted".to_string()
        }
        crate::ConditionExpr::SourceIsHarnessed => format!("as long as {this_perm} is harnessed", this_perm = ironsmith_core::filter_model::this_perm()).to_string(),
        crate::ConditionExpr::SourceIsMonstrous => {
            "as long as this creature is monstrous".to_string()
        }
        crate::ConditionExpr::SourceCrewedByExactly { count, filter } => {
            let count_text =
                ironsmith_core::cardinal_word(*count).unwrap_or_else(|| count.to_string());
            let filter_text = if *count == 1 {
                filter.description()
            } else {
                let desc = filter.description();
                if desc.ends_with('s') {
                    desc
                } else {
                    format!("{desc}s")
                }
            };
            format!("if it was crewed by exactly {count_text} {filter_text}")
        }
        crate::ConditionExpr::SourceDevouredCreaturesOrMore(count) => {
            if *count == 1 {
                "if it devoured a creature".to_string()
            } else {
                format!("if it devoured {count} or more creatures")
            }
        }
        crate::ConditionExpr::SourceFirstCrewedThisTurn => {
            "if it was crewed for the first time this turn".to_string()
        }
        crate::ConditionExpr::EnchantedPermanentIsCreature => {
            "as long as enchanted permanent is a creature".to_string()
        }
        crate::ConditionExpr::EnchantedPermanentIsLand => {
            "as long as enchanted permanent is a land".to_string()
        }
        crate::ConditionExpr::EnchantedPermanentIsEquipment => {
            "as long as enchanted permanent is an equipment".to_string()
        }
        crate::ConditionExpr::EnchantedPermanentIsVehicle => {
            "as long as enchanted permanent is a vehicle".to_string()
        }
        crate::ConditionExpr::EquippedCreatureTapped => {
            "as long as equipped creature is tapped".to_string()
        }
        crate::ConditionExpr::EquippedCreatureUntapped => {
            "as long as equipped creature is untapped".to_string()
        }
        crate::ConditionExpr::EquippedCreatureAttacking => {
            "as long as equipped creature is attacking".to_string()
        }
        crate::ConditionExpr::TaggedObjectMatches(tag, filter)
            if tag.as_str() == "equipped"
                && filter.subtypes.len() == 1
                && filter == &ObjectFilter::default().with_subtype(filter.subtypes[0]) =>
        {
            let subtype = format!("{:?}", filter.subtypes[0]).to_ascii_lowercase();
            format!("as long as equipped creature is a {subtype}")
        }
        crate::ConditionExpr::TaggedObjectMatches(tag, filter)
            if matches!(tag.as_str(), "equipped" | "enchanted")
                && describe_attached_object_predicate(filter).is_some() =>
        {
            format!(
                "as long as {} creature {}",
                tag.as_str(),
                describe_attached_object_predicate(filter).unwrap_or_default()
            )
        }
        crate::ConditionExpr::SourceChosenOption(option) => {
            format!("as long as the chosen option is {}", option)
        }
        crate::ConditionExpr::SourceIsAttacking => {
            "as long as this creature is attacking".to_string()
        }
        crate::ConditionExpr::SourceAttackedThisTurn => {
            "as long as this creature attacked this turn".to_string()
        }
        crate::ConditionExpr::SourceAttackedBattleThisTurn => {
            "as long as this creature attacked a battle this turn".to_string()
        }
        crate::ConditionExpr::OpponentLostLifeThisTurn => {
            "as long as an opponent lost life this turn".to_string()
        }
        crate::ConditionExpr::AnyPlayerLostLifeThisTurnOrMore { count } => {
            format!("as long as a player lost {count} or more life this turn")
        }
        // "As long as an opponent has three or more poison counters"
        // (Corrupted).
        crate::ConditionExpr::PlayerHasPoisonCountersOrMore { player, count } => {
            let count_text =
                ironsmith_core::cardinal_word(*count).unwrap_or_else(|| count.to_string());
            match player {
                PlayerFilter::You => {
                    format!("as long as you have {count_text} or more poison counters")
                }
                PlayerFilter::Opponent => {
                    format!("as long as an opponent has {count_text} or more poison counters")
                }
                PlayerFilter::Any => {
                    format!("as long as a player has {count_text} or more poison counters")
                }
                _ => format!(
                    "as long as {} has {count_text} or more poison counters",
                    describe_player_filter(player)
                ),
            }
        }
        crate::ConditionExpr::PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn {
            player,
            subtype,
        } => {
            let player_text = match player {
                PlayerFilter::Any => "a player".to_string(),
                PlayerFilter::Opponent => "an opponent".to_string(),
                _ => describe_player_filter(player),
            };
            format!("as long as {player_text} was dealt combat damage by a {subtype} this turn")
        }
        crate::ConditionExpr::SourceCameUnderYourControlThisTurn => {
            "as long as this creature came under your control this turn".to_string()
        }
        crate::ConditionExpr::Not(inner)
            if matches!(inner.as_ref(), crate::ConditionExpr::SourceAttackedThisTurn) =>
        {
            "as long as this creature didn't attack this turn".to_string()
        }
        crate::ConditionExpr::Not(inner) => {
            if let crate::ConditionExpr::PlayerIsMonarch { player } = inner.as_ref() {
                return match player {
                    crate::target::PlayerFilter::You => "unless you're the monarch".to_string(),
                    crate::target::PlayerFilter::Opponent => {
                        "unless an opponent is the monarch".to_string()
                    }
                    crate::target::PlayerFilter::Any => {
                        "unless a player is the monarch".to_string()
                    }
                    crate::target::PlayerFilter::NotYou => {
                        "unless another player is the monarch".to_string()
                    }
                    crate::target::PlayerFilter::Defending => {
                        "unless defending player is the monarch".to_string()
                    }
                    crate::target::PlayerFilter::Attacking => {
                        "unless the attacking player is the monarch".to_string()
                    }
                    crate::target::PlayerFilter::IteratedPlayer => {
                        "unless that player is the monarch".to_string()
                    }
                    _ => format!("unless {} is the monarch", describe_player_filter(player)),
                };
            }
            if let crate::ConditionExpr::PlayerCastSpellsThisTurnOrMore { player, count: 1 } =
                inner.as_ref()
            {
                return match player {
                    crate::target::PlayerFilter::You => {
                        "as long as you haven't cast a spell this turn".to_string()
                    }
                    crate::target::PlayerFilter::Opponent => {
                        "as long as an opponent hasn't cast a spell this turn".to_string()
                    }
                    crate::target::PlayerFilter::Any => {
                        "as long as no player has cast a spell this turn".to_string()
                    }
                    _ => "as long as that player hasn't cast a spell this turn".to_string(),
                };
            }
            if let crate::ConditionExpr::PlayerHasEnduringStory {
                player: crate::target::PlayerFilter::You,
            } = inner.as_ref()
            {
                return "unless you have an enduring story".to_string();
            }
            // "can't be the target of spells unless it attacked or blocked
            // this turn" (Lurker).
            if matches!(
                inner.as_ref(),
                crate::ConditionExpr::SourceAttackedOrBlockedThisTurn
            ) {
                return "unless it attacked or blocked this turn".to_string();
            }
            if let crate::ConditionExpr::CountComparison { display, .. } = inner.as_ref() {
                let condition_text = ironsmith_core::semantic_audit::authored(display.as_deref())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        describe_static_condition(inner).replacen("as long as ", "", 1)
                    })
                    .replace(" dont ", " don't ");
                return format!("unless {condition_text}");
            }
            if matches!(
                inner.as_ref(),
                crate::ConditionExpr::SourceHasDealtDamageSinceEntered
            ) {
                return "as long as it hasn't dealt damage yet".to_string();
            }
            // Parenthesized groups are stripped later as reminder text, so a
            // negation reads "unless ..." rather than "not (...)".
            let positive = describe_static_condition(inner);
            format!(
                "unless {}",
                positive.strip_prefix("as long as ").unwrap_or(&positive)
            )
        }
        crate::ConditionExpr::PlayerCastSpellsThisTurnOrMore { player, count } => {
            let subject = describe_static_player(player);
            let count_text = number_word_u32(*count)
                .unwrap_or_else(|| count.to_string());
            if matches!(player, crate::target::PlayerFilter::You) {
                return format!("as long as you've cast {count_text} or more spells this turn");
            }
            let verb = if matches!(player, crate::target::PlayerFilter::You) {
                "have"
            } else {
                "has"
            };
            format!("as long as {subject} {verb} cast {count_text} or more spells this turn")
        }
        crate::ConditionExpr::SourceIsTapped => "as long as this creature is tapped".to_string(),
        crate::ConditionExpr::SourceIsUntapped => {
            "as long as this creature is untapped".to_string()
        }
        crate::ConditionExpr::SourceIsSoulbondPaired => {
            "as long as this creature is paired with another creature".to_string()
        }
        crate::ConditionExpr::PlayerHasCardTypesInGraveyardOrMore { player, count } => {
            let graveyard_owner = match player {
                crate::target::PlayerFilter::You => "your".to_string(),
                crate::target::PlayerFilter::Opponent => "an opponent's".to_string(),
                crate::target::PlayerFilter::Any => "a player's".to_string(),
                _ => "that player's".to_string(),
            };
            // Oracle spells the threshold out ("four or more card types").
            let count = if ironsmith_core::semantic_audit::semantic_audit_active() {
                ironsmith_core::cardinal_word(*count).unwrap_or_else(|| count.to_string())
            } else {
                count.to_string()
            };
            format!(
                "as long as there are {count} or more card types among cards in {graveyard_owner} graveyard"
            )
        }
        crate::ConditionExpr::PlayerCardsInHandOrMore { player, count } => {
            let subject = match player {
                crate::target::PlayerFilter::You => "you",
                crate::target::PlayerFilter::Opponent => "an opponent",
                crate::target::PlayerFilter::Any => "a player",
                _ => "that player",
            };
            let verb = if *player == crate::target::PlayerFilter::You {
                "have"
            } else {
                "has"
            };
            let count_text = u32::try_from(*count)
                .ok()
                .and_then(number_word_u32)
                .unwrap_or_else(|| count.to_string());
            format!("as long as {subject} {verb} {count_text} or more cards in hand")
        }
        crate::ConditionExpr::PlayerCardsInHandOrFewer { player, count } => {
            let subject = match player {
                crate::target::PlayerFilter::You => "you",
                crate::target::PlayerFilter::Opponent => "an opponent",
                crate::target::PlayerFilter::Any => "a player",
                _ => "that player",
            };
            let verb = if *player == crate::target::PlayerFilter::You {
                "have"
            } else {
                "has"
            };
            let count_text = match count {
                0 => "no".to_string(),
                1 => "one".to_string(),
                _ => count.to_string(),
            };
            if *count == 0 {
                return format!("as long as {subject} {verb} no cards in hand");
            }
            format!("as long as {subject} {verb} {count_text} or fewer cards in hand")
        }
        crate::ConditionExpr::PlayerHasAtLeast {
            player,
            filter,
            count,
        } => {
            let subject = match player {
                crate::target::PlayerFilter::You => "you",
                crate::target::PlayerFilter::Opponent => "an opponent",
                crate::target::PlayerFilter::Any => "a player",
                crate::target::PlayerFilter::NotYou => "another player",
                crate::target::PlayerFilter::Teammate => "a teammate",
                crate::target::PlayerFilter::Active => "the active player",
                crate::target::PlayerFilter::Defending => "defending player",
                crate::target::PlayerFilter::Attacking => "the attacking player",
                crate::target::PlayerFilter::DamagedPlayer => "the damaged player",
                _ => "that player",
            };
            let count_text = number_word_u32(*count).unwrap_or_else(|| count.to_string());
            let mut described_filter = filter.clone();
            if described_filter.controller.as_ref() == Some(player) {
                described_filter.controller = None;
            }
            let object_text = pluralized_subject_text(&described_filter);
            let verb = if matches!(player, crate::target::PlayerFilter::You) {
                "control"
            } else {
                "controls"
            };
            if *count == 1 {
                let described = described_filter.description();
                let described = if described.starts_with("a ")
                    || described.starts_with("an ")
                    || described.starts_with("another ")
                {
                    described
                } else if described.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) {
                    format!("an {described}")
                } else {
                    format!("a {described}")
                };
                return format!("as long as {subject} {verb} {described}");
            }
            format!("as long as {subject} {verb} {count_text} or more {object_text}")
        }
        crate::ConditionExpr::PlayerLifeAtMostHalfStartingLifeTotal { player } => {
            let subject = match player {
                crate::target::PlayerFilter::You => "your".to_string(),
                _ => format!("{}'s", describe_static_player(player)),
            };
            format!(
                "as long as {subject} life total is less than or equal to half {} starting life total",
                describe_static_possessive_player(player)
            )
        }
        crate::ConditionExpr::CountComparison {
            count,
            comparison,
            display,
        } => {
            if let Some(display) = ironsmith_core::semantic_audit::authored(display.as_deref()) {
                return format!("as long as {}", display.replace(" dont ", " don't "));
            }
            // "as long as that player controls three or fewer lands"
            // (Sheltering Prayers): a ceiling on the recipient controller's
            // own permanents.
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::MatchingFilter(filter) = count
                && filter.zone == Some(crate::zone::Zone::Battlefield)
                && filter.controller == Some(crate::target::PlayerFilter::IteratedPlayer)
                && let Comparison::LessThanOrEqual(n @ 1..) = comparison
            {
                let mut described = filter.clone();
                described.controller = None;
                let amount = number_word_u32(*n as u32).unwrap_or_else(|| n.to_string());
                return format!(
                    "as long as that player controls {amount} or fewer {}",
                    pluralized_subject_text(&described)
                );
            }
            // "as long as it has three or more +1/+1 counters on it".
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::CountersOnSource(counter_type)
                | AnthemCountExpression::CountersOnSourceWithSurface { counter_type, .. }
                | AnthemCountExpression::CountersOnSourceWithPronoun { counter_type, .. } = count
                && let Comparison::GreaterThanOrEqual(n @ 1..) | Comparison::LessThanOrEqual(n @ 1..) =
                    comparison
            {
                let counter = counter_type.description();
                if matches!(comparison, Comparison::LessThanOrEqual(_)) {
                    let amount = number_word_u32(*n as u32).unwrap_or_else(|| n.to_string());
                    return format!("as long as it has {amount} or fewer {counter} counters on it");
                }
                return if *n == 1 {
                    format!("as long as it has a {counter} counter on it")
                } else {
                    let amount = number_word_u32(*n as u32).unwrap_or_else(|| n.to_string());
                    format!("as long as it has {amount} or more {counter} counters on it")
                };
            }
            // An audit reads a count of permanents you or an opponent control
            // with the installed condition reader ("you control no ...").
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::MatchingFilter(filter) = count
                && filter.zone == Some(crate::zone::Zone::Battlefield)
                && matches!(
                    filter.controller,
                    Some(crate::target::PlayerFilter::You | crate::target::PlayerFilter::Opponent)
                )
                && matches!(
                    comparison,
                    Comparison::GreaterThanOrEqual(1..)
                        | Comparison::LessThanOrEqual(0)
                        | Comparison::LessThan(1)
                        | Comparison::Equal(_)
                )
            {
                return format!(
                    "as long as {}",
                    ironsmith_core::semantic_audit::audited_condition("StaticCondition", condition)
                );
            }
            // A count of the source itself is a state of the source: "as
            // long as it entered this turn", "as long as this card is in
            // your graveyard" (a card is only ever in its owner's graveyard).
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::MatchingFilter(filter) = count
                && filter.source
                && matches!(comparison, Comparison::GreaterThanOrEqual(1))
            {
                let mut rest = filter.clone();
                rest.source = false;
                rest.source_surface = None;
                rest.union_surface = Default::default();
                if rest.entered_battlefield_this_turn {
                    rest.entered_battlefield_this_turn = false;
                    rest.zone = None;
                    if rest == ObjectFilter::default() {
                        return "as long as it entered this turn".to_string();
                    }
                } else if filter.zone == Some(Zone::Graveyard) {
                    rest.zone = None;
                    rest.owner = None;
                    rest.single_graveyard = false;
                    if rest == ObjectFilter::default() {
                        return "as long as this card is in your graveyard".to_string();
                    }
                }
            }
            // "as long as two or more creatures are blocking it" (Rampaging
            // Cyclops).
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && matches!(count, AnthemCountExpression::BlockingSource)
                && let Comparison::GreaterThanOrEqual(n @ 2..) = comparison
                && let Some(word) = number_word_u32(*n as u32)
            {
                return format!("as long as {word} or more creatures are blocking it");
            }
            // "as long as its controller controls another creature"
            // (Favorable Destiny): objects other than the attached object,
            // controlled by that object's controller.
            // "as long as its controller controls no other creatures"
            // (Predator's Gambit): none of them.
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::MatchingFilter(filter) = count
                && matches!(
                    comparison,
                    Comparison::GreaterThanOrEqual(1)
                        | Comparison::LessThanOrEqual(0)
                        | Comparison::Equal(0)
                        | Comparison::LessThan(1)
                )
                && let Some(PlayerFilter::ControllerOf(ObjectRef::Tagged(attached))) =
                    &filter.controller
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.tag == *attached
                && constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject
            {
                let mut rest = filter.clone();
                rest.controller = None;
                rest.zone = None;
                rest.tagged_constraints.clear();
                if !matches!(comparison, Comparison::GreaterThanOrEqual(1)) {
                    return format!(
                        "as long as its controller controls no other {}",
                        pluralized_counted_noun_text(&rest)
                    );
                }
                let noun = rest.description();
                let noun = noun
                    .strip_prefix("a ")
                    .or_else(|| noun.strip_prefix("an "))
                    .unwrap_or(&noun);
                return format!("as long as its controller controls another {noun}");
            }
            // Thresholds read in words: "as long as there are two or more
            // ...", "as long as there is a Lesson card in your graveyard".
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && let AnthemCountExpression::MatchingFilter(filter) = count
                && !filter.source
                && let Comparison::GreaterThanOrEqual(n @ 1..) = comparison
            {
                let subject = describe_anthem_count_expression(count);
                if *n == 1 {
                    let singular = filter.description();
                    // "as long as another Knight entered the battlefield
                    // under your control this turn" (Swordsworn Cavalier).
                    if filter.zone == Some(Zone::Battlefield)
                        && filter.entered_battlefield_this_turn
                        && let Some((noun, rest)) = singular.split_once(" that entered ")
                    {
                        let noun = noun.strip_prefix("other ").map_or(noun.to_string(), |rest| format!("another {rest}"));
                        let noun = if noun.starts_with("a ") || noun.starts_with("an ") || noun.starts_with("another ") {
                            noun
                        } else if noun
                            .chars()
                            .next()
                            .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
                        {
                            format!("an {noun}")
                        } else {
                            format!("a {noun}")
                        };
                        return format!("as long as {noun} entered {rest}");
                    }
                    if !singular.contains(" all graveyards")
                        && !subject.contains(" all graveyards")
                        && filter.zone != Some(Zone::Battlefield)
                    {
                        let singular = if singular.starts_with("a ") || singular.starts_with("an ") {
                            singular
                        } else if singular
                            .chars()
                            .next()
                            .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
                        {
                            format!("an {singular}")
                        } else {
                            format!("a {singular}")
                        };
                        return format!("as long as {} {singular}", filter.existential_there_is());
                    }
                } else if let Some(word) = number_word_u32(*n as u32) {
                    // "as long as two or more nonland permanents entered the
                    // battlefield under your control this turn" (celebration).
                    if filter.zone == Some(Zone::Battlefield)
                        && filter.entered_battlefield_this_turn
                        && let Some((noun, rest)) = subject.split_once(" that entered ")
                        && !noun.is_empty()
                    {
                        return format!("as long as {word} or more {noun} entered {rest}");
                    }
                    return format!("as long as there are {word} or more {subject}");
                }
            }
            format!(
                "as long as there are {} {}",
                comparison_display(comparison),
                describe_anthem_count_expression(count)
            )
        }
        // "as long as it's attacking or blocking" (Tromokratis): two combat
        // roles of the source share one subject.
        crate::ConditionExpr::Or(left, right)
            if source_combat_role(left).zip(source_combat_role(right)).is_some_and(|(l, r)| l != r) =>
        {
            format!(
                "as long as it's {} or {}",
                source_combat_role(left).unwrap_or_default(),
                source_combat_role(right).unwrap_or_default()
            )
        }
        // "as long as they all share a color" (Common Cause): for some
        // color, no subject object lacks it.
        crate::ConditionExpr::Or(_, _) if subjects_all_share_a_color_condition(condition) => {
            "as long as they all share a color".to_string()
        }
        crate::ConditionExpr::Or(left, right) => {
            let left_text = describe_static_condition(left).replacen("as long as ", "", 1);
            let right_text = describe_static_condition(right).replacen("as long as ", "", 1);
            format!("as long as {left_text} or {right_text}")
        }
        crate::ConditionExpr::ValueComparison {
            left: Value::Speed(crate::target::PlayerFilter::You),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(4),
        } => "as long as you have max speed".to_string(),
        // "if a non-Zombie creature died this turn" (Undead Sprinter).
        crate::ConditionExpr::ValueComparison {
            left: Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::Died { filter, .. }),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(1),
        } => {
            let mut subject = filter.clone();
            subject.zone = None;
            let description = subject.description();
            let description = if description.starts_with("a ")
                || description.starts_with("an ")
                || description.starts_with("another ")
            {
                description
            } else if description
                .chars()
                .next()
                .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
            {
                format!("an {description}")
            } else {
                format!("a {description}")
            };
            format!("as long as {description} died this turn")
        }
        crate::ConditionExpr::ValueComparison {
            left:
                Value::SpellsCastThisTurnMatching {
                    exclude_source: false,
                    ..
                },
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count),
        } if *count >= 1 => format!(
            "as long as {}",
            crate::runtime_display::describe_condition(condition)
        ),
        crate::ConditionExpr::ValueComparison {
            left: Value::PlayerCounters(player, counter_type),
            operator,
            right: Value::Fixed(count),
        } if *count >= 0 => {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            let comparison = match operator {
                crate::effect::ValueComparisonOperator::GreaterThan => {
                    format!("more than {count_text}")
                }
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                    format!("{count_text} or more")
                }
                crate::effect::ValueComparisonOperator::Equal => {
                    format!("exactly {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThan => {
                    format!("fewer than {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                    format!("{count_text} or fewer")
                }
                crate::effect::ValueComparisonOperator::NotEqual => {
                    format!("not exactly {count_text}")
                }
            };
            let subject = describe_static_player(player);
            let verb = if matches!(player, crate::target::PlayerFilter::You) {
                "have"
            } else {
                "has"
            };
            format!(
                "as long as {subject} {verb} {comparison} {} counters",
                counter_type.description()
            )
        }
        crate::ConditionExpr::ValueComparison {
            left: Value::CardsInGraveyard(player),
            operator,
            right: Value::Fixed(count),
        } if *count >= 0 => {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            let comparison = match operator {
                crate::effect::ValueComparisonOperator::GreaterThan => {
                    format!("more than {count_text}")
                }
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                    format!("{count_text} or more")
                }
                crate::effect::ValueComparisonOperator::Equal => {
                    format!("exactly {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThan => {
                    format!("fewer than {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                    format!("{count_text} or fewer")
                }
                crate::effect::ValueComparisonOperator::NotEqual => {
                    format!("not exactly {count_text}")
                }
            };
            // "as long as an opponent has eight or more cards in their
            // graveyard": another player's threshold names that player.
            if !matches!(player, crate::target::PlayerFilter::You) {
                let subject = match player {
                    crate::target::PlayerFilter::ControllerOf(
                        crate::filter::ObjectRef::Tagged(tag),
                    ) if matches!(tag.as_str(), "enchanted" | "equipped" | "fortified") => "its controller",
                    _ => describe_static_player(player),
                };
                return format!("as long as {subject} has {comparison} cards in their graveyard");
            }
            format!(
                "as long as there are {comparison} cards in {} graveyard",
                describe_static_possessive_player(player)
            )
        }
        crate::ConditionExpr::ValueComparison {
            left: Value::MaxCardsDrawnThisTurn(player),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count),
        } if *count >= 0 => {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            let subject = match player {
                crate::target::PlayerFilter::You => "you've".to_string(),
                crate::target::PlayerFilter::Opponent | crate::target::PlayerFilter::NotYou => {
                    "an opponent has".to_string()
                }
                crate::target::PlayerFilter::Any => "a player has".to_string(),
                _ => format!("{} has", describe_static_player(player)),
            };
            format!("as long as {subject} drawn {count_text} or more cards this turn")
        }
        crate::ConditionExpr::ValueComparison {
            left: Value::MaxDiceRolledThisTurn(player),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count),
        } if *count >= 0 => {
            let count_text = number_word_u32(*count as u32).unwrap_or_else(|| count.to_string());
            let subject = match player {
                crate::target::PlayerFilter::You => "you've".to_string(),
                crate::target::PlayerFilter::Opponent | crate::target::PlayerFilter::NotYou => {
                    "an opponent has".to_string()
                }
                crate::target::PlayerFilter::Any => "a player has".to_string(),
                _ => format!("{} has", describe_static_player(player)),
            };
            format!("as long as {subject} rolled {count_text} or more dice this turn")
        }
        crate::ConditionExpr::ValueComparison {
            left,
            operator,
            right,
        } => {
            if let Some(described) =
                describe_static_value_threshold_condition(left, *operator, right)
            {
                return format!("as long as {described}");
            }
            // "as long as a library has twenty or fewer cards in it"
            // (Isleback Spawn): at least one player is at or under the cap.
            if let (
                crate::effect::Value::CountPlayersWithCardsInLibraryAtMost(
                    crate::target::PlayerFilter::Any,
                    maximum,
                ),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                crate::effect::Value::Fixed(1),
            ) = (left, operator, right)
            {
                let maximum = number_word_u32(*maximum).unwrap_or_else(|| maximum.to_string());
                return format!("as long as a library has {maximum} or fewer cards in it");
            }
            if let (
                crate::effect::Value::LifeTotal(player),
                crate::effect::ValueComparisonOperator::LessThanOrEqual,
                crate::effect::Value::Fixed(threshold),
            ) = (left, operator, right)
            {
                let subject = describe_static_player(player);
                let verb = if subject == "you" { "have" } else { "has" };
                return format!("as long as {subject} {verb} {threshold} or less life");
            }
            if let (
                crate::effect::Value::LifeTotal(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                crate::effect::Value::Fixed(threshold),
            ) = (left, operator, right)
            {
                let subject = describe_static_player(player);
                let verb = if subject == "you" { "have" } else { "has" };
                return format!("as long as {subject} {verb} {threshold} or more life");
            }
            // "As long as Kosei is enchanted, equipped, and has a counter on
            // it": any counter on the source.
            if let (
                crate::effect::Value::CountersOn(spec, None),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                crate::effect::Value::Fixed(1),
            )
            | (
                crate::effect::Value::CountersOn(spec, None),
                crate::effect::ValueComparisonOperator::GreaterThan,
                crate::effect::Value::Fixed(0),
            ) = (left, operator, right)
                && matches!(spec.as_ref(), crate::target::ChooseSpec::Source)
            {
                return "as long as it has a counter on it".to_string();
            }
            // "As long as there are four or more card types among cards
            // exiled with this creature" (Keen-Eyed Curator): a threshold on
            // a count of card types reads as an existential.
            if let (
                crate::effect::Value::CardTypesAmong(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                crate::effect::Value::Fixed(threshold),
            ) = (left, operator, right)
                && *threshold >= 2
                && ironsmith_core::semantic_audit::semantic_audit_active()
            {
                return format!(
                    "as long as there are {} or more card types among {}",
                    number_word_u32(*threshold as u32).unwrap_or_else(|| threshold.to_string()),
                    crate::static_abilities::pluralized_subject_text(filter)
                );
            }
            let operator_text = match operator {
                crate::effect::ValueComparisonOperator::GreaterThan => "is greater than",
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                    "is greater than or equal to"
                }
                crate::effect::ValueComparisonOperator::Equal => "is equal to",
                crate::effect::ValueComparisonOperator::LessThan => "is less than",
                crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                    "is less than or equal to"
                }
                crate::effect::ValueComparisonOperator::NotEqual => "is not equal to",
            };
            format!(
                "as long as {} {} {}",
                describe_static_condition_value(left),
                operator_text,
                describe_static_condition_value(right)
            )
        }
        crate::ConditionExpr::PlayerIsMonarch { player } => match player {
            crate::target::PlayerFilter::You => "as long as you're the monarch".to_string(),
            crate::target::PlayerFilter::Opponent => {
                "as long as an opponent is the monarch".to_string()
            }
            crate::target::PlayerFilter::Any => "as long as a player is the monarch".to_string(),
            crate::target::PlayerFilter::NotYou => {
                "as long as another player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Teammate => {
                "as long as a teammate is the monarch".to_string()
            }
            crate::target::PlayerFilter::PlayerToYourLeft => {
                "as long as the player to your left is the monarch".to_string()
            }
            crate::target::PlayerFilter::OpponentToYourLeft => {
                "as long as the opponent to your left is the monarch".to_string()
            }
            crate::target::PlayerFilter::Monarch => {
                "as long as there is a monarch".to_string()
            }
            crate::target::PlayerFilter::PlayerToYourRight => {
                "as long as the player to your right is the monarch".to_string()
            }
            crate::target::PlayerFilter::Active => {
                "as long as the active player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Specific(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Defending => {
                "as long as defending player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Attacking => {
                "as long as the attacking player is the monarch".to_string()
            }
            crate::target::PlayerFilter::DamagedPlayer => {
                "as long as the damaged player is the monarch".to_string()
            }
            crate::target::PlayerFilter::EffectController => {
                "as long as that effect's controller is the monarch".to_string()
            }
            crate::target::PlayerFilter::MostLifeTied => {
                "as long as the player with the most life is the monarch".to_string()
            }
            crate::target::PlayerFilter::LowestLifeTied => {
                "as long as the player with the lowest life is the monarch".to_string()
            }
            crate::target::PlayerFilter::MostCardsInHand => {
                "as long as the player who has the most cards in hand is the monarch".to_string()
            }
            crate::target::PlayerFilter::CardsInHandAtLeastMoreThanYou { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::HasMoreLifeThanYou { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::OpponentWithMoreControlledObjectsThan { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::ControlsMost { .. } | crate::target::PlayerFilter::ControlsFewestTied { .. } | crate::target::PlayerFilter::OwnsMatchingObject { .. } | crate::target::PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | crate::target::PlayerFilter::MostLifeTiedAmong { .. } | crate::target::PlayerFilter::QuantityGreaterThanPlayer { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::OpponentOf(_)
            | crate::target::PlayerFilter::PlayerToLeftOf(_)
            | crate::target::PlayerFilter::MaxSpeed { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::CastCardTypeThisTurn(_)
            | crate::target::PlayerFilter::TurnHistory(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::AttackedBySourceThisTurn => {
                "as long as a player this creature attacked this turn is the monarch".to_string()
            }
            crate::target::PlayerFilter::WasDealtDamageBySourceThisGame { .. } => {
                format!("as long as a player {this_src} has dealt damage to this game is the monarch", this_src = ironsmith_core::filter_model::this_src())
                    .to_string()
            }
            crate::target::PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => {
                "as long as that player was dealt combat damage this game by a matching source"
                    .to_string()
            }
            crate::target::PlayerFilter::LostLifeThisTurn { .. } => {
                "as long as a player who lost life this turn is the monarch".to_string()
            }
            filter @ crate::target::PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
                ..
            } => format!("as long as {} is the monarch", filter.description()),
            crate::target::PlayerFilter::ChosenPlayer => {
                "as long as the chosen player is the monarch".to_string()
            }
            crate::target::PlayerFilter::TaggedPlayer(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::IteratedPlayer => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::TargetPlayerOrControllerOfTarget
            | crate::target::PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Target(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::AliasedTarget(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::Excluding { .. } => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::ControllerOf(_) => {
                "as long as that target's controller is the monarch".to_string()
            }
            crate::target::PlayerFilter::OwnerOf(_) => {
                "as long as that target's owner is the monarch".to_string()
            }
            crate::target::PlayerFilter::AliasedOwnerOf(_) => {
                "as long as that player is the monarch".to_string()
            }
            crate::target::PlayerFilter::AliasedControllerOf(_) => {
                "as long as that player is the monarch".to_string()
            }
        },
        crate::ConditionExpr::PlayerHasInitiative { player } => match player {
            crate::target::PlayerFilter::You => "as long as you have the initiative".to_string(),
            _ => "as long as that player has the initiative".to_string(),
        },
        crate::ConditionExpr::PlayerHasCitysBlessing { player } => match player {
            crate::target::PlayerFilter::You => {
                "as long as you have the city's blessing".to_string()
            }
            _ => "as long as that player has the city's blessing".to_string(),
        },
        crate::ConditionExpr::PlayerNamedActionHistory { player, label, window, minimum, minimum_amount } => {
            let is_you = matches!(player, crate::target::PlayerFilter::You);
            let subject = if is_you { "you have" } else { "that player has" };
            let window = if is_you { window.surface().to_string() } else { window.surface().replace("your", "their") };
            let suffix = if *minimum == 1 { String::new() } else { format!(" at least {minimum} times") };
            let amount = if *minimum_amount == 0 { String::new() } else { format!(" with an amount of {minimum_amount} or more") };
            format!("as long as {subject} performed the {label} action{amount} {window}{suffix}")
        },
        crate::ConditionExpr::PlayerHasDesignation { player, designation } => match player {
            crate::target::PlayerFilter::You => format!("as long as you are in your {designation}"),
            _ => format!("as long as that player is in their {designation}"),
        },
        crate::ConditionExpr::PlayerHasEnduringStory { player } => match player {
            crate::target::PlayerFilter::You => {
                "as long as you have an enduring story".to_string()
            }
            _ => "as long as that player has an enduring story".to_string(),
        },
        crate::ConditionExpr::ActivationTiming(
            crate::ability::ActivationTiming::DuringYourTurn,
        ) => "during your turn".to_string(),
        crate::ConditionExpr::ActivationTiming(
            crate::ability::ActivationTiming::DuringOpponentsTurn,
        ) => "during opponents' turns".to_string(),
        crate::ConditionExpr::OwnsCardExiledWithCounter(counter) => {
            let counter_name = format!("{counter:?}").to_ascii_lowercase();
            format!("as long as you own a card exiled with a {counter_name} counter")
        }
        crate::ConditionExpr::TurnHistory(
            ironsmith_core::TurnHistoryCondition::PlayerVisitedAttractionThisTurn(player),
        ) => match player {
            crate::target::PlayerFilter::You => {
                "as long as you've visited an Attraction this turn".to_string()
            }
            crate::target::PlayerFilter::Opponent => {
                "as long as an opponent has visited an Attraction this turn".to_string()
            }
            crate::target::PlayerFilter::Any => {
                "as long as a player has visited an Attraction this turn".to_string()
            }
            _ => "as long as that player has visited an Attraction this turn".to_string(),
        },
        crate::ConditionExpr::PlayerCommittedCrimeThisTurn { player } => match player {
            crate::target::PlayerFilter::You => {
                "as long as you've committed a crime this turn".to_string()
            }
            _ => "as long as that player committed a crime this turn".to_string(),
        },
        crate::ConditionExpr::PlayerCompletedDungeon {
            player,
            dungeon_name,
        } => match (player, dungeon_name.as_deref()) {
            (crate::target::PlayerFilter::You, None) => {
                "as long as you've completed a dungeon".to_string()
            }
            (crate::target::PlayerFilter::You, Some(name)) => {
                format!("as long as you've completed {name}")
            }
            (_, None) => "as long as that player completed a dungeon".to_string(),
            (_, Some(name)) => format!("as long as that player completed {name}"),
        },
        crate::ConditionExpr::YouHaveFullParty => "as long as you have a full party".to_string(),
        _ => format!(
            "as long as {}",
            crate::runtime_display::describe_condition(condition)
        ),
    }
}

/// The single combat or tap state an affected-object condition tests
/// ("attacking", "blocking", "tapped", "untapped").
fn affected_object_state_word(filter: &ObjectFilter) -> Option<&'static str> {
    let mut bare = filter.clone();
    if bare.card_types.as_slice() == [crate::types::CardType::Creature] {
        bare.card_types.clear();
    }
    if bare.zone == Some(crate::zone::Zone::Battlefield) {
        bare.zone = None;
    }
    bare.union_surface = ObjectFilter::default().union_surface;
    let state = |set: fn(&mut ObjectFilter)| {
        let mut expected = ObjectFilter::default();
        set(&mut expected);
        expected == bare
    };
    if state(|f| f.attacking = true) {
        Some("attacking")
    } else if state(|f| f.blocking = true) {
        Some("blocking")
    } else if state(|f| f.tapped = true) {
        Some("tapped")
    } else if state(|f| f.untapped = true) {
        Some("untapped")
    } else {
        None
    }
}

/// "is legendary" / "has defender": a supertype or ability predicate on the
/// attached creature ("as long as equipped creature has defender").
fn describe_attached_object_predicate(filter: &ObjectFilter) -> Option<String> {
    let mut bare = filter.clone();
    if bare.card_types.as_slice() == [crate::types::CardType::Creature] {
        bare.card_types.clear();
    }
    if bare.zone == Some(crate::zone::Zone::Battlefield) {
        bare.zone = None;
    }
    bare.union_surface = ObjectFilter::default().union_surface;
    let mut rest = bare.clone();
    rest.supertypes.clear();
    if !bare.supertypes.is_empty() && rest == ObjectFilter::default() {
        let words = bare
            .supertypes
            .iter()
            .map(|supertype| supertype.to_string().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        return Some(format!("is {words}"));
    }
    let mut rest = bare.clone();
    rest.static_abilities.clear();
    rest.ability_markers.clear();
    if (!bare.static_abilities.is_empty() || !bare.ability_markers.is_empty())
        && rest == ObjectFilter::default()
    {
        let description = bare.description();
        let (_, abilities) = description.split_once("with ")?;
        return Some(format!("has {}", abilities.replace(" with ", " and ")));
    }
    None
}

fn describe_same_source_static_condition(condition: &crate::ConditionExpr) -> String {
    if source_is_attacking_alone_condition(condition) {
        return "as long as it's attacking alone".to_string();
    }
    match condition {
        crate::ConditionExpr::SourceIsEquipped => "as long as it's equipped".to_string(),
        crate::ConditionExpr::SourceIsEnchanted => "as long as it's enchanted".to_string(),
        crate::ConditionExpr::SourceIsMonstrous => "as long as it's monstrous".to_string(),
        crate::ConditionExpr::SourceIsAttacking => "as long as it's attacking".to_string(),
        crate::ConditionExpr::SourceIsUntapped => "as long as it's untapped".to_string(),
        other => describe_static_condition(other),
    }
}

fn source_is_attacking_alone_condition(condition: &crate::ConditionExpr) -> bool {
    fn is_source_attacking(condition: &crate::ConditionExpr) -> bool {
        matches!(condition, crate::ConditionExpr::SourceIsAttacking)
    }

    fn counts_exactly_one_attacking_creature(condition: &crate::ConditionExpr) -> bool {
        let crate::ConditionExpr::CountComparison {
            count: AnthemCountExpression::MatchingFilter(filter),
            comparison: Comparison::Equal(1),
            ..
        } = condition
        else {
            return false;
        };
        let mut attacking_creatures = ObjectFilter::creature();
        attacking_creatures.attacking = true;
        *filter == attacking_creatures
    }

    let crate::ConditionExpr::And(left, right) = condition else {
        return false;
    };
    (is_source_attacking(left) && counts_exactly_one_attacking_creature(right))
        || (is_source_attacking(right) && counts_exactly_one_attacking_creature(left))
}

fn describe_static_possessive_player(player: &crate::target::PlayerFilter) -> &'static str {
    match player {
        crate::target::PlayerFilter::You => "your",
        crate::target::PlayerFilter::Opponent => "an opponent's",
        crate::target::PlayerFilter::Any => "a player's",
        crate::target::PlayerFilter::NotYou => "another player's",
        crate::target::PlayerFilter::Teammate => "a teammate's",
        crate::target::PlayerFilter::Active => "the active player's",
        crate::target::PlayerFilter::Defending => "defending player's",
        crate::target::PlayerFilter::Attacking => "the attacking player's",
        crate::target::PlayerFilter::DamagedPlayer => "the damaged player's",
        _ => "that player's",
    }
}

fn describe_static_player(player: &crate::target::PlayerFilter) -> &'static str {
    match player {
        crate::target::PlayerFilter::You => "you",
        crate::target::PlayerFilter::Opponent => "an opponent",
        crate::target::PlayerFilter::Any => "a player",
        crate::target::PlayerFilter::NotYou => "another player",
        crate::target::PlayerFilter::Teammate => "a teammate",
        crate::target::PlayerFilter::Active => "the active player",
        crate::target::PlayerFilter::Defending => "defending player",
        crate::target::PlayerFilter::Attacking => "the attacking player",
        crate::target::PlayerFilter::DamagedPlayer => "the damaged player",
        crate::target::PlayerFilter::EffectController => "that effect's controller",
        crate::target::PlayerFilter::MostLifeTied => "the player with the most life",
        crate::target::PlayerFilter::LowestLifeTied => "the player with the lowest life",
        crate::target::PlayerFilter::MostCardsInHand => "the player who has the most cards in hand",
        crate::target::PlayerFilter::ChosenPlayer => "the chosen player",
        _ => "that player",
    }
}

/// The characteristics a selection-set constraint reads from one member.
pub(crate) struct SetMember {
    pub power: Option<i32>,
    pub name: String,
    pub mana_value: i32,
    pub subtypes: Vec<crate::types::Subtype>,
    pub card_types: Vec<CardType>,
    pub colors: crate::color::ColorSet,
}

impl SetMember {
    /// Current characteristics, for callers outside layer evaluation.
    pub(crate) fn current(obj: &crate::object::Object, game: &GameState) -> Self {
        let chars = game.calculated_characteristics(obj.id);
        let subtypes = game.calculated_subtypes(obj.id);
        Self {
            power: game.calculated_power(obj.id).or_else(|| obj.power()),
            name: obj.name.to_string(),
            mana_value: obj.subject_mana_value(),
            subtypes: if subtypes.is_empty() { obj.subtypes.to_vec() } else { subtypes },
            card_types: chars
                .as_ref()
                .map(|chars| chars.card_types.to_vec())
                .unwrap_or_else(|| obj.card_types.to_vec()),
            colors: chars.map(|chars| chars.colors).unwrap_or_else(|| obj.colors()),
        }
    }

    /// In-progress layer characteristics, for counts evaluated inside a
    /// continuous-effect calculation (reading current values would recurse).
    pub(crate) fn layered(
        obj: &crate::object::Object,
        chars: &crate::continuous::CalculatedCharacteristics,
    ) -> Self {
        Self {
            power: chars.power,
            name: chars.name.to_string(),
            mana_value: obj.subject_mana_value(),
            subtypes: chars.subtypes.to_vec(),
            card_types: chars.card_types.to_vec(),
            colors: chars.colors,
        }
    }
}

/// Size of the largest collection of `matching` objects that satisfies the
/// filter's selection-set constraints ("creatures with different powers",
/// "lands that share a land type"). Individual-object matching cannot see
/// those constraints, so a count that ignored them would count objects.
pub(crate) fn set_constrained_count<'a>(
    filter: &ObjectFilter,
    matching: impl Iterator<Item = &'a crate::object::Object>,
    game: &GameState,
) -> usize {
    if !filter.has_selection_set_constraint() {
        return matching.count();
    }
    set_constrained_member_count(
        filter,
        matching.map(|obj| SetMember::current(obj, game)).collect(),
    )
}

pub(crate) fn set_constrained_member_count(filter: &ObjectFilter, members: Vec<SetMember>) -> usize {
    use std::collections::{HashMap, HashSet};

    let mut candidates = members;
    if filter.distinct_powers {
        let mut seen = HashSet::new();
        candidates.retain(|member| member.power.is_some_and(|power| seen.insert(power)));
    }
    if filter.distinct_names {
        let mut seen = HashSet::new();
        candidates.retain(|member| seen.insert(member.name.clone()));
    }
    if filter.distinct_mana_values {
        let mut seen = HashSet::new();
        candidates.retain(|member| seen.insert(member.mana_value));
    }
    // "that share a <characteristic>": the largest group sharing one value.
    let largest_sharing_group = |keys: &dyn Fn(&SetMember) -> Vec<String>| -> usize {
        let mut groups: HashMap<String, usize> = HashMap::new();
        for member in &candidates {
            for key in keys(member).into_iter().collect::<HashSet<_>>() {
                *groups.entry(key).or_default() += 1;
            }
        }
        groups.into_values().max().unwrap_or(0)
    };
    if filter.shares_land_type {
        return largest_sharing_group(&|member| {
            member
                .subtypes
                .iter()
                .filter(|subtype| subtype.is_land_subtype())
                .map(|subtype| format!("{subtype:?}"))
                .collect()
        });
    }
    if filter.shares_name {
        return largest_sharing_group(&|member| vec![member.name.clone()]);
    }
    if filter.shares_card_type {
        return largest_sharing_group(&|member| {
            member.card_types.iter().map(|t| format!("{t:?}")).collect()
        });
    }
    if filter.shares_color {
        return largest_sharing_group(&|member| {
            crate::color::Color::ALL
                .into_iter()
                .filter(|color| member.colors.contains(*color))
                .map(|color| color.name().to_string())
                .collect()
        });
    }
    if filter.one_per_card_type {
        let slots: Vec<Vec<String>> = candidates
            .iter()
            .map(|member| member.card_types.iter().map(|t| format!("{t:?}")).collect())
            .collect();
        return maximum_distinct_slot_assignment(&slots);
    }
    if filter.distinct_creature_types {
        // "that share no creature types": the largest pairwise-disjoint
        // collection. Exact for realistic board sizes.
        let type_sets: Vec<HashSet<String>> = candidates
            .iter()
            .map(|member| {
                member
                    .subtypes
                    .iter()
                    .filter(|subtype| subtype.is_creature_type())
                    .map(|subtype| format!("{subtype:?}"))
                    .collect()
            })
            .collect();
        return largest_pairwise_disjoint(&type_sets, 0, &mut Vec::new());
    }
    candidates.len()
}

/// Maximum bipartite matching of objects onto distinct slots (Kuhn's
/// augmenting paths); each object may occupy any one of its slots.
fn maximum_distinct_slot_assignment(slots: &[Vec<String>]) -> usize {
    use std::collections::HashMap;

    fn augment<'a>(
        object: usize,
        slots: &'a [Vec<String>],
        owner: &mut HashMap<&'a str, usize>,
        visited: &mut std::collections::HashSet<&'a str>,
    ) -> bool {
        for slot in &slots[object] {
            if !visited.insert(slot.as_str()) {
                continue;
            }
            let free = match owner.get(slot.as_str()).copied() {
                None => true,
                Some(other) => augment(other, slots, owner, visited),
            };
            if free {
                owner.insert(slot.as_str(), object);
                return true;
            }
        }
        false
    }

    let mut owner = HashMap::new();
    (0..slots.len())
        .filter(|object| {
            augment(
                *object,
                slots,
                &mut owner,
                &mut std::collections::HashSet::new(),
            )
        })
        .count()
}

/// Size of the largest pairwise-disjoint subfamily (branch and bound).
fn largest_pairwise_disjoint(
    sets: &[std::collections::HashSet<String>],
    next: usize,
    chosen: &mut Vec<usize>,
) -> usize {
    if next == sets.len() {
        return chosen.len();
    }
    let mut best = 0;
    if chosen.iter().all(|other| sets[*other].is_disjoint(&sets[next])) {
        chosen.push(next);
        best = largest_pairwise_disjoint(sets, next + 1, chosen);
        chosen.pop();
    }
    // Skipping `next` can only win if the remaining sets could beat `best`.
    if chosen.len() + (sets.len() - next - 1) > best {
        best = best.max(largest_pairwise_disjoint(sets, next + 1, chosen));
    }
    best
}

fn all_game_object_ids(game: &GameState) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    ids.extend(game.battlefield.iter().copied());
    ids.extend(game.exile.iter().copied());
    ids.extend(game.command_zone.iter().copied());
    ids.extend(game.stack.iter().map(|entry| entry.object_id));
    for player in &game.players {
        ids.extend(player.library.iter().copied());
        ids.extend(player.hand.iter().copied());
        ids.extend(player.graveyard.iter().copied());
    }
    ids
}

fn entered_battlefield_this_turn_count(
    filter: &ObjectFilter,
    game: &GameState,
    source: ObjectId,
    filter_ctx: &crate::filter::FilterContext,
) -> i32 {
    // The entry itself supplies the time and controller. "Another"
    // excludes this incarnation, not the same card before it blinked.
    let mut at_entry = filter.clone();
    at_entry.other = false;
    at_entry.entered_battlefield_this_turn = false;
    at_entry.entered_battlefield_controller = None;
    crate::turn_history::completed_entry_snapshots(&game.turn_store.turn_history)
        .into_iter()
        .filter(|snapshot| {
            (!filter.other || snapshot.object_id != source)
                && filter
                    .entered_battlefield_controller
                    .as_ref()
                    .is_none_or(|player| player.matches_player(snapshot.controller, filter_ctx))
                && at_entry.matches_snapshot(snapshot, filter_ctx, game)
        })
        .count() as i32
}

/// Exact player-side aggregate shared by discovery admission and evaluation.
/// Player filters use the ability controller, never the affected creature's
/// owner; only poison is shared by Two-Headed Giant teammates.
fn player_counter_anthem_count(
    player_filter: &PlayerFilter,
    counter_type: CounterType,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> u128 {
    let context = game.filter_context_for(controller, Some(source));
    let mut seen_teams = std::collections::HashSet::new();
    game.players
        .iter()
        .filter(|player| {
            player.is_in_game()
                && crate::filter::player_filter_matches_game(
                    player_filter,
                    player.id,
                    game,
                    &context,
                )
        })
        .filter(|player| {
            counter_type != CounterType::Poison
                || game.two_headed_giant().is_none()
                || game
                    .team_index_for(player.id)
                    .is_none_or(|team| seen_teams.insert(team))
        })
        .map(|player| u128::from(player.counter_count(counter_type)))
        .sum()
}

pub(crate) fn resolve_anthem_count_expression_checked(
    count: &AnthemCountExpression,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> Result<i32, crate::effects::ExecutionError> {
    resolve_anthem_count_expression_checked_in_context(count, game, source, controller, None)
}

pub(crate) fn resolve_anthem_count_expression_checked_in_context(
    count: &AnthemCountExpression,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    base: Option<&crate::filter::FilterContext>,
) -> Result<i32, crate::effects::ExecutionError> {
    if let AnthemCountExpression::PlayerCounters(player, counter_type) = count {
        // Game quantities saturate at the signed scalar range.
        return Ok(i32::try_from(player_counter_anthem_count(
            player,
            *counter_type,
            game,
            source,
            controller,
        ))
        .unwrap_or(i32::MAX));
    }
    let (player_filter, symbol) = match count {
        AnthemCountExpression::TotalUnspentMana(player) => (player, None),
        AnthemCountExpression::UnspentMana { player, symbol } => (player, Some(*symbol)),
        _ => {
            return Ok(resolve_anthem_count_expression_in_context(
                count, game, source, controller, base,
            ));
        }
    };
    let context = base
        .cloned()
        .unwrap_or_else(|| game.filter_context_for(controller, Some(source)));
    let exact: u128 = game
        .players
        .iter()
        .filter(|player| {
            player.is_in_game()
                && crate::filter::player_filter_matches_game(
                    player_filter,
                    player.id,
                    game,
                    &context,
                )
        })
        .filter_map(|player| game.player_mana_pool(player.id))
        .map(|pool| {
            symbol.map_or_else(
                || u128::from(pool.total_wide()),
                |symbol| u128::from(pool.amount(symbol)),
            )
        })
        .sum();
    Ok(i32::try_from(exact).unwrap_or(i32::MAX))
}

/// CR 702.45a/b: an object's total bushido is the sum of N over its
/// "Whenever this creature blocks or becomes blocked, it gets +N/+N until
/// end of turn" abilities (the shape bushido N lowers to).
pub(crate) fn bushido_total(game: &GameState, object: ObjectId) -> i32 {
    let Some(object) = game.object(object) else {
        return 0;
    };
    object
        .abilities
        .iter()
        .filter_map(|ability| {
            let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
                return None;
            };
            // Native trigger instances need not retain a compiler model, so
            // constructing another trigger and comparing identity is insufficient.
            let either = triggered.trigger.downcast_ref::<crate::triggers::OrTrigger>()?;
            if triggered.intervening_if.is_some() || either.triggers.len() != 2
                || !either.triggers.iter().any(|t| t.downcast_ref::<crate::triggers::ThisBlocksTrigger>().is_some())
                || !either.triggers.iter().any(|t| t.downcast_ref::<crate::triggers::ThisBecomesBlockedTrigger>().is_some())
            {
                return None;
            }
            let effects = triggered.effects.all_effects();
            let [effect] = effects.as_slice() else {
                return None;
            };
            let pump = effect.downcast_ref::<crate::effects::ModifyPowerToughnessEffect>()?;
            if !matches!(pump.target, crate::target::ChooseSpec::Source)
                || pump.duration != crate::effect::Until::EndOfTurn
            {
                return None;
            }
            match (&pump.power, &pump.toughness) {
                (crate::effect::Value::Fixed(power), crate::effect::Value::Fixed(toughness))
                    if power == toughness && *power > 0 =>
                {
                    Some(*power)
                }
                _ => None,
            }
        })
        .sum()
}

pub(crate) fn resolve_anthem_count_expression(
    count: &AnthemCountExpression,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> i32 {
    resolve_anthem_count_expression_in_context(count, game, source, controller, None)
}

/// The default static context: "you" is the controller and the affected
/// object (the source) is the only bound reference.
fn static_count_filter_context(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> crate::filter::FilterContext {
    let mut filter_ctx = game.filter_context_for(controller, Some(source));
    if let Some(affected) = game.object(source) {
        filter_ctx.target_objects =
            vec![crate::snapshot::ObjectSnapshot::from_object(affected, game)];
    }
    filter_ctx
}

/// Resolve a count under `base`, the caller's filter context. Resolution
/// callers pass their execution context so tagged references ("a card with
/// the same name as that spell") stay bound; `None` is the static default.
pub(crate) fn resolve_anthem_count_expression_in_context(
    count: &AnthemCountExpression,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    base: Option<&crate::filter::FilterContext>,
) -> i32 {
    let filter_ctx = match base {
        Some(base) => base.clone(),
        None => static_count_filter_context(game, source, controller),
    };
    match count {
        AnthemCountExpression::MatchingFilter(filter)
            if filter.entered_battlefield_this_turn
                || filter.entered_battlefield_controller.is_some() =>
        {
            entered_battlefield_this_turn_count(filter, game, source, &filter_ctx)
        }
        // Counts observe current characteristics, including earlier layers
        // (for example, a land that became an Island). Layer evaluation exposes
        // in-progress characteristics through its calculation guards, so normal
        // matching also works while evaluating a continuous effect's condition.
        AnthemCountExpression::MatchingFilter(filter) => {
            let candidates = if filter.zone.is_some() {
                crate::object_query::candidate_ids_for_filter(game, filter)
            } else {
                all_game_object_ids(game)
            };
            let matching = candidates
                .into_iter()
                .filter_map(|id| game.object(id))
                .filter(|obj| filter.matches(obj, &filter_ctx, game));
            set_constrained_count(filter, matching, game) as i32
        }
        AnthemCountExpression::GraveyardsWithAtLeastCards { minimum_cards } => {
            game.turn_store
                .turn_order
                .iter()
                .filter_map(|player| game.player(*player))
                .filter(|player| {
                    player.is_in_game() && player.graveyard.len() >= *minimum_cards as usize
                })
                .count() as i32
        }
        AnthemCountExpression::GreatestManaValueAmong(filter) => all_game_object_ids(game)
            .into_iter()
            .filter_map(|id| game.object(id))
            .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
            .map(|obj| obj.subject_mana_value())
            .max()
            .unwrap_or(0) as i32,
        AnthemCountExpression::AttachedToSource(filter)
        | AnthemCountExpression::AttachedToAffected(filter) => game
            .object(source)
            .map(|source_obj| {
                source_obj
                    .attachments
                    .iter()
                    .filter_map(|id| game.object(*id))
                    .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
                    .count() as i32
            })
            .unwrap_or(0),
        AnthemCountExpression::ColorsOfAffected => game
            .calculated_characteristics(source)
            .map(|chars| chars.colors.count() as i32)
            .unwrap_or(0),
        // CR 104.3 / 800.4: a player who lost has left the game but stays in
        // the player list.
        AnthemCountExpression::PlayersLostGame => {
            game.players.iter().filter(|player| player.has_lost).count() as i32
        }
        AnthemCountExpression::BushidoOfAffected => bushido_total(game, source),
        AnthemCountExpression::CompletedDungeons => game.completed_dungeons(controller).len() as i32,
        AnthemCountExpression::DifferentlyNamedCompletedDungeons => game.completed_different_dungeon_names_count(controller) as i32,
        AnthemCountExpression::SourcePower => game.calculated_power(source).unwrap_or(0),
        AnthemCountExpression::ManaSymbolsOfColorInAffectedCost(color) => {
            crate::filter::object_current_mana_cost(game, source)
                .as_ref()
                .map_or(0, |cost| crate::targeting::mana_symbols_of_color(cost, *color))
        }
        AnthemCountExpression::AffectedAttackedThisTurn => {
            game.creature_attack_count_this_turn(source) as i32
        }
        AnthemCountExpression::CountersOnSource(counter_type) => {
            ironsmith_core::quantity::clamp_i32_from_u32(game.counter_count(source, *counter_type))
        }
        AnthemCountExpression::CountersOnSourceWithSurface { counter_type, .. } => {
            ironsmith_core::quantity::clamp_i32_from_u32(game.counter_count(source, *counter_type))
        }
        AnthemCountExpression::CountersOnSourceWithPronoun { counter_type, .. } => {
            ironsmith_core::quantity::clamp_i32_from_u32(game.counter_count(source, *counter_type))
        }
        AnthemCountExpression::StickersOnSource {
            action,
            min_name_letters,
            max_name_letters,
            ..
        } => game.sticker_count_on_object_with_name_letter_range(
            source,
            *action,
            *min_name_letters,
            *max_name_letters,
        ) as i32,
        AnthemCountExpression::CountersOnAffected(counter_type) => {
            ironsmith_core::quantity::clamp_i32_from_u32(game.counter_count(source, *counter_type))
        }
        AnthemCountExpression::CountersAmong(filter, counter_type) => all_game_object_ids(game)
            .into_iter()
            .filter_map(|id| game.object(id))
            .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
            .map(|obj| {
                ironsmith_core::quantity::clamp_i32_from_u32(
                    obj.counters.get(counter_type).copied().unwrap_or(0),
                )
            })
            .fold(0i32, i32::saturating_add),
        AnthemCountExpression::DistinctCounterTypesAmong(filter) => {
            use std::collections::HashSet;

            let mut seen = HashSet::new();
            for obj in all_game_object_ids(game)
                .into_iter()
                .filter_map(|id| game.object(id))
                .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
            {
                seen.extend(obj.counters.keys().copied());
            }
            seen.len() as i32
        }
        AnthemCountExpression::BasicLandTypesAmong(filter) => {
            use std::collections::HashSet;

            let mut seen = HashSet::new();
            for obj in all_game_object_ids(game)
                .into_iter()
                .filter_map(|id| game.object(id))
                .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
            {
                for subtype in &obj.subtypes {
                    if matches!(
                        subtype,
                        Subtype::Plains
                            | Subtype::Island
                            | Subtype::Swamp
                            | Subtype::Mountain
                            | Subtype::Forest
                    ) {
                        seen.insert(*subtype);
                    }
                }
            }
            seen.len() as i32
        }
        AnthemCountExpression::CreatureTypesAmong(filter) if filter == &ObjectFilter::source() => {
            game.current_subtypes(source)
                .unwrap_or_default()
                .into_iter()
                .filter(|subtype| subtype.is_creature_type())
                .collect::<std::collections::HashSet<_>>()
                .len() as i32
        }
        AnthemCountExpression::CreatureTypesAmong(filter) => {
            use std::collections::HashSet;

            let mut seen = HashSet::new();
            for obj in all_game_object_ids(game)
                .into_iter()
                .filter_map(|id| game.object(id))
                .filter(|obj| filter.matches_non_recursive(obj, &filter_ctx, game))
            {
                for subtype in &game.subtypes_in_family(SubtypeFamily::Creature) {
                    if obj.has_subtype(*subtype) {
                        seen.insert(*subtype);
                    }
                }
            }
            seen.len() as i32
        }
        AnthemCountExpression::BlockingSource => game
            .combat_for_attacker(source)
            .and_then(|combat| combat.blockers.get(&source))
            .map(|blockers| blockers.len() as i32)
            .unwrap_or(0),
        AnthemCountExpression::CommanderCastCount(player_filter) => game
            .players
            .iter()
            .filter(|player| {
                player.is_in_game() && player_filter.matches_player(player.id, &filter_ctx)
            })
            .map(|player| {
                ironsmith_core::quantity::clamp_i32_from_u32(
                    game.commander_cast_count_for_player(player.id),
                )
            })
            .fold(0i32, i32::saturating_add),
        AnthemCountExpression::PlayerCounters(player_filter, counter_type) => {
            i32::try_from(player_counter_anthem_count(
                player_filter,
                *counter_type,
                game,
                source,
                controller,
            ))
            .unwrap_or(i32::MAX)
        }
        AnthemCountExpression::PlayerSpeed(player_filter) => game
            .players
            .iter()
            .filter(|player| {
                player.is_in_game()
                    && crate::filter::player_filter_matches_game(
                        player_filter,
                        player.id,
                        game,
                        &filter_ctx,
                    )
            })
            .map(|player| game.player_speed(player.id).unwrap_or(0) as i32)
            .sum(),
        AnthemCountExpression::TotalUnspentMana(player_filter) => i32::try_from(
            game.players
                .iter()
                .filter(|player| {
                    player.is_in_game()
                        && crate::filter::player_filter_matches_game(
                            player_filter,
                            player.id,
                            game,
                            &filter_ctx,
                        )
                })
                .filter_map(|player| game.player_mana_pool(player.id))
                .map(|pool| u128::from(pool.total_wide()))
                .sum::<u128>(),
        )
        .unwrap_or(i32::MAX),
        AnthemCountExpression::UnspentMana {
            player: player_filter,
            symbol,
        } => i32::try_from(
            game.players
                .iter()
                .filter(|player| {
                    player.is_in_game()
                        && crate::filter::player_filter_matches_game(
                            player_filter,
                            player.id,
                            game,
                            &filter_ctx,
                        )
                })
                .filter_map(|player| game.player_mana_pool(player.id))
                .map(|pool| u128::from(pool.amount(*symbol)))
                .sum::<u128>(),
        )
        .unwrap_or(i32::MAX),
    }
}

pub(super) fn static_condition_is_active(
    condition: &crate::ConditionExpr,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
) -> bool {
    static_condition_is_active_with_iterated_player(condition, game, source, controller, None)
}

fn static_condition_is_active_with_iterated_player(
    condition: &crate::ConditionExpr,
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    iterated_player: Option<PlayerId>,
) -> bool {
    // "It" in a static condition is the attached permanent for an Aura or
    // Equipment ("enchanted creature has first strike as long as it's
    // blocking") and otherwise the source itself. Filter-wide effects decide
    // their per-recipient conditions in the layer system instead.
    let recipient = crate::condition_eval::condition_reads_static_recipient(condition).then(|| {
        game.object(source)
            .and_then(|object| object.attached_to.and_then(|target| target.object_id()))
            .unwrap_or(source)
    });
    // CR 613.8: re-entering the same static condition while evaluating its own
    // count/filter (e.g. Elvish Reclaimer counting land cards in a graveyard)
    // must break the cycle provisionally rather than recursing factorially.
    let Some(_guard) =
        crate::continuous::ConditionPredicateEvaluationGuard::enter(source, recipient, condition)
    else {
        return false;
    };
    let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
        controller,
        source,
        defending_player: None,
        attacking_player: None,
        filter_source: Some(source),
        iterated_player,
        triggering_event: None,
        trigger_identity: None,
        ability_index: None,
        options: crate::condition_eval::ExternalEvaluationOptions {
            recipient,
            ..Default::default()
        },
    };
    crate::condition_eval::evaluate_condition_external(game, condition, &eval_ctx)
}

fn effect_with_optional_static_condition(
    effect: ContinuousEffect,
    condition: &Option<crate::ConditionExpr>,
) -> ContinuousEffect {
    match condition {
        Some(condition) => effect.with_condition(condition.clone()),
        None => effect,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Anthem {
    /// Filter for which permanents are affected.
    pub filter: ObjectFilter,
    /// If true, the source permanent itself is the only affected object.
    pub source_only: bool,
    /// Power modification.
    pub power: AnthemValue,
    /// Toughness modification.
    pub toughness: AnthemValue,
    /// Optional activation condition.
    pub condition: Option<crate::ConditionExpr>,
    /// Original leading set quantifier, retained only for compiled-text surface.
    pub set_quantifier_surface: Option<ironsmith_core::SetQuantifierSurface>,
    /// True when the original oracle text scaled with a "where X is …" clause
    /// rather than "for each …". Surface hint for rendering only.
    pub count_uses_where_x: bool,
    /// Authored "an additional P/T" surface. Execution remains the same
    /// additive continuous modifier.
    pub additional_surface: bool,
    /// Absolute P/T from a typed "gets P/T instead" continuation. The effect
    /// values above remain the executable conditional delta.
    pub replacement_surface: Option<ironsmith_core::AnthemReplacementSurface>,
}

impl Anthem {
    pub fn new(filter: ObjectFilter, power: i32, toughness: i32) -> Self {
        Self {
            filter,
            source_only: false,
            power: AnthemValue::Fixed(power),
            toughness: AnthemValue::Fixed(toughness),
            condition: None,
            set_quantifier_surface: None,
            count_uses_where_x: false,
            additional_surface: false,
            replacement_surface: None,
        }
    }

    pub fn for_source(power: i32, toughness: i32) -> Self {
        Self {
            filter: ObjectFilter::creature(),
            source_only: true,
            power: AnthemValue::Fixed(power),
            toughness: AnthemValue::Fixed(toughness),
            condition: None,
            set_quantifier_surface: None,
            count_uses_where_x: false,
            additional_surface: false,
            replacement_surface: None,
        }
    }

    pub fn with_values(mut self, power: AnthemValue, toughness: AnthemValue) -> Self {
        self.power = power;
        self.toughness = toughness;
        self
    }

    pub fn with_count_uses_where_x(mut self, uses_where_x: bool) -> Self {
        self.count_uses_where_x = uses_where_x;
        self
    }

    pub fn with_additional_surface(mut self, additional_surface: bool) -> Self {
        self.additional_surface = additional_surface;
        self
    }

    pub fn with_set_quantifier_surface(
        mut self,
        surface: Option<ironsmith_core::SetQuantifierSurface>,
    ) -> Self {
        self.set_quantifier_surface = surface;
        self
    }

    pub fn with_replacement_surface(mut self, power: i32, toughness: i32) -> Self {
        self.replacement_surface =
            Some(ironsmith_core::AnthemReplacementSurface { power, toughness });
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    /// Create a standard anthem for creatures you control.
    pub fn creatures_you_control(power: i32, toughness: i32) -> Self {
        Self::new(ObjectFilter::creature().you_control(), power, toughness)
    }
}

/// Preserve a negative X component without negating its binding a second time.
/// Count-specific/for-each surfaces retain their existing rendering paths.
/// "the number of Auras you control" -> "Aura": one plural noun counted
/// among the permanents you control.
fn anthem_sum_count_noun(text: &str) -> Option<String> {
    let noun = text
        .strip_prefix("the number of ")?
        .strip_suffix(" you control")?
        .strip_suffix('s')?;
    (!noun.is_empty() && noun.chars().all(|c| c.is_ascii_alphabetic())).then(|| noun.to_string())
}

/// During a semantic audit, a for-each-hinted count reads "+1/+1 for each
/// color among permanents you control" from its typed count: "X, where X is
/// the number of <things>" and "for each <thing>" are the same quantity.
fn audit_anthem_for_each_basis(value: &Value) -> Option<(i32, String)> {
    if !ironsmith_core::semantic_audit::semantic_audit_active() {
        return None;
    }
    // "+3/+3 for each opponent whose life total is less than half their
    // starting life total" (Anya): a fixed multiple of a counted basis.
    if let Value::Scaled(inner, multiplier) = value.unhinted()
        && *multiplier > 1
    {
        let (unit, basis) = audit_anthem_for_each_basis(inner)?;
        return Some((unit * *multiplier, basis));
    }
    let described = crate::runtime_display::describe_value(value);
    let counted = described.strip_prefix("the number of ")?;
    if counted.contains(" plus ") || counted.contains(" minus ") || counted.contains(" and ") {
        return None;
    }
    let mut words: Vec<String> = counted.split(' ').map(str::to_string).collect();
    let mut singularized = false;
    for word in words.iter_mut().take(3) {
        if ["among", "in", "on", "you", "your", "that", "with", "attached", "other"]
            .contains(&word.as_str())
        {
            if word.as_str() == "other" {
                continue;
            }
            break;
        }
        let singular = if let Some(stem) = word.strip_suffix("ies") {
            format!("{stem}y")
        } else if word.ends_with("ches") || word.ends_with("shes") || word.ends_with("sses") {
            word[..word.len() - 2].to_string()
        } else if let Some(stem) = word.strip_suffix('s') {
            if stem.ends_with('s') {
                continue;
            }
            stem.to_string()
        } else {
            continue;
        };
        *word = singular;
        singularized = true;
        break;
    }
    singularized.then(|| (1, words.join(" ")))
}

fn signed_dynamic_anthem_basis(value: &Value) -> (&'static str, &Value) {
    match value.unhinted() {
        Value::Scaled(inner, -1) => ("-", inner.as_ref()),
        _ => ("+", value),
    }
}

impl Anthem {
    fn is_source_and_land_creatures(&self) -> bool {
        !self.source_only
            && self.filter.source
            && self.filter.zone == Some(crate::zone::Zone::Battlefield)
            && self.filter.controller == Some(crate::target::PlayerFilter::You)
            && self.filter.card_types.len() == 2
            && self
                .filter
                .card_types
                .contains(&crate::types::CardType::Land)
            && self
                .filter
                .card_types
                .contains(&crate::types::CardType::Creature)
            && self.filter.subtypes.is_empty()
            && self.filter.any_of.is_empty()
    }

    /// The subject this anthem's sentence names ("this creature", "Wurms you
    /// control", "Each creature you control") and whether it takes a singular
    /// verb.
    pub fn display_subject(&self) -> (String, bool) {
        let source_and_land_creatures = self.is_source_and_land_creatures();
        let subject = if self.source_only {
            "this creature".to_string()
        } else if source_and_land_creatures {
            "this creature and land creatures you control".to_string()
        } else if let Some(surface) = self.set_quantifier_surface {
            let mut subject = subject_text(&self.filter);
            if let Some(rest) = subject.strip_prefix("another ") {
                subject = format!("other {rest}");
            }
            let subject = strip_plural_subject_article(&subject);
            match surface {
                ironsmith_core::SetQuantifierSurface::All => {
                    format!("All {}", pluralize_subject_clause(subject))
                }
                ironsmith_core::SetQuantifierSurface::Each => format!("Each {subject}"),
                ironsmith_core::SetQuantifierSurface::They => "They".to_string(),
                ironsmith_core::SetQuantifierSurface::Those => {
                    format!("Those {}", pluralize_subject_clause(subject))
                }
            }
        } else if let Some(subject) =
            exact_one_condition_antecedent_subject(&self.filter, self.condition.as_ref())
        {
            subject
        } else if let Some(subject) = grants::source_and_other_grant_subject(&self.filter) {
            // "this creature and other Vampire creatures you control get
            // +2/+1" (Vampire Nocturnus): the same plural union subject the
            // sibling keyword grant prints.
            subject
        } else {
            subtype_creature_anthem_subject(&self.filter)
                .unwrap_or_else(|| pluralized_subject_text(&self.filter))
        };
        let subject_mentions_plural = subject.contains("creatures")
            || subject.contains("tokens")
            || subject.contains("permanents")
            || subject.contains("artifacts")
            || subject.contains("enchantments")
            || subject.contains("lands")
            || subject.contains("planeswalkers")
            || subject.contains("battles")
            || subject.contains("spells")
            || subject.contains("cards")
            || subject.contains("allies");
        let singular = self.source_only
            || subject.starts_with("Each ")
            || subject.starts_with("a ")
            || subject.starts_with("an ")
            || (subject.starts_with("this ") && !subject.contains(" and "))
            || subject.starts_with("that ")
            || ((subject.starts_with("enchanted ") || subject.starts_with("equipped "))
                && !subject_mentions_plural);
        (subject, singular)
    }

    /// What this anthem's sentence says after its verb ("+1/+1", "+1/+1 for
    /// each artifact you control"), before any condition. The flag is set for
    /// the one reading whose subject is always "Creatures you control" (a
    /// commander-cast count over your creatures).
    pub fn display_modifier(&self) -> (String, bool) {
        let signed = |value: i32| {
            if value >= 0 {
                format!("+{value}")
            } else {
                value.to_string()
            }
        };
        let x_component = |value: i32| {
            if value == 1 {
                "+X".to_string()
            } else if value == -1 {
                "-X".to_string()
            } else if value > 0 {
                format!("+{value}X")
            } else {
                format!("{value}X")
            }
        };
        let signed_toughness = |power: i32, toughness: i32| {
            if power < 0 && toughness == 0 {
                "-0".to_string()
            } else {
                signed(toughness)
            }
        };
        let dynamic_for_each = |value: &Value| {
            value
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach)
                .then(|| {
                    crate::runtime_display::describe_party_size_for_each_basis(value)
                        .or_else(|| crate::runtime_display::describe_counter_for_each_basis(value))
                        .or_else(|| {
                            crate::runtime_display::describe_for_each_multiplier_and_basis(value)
                        })
                        .or_else(|| audit_anthem_for_each_basis(value))
                })
                .flatten()
        };
        let modifier = match (&self.power, &self.toughness) {
            (AnthemValue::Fixed(power), AnthemValue::Fixed(toughness)) => {
                let additional = if self.additional_surface {
                    "an additional "
                } else {
                    ""
                };
                // "gets -0/-1" (Ironclaw Curse): a zero power beside a
                // negative toughness keeps the printed minus sign.
                let power_text = if *power == 0 && *toughness < 0 {
                    "-0".to_string()
                } else {
                    signed(*power)
                };
                format!(
                    "{additional}{power_text}/{}",
                    signed_toughness(*power, *toughness),
                )
            }
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness))
                if dynamic_for_each(power).is_some()
                    && dynamic_for_each(power).map(|(_, subject)| subject)
                        == dynamic_for_each(toughness).map(|(_, subject)| subject) =>
            {
                let (power, basis) =
                    dynamic_for_each(power).expect("for-each value checked in match guard");
                let (toughness, _) = dynamic_for_each(toughness)
                    .expect("matching for-each value checked in match guard");
                format!(
                    "{}/{} for each {basis}",
                    signed(power),
                    signed_toughness(power, toughness),
                )
            }
            (AnthemValue::Dynamic(power), AnthemValue::Fixed(toughness))
                if dynamic_for_each(power).is_some() =>
            {
                let (power, basis) =
                    dynamic_for_each(power).expect("for-each value checked in match guard");
                format!(
                    "{}/{} for each {basis}",
                    signed(power),
                    signed_toughness(power, *toughness),
                )
            }
            // "+2/+0 for every seven cards in your graveyard": a multiple of
            // a count split into groups of a fixed size, rounded down.
            (AnthemValue::Dynamic(power), AnthemValue::Fixed(toughness))
                if anthem_for_every_group(power).is_some() =>
            {
                let (power, basis) =
                    anthem_for_every_group(power).expect("for-every value checked in match guard");
                format!(
                    "{}/{} for every {basis}",
                    signed(power),
                    signed_toughness(power, *toughness),
                )
            }
            (AnthemValue::Fixed(power), AnthemValue::Dynamic(toughness))
                if dynamic_for_each(toughness).is_some() =>
            {
                let (toughness, basis) =
                    dynamic_for_each(toughness).expect("for-each value checked in match guard");
                format!(
                    "{}/{} for each {basis}",
                    signed(*power),
                    signed_toughness(*power, toughness),
                )
            }
            // "+1/+1 for each creature you control and +1/+1 for each Aura
            // you control" (Eidolon of Countless Battles): a sum of two
            // counts authored as two for-each bonuses.
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness))
                if power == toughness
                    && !self.count_uses_where_x
                    && matches!(power.unhinted(), Value::Add(left, right)
                        if anthem_sum_count_noun(&crate::runtime_display::describe_value(left)).is_some()
                            && anthem_sum_count_noun(&crate::runtime_display::describe_value(right)).is_some()) =>
            {
                let Value::Add(left, right) = power.unhinted() else {
                    unreachable!("sum checked in match guard");
                };
                let left = anthem_sum_count_noun(&crate::runtime_display::describe_value(left))
                    .unwrap_or_default();
                let right = anthem_sum_count_noun(&crate::runtime_display::describe_value(right))
                    .unwrap_or_default();
                format!(
                    "+1/+1 for each {left} you control and +1/+1 for each {right} you control"
                )
            }
            // "Squirrels you control get +3/+3 for every seven Foods you
            // control" (Meatsqueak, Hoard Lord): both components count the
            // same fixed-size groups, rounded down.
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness))
                if power == toughness && anthem_for_every_group(power).is_some() =>
            {
                let (amount, basis) =
                    anthem_for_every_group(power).expect("for-every value checked in match guard");
                format!(
                    "{}/{} for every {basis}",
                    signed(amount),
                    signed_toughness(amount, amount),
                )
            }
            // "Other Humans you control get +1/+1 for each counter on Kyler":
            // a counter count authored as a for-each bonus. "+X/+X, where X is
            // the number of counters on Hancock" keeps its where-X surface.
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness))
                if power == toughness
                    && !self.count_uses_where_x
                    && signed_dynamic_anthem_basis(power).0 == "+"
                    && crate::runtime_display::describe_value(signed_dynamic_anthem_basis(power).1)
                        .starts_with("the number of counters on ") =>
            {
                let basis =
                    crate::runtime_display::describe_value(signed_dynamic_anthem_basis(power).1);
                let location = basis
                    .strip_prefix("the number of counters on ")
                    .unwrap_or(basis.as_str());
                format!("+1/+1 for each counter on {location}")
            }
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness))
                if power == toughness =>
            {
                let (sign, basis) = signed_dynamic_anthem_basis(power);
                format!(
                    "{sign}X/{sign}X, where X is {}",
                    crate::runtime_display::describe_value(basis)
                )
            }
            (AnthemValue::Dynamic(power), AnthemValue::Dynamic(toughness)) => {
                let (power_sign, power_basis) = signed_dynamic_anthem_basis(power);
                let (toughness_sign, toughness_basis) = signed_dynamic_anthem_basis(toughness);
                format!(
                    "{power_sign}X/{toughness_sign}Y, where X is {}, and Y is {}",
                    crate::runtime_display::describe_value(power_basis),
                    crate::runtime_display::describe_value(toughness_basis)
                )
            }
            (AnthemValue::Dynamic(power), AnthemValue::Fixed(toughness)) => {
                let (sign, basis) = signed_dynamic_anthem_basis(power);
                let toughness = signed_toughness(if sign == "-" { -1 } else { 1 }, *toughness);
                format!(
                    "{sign}X/{toughness}, where X is {}",
                    crate::runtime_display::describe_value(basis)
                )
            }
            (AnthemValue::Fixed(power), AnthemValue::Dynamic(toughness)) => {
                let (sign, basis) = signed_dynamic_anthem_basis(toughness);
                format!(
                    "{}/{sign}X, where X is {}",
                    signed(*power),
                    crate::runtime_display::describe_value(basis)
                )
            }
            (
                AnthemValue::CappedPerCount {
                    multiplier: power,
                    count: power_count,
                    maximum: power_maximum,
                },
                AnthemValue::CappedPerCount {
                    multiplier: toughness,
                    count: toughness_count,
                    maximum: toughness_maximum,
                },
            ) if power_count == toughness_count
                && power_maximum == toughness_maximum
                && describe_anthem_for_each_count_expression(power_count).is_some() =>
            {
                let count_subject = describe_anthem_for_each_count_expression(power_count)
                    .expect("checked capped anthem count surface");
                format!(
                    "{}/{} for each {count_subject}, to a maximum of {power_maximum}",
                    signed(*power),
                    signed_toughness(*power, *toughness),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: power_count,
                },
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: toughness_count,
                },
            ) if self.count_uses_where_x
                && *power == 1
                && *toughness == 1
                && matching_counter_source_location(power_count, toughness_count).is_some() =>
            {
                let (counter_type, location) =
                    matching_counter_source_location(power_count, toughness_count)
                        .expect("checked counter source location");
                format!(
                    "+X/+X, where X is the number of {} counters on {location}",
                    counter_type.description(),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: power_count,
                },
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: toughness_count,
                },
            ) if self.count_uses_where_x
                && power_count == toughness_count
                && power == toughness =>
            {
                format!(
                    "{}/{}, where X is {}",
                    x_component(*power),
                    x_component(*toughness),
                    describe_anthem_where_x_count_expression(power_count),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: power_count,
                },
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: toughness_count,
                },
            ) if power_count == toughness_count
                && matches!(power_count, AnthemCountExpression::PlayerSpeed(_)) =>
            {
                format!(
                    "{}/{}, where X is {}",
                    x_component(*power),
                    x_component(*toughness),
                    describe_anthem_count_expression(power_count),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: power_count,
                },
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: toughness_count,
                },
            ) if power_count == toughness_count && *power == 1 && *toughness == 1 => {
                if self.count_uses_where_x {
                    format!(
                        "+X/+X, where X is {}",
                        describe_anthem_where_x_count_expression(power_count),
                    )
                } else if let Some(count_subject) =
                    describe_anthem_for_each_count_expression(power_count)
                {
                    if matches!(power_count, AnthemCountExpression::CommanderCastCount(_))
                        && !self.source_only
                        && self.filter.zone == Some(Zone::Battlefield)
                        && self.filter.controller == Some(crate::target::PlayerFilter::You)
                        && self.filter.card_types == vec![CardType::Creature]
                    {
                        return (format!("+1/+1 for each {count_subject}"), true)
                    } else {
                        format!("+1/+1 for each {count_subject}")
                    }
                } else if let Some(count_subject) =
                    describe_anthem_for_each_graveyard_count_expression(power_count)
                {
                    // The original oracle wrote "for each …" (no "where X is" clause):
                    // prefer the "for each" surface for counts the primary helper can't
                    // express on its own, such as cards in a graveyard.
                    format!("+1/+1 for each {count_subject}")
                } else {
                    format!(
                        "+X/+X, where X is {}",
                        describe_anthem_where_x_count_expression(power_count),
                    )
                }
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: power_count,
                },
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: toughness_count,
                },
            ) if power_count == toughness_count => {
                format!(
                    "{}/{} for each {}",
                    signed(*power),
                    signed_toughness(*power, *toughness),
                    describe_anthem_count_expression(power_count),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count: count @ AnthemCountExpression::PlayerSpeed(_),
                },
                AnthemValue::Fixed(toughness),
            ) if *toughness == 0 => {
                format!(
                    "{}/+0, where X is {}",
                    x_component(*power),
                    describe_anthem_count_expression(count),
                )
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count,
                },
                AnthemValue::Fixed(toughness),
            ) if *toughness == 0 => {
                if self.count_uses_where_x {
                    // "gets -X/-0" (Fear of Death): a negative power keeps
                    // the printed minus on its zero toughness.
                    format!(
                        "{}/{}, where X is {}",
                        x_component(*power),
                        signed_toughness(*power, 0),
                        describe_anthem_where_x_count_expression(count),
                    )
                } else if let Some(count_subject) = describe_anthem_for_each_count_expression(count)
                {
                    format!(
                        "{}/{} for each {count_subject}",
                        signed(*power),
                        signed_toughness(*power, 0),
                    )
                } else if let Some(count_subject) =
                    describe_anthem_for_each_graveyard_count_expression(count)
                {
                    format!(
                        "{}/{} for each {count_subject}",
                        signed(*power),
                        signed_toughness(*power, 0),
                    )
                } else {
                    format!(
                        "{}/{}, where X is {}",
                        x_component(*power),
                        signed_toughness(*power, *toughness),
                        describe_anthem_where_x_count_expression(count),
                    )
                }
            }
            (
                AnthemValue::PerCount {
                    multiplier: power,
                    count,
                },
                AnthemValue::Fixed(toughness),
            ) => format!(
                "{}/{}, where X is {}",
                x_component(*power),
                signed_toughness(*power, *toughness),
                describe_anthem_where_x_count_expression(count),
            ),
            (
                AnthemValue::Fixed(power),
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count,
                },
            ) if *power == 0 => {
                if let Some(count_subject) = describe_anthem_for_each_count_expression(count) {
                    format!(
                        "+0/{} for each {count_subject}",
                        signed(*toughness),
                    )
                } else if let Some(count_subject) =
                    describe_anthem_for_each_graveyard_count_expression(count)
                {
                    format!(
                        "+0/{} for each {count_subject}",
                        signed(*toughness),
                    )
                } else {
                    format!(
                        "{}/{}, where X is {}",
                        signed(*power),
                        x_component(*toughness),
                        describe_anthem_where_x_count_expression(count),
                    )
                }
            }
            (
                AnthemValue::Fixed(power),
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count: count @ AnthemCountExpression::PlayerSpeed(_),
                },
            ) if *power == 0 => {
                format!(
                    "+0/{}, where X is {}",
                    x_component(*toughness),
                    describe_anthem_count_expression(count),
                )
            }
            (
                AnthemValue::Fixed(power),
                AnthemValue::PerCount {
                    multiplier: toughness,
                    count,
                },
            ) => format!(
                "{}/{}, where X is the number of {}",
                signed(*power),
                x_component(*toughness),
                describe_anthem_count_expression(count),
            ),
            _ => format!("dynamic power/toughness"),
        };
        (modifier, false)
    }

    /// Where this anthem's condition reads around the sentence `text` it
    /// gates.
    fn display_condition(
        &self,
        condition: &crate::ConditionExpr,
        subject: &str,
        singular: bool,
        text: &str,
    ) -> AnthemConditionReading {
        let condition_text = if self.source_only {
            describe_same_source_static_condition(condition)
        } else if let Some(described) = describe_attached_subject_static_condition(condition, subject)
        {
            described
        } else {
            describe_static_condition(condition)
        };
        if static_condition_is_during_your_turn(condition) {
            return AnthemConditionReading::Reading(StaticConditionReading::DuringYourTurn);
        }
        if matches!(condition, crate::ConditionExpr::SourceControllersEndStep) {
            return AnthemConditionReading::Reading(StaticConditionReading::DuringYourEndStep);
        }
        if self.is_source_and_land_creatures()
            && let Some(rest) = condition_text.strip_prefix("as long as ")
        {
            return AnthemConditionReading::Reading(StaticConditionReading::Leading(format!(
                "As long as {rest}"
            )));
        }
        if !singular
            && text.contains(" that shares a color with it ")
            && let Some(rest) =
                condition_text.strip_prefix("as long as the top card of your library is ")
        {
            let rest = rest.strip_suffix(" in library").unwrap_or(rest);
            return AnthemConditionReading::SharedColorWithTopCard(rest.to_string());
        }
        // Only the "different kinds of counters among ..." count condition reads
        // naturally in the leading form (e.g. Hundred-Battle Veteran). All other
        // source-only pump conditions keep the trailing "... as long as ..." form.
        if self.source_only
            && matches!(
                condition,
                crate::ConditionExpr::CountComparison {
                    count: AnthemCountExpression::DistinctCounterTypesAmong(_),
                    ..
                }
            )
            && let Some(rest) = condition_text.strip_prefix("as long as ")
        {
            return AnthemConditionReading::Reading(StaticConditionReading::Leading(format!(
                "As long as {rest}"
            )));
        }
        AnthemConditionReading::Reading(StaticConditionReading::Trailing(condition_text))
    }

    /// This anthem as the typed parts of "<subject> gets <modifier>
    /// [<condition>]", exactly as [`StaticAbilityKind::display`] words them.
    /// `None` for the readings that are not that sentence (a replacement
    /// bonus, a shared-color reference into the condition).
    pub fn clause_reading(&self) -> Option<StaticClauseReading> {
        if self.replacement_surface.is_some() && self.condition.is_some() {
            return None;
        }
        let (subject, singular) = self.display_subject();
        let (modifier, creatures_you_control_subject) = self.display_modifier();
        let condition = match &self.condition {
            None => None,
            Some(condition) => {
                let verb = if singular { "gets" } else { "get" };
                let text = if creatures_you_control_subject {
                    format!("Creatures you control get {modifier}")
                } else {
                    format!("{subject} {verb} {modifier}")
                };
                match self.display_condition(condition, &subject, singular, &text) {
                    AnthemConditionReading::Reading(reading) => Some(reading),
                    AnthemConditionReading::SharedColorWithTopCard(_) => return None,
                }
            }
        };
        let (subject, singular) = if creatures_you_control_subject {
            ("Creatures you control".to_string(), false)
        } else {
            (subject, singular)
        };
        Some(StaticClauseReading {
            subject,
            singular,
            predicate: StaticClausePredicate::Gets(modifier),
            condition,
            pronoun_after_lead: false,
            granted_closing: None,
        })
    }
}

enum AnthemConditionReading {
    Reading(StaticConditionReading),
    SharedColorWithTopCard(String),
}

/// How a static sentence words its condition, apart from the sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticConditionReading {
    /// "During your turn, <sentence>".
    DuringYourTurn,
    /// "During your end step, <sentence>".
    DuringYourEndStep,
    /// The condition opens the sentence ("As long as you control an
    /// artifact"); the sentence follows a comma.
    Leading(String),
    /// The condition closes the sentence ("as long as you control an
    /// artifact").
    Trailing(String),
}

/// What a static sentence says of its subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticClausePredicate {
    /// "gets <modifier>".
    Gets(String),
    /// "has <granted>"; `keyword` when the granted ability is a keyword.
    Has { granted: String, keyword: bool },
    /// "can't be blocked".
    CantBeBlocked,
    /// "is <complement>" ("is a Ninja in addition to its other types"); the
    /// complement is worded for the reading's own number.
    Is(String),
}

/// The card a characteristic-defining ability is printed on, for the installed
/// audit reader ([`ironsmith_core::semantic_audit::described_value`]) to name
/// by its own kind ("this creature", "this spell").
pub struct SourceCardSubject;

/// A static ability read as "<subject> <verb> <predicate> [<condition>]":
/// the parts its display joins, for a renderer that prints several such
/// abilities of one printed sentence together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticClauseReading {
    pub subject: String,
    pub singular: bool,
    pub predicate: StaticClausePredicate,
    pub condition: Option<StaticConditionReading>,
    /// After a leading condition that names the subject ("As long as
    /// enchanted creature is red"), the sentence refers back to it as "it".
    pub pronoun_after_lead: bool,
    /// The granted ability of a "has" predicate as it reads when it ends the
    /// sentence, for a quoted ability that then closes inside its quotation
    /// marks.
    pub granted_closing: Option<String>,
}

/// The condition of a grant to the attached object, worded as that grant's
/// display words it after the sentence about `subject` ("enchanted
/// creature").
pub fn attached_grant_condition_reading(condition: &crate::ConditionExpr, subject: Option<&str>) -> String {
    subject
        .and_then(|subject| describe_attached_subject_static_condition(condition, subject))
        .unwrap_or_else(|| describe_static_condition(condition))
}

impl StaticAbilityKind for Anthem {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Anthem
    }

    fn only_modifies_power_and_toughness(&self) -> bool {
        true
    }

    fn structural_effect_filter(&self) -> Option<&ObjectFilter> {
        (!self.source_only).then_some(&self.filter)
    }

    fn display(&self) -> String {
        let (subject, singular) = self.display_subject();
        let verb = if singular { "gets" } else { "get" };

        let signed = |value: i32| {
            if value >= 0 {
                format!("+{value}")
            } else {
                value.to_string()
            }
        };
        let signed_toughness = |power: i32, toughness: i32| {
            if power < 0 && toughness == 0 {
                "-0".to_string()
            } else {
                signed(toughness)
            }
        };

        if let (Some(surface), Some(condition)) = (self.replacement_surface, &self.condition) {
            let described = describe_attached_subject_static_condition(condition, &subject)
                .unwrap_or_else(|| describe_static_condition(condition));
            let condition_text = described
                .strip_prefix("as long as ")
                .unwrap_or(&described)
                .to_string();
            return format!(
                "{subject} {verb} {}/{} instead as long as {condition_text}",
                signed(surface.power),
                signed_toughness(surface.power, surface.toughness),
            );
        }

        let (modifier, creatures_you_control_subject) = self.display_modifier();
        let mut text = if creatures_you_control_subject {
            format!("Creatures you control get {modifier}")
        } else {
            format!("{subject} {verb} {modifier}")
        };

        if let Some(condition) = &self.condition {
            match self.display_condition(condition, &subject, singular, &text) {
                AnthemConditionReading::Reading(StaticConditionReading::DuringYourTurn) => {
                    return format!("During your turn, {text}");
                }
                AnthemConditionReading::Reading(StaticConditionReading::DuringYourEndStep) => {
                    return format!("During your end step, {text}");
                }
                AnthemConditionReading::Reading(StaticConditionReading::Leading(lead)) => {
                    return format!("{lead}, {text}");
                }
                // "As long as the top card of your library is a creature card,
                // creatures you control that share a color with that card get
                // +1/+1." (Crown of Convergence): the shared-color reference
                // names the top card the condition introduces.
                AnthemConditionReading::SharedColorWithTopCard(rest) => {
                    let body = text.replacen(
                        " that shares a color with it ",
                        " that share a color with that card ",
                        1,
                    );
                    let mut chars = body.chars();
                    let body = match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
                        None => body,
                    };
                    return format!("As long as the top card of your library is {rest}, {body}");
                }
                AnthemConditionReading::Reading(StaticConditionReading::Trailing(condition_text)) => {
                    text.push(' ');
                    text.push_str(&condition_text);
                }
            }
        }
        text
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        Anthem::clause_reading(self)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn validate_mana_scalar_ranges(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let mut needs_pt = false;
        for value in [&self.power, &self.toughness] {
            let (AnthemValue::PerCount { count, .. } | AnthemValue::CappedPerCount { count, .. }) =
                value
            else {
                continue;
            };
            // Game quantities saturate: these counts and modifiers clamp to
            // the signed P/T range when generated, so admission never fails.
            // The families still mark that final P/T must be checked.
            if matches!(
                count,
                AnthemCountExpression::PlayerCounters(..)
                    | AnthemCountExpression::UnspentMana { .. }
                    | AnthemCountExpression::TotalUnspentMana(_)
            ) {
                needs_pt = true;
            }
        }
        Ok(needs_pt)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        if let (Some(power), Some(toughness)) = (
            creature_type_scale(&self.power),
            creature_type_scale(&self.toughness),
        ) && (power.multiplier != 0 || toughness.multiplier != 0)
        {
            let target = if self.source_only {
                EffectTarget::Source
            } else {
                effect_target_for_filter(source, &self.filter)
            };
            return vec![effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    target,
                    Modification::ModifyPowerToughnessByCreatureTypes { power, toughness },
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            )];
        }
        // Color-count anthems need the affected object's layer-5 colors, so keep
        // the target dynamic and defer the count until layer 7 applies.
        if let (Some(power_multiplier), Some(toughness_multiplier)) = (
            color_count_multiplier(&self.power),
            color_count_multiplier(&self.toughness),
        ) {
            let target = if self.source_only {
                EffectTarget::Source
            } else {
                effect_target_for_filter(source, &self.filter)
            };
            return vec![effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    target,
                    Modification::ModifyPowerToughnessByColorCount {
                        power_multiplier,
                        toughness_multiplier,
                    },
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            )];
        }

        let target = if self.source_only {
            EffectTarget::Source
        } else {
            effect_target_for_filter(source, &self.filter)
        };
        if (!matches!(self.power, AnthemValue::Fixed(_))
            || !matches!(self.toughness, AnthemValue::Fixed(_)))
            && let (Some(power), Some(toughness)) = (
                anthem_value_as_layer_value(&self.power),
                anthem_value_as_layer_value(&self.toughness),
            )
        {
            return vec![effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    target,
                    Modification::ModifyPowerToughnessValue { power, toughness },
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            )];
        }

        let uses_affected =
            self.power.uses_affected_object() || self.toughness.uses_affected_object();

        // Other affected-object counts are game-state counts, so enumerate each
        // affected creature and evaluate the count per-creature.
        if uses_affected && !self.source_only {
            let filter_ctx = game.filter_context_for(controller, Some(source));
            let attached_target = if attached_subject(&self.filter).is_some() {
                game.object(source)
                    .and_then(|source_obj| source_obj.attached_to)
                    .and_then(|target| target.object_id())
            } else {
                None
            };
            let match_filter = attached_target
                .is_some()
                .then(|| filter_for_attached_subject_match(&self.filter));
            let mut effects = Vec::new();
            let candidate_ids: Vec<ObjectId> = attached_target
                .map(|id| vec![id])
                .unwrap_or_else(|| game.battlefield.to_vec());
            for obj_id in candidate_ids {
                let Some(obj) = game.object(obj_id) else {
                    continue;
                };
                if obj.zone != Zone::Battlefield {
                    continue;
                }
                let matches_filter = match_filter
                    .as_ref()
                    .unwrap_or(&self.filter)
                    .matches_non_recursive(obj, &filter_ctx, game);
                if !matches_filter {
                    continue;
                }
                // Evaluate the anthem values using the affected creature's id
                // so AttachedToAffected counts attachments on *that* creature.
                let power = self.power.evaluate(game, obj_id, controller);
                let toughness = self.toughness.evaluate(game, obj_id, controller);
                effects.push(effect_with_optional_static_condition(
                    ContinuousEffect::new(
                        source,
                        controller,
                        EffectTarget::Specific(obj_id),
                        Modification::ModifyPowerToughness { power, toughness },
                    )
                    .with_source_type(EffectSourceType::StaticAbility),
                    &self.condition,
                ));
            }
            return effects;
        }

        let power = self.power.evaluate(game, source, controller);
        let toughness = self.toughness.evaluate(game, source, controller);
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                target,
                Modification::ModifyPowerToughness { power, toughness },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };
        let Some(source_obj) = game.object(source) else {
            return false;
        };
        static_condition_is_active(condition, game, source, game.controller_of(source_obj))
    }

    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }

    fn is_anthem(&self) -> bool {
        true
    }
}

/// Constructor facade for static-ability grants.
///
/// These were a second `StaticAbilityKind` alongside
/// [`GrantObjectAbilityForFilter`]. Both expressed "objects matching this
/// filter have this ability", so every behavior had to be written twice and
/// the two drifted: restriction forwarding, condition gating and stack
/// coverage each existed on one and not the other. There is now one kind,
/// with the rendering mode carried as data, and these constructors keep the
/// call sites that build a static grant reading the way they did.
pub struct GrantAbility;

impl GrantAbility {
    pub fn new(filter: ObjectFilter, ability: StaticAbility) -> GrantObjectAbilityForFilter {
        GrantObjectAbilityForFilter::from_static_ability(filter, ability)
    }

    pub fn source(ability: StaticAbility) -> GrantObjectAbilityForFilter {
        GrantObjectAbilityForFilter::source_static_ability(ability)
    }
}

fn leading_source_keyword_condition(condition: &crate::ConditionExpr) -> bool {
    match condition {
        crate::ConditionExpr::OwnsCardExiledWithCounter(_) => true,
        crate::ConditionExpr::TurnHistory(
            ironsmith_core::TurnHistoryCondition::PlayerVisitedAttractionThisTurn(_),
        ) => true,
        crate::ConditionExpr::CountComparison {
            display: Some(display),
            ..
        } => {
            display.starts_with("you own a card exiled with ")
                || display.starts_with("this has ")
                || display.starts_with("this creature has ")
        }
        _ => false,
    }
}

fn static_condition_is_during_your_turn(condition: &crate::ConditionExpr) -> bool {
    matches!(
        condition,
        crate::ConditionExpr::YourTurn
            | crate::ConditionExpr::ActivationTiming(
                crate::ability::ActivationTiming::DuringYourTurn
            )
    )
}

fn normalize_source_counter_condition_text(condition_text: &str) -> String {
    condition_text
        .strip_prefix("as long as this has ")
        .map(|rest| format!("as long as this creature has {rest}"))
        .unwrap_or_else(|| condition_text.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub enum SoulbondSharedMode {
    PowerToughness { power: i32, toughness: i32 },
    Ability(StaticAbility),
    ObjectAbility(Ability),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoulbondSharedBonus {
    pub mode: SoulbondSharedMode,
}

impl SoulbondSharedBonus {
    pub fn power_toughness(power: i32, toughness: i32) -> Self {
        Self {
            mode: SoulbondSharedMode::PowerToughness { power, toughness },
        }
    }

    pub fn ability(ability: StaticAbility) -> Self {
        Self {
            mode: SoulbondSharedMode::Ability(ability),
        }
    }

    pub fn object_ability(ability: Ability) -> Self {
        Self {
            mode: SoulbondSharedMode::ObjectAbility(ability),
        }
    }
}

impl StaticAbilityKind for SoulbondSharedBonus {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SoulbondSharedBonus
    }

    fn display(&self) -> String {
        match &self.mode {
            SoulbondSharedMode::PowerToughness { power, toughness } => {
                let signed = |value: i32| {
                    if value >= 0 {
                        format!("+{value}")
                    } else {
                        value.to_string()
                    }
                };
                format!(
                    "As long as this creature is paired with another creature, each of those creatures gets {}/{}",
                    signed(*power),
                    signed(*toughness)
                )
            }
            // A granted keyword is a common noun in running text ("both
            // creatures have protection from Zombies").
            SoulbondSharedMode::Ability(ability) => format!(
                "As long as this creature is paired with another creature, both creatures have {}",
                if ability.is_keyword() {
                    lowercase_first_ascii(&ability.display())
                } else {
                    ability.display()
                }
            ),
            // The paired creatures' granted ability, read from its model.
            SoulbondSharedMode::ObjectAbility(ability)
                if ironsmith_core::semantic_audit::semantic_audit_active() =>
            {
                let text = match &ability.kind {
                    AbilityKind::Static(static_ability) => static_ability.display(),
                    _ => quote_granted_ability_reading(
                        ironsmith_core::semantic_audit::audited_value("GrantedAbility", ability, ability),
                        ability_reading_ends_with_quotation(ability),
                    ),
                };
                format!(
                    "As long as this creature is paired with another creature, each of those creatures has {}",
                    text.trim().trim_end_matches('.')
                )
            }
            SoulbondSharedMode::ObjectAbility(ability) => {
                let text = match &ability.kind {
                    AbilityKind::Static(static_ability) => static_ability.display(),
                    AbilityKind::Triggered(triggered) => {
                        format!("a triggered ability ({})", triggered.trigger.display())
                    }
                    AbilityKind::Activated(_) => "an activated ability".to_string(),
                };
                format!(
                    "As long as this creature is paired with another creature, both creatures have \"{}\"",
                    text
                )
            }
        }
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(partner) = game.soulbond_partner_for_shared_bonus(source) else {
            return Vec::new();
        };

        let modification = |mode: &SoulbondSharedMode| match mode {
            SoulbondSharedMode::PowerToughness { power, toughness } => {
                Modification::ModifyPowerToughness {
                    power: *power,
                    toughness: *toughness,
                }
            }
            SoulbondSharedMode::Ability(ability) => Modification::AddAbility(ability.clone()),
            SoulbondSharedMode::ObjectAbility(ability) => {
                Modification::AddAbilityGeneric(ability.clone())
            }
        };

        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Specific(source),
                modification(&self.mode),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Specific(partner),
                modification(&self.mode),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let SoulbondSharedMode::Ability(ability) = &self.mode else {
            return;
        };
        let Some(partner) = game.soulbond_partner_for_shared_bonus(source) else {
            return;
        };
        ability.apply_restrictions(game, source, controller);
        ability.apply_restrictions(game, partner, controller);
    }

    fn granted_inline_ability(&self) -> Option<&crate::ability::Ability> {
        match &self.mode {
            SoulbondSharedMode::ObjectAbility(ability) => Some(ability),
            _ => None,
        }
    }
}

/// The semantic audit's reading of a list of abilities ("flying and first
/// strike"): each from the installed structural reader, or an explicit
/// marker when none handles it.
fn audited_ability_list(abilities: &[Ability]) -> String {
    let readings = abilities
        .iter()
        .map(|ability| {
            let reading =
                ironsmith_core::semantic_audit::audited_value("Ability", ability, ability);
            let reading = reading.trim().trim_end_matches('.');
            // A lost keyword is named by the keyword alone; its reminder
            // parenthetical ("Islandwalk (This creature can't be blocked
            // ...)") describes having the ability, not losing it.
            let reading = if object_ability_is_static_keyword(ability)
                && reading.ends_with(')')
                && let Some((keyword, _)) = reading.split_once(" (")
            {
                keyword
            } else {
                reading
            };
            reading.to_string()
        })
        .collect::<Vec<_>>();
    match readings.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// Remove ability: "Creatures lose [ability]"
#[derive(Debug, Clone)]
pub struct RemoveAbilityForFilter {
    /// Filter for which permanents lose the ability.
    pub filter: ObjectFilter,
    /// The ability to remove.
    pub abilities: Vec<Ability>,
    pub display: String,
    pub mode: ironsmith_core::AbilityLossMode,
    pub condition: Option<crate::ConditionExpr>,
}

impl RemoveAbilityForFilter {
    pub fn new(filter: ObjectFilter, ability: StaticAbility) -> Self {
        Self::new_with_mode(filter, ability, ironsmith_core::AbilityLossMode::Lose)
    }

    pub fn new_with_mode(
        filter: ObjectFilter,
        ability: StaticAbility,
        mode: ironsmith_core::AbilityLossMode,
    ) -> Self {
        let display = ability.display();
        Self {
            filter,
            abilities: vec![Ability::static_ability(ability)],
            display,
            mode,
            condition: None,
        }
    }

    pub fn object_abilities(
        filter: ObjectFilter,
        abilities: Vec<Ability>,
        display: String,
    ) -> Self {
        Self::object_abilities_with_mode(
            filter,
            abilities,
            display,
            ironsmith_core::AbilityLossMode::Lose,
        )
    }

    pub fn object_abilities_with_mode(
        filter: ObjectFilter,
        abilities: Vec<Ability>,
        display: String,
        mode: ironsmith_core::AbilityLossMode,
    ) -> Self {
        Self {
            filter,
            abilities,
            display,
            mode,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }
}

impl PartialEq for RemoveAbilityForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.abilities == other.abilities
            && self.display == other.display
            && self.mode == other.mode
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for RemoveAbilityForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RemoveAbilityForFilter
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let singular_subject = subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ");
        let verb = if singular_subject { "loses" } else { "lose" };
        // `display` is the authored list of lost abilities; an audit reads
        // each lost ability from its model instead.
        let lost = if ironsmith_core::semantic_audit::semantic_audit_active() {
            audited_ability_list(&self.abilities)
        } else {
            self.display.clone()
        };
        // Keyword names render lowercase mid-sentence ("lose trample", not
        // "lose Trample"); non-keyword displays (quoted ability text) keep
        // their original casing.
        let ability_text = if self.abilities.iter().all(object_ability_is_static_keyword) {
            lost.to_ascii_lowercase()
        } else {
            lost
        };
        let suffix = match self.mode {
            ironsmith_core::AbilityLossMode::Lose => String::new(),
            ironsmith_core::AbilityLossMode::LoseAndCantGain => {
                format!(" and can't gain {ability_text}")
            }
            ironsmith_core::AbilityLossMode::LoseAndCantHaveOrGain => {
                format!(" and can't have or gain {ability_text}")
            }
        };
        let text = format!("{subject} {verb} {ability_text}{suffix}");
        if let Some(condition) = &self.condition {
            let condition_text = describe_static_condition(condition);
            if let Some(rest) = condition_text.strip_prefix("as long as ") {
                if subject.eq_ignore_ascii_case("enchanted permanent") {
                    return format!("As long as {rest}, it {verb} {ability_text}{suffix}");
                }
                return format!("As long as {rest}, {text}");
            }
            return format!("{text} {condition_text}");
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        self.abilities
            .iter()
            .cloned()
            .map(|ability| {
                effect_with_optional_static_condition(
                    ContinuousEffect::new(
                        source,
                        controller,
                        EffectTarget::Filter(self.filter.clone()),
                        Modification::RemoveAbilityGeneric {
                            ability,
                            mode: self.mode,
                        },
                    )
                    .with_source_type(EffectSourceType::StaticAbility),
                    &self.condition,
                )
            })
            .collect()
    }
}

/// Remove all abilities: "Creatures lose all abilities"
#[derive(Debug, Clone, PartialEq)]
pub struct RemoveAllAbilitiesForFilter {
    /// Filter for which permanents lose all abilities.
    pub filter: ObjectFilter,
}

impl RemoveAllAbilitiesForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for RemoveAllAbilitiesForFilter {
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        let Self { filter } = self;
        Some(super::CompiledStaticAbility::remove_all_abilities(
            filter.clone(),
        ))
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RemoveAllAbilitiesForFilter
    }

    fn structural_effect_filter(&self) -> Option<&ObjectFilter> {
        Some(&self.filter)
    }

    fn display(&self) -> String {
        let (subject, _) =
            grant_subject_with_set_quantifier(&self.filter, self.filter.set_quantifier_surface());
        let (copula, _) = subject_verb_and_possessive(&subject);
        let verb = if copula == "is" { "loses" } else { "lose" };
        format!("{subject} {verb} all abilities")
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::RemoveAllAbilities,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Remove all non-mana abilities: "Lands lose all abilities except mana abilities"
#[derive(Debug, Clone, PartialEq)]
pub struct RemoveAllAbilitiesExceptManaForFilter {
    /// Filter for which permanents lose non-mana abilities.
    pub filter: ObjectFilter,
}

impl RemoveAllAbilitiesExceptManaForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl StaticAbilityKind for RemoveAllAbilitiesExceptManaForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RemoveAllAbilitiesExceptManaForFilter
    }

    fn display(&self) -> String {
        let (subject, _) =
            grant_subject_with_set_quantifier(&self.filter, self.filter.set_quantifier_surface());
        let (copula, _) = subject_verb_and_possessive(&subject);
        let verb = if copula == "is" { "loses" } else { "lose" };
        format!("{subject} {verb} all abilities except mana abilities")
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::RemoveAllAbilitiesExceptMana,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Set base P/T: "... have base power and toughness N/M"
#[derive(Debug, Clone, PartialEq)]
pub struct SetBasePowerToughnessForFilter {
    /// Filter for which permanents get base P/T set.
    pub filter: ObjectFilter,
    /// Base power value.
    pub power: i32,
    /// Base toughness value.
    pub toughness: i32,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetBasePowerToughnessForFilter {
    pub fn new(filter: ObjectFilter, power: i32, toughness: i32) -> Self {
        Self {
            filter,
            power,
            toughness,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl SetBasePowerToughnessForFilter {
    /// The subject this sentence names and whether it takes a singular verb.
    fn display_subject(&self) -> (String, bool) {
        let subject = pluralized_subject_text(&self.filter);
        let singular = subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ");
        (subject, singular)
    }

    /// What the subject has: "base power and toughness 0/2".
    fn display_base_pt(&self) -> String {
        format!("base power and toughness {}/{}", self.power, self.toughness)
    }
}

impl StaticAbilityKind for SetBasePowerToughnessForFilter {
    fn only_modifies_power_and_toughness(&self) -> bool {
        true
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetBasePowerToughnessForFilter
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        if self.condition.is_some() {
            return None;
        }
        let (subject, singular) = self.display_subject();
        Some(StaticClauseReading {
            subject,
            singular,
            predicate: StaticClausePredicate::Has {
                granted: self.display_base_pt(),
                keyword: true,
            },
            condition: None,
            pronoun_after_lead: false,
            granted_closing: None,
        })
    }

    fn display(&self) -> String {
        let (subject, singular) = self.display_subject();
        let verb = if singular { "has" } else { "have" };
        let mut text = format!("{subject} {verb} {}", self.display_base_pt());
        if let Some(condition) = &self.condition {
            if matches!(
                condition,
                crate::ConditionExpr::EnchantedPermanentIsCreature
                    | crate::ConditionExpr::EnchantedPermanentIsLand
                    | crate::ConditionExpr::EnchantedPermanentIsEquipment
                    | crate::ConditionExpr::EnchantedPermanentIsVehicle
            ) {
                let condition_text = describe_static_condition(condition);
                if let Some(condition_body) = condition_text.strip_prefix("as long as ") {
                    if subject.eq_ignore_ascii_case("enchanted permanent") {
                        return format!(
                            "As long as {condition_body}, it has base power and toughness {}/{}",
                            self.power, self.toughness
                        );
                    }
                    return format!("As long as {condition_body}, {text}");
                }
            }
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                // Keep the host scope shared with the type-changing
                // component. A later subtype change can make the Aura
                // illegal, but the animation retains its base P/T until
                // state-based actions actually remove the Aura (CR 613.6).
                effect_target_for_filter(source, &self.filter),
                Modification::SetPowerToughness {
                    power: Value::Fixed(self.power),
                    toughness: Value::Fixed(self.toughness),
                    sublayer: PtSublayer::Setting,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Set only base power, leaving base toughness unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct SetBasePowerForFilter {
    pub filter: ObjectFilter,
    pub power: i32,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetBasePowerForFilter {
    pub fn new(filter: ObjectFilter, power: i32) -> Self {
        Self {
            filter,
            power,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl StaticAbilityKind for SetBasePowerForFilter {
    fn only_modifies_power_and_toughness(&self) -> bool {
        true
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetBasePowerToughnessForFilter
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let singular = subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ");
        let verb = if singular { "has" } else { "have" };
        let mut text = format!("{subject} {verb} base power {}", self.power);
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::SetPower {
                    value: Value::Fixed(self.power),
                    sublayer: PtSublayer::Setting,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Set dynamic base P/T: "... have base power and toughness each equal to ..."
#[derive(Debug, Clone, PartialEq)]
pub struct SetBasePowerToughnessValueForFilter {
    /// Filter for which permanents get base P/T set.
    pub filter: ObjectFilter,
    /// Base power value.
    pub power: Value,
    /// Base toughness value.
    pub toughness: Value,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetBasePowerToughnessValueForFilter {
    pub fn new(filter: ObjectFilter, power: Value, toughness: Value) -> Self {
        Self {
            filter,
            power,
            toughness,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

fn describe_static_iterated_value(value: &Value, possessive: &str) -> String {
    if let Value::ManaValueOf(spec) = value.unhinted()
        && matches!(spec.base(), ChooseSpec::Iterated)
    {
        return format!("{possessive} mana value");
    }
    // "each equal to the number of creatures you control" (Porcelain Gallery)
    if let Value::Count(filter) = value.unhinted() {
        return format!(
            "the number of {}",
            describe_anthem_count_expression(&AnthemCountExpression::MatchingFilter(
                filter.clone()
            ))
        );
    }
    crate::runtime_display::describe_value(value)
}

impl StaticAbilityKind for SetBasePowerToughnessValueForFilter {
    fn only_modifies_power_and_toughness(&self) -> bool {
        true
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetBasePowerToughnessForFilter
    }

    fn display(&self) -> String {
        let (subject, _) =
            grant_subject_with_set_quantifier(&self.filter, self.filter.set_quantifier_surface());
        let (copula, possessive) = subject_verb_and_possessive(&subject);
        let verb = if copula == "is" { "has" } else { "have" };
        let mut text = if self.power == self.toughness
            && self
                .power
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
        {
            format!(
                "{subject} {verb} base power and toughness X/X, where X is {}",
                describe_static_iterated_value(&self.power, possessive)
            )
        } else if self.power == self.toughness {
            format!(
                "{subject} {verb} base power and base toughness each equal to {}",
                describe_static_iterated_value(&self.power, possessive)
            )
        } else {
            format!(
                "{subject} {verb} base power {} and base toughness {}",
                describe_static_iterated_value(&self.power, possessive),
                describe_static_iterated_value(&self.toughness, possessive)
            )
        };
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::SetPowerToughness {
                    power: self.power.clone(),
                    toughness: self.toughness.clone(),
                    sublayer: PtSublayer::Setting,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Copy activated abilities from objects matching a filter.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyActivatedAbilities {
    pub filter: ObjectFilter,
    pub excluded_ability_designations: Vec<String>,
    pub counter: Option<CounterType>,
    pub include_mana: bool,
    pub only_loyalty: bool,
    pub exclude_source_name: bool,
    pub exclude_source_id: bool,
    pub force_once_each_turn: bool,
    pub condition: Option<crate::ConditionExpr>,
    pub display: String,
    /// "... except for loyalty abilities" (Scheming Fence).
    pub exclude_loyalty: bool,
}

impl CopyActivatedAbilities {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            filter,
            counter: None,
            include_mana: true,
            only_loyalty: false,
            exclude_source_name: false,
            exclude_source_id: true,
            force_once_each_turn: false,
            exclude_loyalty: false,
            condition: None,
            display: "Has all activated abilities of matching objects".to_string(),
        }
    }

    pub fn with_counter(mut self, counter: CounterType) -> Self {
        self.counter = Some(counter);
        self
    }

    pub fn with_only_loyalty(mut self) -> Self {
        self.only_loyalty = true;
        self
    }

    pub fn with_exclude_source_name(mut self, exclude: bool) -> Self {
        self.exclude_source_name = exclude;
        self
    }

    pub fn with_exclude_source_id(mut self, exclude: bool) -> Self {
        self.exclude_source_id = exclude;
        self
    }

    pub fn with_once_each_turn(mut self) -> Self {
        self.force_once_each_turn = true;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn with_display(mut self, display: String) -> Self {
        self.display = display;
        self
    }
}

impl StaticAbilityKind for CopyActivatedAbilities {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CopyActivatedAbilities
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CopyActivatedAbilities", &self.display, self)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::CopyActivatedAbilities {
                    excluded_ability_designations: self.excluded_ability_designations.clone(),
                    filter: self.filter.clone(),
                    counter: self.counter,
                    include_mana: self.include_mana,
                    only_loyalty: self.only_loyalty,
                    exclude_source_name: self.exclude_source_name,
                    exclude_source_id: self.exclude_source_id,
                    force_once_each_turn: self.force_once_each_turn,
                    exclude_loyalty: self.exclude_loyalty,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };

        let Some(source_obj) = game.object(source) else {
            return false;
        };
        static_condition_is_active(condition, game, source, game.controller_of(source_obj))
    }
}

/// Inherit complete static-ability variants from objects matching a filter.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyStaticAbilityVariants {
    pub filter: ObjectFilter,
    pub excluded_ability_designations: Vec<String>,
    pub copy_all: bool,
    pub selectors: Vec<ironsmith_core::StaticAbilityVariantSelector>,
    pub exclude_source_id: bool,
    pub condition: Option<crate::ConditionExpr>,
    pub display: String,
    /// The inheriting objects; `None` is the source itself.
    pub recipient: Option<ObjectFilter>,
}

impl CopyStaticAbilityVariants {
    pub fn new(
        filter: ObjectFilter,
        selectors: Vec<ironsmith_core::StaticAbilityVariantSelector>,
        display: String,
    ) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            copy_all: false,
            filter,
            selectors,
            exclude_source_id: true,
            condition: None,
            display,
            recipient: None,
        }
    }

    pub fn with_exclude_source_id(mut self, exclude: bool) -> Self {
        self.exclude_source_id = exclude;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl StaticAbilityKind for CopyStaticAbilityVariants {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CopyStaticAbilityVariants
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CopyStaticAbilityVariants", &self.display, self)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                self.recipient
                    .as_ref()
                    .map_or(EffectTarget::Source, |filter| effect_target_for_filter(source, filter)),
                Modification::CopyStaticAbilityVariants {
                    excluded_ability_designations: self.excluded_ability_designations.clone(),
                    copy_all: self.copy_all,
                    filter: self.filter.clone(),
                    selectors: self.selectors.clone(),
                    exclude_source_id: self.exclude_source_id,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };
        let Some(source_obj) = game.object(source) else {
            return false;
        };
        static_condition_is_active(condition, game, source, game.controller_of(source_obj))
    }
}

/// Copy triggered abilities from objects matching a filter.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyTriggeredAbilities {
    pub filter: ObjectFilter,
    pub excluded_ability_designations: Vec<String>,
    pub exclude_source_name: bool,
    pub exclude_source_id: bool,
    pub condition: Option<crate::ConditionExpr>,
    pub display: String,
}

impl CopyTriggeredAbilities {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            filter,
            exclude_source_name: false,
            exclude_source_id: true,
            condition: None,
            display: "Has all triggered abilities of matching objects".to_string(),
        }
    }

    pub fn with_exclude_source_name(mut self, exclude: bool) -> Self {
        self.exclude_source_name = exclude;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn with_display(mut self, display: String) -> Self {
        self.display = display;
        self
    }
}

impl StaticAbilityKind for CopyTriggeredAbilities {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CopyTriggeredAbilities
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CopyTriggeredAbilities", &self.display, self)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::CopyTriggeredAbilities {
                    excluded_ability_designations: self.excluded_ability_designations.clone(),
                    filter: self.filter.clone(),
                    exclude_source_name: self.exclude_source_name,
                    exclude_source_id: self.exclude_source_id,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };

        let Some(source_obj) = game.object(source) else {
            return false;
        };
        static_condition_is_active(condition, game, source, game.controller_of(source_obj))
    }
}

/// Equipment grant: "Equipped creature has [abilities]"
#[derive(Debug, Clone)]
pub struct EquipmentGrant {
    /// The abilities to grant to the equipped creature.
    pub abilities: Vec<StaticAbility>,
}

/// Set colors: "All creatures are black."
#[derive(Debug, Clone)]
pub struct SetColorsForFilter {
    pub exclude_from_color_identity: bool,
    pub filter: ObjectFilter,
    pub colors: crate::color::ColorSet,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetColorsForFilter {
    pub fn new(filter: ObjectFilter, colors: crate::color::ColorSet) -> Self {
        Self {
            filter,
            colors,
            exclude_from_color_identity: false,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for SetColorsForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.exclude_from_color_identity == other.exclude_from_color_identity
            && self.colors == other.colors
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for SetColorsForFilter {
    fn color_identity_contribution(&self) -> Option<crate::color::ColorSet> {
        if self.exclude_from_color_identity { None } else { self.characteristic_defining_colors() }
    }

    fn characteristic_defining_colors(&self) -> Option<crate::color::ColorSet> {
        (self.condition.is_none() && self.filter.is_source_only()).then_some(self.colors)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetColors
    }

    fn structural_effect_filter(&self) -> Option<&ObjectFilter> {
        Some(&self.filter)
    }

    fn display(&self) -> String {
        if self.exclude_from_color_identity {
            let mut ordinary = self.clone();
            ordinary.exclude_from_color_identity = false;
            return format!("{}. This ability doesn't affect its color identity", ordinary.display());
        }

        // A characteristic-defining color names the card itself ("Ghostfire
        // is colorless"), never a pluralized set.
        let subject = if self.filter.is_source_only() {
            match self.filter.source_surface.as_ref() {
                Some(
                    ironsmith_core::SourceReferenceSurface::FullName(name)
                    | ironsmith_core::SourceReferenceSurface::ShortName(name),
                ) => name.clone(),
                Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(surface))
                    if surface.contains(' ') =>
                {
                    capitalize_first_ascii(surface)
                }
                // The audit reader names the card by its own kind ("This
                // creature is all colors", "This spell is colorless").
                _ => ironsmith_core::semantic_audit::described_value(&SourceCardSubject)
                    .map(|subject| capitalize_first_ascii(&subject))
                    .unwrap_or_else(|| "This card".to_string()),
            }
        } else {
            pluralized_subject_text(&self.filter)
        };
        let (verb, _) = if self.filter.is_source_only() {
            ("is", "its")
        } else {
            subject_verb_and_possessive(&subject)
        };
        if is_all_colors(self.colors) {
            if verb == "are" {
                let each_subject = lowercase_first_ascii(strip_plural_subject_article(
                    &subject_text(&self.filter),
                ));
                let mut text = format!("Each {each_subject} is all colors");
                if let Some(condition) = &self.condition {
                    if static_condition_is_during_your_turn(condition) {
                        return format!("During your turn, {text}");
                    }
                    text.push(' ');
                    text.push_str(&describe_static_condition(condition));
                }
                return text;
            }
            let mut text = format!("{subject} {verb} all colors");
            if let Some(condition) = &self.condition {
                if static_condition_is_during_your_turn(condition) {
                    return format!("During your turn, {text}");
                }
                text.push(' ');
                text.push_str(&describe_static_condition(condition));
            }
            return text;
        }
        let colors = if self.colors.is_empty() {
            "colorless".to_string()
        } else {
            join_with_and(&color_list(self.colors))
        };
        let mut text = format!("{subject} {verb} {colors}");
        if let Some(condition) = &self.condition {
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::SetColors(self.colors),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Set name: "Enchanted creature is named Legitimate Businessperson."
#[derive(Debug, Clone, PartialEq)]
pub struct SetNameForFilter {
    pub filter: ObjectFilter,
    pub name: String,
}

impl SetNameForFilter {
    pub fn new(filter: ObjectFilter, name: String) -> Self {
        Self { filter, name }
    }
}

impl StaticAbilityKind for SetNameForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetName
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let (verb, _) = subject_verb_and_possessive(&subject);
        format!("{subject} {verb} named {}", self.name)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::SetName(self.name.to_string()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Add colors: "Enchanted creature is black in addition to its other colors."
#[derive(Debug, Clone)]
pub struct AddColorsForFilter {
    pub filter: ObjectFilter,
    pub colors: crate::color::ColorSet,
}

impl AddColorsForFilter {
    pub fn new(filter: ObjectFilter, colors: crate::color::ColorSet) -> Self {
        Self { filter, colors }
    }
}

impl PartialEq for AddColorsForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter && self.colors == other.colors
    }
}

impl StaticAbilityKind for AddColorsForFilter {
    fn characteristic_defining_colors(&self) -> Option<crate::color::ColorSet> {
        self.filter.is_source_only().then_some(self.colors)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddColors
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let (verb, possessive) = subject_verb_and_possessive(&subject);
        let colors = join_with_and(&color_list(self.colors));
        format!("{subject} {verb} {colors} in addition to {possessive} other colors")
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddColors(self.colors),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Add card types: "All permanents are artifacts in addition to their other types."
#[derive(Debug, Clone)]
pub struct AddCardTypesForFilter {
    pub filter: ObjectFilter,
    pub card_types: Vec<CardType>,
    pub condition: Option<crate::ConditionExpr>,
}

impl AddCardTypesForFilter {
    pub fn new(filter: ObjectFilter, card_types: Vec<CardType>) -> Self {
        Self {
            filter,
            card_types,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for AddCardTypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.card_types == other.card_types
            && self.condition == other.condition
    }
}

impl AddCardTypesForFilter {
    /// The subject, its verb, and what the sentence says it is ("a creature
    /// in addition to its other types").
    fn display_parts(&self) -> (String, &'static str, String) {
        let (subject, _) =
            grant_subject_with_set_quantifier(&self.filter, self.filter.set_quantifier_surface());
        let (verb, possessive) = subject_verb_and_possessive(&subject);
        let types = self
            .card_types
            .iter()
            .map(|card_type| {
                let name = card_type.name();
                if verb == "are" {
                    simple_pluralize(name)
                } else {
                    name.to_string()
                }
            })
            .collect::<Vec<_>>();
        // "is a creature in addition to its other types": one object takes
        // the article (Aerial Modification, Gideon Blackblade).
        let types = if verb == "is" && types.len() == 1 {
            format!("{} {}", indefinite_article_for(&types[0]), types[0])
        } else if verb == "is" && types.len() > 1 {
            // "is an artifact creature": stacked card types on one object.
            format!("{} {}", indefinite_article_for(&types[0]), types.join(" "))
        } else {
            join_with_and(&types)
        };
        let complement = format!("{types} in addition to {possessive} other types");
        (subject, verb, complement)
    }
}

impl StaticAbilityKind for AddCardTypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddCardTypes
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        if self.condition.is_some() {
            return None;
        }
        let (subject, verb, complement) = self.display_parts();
        Some(StaticClauseReading {
            subject,
            singular: verb == "is",
            predicate: StaticClausePredicate::Is(complement),
            condition: None,
            pronoun_after_lead: false,
            granted_closing: None,
        })
    }

    fn display(&self) -> String {
        let (subject, verb, complement) = self.display_parts();
        let mut text = format!("{subject} {verb} {complement}");
        if let Some(condition) = &self.condition {
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddCardTypes(self.card_types.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Remove card types: "This creature isn't a creature."
#[derive(Debug, Clone)]
pub struct RemoveCardTypesForFilter {
    pub filter: ObjectFilter,
    pub card_types: Vec<CardType>,
    pub condition: Option<crate::ConditionExpr>,
}

impl RemoveCardTypesForFilter {
    pub fn new(filter: ObjectFilter, card_types: Vec<CardType>) -> Self {
        Self {
            filter,
            card_types,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for RemoveCardTypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.card_types == other.card_types
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for RemoveCardTypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RemoveCardTypes
    }

    fn display(&self) -> String {
        if self.filter.source && self.card_types == [CardType::Creature] {
            let mut text = "this card isn't a creature".to_string();
            if let Some(condition) = &self.condition {
                if static_condition_is_during_your_turn(condition) {
                    return format!("During your turn, {text}");
                }
                text.push(' ');
                text.push_str(&describe_static_condition(condition));
            }
            return text;
        }
        let subject = pluralized_subject_text(&self.filter);
        let (verb, _) = subject_verb_and_possessive(&subject);
        let types = self
            .card_types
            .iter()
            .map(|card_type| {
                let name = card_type.name();
                if verb == "are" {
                    simple_pluralize(name)
                } else {
                    name.to_string()
                }
            })
            .collect::<Vec<_>>();
        let mut text = format!("{subject} {verb} no longer {}", join_with_and(&types));
        if let Some(condition) = &self.condition {
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::RemoveCardTypes(self.card_types.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Set card types: "Enchanted permanent is a creature."
#[derive(Debug, Clone)]
pub struct SetCardTypesForFilter {
    pub filter: ObjectFilter,
    pub card_types: Vec<CardType>,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetCardTypesForFilter {
    pub fn new(filter: ObjectFilter, card_types: Vec<CardType>) -> Self {
        Self {
            filter,
            card_types,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for SetCardTypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.card_types == other.card_types
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for SetCardTypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetCardTypes
    }

    fn display(&self) -> String {
        let (subject, _) =
            grant_subject_with_set_quantifier(&self.filter, self.filter.set_quantifier_surface());
        let (verb, _) = subject_verb_and_possessive(&subject);
        let mut types = self
            .card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect::<Vec<_>>();
        if verb == "are"
            && let Some(last) = types.last_mut()
        {
            *last = simple_pluralize(last);
        }
        let type_phrase = types.join(" ");
        let type_phrase = if verb == "are" || type_phrase.is_empty() {
            type_phrase
        } else {
            format!("{} {type_phrase}", indefinite_article_for(&type_phrase))
        };
        let mut text = format!("{subject} {verb} {type_phrase}");
        if let Some(condition) = &self.condition {
            let condition_text =
                normalize_source_counter_condition_text(&describe_static_condition(condition));
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            if condition_text.starts_with("as long as ") {
                return format!("{condition_text}, {text}");
            }
            text.push(' ');
            text.push_str(&condition_text);
        }
        text
    }

    fn prefers_card_name_subject(&self) -> bool {
        self.filter.source && self.filter.source_surface.is_none()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::SetCardTypes(self.card_types.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Add subtypes: "Enchanted creature is a Zombie in addition to its other types."
#[derive(Debug, Clone)]
pub struct AddSubtypesForFilter {
    pub filter: ObjectFilter,
    pub subtypes: Vec<Subtype>,
    pub condition: Option<crate::ConditionExpr>,
}

impl AddSubtypesForFilter {
    pub fn new(filter: ObjectFilter, subtypes: Vec<Subtype>) -> Self {
        Self {
            filter,
            subtypes,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for AddSubtypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.subtypes == other.subtypes
            && self.condition == other.condition
    }
}

impl AddSubtypesForFilter {
    /// The subject the general sentence names ("this creature", "Each
    /// creature your opponents control", "Zombies you control").
    fn display_subject(&self) -> String {
        if self.filter == ObjectFilter::source() {
            "this creature".to_string()
        } else if self.condition.is_none()
            && self.filter.set_quantifier_surface()
                == Some(ironsmith_core::SetQuantifierSurface::Each)
        {
            // "Each creature your opponents control is an Illusion in
            // addition to its other types" (Dismiss into Dream). Conditional
            // animation bundles keep the plural layer surfaces their
            // sentence merge rebuilds (Bello, Bard of the Brambles).
            grant_subject_with_set_quantifier(
                &self.filter,
                Some(ironsmith_core::SetQuantifierSurface::Each),
            )
            .0
        } else {
            pluralized_subject_text(&self.filter)
        }
    }

    /// What the general sentence says its subject is: "a Ninja in addition
    /// to its other types", "Zombies in addition to their other types".
    fn display_added_subtypes(
        &self,
        verb: &str,
        possessive: &str,
        subtype_words: &[String],
    ) -> String {
        let base_phrase = subtype_words.join(" ");
        let subtype_phrase = if verb == "are" {
            pluralize_terminal_word(&base_phrase)
        } else if let Some(first) = subtype_words.first() {
            format!("{} {base_phrase}", indefinite_article_for(first))
        } else {
            base_phrase
        };
        let filter_subject = subject_text(&self.filter);
        let (base, suffix) = split_subject_suffix(&filter_subject);
        let filter_is_single_creature_type = suffix.is_empty()
            && !base.contains(' ')
            && base
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_uppercase());
        let adding_creature_types = self.subtypes.iter().all(Subtype::is_creature_type);
        // A single object keeps "its other types"; a creature-type group
        // keeps "their other creature types" (Sliver and tribal lords).
        let other_types = if filter_is_single_creature_type && adding_creature_types && verb == "are"
        {
            "other creature types"
        } else {
            "other types"
        };
        format!("{subtype_phrase} in addition to {possessive} {other_types}")
    }

    /// The general, unconditional sentence as typed parts; `None` for the
    /// land-type and "is also" readings.
    fn general_clause_reading(&self) -> Option<StaticClauseReading> {
        if self.condition.is_some()
            || (self.filter == ObjectFilter::land()
                && matches!(self.subtypes.as_slice(), [subtype] if subtype.is_land_subtype()))
            || is_exactly_nonbasic_land_types(&self.subtypes)
            || is_exactly_basic_land_types(&self.subtypes)
            || (self.filter == ObjectFilter::source()
                && self.subtypes.len() >= 3
                && self.subtypes.iter().all(Subtype::is_creature_type))
        {
            return None;
        }
        let subject = self.display_subject();
        let (verb, possessive) = subject_verb_and_possessive(&subject);
        let subtype_words = self
            .subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>();
        let complement = self.display_added_subtypes(verb, possessive, &subtype_words);
        Some(StaticClauseReading {
            subject,
            singular: verb == "is",
            predicate: StaticClausePredicate::Is(complement),
            condition: None,
            pronoun_after_lead: false,
            granted_closing: None,
        })
    }
}

impl StaticAbilityKind for AddSubtypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddSubtypes
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        self.general_clause_reading()
    }

    fn characteristic_defining_subtypes(&self) -> Option<&[Subtype]> {
        (self.condition.is_none() && self.filter.is_source_only() && !self.subtypes.is_empty())
            .then_some(self.subtypes.as_slice())
    }

    fn display(&self) -> String {
        if self.filter == ObjectFilter::land()
            && let [subtype] = self.subtypes.as_slice()
            && subtype.is_land_subtype()
        {
            let subtype = subtype.to_string();
            let mut text = format!(
                "Each land is {} {subtype} in addition to its other land types",
                indefinite_article_for(&subtype)
            );
            if let Some(condition) = &self.condition {
                let condition_text =
                    normalize_source_counter_condition_text(&describe_static_condition(condition));
                if static_condition_is_during_your_turn(condition) {
                    return format!("During your turn, {text}");
                }
                if condition_text.starts_with("as long as ") {
                    return format!("{condition_text}, {text}");
                }
                text.push(' ');
                text.push_str(&condition_text);
            }
            return text;
        }

        let subject = self.display_subject();
        let (verb, possessive) = subject_verb_and_possessive(&subject);
        if is_exactly_nonbasic_land_types(&self.subtypes) && self.condition.is_none() {
            // "This land is every nonbasic land type." (Planar Nexus). The
            // card renderer maps a neutral self-reference to its type noun.
            if self.filter == ObjectFilter::source() {
                return format!("{this_src} is every nonbasic land type", this_src = ironsmith_core::filter_model::this_src()).to_string();
            }
            return format!("{subject} {verb} every nonbasic land type");
        }
        if is_exactly_basic_land_types(&self.subtypes) {
            let mut text = format!(
                "{subject} {verb} every basic land type in addition to {possessive} other types"
            );
            if let Some(condition) = &self.condition {
                let condition_text =
                    normalize_source_counter_condition_text(&describe_static_condition(condition));
                if static_condition_is_during_your_turn(condition) {
                    return format!("During your turn, {text}");
                }
                if condition_text.starts_with("as long as ") {
                    return format!("{condition_text}, {text}");
                }
                text.push(' ');
                text.push_str(&condition_text);
            }
            return text;
        }
        let subtype_words = self
            .subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>();
        // "Stonework Packbeast is also a Cleric, Rogue, Warrior, and Wizard."
        // A self-applied list of several creature types is printed as a
        // serial list after "is also".
        if self.filter == ObjectFilter::source()
            && self.condition.is_none()
            && subtype_words.len() >= 3
            && self.subtypes.iter().all(Subtype::is_creature_type)
            && let Some((last, leading)) = subtype_words.split_last()
        {
            return format!(
                "{subject} is also {} {}, and {last}",
                indefinite_article_for(&subtype_words[0]),
                leading.join(", ")
            );
        }
        let mut text = format!(
            "{subject} {verb} {}",
            self.display_added_subtypes(verb, possessive, &subtype_words)
        );
        if let Some(condition) = &self.condition {
            let condition_text =
                normalize_source_counter_condition_text(&describe_static_condition(condition));
            if static_condition_is_during_your_turn(condition) {
                return format!("During your turn, {text}");
            }
            if condition_text.starts_with("as long as ") {
                return format!("{condition_text}, {text}");
            }
            text.push(' ');
            text.push_str(&condition_text);
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddSubtypes(self.subtypes.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Add every subtype from a family: "Creatures you control are every creature type."
#[derive(Debug, Clone)]
pub struct AddAllSubtypesOfFamilyForFilter {
    pub filter: ObjectFilter,
    pub family: SubtypeFamily,
    pub condition: Option<crate::ConditionExpr>,
}

impl AddAllSubtypesOfFamilyForFilter {
    pub fn new(filter: ObjectFilter, family: SubtypeFamily) -> Self {
        Self {
            filter,
            family,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for AddAllSubtypesOfFamilyForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.family == other.family
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for AddAllSubtypesOfFamilyForFilter {
    fn is_characteristic_defining_subtype_family(&self) -> bool {
        self.condition.is_none() && self.filter.is_source_only()
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddAllSubtypesOfFamily
    }

    fn display(&self) -> String {
        // "Each land with an everything counter on it is every land type in
        // addition to its other types" (Omo): a per-object counter qualifier
        // ("on it") reads with a distributive singular subject. Land subtypes
        // otherwise replace (CR 305.7), so the additive grant is explicit.
        if self.filter.with_counter.is_some() {
            let mut singular_filter = self.filter.clone();
            if singular_filter.zone == Some(Zone::Battlefield) {
                singular_filter.zone = None;
            }
            let description = singular_filter.description();
            let noun = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(description.as_str())
                .trim();
            if !noun.is_empty() && !noun.starts_with("each ") {
                let mut text = format!("Each {noun} is every {}", self.family.type_phrase());
                if self.family == SubtypeFamily::Land {
                    text.push_str(" in addition to its other types");
                }
                if let Some(condition) = &self.condition {
                    text.push(' ');
                    text.push_str(&describe_static_condition(condition));
                }
                return text;
            }
        }
        let subject = pluralized_subject_text(&self.filter);
        let (verb, _) = subject_verb_and_possessive(&subject);
        let mut text = format!("{subject} {verb} every {}", self.family.type_phrase());
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                Modification::AddAllSubtypesOfFamily(self.family),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// Set land subtypes by removing all land types first, then adding the new list.
#[derive(Debug, Clone)]
pub struct SetLandSubtypesForFilter {
    pub filter: ObjectFilter,
    pub subtypes: Vec<Subtype>,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetLandSubtypesForFilter {
    pub fn new(filter: ObjectFilter, subtypes: Vec<Subtype>) -> Self {
        Self {
            filter,
            subtypes,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for SetLandSubtypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.subtypes == other.subtypes
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for SetLandSubtypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetLandSubtypes
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let (verb, _) = subject_verb_and_possessive(&subject);
        let subtypes = if verb == "is"
            && self.subtypes.iter().all(Subtype::is_land_subtype)
            && !self.subtypes.is_empty()
        {
            self.subtypes
                .iter()
                .enumerate()
                .map(|(index, subtype)| {
                    let name = subtype.to_string();
                    if index == 0 {
                        format!("{} {name}", indefinite_article_for(&name))
                    } else {
                        name
                    }
                })
                .collect::<Vec<_>>()
        } else {
            self.subtypes
                .iter()
                .map(|subtype| {
                    let name = subtype.to_string().to_ascii_lowercase();
                    if verb == "are" {
                        simple_pluralize(&name)
                    } else {
                        format!("{} {name}", indefinite_article_for(&name))
                    }
                })
                .collect::<Vec<_>>()
        };
        let mut text = if self.subtypes.is_empty() {
            format!("{subject} {} all land types", if verb == "is" { "loses" } else { "lose" })
        } else {
            format!("{subject} {verb} {}", join_with_and(&subtypes))
        };
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        // "Lose all land types" (Alpine Moon) names no replacement types, so
        // it removes the whole land-type family; setting an empty list would
        // leave every land type in place (CR 205.1a).
        let type_change = if self.subtypes.is_empty() {
            Modification::RemoveAllSubtypesOfFamily(SubtypeFamily::Land)
        } else {
            Modification::SetSubtypes(self.subtypes.clone())
        };
        let mut effects = vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                effect_target_for_filter(source, &self.filter),
                type_change,
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )];
        // CR 305.7: only setting a land's subtype to basic land types removes
        // the abilities from its rules text in layer 4. Losing all land types
        // does not; a printed "and abilities" is its own layer-6 effect.
        if self.subtypes.iter().any(|subtype| subtype.is_basic_land_type()) {
            effects.push(effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    effect_target_for_filter(source, &self.filter),
                    Modification::RemoveAllAbilities,
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            ));
        }
        effects
    }
}

/// Set creature subtypes by removing all creature types first, then adding the new list.
#[derive(Debug, Clone)]
pub struct SetCreatureSubtypesForFilter {
    pub filter: ObjectFilter,
    pub subtypes: Vec<Subtype>,
    pub condition: Option<crate::ConditionExpr>,
}

impl SetCreatureSubtypesForFilter {
    pub fn new(filter: ObjectFilter, subtypes: Vec<Subtype>) -> Self {
        Self {
            filter,
            subtypes,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl PartialEq for SetCreatureSubtypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
            && self.subtypes == other.subtypes
            && self.condition == other.condition
    }
}

impl StaticAbilityKind for SetCreatureSubtypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SetCreatureSubtypes
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let (verb, _) = subject_verb_and_possessive(&subject);
        let subtypes = self
            .subtypes
            .iter()
            .map(|subtype| subtype.to_string().to_ascii_lowercase())
            .collect::<Vec<_>>();
        // An empty set is "lose all creature types" (Curse of Conformity).
        let mut text = if subtypes.is_empty() {
            let lose = if verb == "is" { "loses" } else { "lose" };
            format!("{subject} {lose} all creature types")
        } else if ironsmith_core::semantic_audit::semantic_audit_active()
            && verb == "is"
            && self.subtypes.len() == 1
        {
            // A new creature type replaces the old ones (CR 205.1b): "Enchanted
            // creature is a Turtle" (Retro-Mutation).
            let subtype = self.subtypes[0].to_string();
            let article = if subtype.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
            format!("{subject} is {article} {subtype}")
        } else {
            format!("{subject} {verb} {}", join_with_and(&subtypes))
        };
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    effect_target_for_filter(source, &self.filter),
                    Modification::RemoveAllSubtypesOfFamily(SubtypeFamily::Creature),
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            ),
            effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    effect_target_for_filter(source, &self.filter),
                    Modification::AddSubtypes(self.subtypes.clone()),
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            ),
        ]
    }
}

/// This source has the base power, toughness, and creature types of the last
/// matching creature card exiled with it, while retaining listed creature types.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceCharacteristicsOfLastExiledCreatureCard {
    pub filter: ObjectFilter,
    pub retained_subtypes: Vec<Subtype>,
}

impl SourceCharacteristicsOfLastExiledCreatureCard {
    pub fn new(filter: ObjectFilter, retained_subtypes: Vec<Subtype>) -> Self {
        Self {
            filter,
            retained_subtypes,
        }
    }

    fn linked_card(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Option<ObjectId> {
        let filter_ctx = game.filter_context_for_combat(controller, Some(source), None, None);
        game.get_exiled_with_source_links(source)
            .iter()
            .rev()
            .filter_map(|id| game.object(*id))
            .find(|object| {
                object.zone == crate::zone::Zone::Exile
                    && self.filter.matches_non_recursive(object, &filter_ctx, game)
            })
            .map(|object| object.id)
    }
}

impl StaticAbilityKind for SourceCharacteristicsOfLastExiledCreatureCard {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SourceCharacteristicsOfLastExiledCreatureCard
    }

    fn display(&self) -> String {
        let retained = if self.retained_subtypes.is_empty() {
            String::new()
        } else {
            let names = self
                .retained_subtypes
                .iter()
                .map(|subtype| subtype.to_string())
                .collect::<Vec<_>>();
            format!(" It's still a {}.", join_with_and(&names))
        };
        format!(
            "As long as a card exiled with this creature is a creature card, this creature has the power, toughness, and creature types of the last creature card exiled with it.{retained}"
        )
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(donor) = self.linked_card(source, controller, game) else {
            return Vec::new();
        };

        let donor_filter = ObjectFilter::specific(donor).in_zone(crate::zone::Zone::Exile);
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::SetCreatureTypesFrom {
                    donor,
                    retained: self.retained_subtypes.clone(),
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::SetPowerToughness {
                    power: Value::TotalPower(donor_filter.clone()),
                    toughness: Value::TotalToughness(donor_filter),
                    sublayer: PtSublayer::Setting,
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// "As long as the top card of your graveyard is a creature card, this
/// creature has the full text of that card and has the text "{2}: Discard a
/// card."" (Volrath's Shapeshifter): while the top card of the controller's
/// graveyard matches `filter`, a layer-1 copy effect (CR 613.2a, 707.2)
/// gives this permanent that card's copiable values plus `abilities`.
///
/// The overwrite replaces this static ability in the permanent's text, but
/// static effects are generated from the printed text box (only registered
/// text-changing effects reach the generator), and the layer-1 effect checks
/// its source before it applies, so the overwrite keeps applying for as long
/// as the condition holds. Its copiable values are read afresh each time
/// characteristics are determined, so a new top card changes the text too.
#[derive(Debug, Clone)]
pub struct SourceHasFullTextOfTopGraveyardCard {
    pub filter: ObjectFilter,
    pub abilities: Vec<Ability>,
    pub ability_labels: Vec<String>,
    pub display: String,
}

impl SourceHasFullTextOfTopGraveyardCard {
    pub fn new(
        filter: ObjectFilter,
        abilities: Vec<Ability>,
        ability_labels: Vec<String>,
        display: String,
    ) -> Self {
        Self {
            filter,
            abilities,
            ability_labels,
            display,
        }
    }

    /// The top card of `controller`'s graveyard, when it matches the filter.
    fn qualifying_top_card(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Option<ObjectId> {
        let top = *game.player(controller)?.graveyard.last()?;
        let card = game.object(top)?;
        let filter_ctx = game.filter_context_for_combat(controller, Some(source), None, None);
        self.filter
            .matches_non_recursive(card, &filter_ctx, game)
            .then_some(top)
    }
}

impl StaticAbilityKind for SourceHasFullTextOfTopGraveyardCard {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SourceHasFullTextOfTopGraveyardCard
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("SourceHasFullTextOfTopGraveyardCard", &self.display, self)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(top) = self.qualifying_top_card(source, controller, game) else {
            return Vec::new();
        };
        let Some(card) = game.object(top) else {
            return Vec::new();
        };
        let mut values = crate::snapshot::CopiableValues::from_object(card);
        // Full-text substitution leaves undefined characteristics alone.
        // Use printed stats here so later layers can still modify them.
        if let Some(original) = game.object(source) {
            if card.base_power.is_none() {
                values.power = original.base_power.map(|power| power.base_value());
            }
            if card.base_toughness.is_none() {
                values.toughness = original.base_toughness.map(|toughness| toughness.base_value());
            }
        }
        let mut abilities = values.abilities.as_ref().clone();
        abilities.extend(self.abilities.iter().cloned());
        values.abilities = std::sync::Arc::new(abilities);
        values
            .ability_labels
            .extend(self.ability_labels.iter().cloned());
        for label in &self.ability_labels {
            if !values.compiled_card_text.is_empty() {
                values.compiled_card_text.push('\n');
            }
            values.compiled_card_text.push_str(label);
        }
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::CopyOf {
retain_original_types: false,
                    retain_original_name: false,
                    target_id: top,
                    copiable_values: Box::new(values),
                    preserve_source_abilities: false,
                    name_override: None,
                    name_override_surface: None,
                    add_supertypes: Vec::new(),
                },
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Make colorless: "All permanents are colorless."
#[derive(Debug, Clone)]
pub struct MakeColorlessForFilter {
    pub filter: ObjectFilter,
}

impl MakeColorlessForFilter {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl PartialEq for MakeColorlessForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter
    }
}

impl StaticAbilityKind for MakeColorlessForFilter {
    fn characteristic_defining_colors(&self) -> Option<crate::color::ColorSet> {
        self.filter.is_source_only().then_some(crate::color::ColorSet::COLORLESS)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MakeColorless
    }

    fn display(&self) -> String {
        if self.filter == ObjectFilter::source() {
            "Devoid".to_string()
        } else if self.filter.global_characteristic_domain_surface()
            == Some(
                ironsmith_core::GlobalCharacteristicDomainSurface::CardsOutsideBattlefieldSpellsAndPermanents,
            )
        {
            "All cards that aren't on the battlefield, spells, and permanents are colorless"
                .to_string()
        } else {
            let subject = pluralized_subject_text(&self.filter);
            let (verb, _) = subject_verb_and_possessive(&subject);
            format!("{subject} {verb} colorless")
        }
    }

    fn is_devoid(&self) -> bool {
        self.filter == ObjectFilter::source()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::MakeColorless,
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

/// Remove supertypes: "All lands are no longer snow."
#[derive(Debug, Clone)]
pub struct RemoveSupertypesForFilter {
    pub filter: ObjectFilter,
    pub supertypes: Vec<Supertype>,
}

/// Add supertypes: "Enchanted creature is legendary."
#[derive(Debug, Clone)]
pub struct AddSupertypesForFilter {
    pub filter: ObjectFilter,
    pub supertypes: Vec<Supertype>,
}

impl AddSupertypesForFilter {
    pub fn new(filter: ObjectFilter, supertypes: Vec<Supertype>) -> Self {
        Self { filter, supertypes }
    }
}

impl PartialEq for AddSupertypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter && self.supertypes == other.supertypes
    }
}

impl StaticAbilityKind for AddSupertypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AddSupertypes
    }

    fn display(&self) -> String {
        let subject = pluralized_subject_text(&self.filter);
        let singular = subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ")
            || subject == "land";
        let verb = if singular { "is" } else { "are" };
        let supertypes = self
            .supertypes
            .iter()
            .map(|supertype| supertype.name().to_string())
            .collect::<Vec<_>>()
            .join(" and ");
        format!("{subject} {verb} {supertypes}")
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::AddSupertypes(self.supertypes.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

impl RemoveSupertypesForFilter {
    pub fn new(filter: ObjectFilter, supertypes: Vec<Supertype>) -> Self {
        Self { filter, supertypes }
    }
}

impl PartialEq for RemoveSupertypesForFilter {
    fn eq(&self, other: &Self) -> bool {
        self.filter == other.filter && self.supertypes == other.supertypes
    }
}

impl StaticAbilityKind for RemoveSupertypesForFilter {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RemoveSupertypes
    }

    fn display(&self) -> String {
        let subject = if self.filter == ObjectFilter::land() {
            "All lands".to_string()
        } else {
            pluralized_subject_text(&self.filter)
        };
        let singular = subject.starts_with("enchanted ")
            || subject.starts_with("equipped ")
            || subject.starts_with("this ")
            || subject.starts_with("that ")
            || subject == "land";
        let verb = if singular { "is" } else { "are" };
        let supertypes = self
            .supertypes
            .iter()
            .map(|supertype| supertype.name().to_string())
            .collect::<Vec<_>>()
            .join(" and ");
        // "Aeve isn't legendary if it's a token": a self-only removal gated
        // on the source being a token.
        if self.filter.source && self.filter.token {
            let mut source = self.filter.clone();
            source.token = false;
            let subject = pluralized_subject_text(&source);
            return format!("{subject} isn't {supertypes} if it's a token");
        }
        format!("{subject} {verb} no longer {supertypes}")
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Filter(self.filter.clone()),
                Modification::RemoveSupertypes(self.supertypes.clone()),
            )
            .with_source_type(EffectSourceType::StaticAbility),
        ]
    }
}

impl EquipmentGrant {
    pub fn new(abilities: Vec<StaticAbility>) -> Self {
        Self { abilities }
    }
}

impl PartialEq for EquipmentGrant {
    fn eq(&self, other: &Self) -> bool {
        self.abilities == other.abilities
    }
}

impl StaticAbilityKind for EquipmentGrant {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::EquipmentGrant
    }

    fn display(&self) -> String {
        let ability_names: Vec<String> = self.abilities.iter().map(|a| a.display()).collect();
        format!("Equipped creature has {}", ability_names.join(", "))
    }

    fn grants_abilities(&self) -> bool {
        true
    }

    fn equipment_grant_abilities(&self) -> Option<&[StaticAbility]> {
        Some(&self.abilities)
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        self.abilities
            .iter()
            .map(|ability| {
                ContinuousEffect::new(
                    source,
                    controller,
                    EffectTarget::AttachedTo(source),
                    Modification::AddAbility(ability.clone()),
                )
                .with_source_type(EffectSourceType::StaticAbility)
            })
            .collect()
    }
}

/// Enchanted/attached permanent has an activated or triggered ability.
#[derive(Debug, Clone, PartialEq)]
pub struct AttachedAbilityGrant {
    pub ability: Ability,
    pub additional_abilities: Vec<Ability>,
    pub display: String,
    pub condition: Option<crate::ConditionExpr>,
    pub protection_does_not_remove_controlled_attachments: bool,
}

impl AttachedAbilityGrant {
    pub fn new(ability: Ability, display: String) -> Self {
        Self {
            ability,
            additional_abilities: Vec::new(),
            display,
            condition: None,
            protection_does_not_remove_controlled_attachments: false,
        }
    }

    pub fn with_additional_abilities(mut self, abilities: Vec<Ability>) -> Self {
        self.additional_abilities = abilities;
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn with_protection_attachment_exception(mut self, enabled: bool) -> Self {
        self.protection_does_not_remove_controlled_attachments = enabled;
        self
    }

    /// CR 113.12: "Enchanted creature can't block" states a quality of the
    /// attached object; it does not grant an ability. The restriction is
    /// applied directly by [`StaticAbilityKind::apply_restrictions`], so it
    /// survives the object losing its abilities and never makes the object
    /// count as having an ability. A quoted grant ("has \"...\"") is an ability.
    fn states_restriction_quality(&self) -> bool {
        let display = self.display.to_ascii_lowercase();
        if display.contains('"') || display.contains(" has ") || display.contains(" have ")
            || !display.contains("can't")
        {
            return false;
        }
        std::iter::once(&self.ability).chain(&self.additional_abilities).all(|ability| {
            matches!(&ability.kind, AbilityKind::Static(granted) if matches!(granted.id(),
                StaticAbilityId::RuleRestriction | StaticAbilityId::Unblockable
                    | StaticAbilityId::CantAttack | StaticAbilityId::CantBlock))
        })
    }
}

fn materialize_named_granting_source_in_effect(
    effect: &crate::effect::Effect,
    source: ObjectId,
) -> crate::effect::Effect {
    if let Some(fight) = effect.downcast_ref::<crate::effects::FightEffect>() {
        let mut fight = fight.clone();
        for spec in [&mut fight.creature1, &mut fight.creature2] {
            let named = matches!(spec.base(), ChooseSpec::Source)
                && matches!(
                    spec.source_reference_surface(),
                    Some(
                        SourceReferenceSurface::FullName(_) | SourceReferenceSurface::ShortName(_)
                    )
                );
            let tagged = matches!(spec.base(),ChooseSpec::Tagged(tag) if tag.as_str()==crate::tag::GRANTING_SOURCE_TAG);
            if named || tagged {
                *spec = ChooseSpec::SpecificObject(source)
                    .with_surface_hints(spec.surface_hints().iter().cloned());
            }
        }
        return crate::effect::Effect::new(fight);
    }
    if let Some(optional) = effect.downcast_ref::<crate::effects::MayEffect>() {
        let mut optional = optional.clone();
        optional.effects = optional
            .effects
            .iter()
            .map(|effect| materialize_named_granting_source_in_effect(effect, source))
            .collect();
        return crate::effect::Effect::new(optional);
    }
    if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
        let mut sequence = sequence.clone();
        sequence.effects = sequence
            .effects
            .iter()
            .map(|effect| materialize_named_granting_source_in_effect(effect, source))
            .collect();
        return crate::effect::Effect::new(sequence);
    }
    // A named-source step can sit under a result tag ("Shuriken deals 2
    // damage to target creature. That creature's controller ...") or in a
    // conditional branch ("... unless it was unattached from a Ninja").
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        let mut tagged = tagged.clone();
        tagged.effect = Box::new(materialize_named_granting_source_in_effect(
            &tagged.effect,
            source,
        ));
        return crate::effect::Effect::new(tagged);
    }
    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() {
        let mut conditional = conditional.clone();
        conditional.if_true = conditional
            .if_true
            .iter()
            .map(|effect| materialize_named_granting_source_in_effect(effect, source))
            .collect();
        conditional.if_false = conditional
            .if_false
            .iter()
            .map(|effect| materialize_named_granting_source_in_effect(effect, source))
            .collect();
        return crate::effect::Effect::new(conditional);
    }

    let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() else {
        return effect.clone();
    };
    if !matches!(with_source.source.base(), ChooseSpec::Source)
        || !matches!(
            with_source.source.source_reference_surface(),
            Some(SourceReferenceSurface::FullName(_) | SourceReferenceSurface::ShortName(_))
        )
    {
        return effect.clone();
    }

    let materialized_source = ChooseSpec::SpecificObject(source)
        .with_surface_hints(with_source.source.surface_hints().iter().cloned());
    crate::effect::Effect::new(crate::effects::ExecuteWithSourceEffect::new(
        materialized_source,
        (*with_source.effect).clone(),
    ))
}

/// "Unattach <this Equipment>" in a granted ability names the granting
/// attachment, not the host that now has the ability: the host is never an
/// attached object. The cost is lowered as a choice of the ability's source
/// followed by an unattach of that choice, so bind the choice to the
/// granting object.
fn materialize_granting_source_costs(
    cost: &crate::cost::TotalCost,
    source: ObjectId,
) -> Option<crate::cost::TotalCost> {
    let components = match cost.kind() {
        ironsmith_core::TotalCostKind::All(components) => components,
        ironsmith_core::TotalCostKind::OneOf(_) => return None,
    };
    let mut changed = false;
    let mut rebuilt = components.to_vec();
    for idx in 0..components.len() {
        // "{T}, Sacrifice Blazing Torch:": the sacrifice selects the granting
        // object by identity.
        if let Some(effect) = components[idx]
            .effect_ref()
            .and_then(|effect| bind_granting_source_cost_effect(effect, source))
        {
            rebuilt[idx] = crate::costs::Cost::validated_effect(effect);
            changed = true;
            continue;
        }
        let Some(choose) = crate::cost::tagged_choice_pair_at(components, idx) else {
            continue;
        };
        // The compiler binds the choice to the granting object
        // (`GRANTING_SOURCE_TAG`); older definitions chose "the source".
        let names_granting_source = choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::GRANTING_SOURCE_TAG
        });
        if !choose.filter.source && !names_granting_source {
            continue;
        }
        // A choice the compiler bound to the granting object is that object
        // whatever consumes it (unattach, sacrifice, ...).
        if names_granting_source {
            let mut choose = choose.clone();
            choose
                .filter
                .tagged_constraints
                .retain(|constraint| constraint.tag.as_str() != crate::tag::GRANTING_SOURCE_TAG);
            choose.filter.specific = Some(source);
            // Preserve that the named attachment itself is the cost.
            // A copy on another creature can still unattach it from
            // its current host. An ordinary "from this creature"
            // choice retains its original tag and host restriction.
            if components[idx + 1].effect_ref()
                .and_then(|effect| effect.downcast_ref::<crate::effects::UnattachObjectsEffect>())
                .is_some()
            {
                choose.tag = crate::tag::GRANTING_SOURCE_TAG.into();
                let unattach = crate::effects::UnattachObjectsEffect::new(
                    crate::target::ChooseSpec::Tagged(choose.tag.clone()),
                );
                rebuilt[idx + 1] = crate::costs::Cost::validated_effect(
                    crate::effect::Effect::new(unattach),
                );
            }
            rebuilt[idx] = crate::costs::Cost::validated_effect(crate::effect::Effect::new(choose));
            changed = true;
            continue;
        }
        let consumes_by_unattach = components[idx + 1]
            .effect_ref()
            .map(|effect| {
                let mut effect = effect;
                while let Some(inner) = effect.transparent_child_effect() {
                    effect = inner;
                }
                effect
            })
            .is_some_and(|effect| {
                effect
                    .downcast_ref::<crate::effects::UnattachObjectsEffect>()
                    .is_some()
            });
        if !consumes_by_unattach {
            continue;
        }
        let mut choose = choose.clone();
        choose.filter.source = false;
        choose
            .filter
            .tagged_constraints
            .retain(|constraint| constraint.tag.as_str() != crate::tag::GRANTING_SOURCE_TAG);
        choose.filter.specific = Some(source);
        rebuilt[idx] = crate::costs::Cost::validated_effect(crate::effect::Effect::new(choose));
        changed = true;
    }
    changed.then(|| crate::cost::TotalCost::from_costs(rebuilt))
}

fn filter_names_granting_source(filter: &crate::filter::ObjectFilter) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == crate::tag::GRANTING_SOURCE_TAG
    })
}

/// A sacrifice cost (possibly under a result tag) whose filter names the
/// granting object, rebound to that concrete object.
fn bind_granting_source_cost_effect(
    effect: &crate::effect::Effect,
    source: ObjectId,
) -> Option<crate::effect::Effect> {
    if let Some(observed) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        let inner = bind_granting_source_cost_effect(&observed.effect, source)?;
        return Some(crate::effect::Effect::new(crate::effects::WithIdEffect::new(observed.id, inner)));
    }
    if let Some(remove) = effect.downcast_ref::<crate::effects::RemoveCountersEffect>()
        && matches!(remove.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::GRANTING_SOURCE_TAG) {
        let mut remove = remove.clone();
        if let crate::effect::Value::CountersOn(spec, kind) = remove.count.unhinted()
            && spec.base() == remove.target.base() && *kind == Some(remove.counter_type) {
            remove.count = crate::effect::Value::CountersOn(Box::new(ChooseSpec::SpecificObject(source)), *kind);
        }
        remove.target = ChooseSpec::SpecificObject(source);
        return Some(crate::effect::Effect::new(remove));
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        let inner = bind_granting_source_cost_effect(&tagged.effect, source)?;
        let mut tagged = tagged.clone();
        tagged.effect = Box::new(inner);
        return Some(crate::effect::Effect::new(tagged));
    }
    let sacrifice = effect.downcast_ref::<crate::effects::SacrificeEffect>()?;
    if !filter_names_granting_source(&sacrifice.filter) {
        return None;
    }
    let mut sacrifice = sacrifice.clone();
    sacrifice
        .filter
        .tagged_constraints
        .retain(|constraint| constraint.tag.as_str() != crate::tag::GRANTING_SOURCE_TAG);
    sacrifice.filter.specific = Some(source);
    Some(crate::effect::Effect::new(sacrifice))
}

fn materialize_named_granting_source(ability: &Ability, source: ObjectId) -> Ability {
    let mut ability = ability.clone();
    if let AbilityKind::Activated(activated) = &mut ability.kind
        && let Some(cost) = materialize_granting_source_costs(&activated.mana_cost, source)
    {
        activated.mana_cost = cost;
    }
    let program = match &mut ability.kind {
        AbilityKind::Triggered(triggered) => &mut triggered.effects,
        AbilityKind::Activated(activated) => &mut activated.effects,
        AbilityKind::Static(_) => return ability,
    };
    *program = program
        .clone()
        .try_map_effects(|effect| {
            Ok::<_, std::convert::Infallible>(materialize_named_granting_source_in_effect(
                &effect, source,
            ))
        })
        .expect("infallible granting-source materialization");
    ability
}

/// A granted activated or triggered ability reads as a quoted ability
/// (CR 113.1a): `has "{T}: Add {G}."`. Keyword readings ("equip {2}",
/// "exalted") stay bare.
/// A granted non-keyword static ability that reads as a whole sentence
/// ("If this creature would untap ...", "Other creatures you control enter
/// with ...") is a quoted ability, as Oracle prints every such grant.
pub(crate) fn quote_granted_static_sentence_r5f(
    granted: &crate::static_abilities::StaticAbility,
    text: String,
    creature_subject: bool,
) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
    use ironsmith_core::sentence_punctuation::SentenceEnding;
    let body = text.trim().trim_end_matches('.');
    // "Equipped creature has "This creature has hexproof as long as it's
    // untapped."" (Giant's Amulet): a granted self-grant names the creature
    // that receives it, never the granting permanent.
    if creature_subject
        && !granted.is_keyword()
        && !body.contains('"')
        && !body.contains(ironsmith_core::semantic_audit::UNVERIFIED_MARKER_PREFIX)
        // The granting card's own self-reference ("this Equipment") names
        // the same source.
        && let Some(rest) = ["this permanent ", "this source ", "this object ", "this creature "]
            .iter()
            .find_map(|head| body.strip_prefix(head))
            .or_else(|| body.strip_prefix(ironsmith_core::filter_model::this_src()).and_then(|rest| rest.strip_prefix(' ')))
        // Only a conditional self-grant is quoted; an anthem ("gets +1/+1")
        // reads as the recipient's own bonus.
        && rest.starts_with("has ")
        && rest.contains(" as long as ")
    {
        let rest = rest.replacen(" as long as this creature is ", " as long as it's ", 1);
        return (format!("\"This creature {rest}.\""), SentenceEnding::ClosedQuote);
    }
    if granted.is_keyword()
        || body.starts_with('"')
        || body.contains('"')
        || body.contains(ironsmith_core::semantic_audit::UNVERIFIED_MARKER_PREFIX)
        || !["If ", "Enters with ", "Other ", "Enchanted ", "Equipped "]
            .iter()
            .any(|prefix| body.starts_with(prefix))
    {
        return (text, SentenceEnding::Open);
    }
    let body = match body.strip_prefix("Enters with ") {
        Some(rest) if creature_subject => format!("This creature enters with {rest}"),
        Some(rest) => format!("{cap_this_perm} enters with {rest}", cap_this_perm = ironsmith_core::filter_model::cap_this_perm()),
        None => body.to_string(),
    };
    (format!("\"{body}.\""), SentenceEnding::ClosedQuote)
}

pub(crate) fn quote_granted_ability_reading(text: String, body_closes: bool) -> String {
    quote_granted_ability_reading_within(text, true, body_closes)
}

/// Quote a granted ability's reading. Only a quote that ends its sentence
/// carries the ability's closing period inside it; one followed by more of
/// the sentence (another granted ability, a trailing gate) does not:
/// `has "A" and "B."`, `has "A" as long as ...`.
///
/// `body_closes`: the granted ability's own reading already ends with a
/// quoted rule closed by its period (an emblem's "You get an emblem with
/// "..."", [`ability_reading_ends_with_quotation`]); that inner period
/// closes the outer quote's sentence too.
pub fn quote_granted_ability_reading_within(text: String, terminal: bool, body_closes: bool) -> String {
    quote_granted_ability_reading_ending(text, terminal, body_closes).0
}

/// [`quote_granted_ability_reading_within`] and how the reading ends: a
/// terminal quote closes its sentence.
pub fn quote_granted_ability_reading_ending(
    text: String,
    terminal: bool,
    body_closes: bool,
) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
    use ironsmith_core::sentence_punctuation::SentenceEnding;
    let body = text.trim().trim_end_matches('.');
    let is_ability_text = body.contains(": ")
        || body.starts_with("When ")
        || body.starts_with("Whenever ")
        || body.starts_with("At ");
    // A marker for a model gap passes through untouched.
    if !is_ability_text || body.starts_with('"') || body.contains(ironsmith_core::semantic_audit::UNVERIFIED_MARKER_PREFIX) {
        return (text, SentenceEnding::Open);
    }
    let body = match body.split_once(": ") {
        Some((head, tail)) => format!("{head}: {}", capitalize_first(tail)),
        None => body.to_string(),
    };
    // A body ending with its own nested quotation already closes its
    // sentence inside that quotation.
    let period = if terminal && !body_closes { "." } else { "" };
    let ending = if terminal { SentenceEnding::ClosedQuote } else { SentenceEnding::Open };
    (format!("\"{body}{period}\""), ending)
}

/// Whether an ability's reading ends with a quoted rule closed by its own
/// period: its last instruction gives an emblem with rules text ("[−12]: You
/// get an emblem with "You may activate ... instant."", Teferi's Talent).
pub fn ability_reading_ends_with_quotation(ability: &crate::ability::Ability) -> bool {
    let effects = match &ability.kind {
        AbilityKind::Activated(activated) => activated.effects.all_effects(),
        AbilityKind::Triggered(triggered) => triggered.effects.all_effects(),
        _ => return false,
    };
    effects.last().is_some_and(|effect| {
        effect
            .downcast_ref::<crate::effects::CreateEmblemEffect>()
            .is_some_and(|emblem| !emblem.emblem.text.trim().is_empty())
    })
}

impl AttachedAbilityGrant {
    /// The parts of the audit reading: the attached host, the granted
    /// abilities after "has", how the last one ends, and the predicate of a
    /// granted self-referential bonus ("gets +1/+1") that reads as the
    /// host's own.
    fn audit_reading_parts(
        &self,
    ) -> (
        String,
        Vec<String>,
        ironsmith_core::sentence_punctuation::SentenceEnding,
        Option<String>,
    ) {
        let last = self.additional_abilities.len();
        let abilities = std::iter::once(&self.ability)
            .chain(&self.additional_abilities)
            .enumerate()
            .map(|(index, ability)| match &ability.kind {
                AbilityKind::Static(granted) => {
                    quote_granted_static_sentence_r5f(granted, granted.display(), true)
                }
                _ => quote_granted_ability_reading_ending(
                    ironsmith_core::semantic_audit::audited_value("GrantedAbility", ability, ability),
                    index == last && self.condition.is_none(),
                    ability_reading_ends_with_quotation(ability),
                ),
            })
            .collect::<Vec<_>>();
        let last_ending = abilities.last().map(|(_, ending)| *ending).unwrap_or_default();
        let abilities = abilities.into_iter().map(|(text, _)| text).collect::<Vec<_>>();
        // A granted self-referential static ("this token gets +1/+1")
        // applies to the object it is granted to: "The object this is
        // attached to gets +1/+1".
        let self_rule = |text: &str| {
            ["this token ", "this creature ", "this permanent ", "this "]
                .iter()
                .find_map(|subject| text.strip_prefix(*subject))
                .filter(|rest| rest.starts_with("gets ") || rest.starts_with("get "))
                .map(str::to_string)
        };
        let self_rest = match abilities.as_slice() {
            [only] => self_rule(only.as_str()),
            _ => None,
        };
        let host = ironsmith_core::filter_model::attached_object_subject();
        let mut host_chars = host.chars();
        let host = host_chars
            .next()
            .map(|first| first.to_uppercase().chain(host_chars).collect::<String>())
            .unwrap_or_default();
        (host, abilities, last_ending, self_rest)
    }

    /// The audit display as the typed parts of "<host> has <granted>
    /// [<condition>]". `None` outside the audit (the ordinary sentence is the
    /// authored one, read from `authored_parts`), for several granted
    /// abilities, and for the readings that are not that sentence.
    fn audit_clause_reading(&self) -> Option<StaticClauseReading> {
        use ironsmith_core::sentence_punctuation::SentenceEnding;
        if !ironsmith_core::semantic_audit::semantic_audit_active()
            || !self.additional_abilities.is_empty()
            || self.protection_does_not_remove_controlled_attachments
        {
            return None;
        }
        // A granted keyword, or a granted activated or triggered ability in
        // quotation marks; a granted rule sentence is not a "has" fragment.
        let keyword = match &self.ability.kind {
            AbilityKind::Static(granted) if granted.is_keyword() => true,
            AbilityKind::Static(_) => return None,
            _ => false,
        };
        let (host, mut abilities, last_ending, self_rest) = self.audit_reading_parts();
        if self_rest.is_some() {
            return None;
        }
        let granted = abilities.pop()?;
        // The same ability closing the sentence, whatever follows it here.
        let granted_closing = if keyword {
            None
        } else if last_ending == SentenceEnding::ClosedQuote {
            Some(granted.clone())
        } else {
            Some(quote_granted_ability_reading_ending(
                ironsmith_core::semantic_audit::audited_value("GrantedAbility", &self.ability, &self.ability),
                true,
                ability_reading_ends_with_quotation(&self.ability),
            ))
            .filter(|(_, ending)| *ending == SentenceEnding::ClosedQuote)
            .map(|(text, _)| text)
        };
        if !keyword && granted_closing.is_none() {
            return None;
        }
        Some(StaticClauseReading {
            subject: host,
            singular: true,
            predicate: StaticClausePredicate::Has { granted, keyword },
            condition: self
                .condition
                .as_ref()
                .map(|condition| StaticConditionReading::Trailing(describe_static_condition(condition))),
            pronoun_after_lead: false,
            granted_closing,
        })
    }
}

impl StaticAbilityKind for AttachedAbilityGrant {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedAbilityGrant
    }

    fn clause_reading(&self) -> Option<StaticClauseReading> {
        self.audit_clause_reading()
    }

    fn display(&self) -> String {
        self.display_with_ending().0
    }

    fn display_with_ending(&self) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
        use ironsmith_core::sentence_punctuation::SentenceEnding;
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            // The granted abilities and the gate, never the authored sentence.
            let (host, abilities, last_ending, self_rest) = self.audit_reading_parts();
            // A granted rule with no subject of its own ("can't attack or
            // block") is the attached object's own rule.
            let host_rule = match &self.ability.kind {
                AbilityKind::Static(granted) => granted
                    .recipient_reading(&host, true)
                    .filter(|reading| {
                        reading.subject_led
                            || (self.additional_abilities.is_empty() && self.condition.is_none())
                    }),
                _ => None,
            };
            if let Some(reading) = host_rule
                && !self.protection_does_not_remove_controlled_attachments
            {
                // What else the host has follows its rule.
                let mut sentence = reading.sentence.clone();
                for other in abilities.iter().skip(1) {
                    sentence.push_str(" and ");
                    sentence.push_str(other);
                }
                let ending = if self.condition.is_none() && abilities.len() > 1 {
                    last_ending
                } else {
                    SentenceEnding::Open
                };
                let gate = self.condition.as_ref().map(describe_static_condition);
                return (
                    super::RecipientReading { sentence, ..reading }.gated(gate.as_deref()),
                    ending,
                );
            }
            let (mut text, mut ending) = match self_rest {
                Some(rest) => (format!("{host} {rest}"), SentenceEnding::Open),
                None => (format!("{host} has {}", abilities.join(" and ")), last_ending),
            };
            if let Some(condition) = &self.condition {
                text.push(' ');
                text.push_str(&describe_static_condition(condition));
                ending = SentenceEnding::Open;
            }
            // The granted protection leaves this controller's Auras and
            // Equipment attached (state_based.rs; Benevolent Blessing).
            if self.protection_does_not_remove_controlled_attachments {
                text.push_str(". This effect doesn't remove Auras and Equipment you control that are already attached to it");
                ending = SentenceEnding::Open;
            }
            return (text, ending);
        }
        // A conditioned grant that removes all abilities describes a rule on
        // the attached permanent, not a global loss rule.  Keep the authored
        // attachment subject in front of the condition and use the pronoun in
        // the consequent: "As long as enchanted creature is red, it loses all
        // abilities."  Restrict this presentation to the typed ability-loss
        // payload so ordinary conditional grants retain their existing form.
        if self.additional_abilities.is_empty()
            && let Some(condition) = &self.condition
            && let AbilityKind::Static(granted) = &self.ability.kind
            && granted.id() == StaticAbilityId::RemoveAllAbilitiesForFilter
            && let Some(subject) = self
                .display
                .trim()
                .trim_end_matches('.')
                .strip_suffix(" loses all abilities")
            && matches!(
                subject,
                "enchanted creature" | "enchanted permanent" | "equipped creature"
            )
            && let Some(condition_text) =
                describe_attached_subject_static_condition(condition, subject)
        {
            return (format!("{condition_text}, it loses all abilities"), SentenceEnding::Open);
        }
        let mut text = self.display.clone();
        if let Some(condition) = &self.condition {
            text.push(' ');
            let attached_subject = self
                .display
                .trim()
                .trim_end_matches('.')
                .split_once(" has ")
                .map(|(subject, _)| subject)
                .or_else(|| {
                    self.display
                        .trim()
                        .trim_end_matches('.')
                        .split_once(" have ")
                        .map(|(subject, _)| subject)
                });
            let condition_text = attached_grant_condition_reading(condition, attached_subject);
            // An imperative prevention rule takes its condition first: "As
            // long as you have a full party, prevent all damage that would be
            // dealt to equipped creature." (Multiclass Baldric)
            let body = self.display.trim().trim_end_matches('.');
            if body.to_ascii_lowercase().starts_with("prevent ")
                && let Some(rest) = condition_text.strip_prefix("as long as ")
            {
                let mut chars = body.chars();
                let lowered = chars
                    .next()
                    .map(|first| first.to_lowercase().chain(chars).collect::<String>())
                    .unwrap_or_default();
                return (format!("As long as {rest}, {lowered}"), SentenceEnding::Open);
            }
            text.push_str(&condition_text);
        }
        (text, SentenceEnding::Open)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn granted_inline_ability(&self) -> Option<&crate::ability::Ability> {
        Some(&self.ability)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        if let Some(condition) = &self.condition {
            let iterated_player = game
                .object(source)
                .and_then(|object| object.attached_to.and_then(|target| target.object_id()))
                .and_then(|attached_to| game.object(attached_to))
                .map(|attached_object| game.controller_of(attached_object));
            if !static_condition_is_active_with_iterated_player(
                condition,
                game,
                source,
                controller,
                iterated_player,
            ) {
                return;
            }
        }

        let Some(attached_to) = game
            .object(source)
            .and_then(|object| object.attached_to)
            .and_then(|target| target.object_id())
        else {
            return;
        };
        let attached_controller = game
            .object(attached_to)
            .map(|object| game.controller_of(object))
            .unwrap_or(controller);

        if let crate::ability::AbilityKind::Static(static_ability) = &self.ability.kind {
            static_ability.apply_restrictions(game, attached_to, attached_controller);
        }
        for ability in &self.additional_abilities {
            if let crate::ability::AbilityKind::Static(static_ability) = &ability.kind {
                static_ability.apply_restrictions(game, attached_to, attached_controller);
            }
        }
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        // Removing all abilities is itself a layer-6 modification. Adding a
        // granted static ability whose payload removes abilities would require
        // the layer engine to discover a new continuous effect while already
        // evaluating that layer, and the newly granted rule would never take
        // effect. Apply this exact typed payload directly to the attached
        // object while retaining the grant's attachment-relative condition.
        if self.additional_abilities.is_empty()
            && let AbilityKind::Static(static_ability) = &self.ability.kind
            && let Some(model) = static_ability.compiled_model()
            && matches!(
                &model.payload,
                ironsmith_core::StaticAbilityPayload::RemoveAllAbilities(filter)
                    if filter == &ObjectFilter::source()
            )
        {
            return vec![effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    EffectTarget::AttachedTo(source),
                    Modification::RemoveAllAbilities,
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            )];
        }
        if self.states_restriction_quality() {
            return Vec::new();
        }
        let mut effects = Vec::with_capacity(1 + self.additional_abilities.len());
        effects.push(effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                // Chosen or controller-relative protection qualities belong
                // to the attached granting object (CR 702.16a, 903.4).
                Modification::AddAbilityGeneric(materialize_named_granting_source(
                    &self.ability,
                    source,
                ))
                .bind_chosen_protection_qualities(game, source, true),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        ));
        effects.extend(self.additional_abilities.iter().cloned().map(|ability| {
            effect_with_optional_static_condition(
                ContinuousEffect::new(
                    source,
                    controller,
                    EffectTarget::AttachedTo(source),
                    Modification::AddAbilityGeneric(materialize_named_granting_source(
                        &ability, source,
                    ))
                    .bind_chosen_protection_qualities(game, source, true),
                )
                .with_source_type(EffectSourceType::StaticAbility),
                &self.condition,
            )
        }));
        effects
    }

    fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<crate::replacement::ReplacementEffect> {
        let AbilityKind::Static(static_ability) = &self.ability.kind else {
            return None;
        };
        if static_ability.id() != StaticAbilityId::PreventAllDamageToSelf {
            return None;
        }

        Some(crate::replacement::ReplacementEffect::with_matcher(
            source,
            controller,
            crate::events::DamageToAttachedObjectMatcher::new(),
            crate::replacement::ReplacementAction::PreventDamage,
        ))
    }
}

/// Enchanted/attached permanent has landwalk of the chosen land type.
#[derive(Debug, Clone, PartialEq)]
pub struct AttachedChosenLandwalkGrant {
    pub display: String,
    pub snow: bool,
    pub condition: Option<crate::ConditionExpr>,
}

impl AttachedChosenLandwalkGrant {
    pub fn new(display: String, snow: bool) -> Self {
        Self {
            display,
            snow,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(condition);
        self
    }
}

impl StaticAbilityKind for AttachedChosenLandwalkGrant {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedChosenLandwalkGrant
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            let mut text = format!(
                "The creature this is attached to has {}landwalk of the chosen land type",
                if self.snow { "snow " } else { "" }
            );
            if let Some(condition) = &self.condition {
                text.push(' ');
                text.push_str(&describe_static_condition(condition));
            }
            return text;
        }
        let mut text = self.display.clone();
        if let Some(condition) = &self.condition {
            text.push(' ');
            text.push_str(&describe_static_condition(condition));
        }
        text
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        let Some(chosen_type) = game.chosen_land_type(source) else {
            return Vec::new();
        };

        let ability = if self.snow {
            StaticAbility::snow_landwalk(chosen_type)
        } else {
            StaticAbility::landwalk(chosen_type)
        };

        vec![effect_with_optional_static_condition(
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::AttachedTo(source),
                Modification::AddAbility(ability),
            )
            .with_source_type(EffectSourceType::StaticAbility),
            &self.condition,
        )]
    }
}

/// "+2/+0 for every seven cards in your graveyard" (Dark Matter Manipulator):
/// `k * floor(count / n)` reads as `k` per group of `n` counted objects.
fn anthem_for_every_group(value: &Value) -> Option<(i32, String)> {
    let (multiplier, divided) = match value.unhinted() {
        Value::Scaled(inner, factor) if *factor > 0 => (*factor, inner.unhinted()),
        other => (1, other),
    };
    let Value::DividedRoundedDown(counted, divisor) = divided else {
        return None;
    };
    if !matches!(counted.unhinted(), Value::Count(_)) || *divisor < 2 {
        return None;
    }
    let counted = crate::runtime_display::describe_value(counted);
    let objects = counted.strip_prefix("the number of ")?.to_string();
    let group = ironsmith_core::cardinal_word(u32::try_from(*divisor).ok()?)?;
    Some((multiplier, format!("{group} {objects}")))
}

/// `A or B` over two affected-object states (`attacking`, `blocking`,
/// `tapped`, `untapped`), as read by [`affected_object_state_word`].
fn affected_object_state_disjunction(
    condition: &crate::ConditionExpr,
) -> Option<(&'static str, &'static str)> {
    let crate::ConditionExpr::Or(left, right) = condition else {
        return None;
    };
    let state = |side: &crate::ConditionExpr| match side {
        crate::ConditionExpr::TargetMatches(filter) => affected_object_state_word(filter),
        _ => None,
    };
    Some((state(&**left)?, state(&**right)?))
}

/// The combat role a condition checks on the source, when that is all it
/// checks: "attacking" or "blocking".
fn source_combat_role(condition: &crate::ConditionExpr) -> Option<&'static str> {
    match condition {
        crate::ConditionExpr::SourceIsAttacking => Some("attacking"),
        crate::ConditionExpr::SourceMatches(filter) if filter.attacking != filter.blocking => {
            let mut state = filter.clone();
            state.attacking = false;
            state.blocking = false;
            if state.zone == Some(crate::zone::Zone::Battlefield) {
                state.zone = None;
            }
            (state == crate::target::ObjectFilter::default())
                .then_some(if filter.blocking { "blocking" } else { "attacking" })
        }
        _ => None,
    }
}
