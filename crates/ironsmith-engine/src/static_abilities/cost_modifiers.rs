//! Cost modification static abilities.
//!
//! These abilities modify the costs of spells being cast.

use super::{
    StaticAbility, StaticAbilityId, StaticAbilityKind,
    text_utils::{capitalize_first, join_with_and, number_word_u32},
};
use crate::color::{Color, ColorSet};
use crate::effect::Value;
use crate::filter::ObjectFilterExt as _;
use crate::filter::{AlternativeCastKind, Comparison, PlayerFilterExt};
use crate::mana::{ManaCost, ManaSymbol};
use crate::runtime_display::describe_value;
use crate::target::{ObjectFilter, PlayerFilter, TaggedOpbjectRelation};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

fn describe_comparison(cmp: &Comparison) -> String {
    let describe_values = |values: &[i32]| -> String {
        match values.len() {
            0 => String::new(),
            1 => values[0].to_string(),
            2 => format!("{} or {}", values[0], values[1]),
            _ => {
                let head = values[..values.len() - 1]
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{head}, or {}", values[values.len() - 1])
            }
        }
    };
    match cmp {
        Comparison::Equal(v) => v.to_string(),
        Comparison::OneOf(values) => describe_values(values),
        Comparison::NotEqual(v) => format!("not equal to {v}"),
        Comparison::LessThan(v) => format!("less than {v}"),
        Comparison::LessThanOrEqual(v) => format!("{v} or less"),
        Comparison::GreaterThan(v) => format!("greater than {v}"),
        Comparison::GreaterThanOrEqual(v) => format!("{v} or greater"),
        Comparison::EqualExpr(value) => format!("equal to {}", describe_value(value)),
        Comparison::NotEqualExpr(value) => {
            format!("not equal to {}", describe_value(value))
        }
        Comparison::LessThanExpr(value) => format!("less than {}", describe_value(value)),
        Comparison::LessThanOrEqualExpr(value) => {
            format!("{} or less", describe_value(value))
        }
        Comparison::GreaterThanExpr(value) => {
            format!("greater than {}", describe_value(value))
        }
        Comparison::GreaterThanOrEqualExpr(value) => {
            format!("{} or greater", describe_value(value))
        }
    }
}

fn describe_card_type(card_type: CardType) -> &'static str {
    card_type.name()
}

fn join_with_or(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} or {}", items[0], items[1]),
        _ => {
            let mut out = items[..items.len() - 1].join(", ");
            out.push_str(", or ");
            out.push_str(items.last().map(String::as_str).unwrap_or_default());
            out
        }
    }
}

fn join_with_and_or(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and/or {}", items[0], items[1]),
        _ => {
            let mut out = items[..items.len() - 1].join(", ");
            out.push_str(", and/or ");
            out.push_str(items.last().map(String::as_str).unwrap_or_default());
            out
        }
    }
}

fn strip_indefinite_article(text: &str) -> &str {
    text.strip_prefix("a ")
        .or_else(|| text.strip_prefix("an "))
        .unwrap_or(text)
}

fn pluralize_cost_noun_phrase(phrase: &str) -> String {
    if let Some((head, tail)) = phrase.split_once(" ")
        && matches!(
            tail,
            "you control" | "an opponent controls" | "that player controls"
        )
    {
        return format!("{} {tail}", pluralize_cost_noun_phrase(head));
    }
    match phrase {
        "Elf" => "Elves".to_string(),
        "Ally" => "Allies".to_string(),
        "Equipment" => "Equipment".to_string(),
        "artifact" => "artifacts".to_string(),
        "creature" => "creatures".to_string(),
        "enchantment" => "enchantments".to_string(),
        "land" => "lands".to_string(),
        "permanent" => "permanents".to_string(),
        "card" => "cards".to_string(),
        _ if phrase.ends_with('s') => phrase.to_string(),
        _ => format!("{phrase}s"),
    }
}

fn describe_affinity_filter(filter: &ObjectFilter) -> String {
    if filter.card_types.is_empty() && filter.subtypes.len() == 1 {
        return pluralize_cost_noun_phrase(&filter.subtypes[0].to_string());
    }
    if filter.card_types.len() == 1 && filter.subtypes.is_empty() {
        // "Affinity for snow lands" keeps its supertype adjective.
        let supertypes = filter
            .supertypes
            .iter()
            .map(|supertype| format!("{} ", supertype.name().to_ascii_lowercase()))
            .collect::<String>();
        return pluralize_cost_noun_phrase(&format!(
            "{supertypes}{}",
            filter.card_types[0].name()
        ));
    }

    let mut bare = filter.clone();
    bare.controller = None;
    pluralize_cost_noun_phrase(
        strip_indefinite_article(&bare.description())
            .trim()
            .trim_end_matches(" on the battlefield")
            .trim(),
    )
}

fn describe_greatest_count_cost_filter(filter: &ObjectFilter) -> String {
    let Some(controller) = &filter.controller else {
        return pluralize_cost_noun_phrase(strip_indefinite_article(&filter.description()));
    };

    let mut bare = filter.clone();
    bare.controller = None;
    let bare_description = bare.description();
    let subject = pluralize_cost_noun_phrase(
        strip_indefinite_article(&bare_description)
            .trim()
            .trim_end_matches(" on the battlefield")
            .trim(),
    );
    let suffix = match controller {
        PlayerFilter::You => "you control",
        PlayerFilter::Opponent => "an opponent controls",
        PlayerFilter::Any => "a player controls",
        PlayerFilter::DamagedPlayer
        | PlayerFilter::Specific(_)
        | PlayerFilter::Target(_)
        | PlayerFilter::AliasedTarget(_) => "that player controls",
        PlayerFilter::IteratedPlayer => "they control",
        _ => return pluralize_cost_noun_phrase(strip_indefinite_article(&filter.description())),
    };
    format!("{subject} {suffix}")
}

fn append_cost_modifier_tail(line: &mut String, tail: &str) {
    if tail.starts_with("where ") {
        line.push_str(", ");
    } else {
        line.push(' ');
    }
    line.push_str(tail);
}

fn describe_colors(colors: ColorSet) -> String {
    let mut words = Vec::new();
    if colors.contains(Color::White) {
        words.push("white".to_string());
    }
    if colors.contains(Color::Blue) {
        words.push("blue".to_string());
    }
    if colors.contains(Color::Black) {
        words.push("black".to_string());
    }
    if colors.contains(Color::Red) {
        words.push("red".to_string());
    }
    if colors.contains(Color::Green) {
        words.push("green".to_string());
    }
    // `colors` matches a spell of any listed color: "red or green creature
    // spells" (World War Hulk), never a spell that is both.
    join_with_or(&words)
}

fn describe_player_filter_for_spell_target(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::Opponent => "an opponent".to_string(),
        PlayerFilter::Any => "a player".to_string(),
        PlayerFilter::Target(inner) => {
            format!("target {}", describe_player_filter_for_spell_target(inner))
        }
        PlayerFilter::AliasedTarget(_) => "that player".to_string(),
        // "Spells you cast that target enchanted player" (Infectious Curse).
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => {
            ironsmith_core::filter_model::enchanted_player_name()
        }
        _ => "a player".to_string(),
    }
}

fn describe_object_filter_for_spell_target(filter: &ObjectFilter) -> String {
    if filter.subtypes.len() == 1
        && (filter.card_types.is_empty() || filter.card_types.as_slice() == [CardType::Creature])
        && filter.controller.is_none()
        && filter.owner.is_none()
        && matches!(filter.zone, None | Some(Zone::Battlefield))
        && filter.any_of.is_empty()
    {
        return format!("a {}", filter.subtypes[0]);
    }
    let description = filter.description();
    if description.split_whitespace().count() == 1 {
        let first = description
            .chars()
            .next()
            .unwrap_or('a')
            .to_ascii_lowercase();
        let article = if matches!(first, 'a' | 'e' | 'i' | 'o' | 'u') {
            "an"
        } else {
            "a"
        };
        format!("{article} {description}")
    } else {
        description
    }
}

fn describe_alternative_cast_kind(kind: AlternativeCastKind) -> &'static str {
    match kind {
        AlternativeCastKind::Blitz => "blitz",
        AlternativeCastKind::Dash => "dash",
        AlternativeCastKind::Flashback => "flashback",
        AlternativeCastKind::JumpStart => "jump-start",
        AlternativeCastKind::Escape => "escape",
        AlternativeCastKind::Madness => "madness",
        AlternativeCastKind::Miracle => "miracle",
        AlternativeCastKind::Suspend => "suspend",
        AlternativeCastKind::Foretell => "foretell",
    }
}

fn scaled_basic_land_type_count(value: &Value) -> Option<(i32, &ObjectFilter)> {
    match value {
        Value::BasicLandTypesAmong(filter) => Some((1, filter)),
        Value::Add(left, right) => {
            let (left_factor, left_filter) = scaled_basic_land_type_count(left)?;
            let (right_factor, right_filter) = scaled_basic_land_type_count(right)?;
            if left_filter != right_filter {
                return None;
            }
            Some((left_factor.checked_add(right_factor)?, left_filter))
        }
        _ => None,
    }
}

fn scaled_creatures_died_this_turn(value: &Value) -> Option<i32> {
    match value {
        Value::CreaturesDiedThisTurn => Some(1),
        Value::Add(left, right) => {
            scaled_creatures_died_this_turn(left)?.checked_add(scaled_creatures_died_this_turn(right)?)
        }
        _ => None,
    }
}

fn basic_land_type_count_filter(value: &Value) -> Option<&ObjectFilter> {
    match value {
        Value::BasicLandTypesAmong(filter) => Some(filter),
        Value::Add(_, _) => scaled_basic_land_type_count(value).map(|(_, filter)| filter),
        Value::Min(value, _) => basic_land_type_count_filter(value),
        _ => None,
    }
}

fn is_domain_cost_reduction(value: &Value, condition: &ThisSpellCostCondition) -> bool {
    if !matches!(condition, ThisSpellCostCondition::Always) {
        return false;
    }

    let Some(filter) = basic_land_type_count_filter(value) else {
        return false;
    };

    *filter == ObjectFilter::land().you_control()
}

fn describe_types_among_scope(filter: &ObjectFilter) -> String {
    let description = filter.description();
    for (singular, plural) in [
        ("a creature", "creatures"),
        ("a land", "lands"),
        ("a card", "cards"),
        ("card", "cards"),
    ] {
        if description == singular {
            return plural.to_string();
        }
        if let Some(rest) = description.strip_prefix(&format!("{singular} ")) {
            return format!("{plural} {rest}");
        }
    }
    description
}

fn describe_colors_among_scope(filter: &ObjectFilter) -> String {
    let description = filter.description();
    pluralize_cost_noun_phrase(strip_indefinite_article(&description))
}

fn is_source_exiled_count_filter(filter: &ObjectFilter) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
    })
}

/// The counted object after "for each": a bare noun phrase ("for each
/// creature you control").
fn describe_cost_count_filter(filter: &ObjectFilter) -> String {
    let description = filter.quantified_description();
    if filter.card_types.as_slice() == [CardType::Instant, CardType::Sorcery] {
        return description.replace("instant or sorcery card", "instant and sorcery card");
    }
    description
}

fn describe_attacking_player_cost_basis(filter: &ObjectFilter) -> Option<String> {
    if !filter.attacking || !filter.attacking_player_only {
        return None;
    }
    let attacked_player = filter
        .attacking_player_or_planeswalker_controlled_by
        .as_ref()?;

    let mut plain_creature = filter.clone();
    plain_creature.attacking = false;
    plain_creature.attacking_player_only = false;
    plain_creature.attacking_player_or_planeswalker_controlled_by = None;
    if plain_creature != ObjectFilter::creature() {
        return None;
    }

    let player = match attacked_player {
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::Opponent => "an opponent".to_string(),
        PlayerFilter::Any => "a player".to_string(),
        PlayerFilter::Specific(_)
        | PlayerFilter::Target(_)
        | PlayerFilter::AliasedTarget(_)
        | PlayerFilter::TaggedPlayer(_) => "that player".to_string(),
        other => other.description(),
    };
    Some(format!("creature attacking {player}"))
}

fn describe_shared_multi_zone_characteristic_union_cost_basis(
    filter: &ObjectFilter,
) -> Option<String> {
    let mut semantic_base = filter.clone();
    let owner = semantic_base.owner.take()?;
    let card_types = std::mem::take(&mut semantic_base.card_types);
    let subtypes = std::mem::take(&mut semantic_base.subtypes);
    let type_or_subtype_union = semantic_base.type_or_subtype_union;
    let parser_elided_characteristic_union = !type_or_subtype_union
        && card_types.as_slice() == [CardType::Instant, CardType::Sorcery]
        && subtypes.as_slice() == [Subtype::Adventure]
        && semantic_base.has_explicit_card_noun()
        && semantic_base.explicit_card_type_noun() == Some(CardType::Sorcery);
    semantic_base.type_or_subtype_union = false;
    semantic_base.union_surface = Default::default();
    let zone_branches = std::mem::take(&mut semantic_base.any_of);
    if owner != PlayerFilter::You
        || !(type_or_subtype_union || parser_elided_characteristic_union)
        || semantic_base != ObjectFilter::default()
        || zone_branches.len() != 2
        || card_types.is_empty()
        || subtypes.len() != 1
    {
        return None;
    }

    let mut zones = Vec::with_capacity(zone_branches.len());
    for mut zone_branch in zone_branches {
        let zone = zone_branch.zone.take()?;
        if zone_branch != ObjectFilter::default() {
            return None;
        }
        zones.push(zone);
    }
    zones.sort_by_key(|zone| match zone {
        Zone::Exile => 0,
        Zone::Graveyard => 1,
        _ => 2,
    });
    if zones.as_slice() != [Zone::Exile, Zone::Graveyard] {
        return None;
    }

    let card_type_alternatives = card_types.iter().map(|card_type| {
        let name = card_type.name();
        let article = if name.chars().next().is_some_and(|character| {
            matches!(character.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
        }) {
            "an"
        } else {
            "a"
        };
        format!("{article} {name} card")
    });
    let subtype = subtypes[0].to_string();
    let subtype_article = if subtype.chars().next().is_some_and(|character| {
        matches!(character.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
    }) {
        "an"
    } else {
        "a"
    };
    let mut alternatives = card_type_alternatives.collect::<Vec<_>>();
    alternatives.push(format!("a card that has {subtype_article} {subtype}"));

    Some(format!(
        "card you own in exile and in your graveyard that's {}",
        join_with_or(&alternatives)
    ))
}

fn describe_owned_multi_zone_characteristic_union_cost_basis(
    filter: &ObjectFilter,
) -> Option<String> {
    fn branch_parts(
        branch: &ObjectFilter,
    ) -> Option<(PlayerFilter, Vec<CardType>, Vec<Subtype>, Vec<Zone>)> {
        let mut semantic_base = branch.clone();
        let owner = semantic_base.owner.take()?;
        let card_types = std::mem::take(&mut semantic_base.card_types);
        let subtypes = std::mem::take(&mut semantic_base.subtypes);
        let zone_branches = std::mem::take(&mut semantic_base.any_of);
        if semantic_base != ObjectFilter::default()
            || zone_branches.len() != 2
            || (card_types.is_empty() == subtypes.is_empty())
        {
            return None;
        }

        let mut zones = Vec::with_capacity(zone_branches.len());
        for mut zone_branch in zone_branches {
            let zone = zone_branch.zone.take()?;
            if zone_branch != ObjectFilter::default() {
                return None;
            }
            zones.push(zone);
        }
        zones.sort_by_key(|zone| match zone {
            Zone::Exile => 0,
            Zone::Graveyard => 1,
            _ => 2,
        });
        Some((owner, card_types, subtypes, zones))
    }

    let mut outer = filter.clone();
    let branches = std::mem::take(&mut outer.any_of);
    if outer != ObjectFilter::default() || branches.len() != 2 {
        return None;
    }

    let first = branch_parts(&branches[0])?;
    let second = branch_parts(&branches[1])?;
    if first.0 != second.0
        || first.3 != second.3
        || first.3.as_slice() != [Zone::Exile, Zone::Graveyard]
        || first.0 != PlayerFilter::You
    {
        return None;
    }

    let (card_types, subtypes) = if !first.1.is_empty() && !second.2.is_empty() {
        (&first.1, &second.2)
    } else if !second.1.is_empty() && !first.2.is_empty() {
        (&second.1, &first.2)
    } else {
        return None;
    };
    if card_types.is_empty() || subtypes.len() != 1 {
        return None;
    }

    let card_type_alternatives = card_types.iter().map(|card_type| {
        let name = card_type.name();
        let article = if name.chars().next().is_some_and(|character| {
            matches!(character.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
        }) {
            "an"
        } else {
            "a"
        };
        format!("{article} {name} card")
    });
    let subtype = subtypes[0].to_string();
    let subtype_article = if subtype.chars().next().is_some_and(|character| {
        matches!(character.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
    }) {
        "an"
    } else {
        "a"
    };
    let mut alternatives = card_type_alternatives.collect::<Vec<_>>();
    alternatives.push(format!("a card that has {subtype_article} {subtype}"));

    Some(format!(
        "card you own in exile and in your graveyard that's {}",
        join_with_or(&alternatives)
    ))
}

fn describe_dynamic_count_cost_tail(filter: &ObjectFilter) -> Option<String> {
    if matches!(filter.zone, Some(Zone::Graveyard))
        && filter.owner == Some(PlayerFilter::You)
        && filter.card_types.as_slice() == [CardType::Instant, CardType::Sorcery]
        && filter.subtypes.as_slice() == [Subtype::Adventure]
        && filter.type_or_subtype_union
    {
        return Some(
            "where X is the number of cards in your graveyard that are instant cards, sorcery cards, and/or have an Adventure"
                .to_string(),
        );
    }

    None
}

fn is_owned_commander_battlefield_or_command_zone_filter(filter: &ObjectFilter) -> bool {
    let mut battlefield = ObjectFilter::default();
    battlefield.zone = Some(Zone::Battlefield);
    battlefield.owner = Some(PlayerFilter::You);
    battlefield.is_commander = true;

    let mut command_zone = battlefield.clone();
    command_zone.zone = Some(Zone::Command);

    let mut expected = ObjectFilter::default();
    expected.any_of = vec![battlefield.clone(), command_zone.clone()];
    if filter == &expected {
        return true;
    }

    expected.any_of = vec![command_zone, battlefield];
    filter == &expected
}

fn describe_spell_cast_count_tail(
    player: &PlayerFilter,
    filter: &ObjectFilter,
    exclude_source: bool,
) -> String {
    format!("for each {}", describe_spell_cast_count_item(player, filter, exclude_source))
}

/// "spell your opponents have cast this turn" (Delightful Discovery): one
/// spell of a this-turn cast history, as the item a cost counts.
fn describe_spell_cast_count_item(
    player: &PlayerFilter,
    filter: &ObjectFilter,
    exclude_source: bool,
) -> String {
    let spell_text = match filter.card_types.as_slice() {
        [] => "spell".to_string(),
        [one] => format!("{} spell", one.to_string().to_ascii_lowercase()),
        [left, right] => format!(
            "{} and {} spell",
            left.to_string().to_ascii_lowercase(),
            right.to_string().to_ascii_lowercase()
        ),
        _ => {
            let names = filter
                .card_types
                .iter()
                .map(|card_type| card_type.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>();
            format!("{} spell", names.join(", "))
        }
    };
    let other = if exclude_source { "other " } else { "" };
    let cast_text = match player {
        PlayerFilter::You => "you've cast this turn".to_string(),
        PlayerFilter::Opponent => "your opponents have cast this turn".to_string(),
        _ => format!(
            "{} has cast this turn",
            describe_player_filter_for_spell_target(player)
        ),
    };
    format!("{other}{spell_text} {cast_text}")
}

/// The cast-history count a filter alone expresses ("spells an opponent cast
/// this turn"), read as one counted spell.
fn describe_spell_cast_history_cost_basis(filter: &ObjectFilter) -> Option<String> {
    if !filter.cast_this_turn || filter.zone != Some(Zone::Stack) {
        return None;
    }
    let caster = filter.cast_by.clone()?;
    let mut rest = filter.clone();
    rest.cast_this_turn = false;
    rest.cast_by = None;
    rest.zone = None;
    rest.stack_kind = None;
    rest.card_types.clear();
    (rest == ObjectFilter::default())
        .then(|| describe_spell_cast_count_item(&caster, filter, false))
}

fn repeated_for_each_cost_value(value: &Value) -> Option<(i32, &Value)> {
    match value {
        Value::SurfaceHinted { value, hints }
            if hints.contains(&ironsmith_core::ValueSurfaceHint::ForEach) =>
        {
            Some((1, value.unhinted()))
        }
        Value::Add(left, right) => {
            let (left_count, left_value) = repeated_for_each_cost_value(left)?;
            let (right_count, right_value) = repeated_for_each_cost_value(right)?;
            if left_value != right_value {
                return None;
            }
            Some((left_count.saturating_add(right_count), left_value))
        }
        _ => None,
    }
}

fn singularize_first_plural_word(phrase: &str) -> String {
    let mut singularized = false;
    phrase
        .split_whitespace()
        .map(|word| {
            if singularized {
                return word.to_string();
            }
            let core = word.trim_end_matches([',', '.', ';', ':']);
            if matches!(core, "this" | "its" | "has" | "is" | "was") {
                return word.to_string();
            }
            let singular = if let Some(stem) = core.strip_suffix("ies") {
                Some(format!("{stem}y"))
            } else if let Some(stem) = core.strip_suffix("sses") {
                Some(format!("{stem}ss"))
            } else if core.ends_with("ches")
                || core.ends_with("shes")
                || core.ends_with("xes")
                || core.ends_with("zes")
            {
                Some(core[..core.len().saturating_sub(2)].to_string())
            } else if let Some(stem) = core.strip_suffix('s') {
                (!core.ends_with("ss")).then(|| stem.to_string())
            } else {
                None
            };
            let Some(singular) = singular else {
                return word.to_string();
            };
            singularized = true;
            format!("{singular}{}", &word[core.len()..])
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "{2} less to cast for each counter removed this way" (Hierophant
/// Bio-Titan): the reduction repeats the counters-removed metric per mana.
fn counters_removed_this_way_multiplier(value: &Value) -> Option<i32> {
    match value {
        Value::SurfaceHinted { hints, .. }
            if hints.contains(&ironsmith_core::ValueSurfaceHint::CountersRemovedThisWay) =>
        {
            Some(1)
        }
        Value::Add(left, right) => Some(
            counters_removed_this_way_multiplier(left)?
                .saturating_add(counters_removed_this_way_multiplier(right)?),
        ),
        _ => None,
    }
}

fn describe_for_each_cost_modifier_amount(amount: &Value) -> Option<(String, Option<String>)> {
    // "costs {1} less to cast for each counter among players and permanents"
    // (Lumbering Megasloth): the counters on every player plus the counters
    // on every permanent, authored as one "among" set.
    if amount.has_surface_hint(ironsmith_core::ValueSurfaceHint::CountersAmong)
        && amount.has_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach)
        && let Value::Add(players, permanents) = amount.unhinted()
        && let Value::CountersOn(players, None) = players.unhinted()
        && matches!(
            players.base(),
            crate::target::ChooseSpec::EachPlayer(PlayerFilter::Any)
        )
        && let Value::CountersOn(permanents, None) = permanents.unhinted()
        && let crate::target::ChooseSpec::All(filter) = permanents.base()
        && filter.zone == Some(Zone::Battlefield)
        && {
            let mut rest = filter.clone();
            rest.zone = None;
            rest == ObjectFilter::default()
        }
    {
        return Some((
            "{1}".to_string(),
            Some("for each counter among players and permanents".to_string()),
        ));
    }
    if let Some(multiplier) = counters_removed_this_way_multiplier(amount) {
        return Some((
            format!("{{{multiplier}}}"),
            Some("for each counter removed this way".to_string()),
        ));
    }
    if amount.has_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach)
        && (matches!(
            amount.unhinted(),
            Value::CommandersCastFromCommandZoneBy(PlayerFilter::You)
        ) || (amount
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::IndefiniteCommanderReference)
            && matches!(amount.unhinted(), Value::CommanderCastCount(PlayerFilter::You))))
    {
        return Some((
            "{1}".to_string(),
            Some(
                "for each time you've cast a commander from the command zone this game".to_string(),
            ),
        ));
    }
    let (multiplier, repeated_value) = repeated_for_each_cost_value(amount)?;
    let item = match repeated_value {
        Value::Count(filter) => describe_attacking_player_cost_basis(filter)
            .or_else(|| describe_spell_cast_history_cost_basis(filter))
            .or_else(|| describe_shared_multi_zone_characteristic_union_cost_basis(filter))
            .or_else(|| describe_owned_multi_zone_characteristic_union_cost_basis(filter))
            .or_else(|| Some(describe_cost_count_filter(filter))),
        Value::PlayersBeingAttacked => Some("opponent you're attacking".to_string()),
        Value::SpellsCastThisTurnMatching { player, filter, exclude_source } => {
            Some(describe_spell_cast_count_item(player, filter, *exclude_source))
        }
        // "for each spell your opponents have cast this turn" (Delightful
        // Discovery): one spell of the cast history, typed by card type only.
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::SpellsCast {
            player,
            filter,
            from_zone: None,
            from_outside_hand: false,
            exclude_source,
            before_triggering_spell: false,
        }) if matches!(player, PlayerFilter::You | PlayerFilter::Opponent) && {
            let mut rest = filter.clone();
            rest.card_types.clear();
            rest.zone = None;
            rest.stack_kind = None;
            rest == ObjectFilter::default()
        } =>
        {
            Some(describe_spell_cast_count_item(player, filter, *exclude_source))
        }
        // "for each opponent who was dealt damage this turn" (Gnoll War
        // Band): one player of the dealt-damage history.
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersDealtDamage(player)) => {
            match player {
                PlayerFilter::Opponent => Some("opponent who was dealt damage this turn".to_string()),
                PlayerFilter::Any => Some("player who was dealt damage this turn".to_string()),
                _ => None,
            }
        }
        _ => None,
    }
    .or_else(|| {
        crate::runtime_display::describe_turn_history_for_each_basis(
            &repeated_value
                .clone()
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
        )
    })
    .or_else(|| {
        let description = describe_value(repeated_value);
        if let Some(counted) = description.strip_prefix("the number of ") {
            Some(singularize_first_plural_word(counted))
        } else {
            description
                .strip_prefix("the amount of life ")
                .map(|gained| format!("1 life {gained}"))
        }
    })?;
    let item = item
        .strip_prefix("another ")
        .map(|rest| format!("other {rest}"))
        .unwrap_or(item);
    Some((
        format!("{{{multiplier}}}"),
        Some(format!("for each {item}")),
    ))
}

fn describe_compound_for_each_cost_reduction(amount: &Value) -> Option<String> {
    fn collect_clauses(value: &Value, clauses: &mut Vec<(String, String)>) -> Option<()> {
        if let Some((amount, Some(tail))) = describe_for_each_cost_modifier_amount(value) {
            clauses.push((amount, tail));
            return Some(());
        }
        let Value::Add(left, right) = value else {
            return None;
        };
        collect_clauses(left, clauses)?;
        collect_clauses(right, clauses)
    }

    let mut clauses = Vec::new();
    collect_clauses(amount, &mut clauses)?;
    if clauses.len() < 2 {
        return None;
    }

    let (first_amount, first_tail) = &clauses[0];
    let mut line = format!("This spell costs {first_amount} less to cast {first_tail}");
    for (amount, tail) in &clauses[1..] {
        line.push_str(&format!(" and {amount} less to cast {tail}"));
    }
    Some(line)
}

fn describe_cost_modifier_amount(amount: &Value) -> (String, Option<String>) {
    if let Some(rendered) = describe_for_each_cost_modifier_amount(amount) {
        return rendered;
    }
    match amount {
        Value::Min(value, cap) => {
            let (amount_text, tail) = describe_cost_modifier_amount(value);
            let cap_text = match cap.as_ref() {
                Value::Fixed(n) => format!("{{{n}}}"),
                other => format!("{{{}}}", describe_cost_modifier_amount(other).0),
            };
            let cap_sentence = format!(
                "This effect can't reduce the amount of mana this spell costs by more than {cap_text}"
            );
            let tail = match tail {
                Some(tail) => format!("{tail}. {cap_sentence}"),
                None => cap_sentence,
            };
            (amount_text, Some(tail))
        }
        Value::Fixed(n) => (format!("{{{n}}}"), None),
        Value::X => ("{X}".to_string(), None),
        // "where X is the difference" (Shadow of Mortality): the starting
        // life total minus the life total.
        Value::Add(starting, current)
            if matches!(**starting, Value::StartingLifeTotal(PlayerFilter::You))
                && matches!(&**current, Value::Scaled(life, -1)
                    if matches!(**life, Value::LifeTotal(PlayerFilter::You))) =>
        {
            (
                "{X}".to_string(),
                Some(
                    "where X is the difference between your starting life total and your life total"
                        .to_string(),
                ),
            )
        }
        Value::PlayerCounters(player, counter) => {
            let subject = player.description();
            let verb = if *player == PlayerFilter::You {
                "have"
            } else {
                "has"
            };
            (
                "{1}".to_string(),
                Some(format!(
                    "for each {} counter {subject} {verb}",
                    counter.description()
                )),
            )
        }
        Value::PowerOf(_) | Value::ToughnessOf(_) | Value::ManaValueOf(_) => (
            "{X}".to_string(),
            Some(format!("where X is {}", describe_value(amount))),
        ),
        // "{1} less to activate for each color of the creature it targets"
        // (Dragonfire Blade): one generic mana per color of the target.
        Value::ColorsOf(spec)
            if spec.is_target()
                && matches!(spec.base(), crate::target::ChooseSpec::Object(_)) =>
        {
            let noun = match spec.base() {
                crate::target::ChooseSpec::Object(filter) => {
                    let description = filter.description();
                    description
                        .strip_prefix("a ")
                        .or_else(|| description.strip_prefix("an "))
                        .unwrap_or(&description)
                        .to_string()
                }
                _ => "permanent".to_string(),
            };
            (
                "{1}".to_string(),
                Some(format!("for each color of the {noun} it targets")),
            )
        }
        Value::Count(filter) => {
            if let Some(tail) = describe_dynamic_count_cost_tail(filter) {
                ("{X}".to_string(), Some(tail))
            } else {
                (
                    "{1}".to_string(),
                    Some(if is_source_exiled_count_filter(filter) {
                        "for each card exiled this way".to_string()
                    } else {
                        format!("for each {}", describe_cost_count_filter(filter))
                    }),
                )
            }
        }
        Value::CountScaled(filter, multiplier) => (
            format!("{{{multiplier}}}"),
            Some(if is_source_exiled_count_filter(filter) {
                "for each card exiled this way".to_string()
            } else {
                format!("for each {}", describe_cost_count_filter(filter))
            }),
        ),
        Value::GreatestCount(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the greatest number of {}",
                describe_greatest_count_cost_filter(filter)
            )),
        ),
        Value::LeastCount(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the fewest number of {}",
                describe_greatest_count_cost_filter(filter)
            )),
        ),
        Value::GreatestSharedCreatureTypeCount(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the greatest number of {} that have a creature type in common",
                describe_greatest_count_cost_filter(filter)
            )),
        ),
        Value::BasicLandTypesAmong(filter) => (
            "{1}".to_string(),
            Some(format!(
                "for each basic land type among {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::CreatureTypesAmong(filter) => (
            "{1}".to_string(),
            Some(format!(
                "for each creature type among {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::CardTypesAmong(filter) => (
            "{1}".to_string(),
            Some(format!(
                "for each card type among {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::PermanentTypesAmong(filter) => (
            "{1}".to_string(),
            Some(format!(
                "for each permanent type among {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::ColorsAmong(filter) => (
            "{1}".to_string(),
            Some(format!(
                "for each color among {}",
                describe_colors_among_scope(filter)
            )),
        ),
        Value::CreaturesDiedThisTurn => (
            "{1}".to_string(),
            Some("for each creature that died this turn".to_string()),
        ),
        Value::Add(_, _) if scaled_creatures_died_this_turn(amount).is_some() => {
            let multiplier = scaled_creatures_died_this_turn(amount)
                .expect("checked is_some above for scaled creatures-died count");
            (
                format!("{{{multiplier}}}"),
                Some("for each creature that died this turn".to_string()),
            )
        }
        Value::Add(_, _) if scaled_basic_land_type_count(amount).is_some() => {
            let (multiplier, filter) = scaled_basic_land_type_count(amount)
                .expect("checked is_some above for scaled basic land type count");
            (
                format!("{{{multiplier}}}"),
                Some(format!(
                    "for each basic land type among {}",
                    describe_types_among_scope(filter)
                )),
            )
        }
        Value::TotalPower(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the total power of {}",
                filter.description()
            )),
        ),
        Value::TotalToughness(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the total toughness of {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::TotalManaValue(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the total mana value of {}",
                filter.description()
            )),
        ),
        Value::GreatestPower(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the greatest power among {}",
                describe_types_among_scope(filter)
            )),
        ),
        Value::GreatestToughness(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the greatest toughness among {}",
                filter.description()
            )),
        ),
        Value::GreatestManaValue(filter) => {
            let tail = if is_owned_commander_battlefield_or_command_zone_filter(filter) {
                "where X is the greatest mana value of a commander you own on the battlefield or in the command zone"
                    .to_string()
            } else {
                format!(
                    "where X is the greatest mana value among {}",
                    filter.description()
                )
            };
            ("{X}".to_string(), Some(tail))
        }
        Value::LeastPower(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the least power among {}",
                filter.description()
            )),
        ),
        Value::LeastToughness(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the lowest toughness among {}",
                filter.description()
            )),
        ),
        Value::LeastManaValue(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the lowest mana value among {}",
                filter.description()
            )),
        ),
        Value::DistinctNames(filter) => {
            let named = filter.without_distinct_names();
            let basis = if filter.distinct_names {
                // A count names its objects in the plural: "the number of
                // differently named lands you control" (Astute Terraformer).
                format!(
                    "differently named {}",
                    crate::static_abilities::pluralized_subject_text(&named)
                )
            } else {
                format!("different names among {}", named.description())
            };
            ("{X}".to_owned(), Some(format!("where X is the number of {basis}")))
        }
        Value::UnlockedDoorsAmong(filter) if filter.distinct_names => (
            "{X}".to_string(),
            Some(format!("where X is the number of different names among unlocked doors of {}", filter.without_distinct_names().description())),
        ),
        Value::UnlockedDoorsAmong(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the number of unlocked doors among {}",
                filter.description()
            )),
        ),
        Value::DistinctManaValues(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the number of different mana values among {}",
                filter.description()
            )),
        ),
        Value::DistinctPowers(filter) => (
            "{X}".to_string(),
            Some(format!(
                "where X is the number of different powers among {}",
                filter.description()
            )),
        ),
        Value::PartySize(player) => {
            let owner = match player {
                PlayerFilter::You => "your",
                PlayerFilter::Opponent => "an opponent's",
                _ => "a player's",
            };
            (
                "{1}".to_string(),
                Some(format!("for each creature in {owner} party")),
            )
        }
        Value::Devotion { player, color } => {
            let owner = match player {
                PlayerFilter::You => "your".to_string(),
                PlayerFilter::Opponent => "an opponent's".to_string(),
                _ => format!("{}'s", describe_player_filter_for_spell_target(player)),
            };
            (
                "{X}".to_string(),
                Some(format!(
                    "where X is {owner} devotion to {}",
                    match color {
                        Color::White => "white",
                        Color::Blue => "blue",
                        Color::Black => "black",
                        Color::Red => "red",
                        Color::Green => "green",
                    }
                )),
            )
        }
        // "{1} less to cast for each 1 life your opponents have lost this
        // turn" (Bloodsoaked Insight).
        Value::LifeLostThisTurn(PlayerFilter::Opponent) => (
            "{1}".to_string(),
            Some("for each 1 life your opponents have lost this turn".to_string()),
        ),
        Value::LifeLostThisTurn(PlayerFilter::You) => (
            "{1}".to_string(),
            Some("for each 1 life you've lost this turn".to_string()),
        ),
        Value::LifeGainedThisTurn(player) => {
            let phrase = match player {
                PlayerFilter::You => "the amount of life you gained this turn".to_string(),
                PlayerFilter::Opponent => {
                    "the amount of life your opponents gained this turn".to_string()
                }
                _ => format!(
                    "the amount of life {} gained this turn",
                    describe_player_filter_for_spell_target(player)
                ),
            };
            ("{X}".to_string(), Some(format!("where X is {phrase}")))
        }
        Value::NoncombatDamageDealtToPlayersThisTurn(player) => {
            let phrase = match player {
                PlayerFilter::You => {
                    "the total amount of noncombat damage dealt to you this turn".to_string()
                }
                PlayerFilter::Opponent => {
                    "the total amount of noncombat damage dealt to your opponents this turn"
                        .to_string()
                }
                _ => format!(
                    "the total amount of noncombat damage dealt to {} this turn",
                    describe_player_filter_for_spell_target(player)
                ),
            };
            ("{X}".to_string(), Some(format!("where X is {phrase}")))
        }
        Value::DamageDealtToPlayersThisTurn(player) => {
            let phrase = match player {
                PlayerFilter::You => "the damage already dealt to you this turn".to_string(),
                PlayerFilter::Opponent => {
                    "the damage already dealt to your opponents this turn".to_string()
                }
                PlayerFilter::Target(_) => {
                    "the damage already dealt to that player this turn".to_string()
                }
                _ => format!(
                    "the damage already dealt to {} this turn",
                    describe_player_filter_for_spell_target(player)
                ),
            };
            ("{X}".to_string(), Some(format!("where X is {phrase}")))
        }
        Value::NoncombatDamageDealtBySourcesControlledThisTurn { player, colors } => {
            let source = match (player, colors) {
                (PlayerFilter::You, Some(colors))
                    if colors.contains(crate::color::Color::Red) && colors.count() == 1 =>
                {
                    "red sources you controlled"
                }
                (PlayerFilter::You, _) => "sources you controlled",
                (PlayerFilter::Opponent, _) => "sources your opponents controlled",
                _ => "matching sources",
            };
            (
                "{X}".to_string(),
                Some(format!(
                    "where X is the total amount of noncombat damage {source} dealt this turn"
                )),
            )
        }
        Value::LandsEnteredBattlefieldThisTurn(player) => {
            let phrase = match player {
                PlayerFilter::You => {
                    "the number of lands that entered the battlefield under your control this turn"
                        .to_string()
                }
                PlayerFilter::Opponent => {
                    "the number of lands that entered the battlefield under opponents' control this turn"
                        .to_string()
                }
                _ => format!(
                    "the number of lands that entered the battlefield under {}'s control this turn",
                    describe_player_filter_for_spell_target(player)
                ),
            };
            ("{X}".to_string(), Some(format!("where X is {phrase}")))
        }
        Value::CountersOnSource(counter_type) => (
            "{1}".to_string(),
            Some(format!(
                "for each {} counter on {this_perm}",
                counter_type.description()
            , this_perm = ironsmith_core::filter_model::this_perm())),
        ),
        Value::CardTypesInGraveyard(player) => {
            let owner = match player {
                PlayerFilter::You => "your",
                PlayerFilter::Opponent => "an opponent's",
                _ => "a player's",
            };
            (
                "{1}".to_string(),
                Some(format!(
                    "for each card type among cards in {owner} graveyard"
                )),
            )
        }
        Value::CommanderCastCount(player) => {
            let subject = match player {
                PlayerFilter::You => "you've cast your commander",
                PlayerFilter::Opponent => "an opponent has cast their commander",
                _ => "that player has cast their commander",
            };
            (
                "{1}".to_string(),
                Some(format!(
                    "for each time {subject} from the command zone this game"
                )),
            )
        }
        Value::SpellsCastThisTurnMatching {
            player,
            filter,
            exclude_source,
        } => (
            "{1}".to_string(),
            Some(describe_spell_cast_count_tail(
                player,
                filter,
                *exclude_source,
            )),
        ),
        Value::Speed(player) => {
            let phrase = match player {
                PlayerFilter::You => "your speed".to_string(),
                PlayerFilter::Opponent => "an opponent's speed".to_string(),
                PlayerFilter::Any => "a player's speed".to_string(),
                _ => "that player's speed".to_string(),
            };
            ("{X}".to_string(), Some(format!("where X is {phrase}")))
        }
        // "This spell costs {1} less to cast for each {E} you've paid or
        // lost this turn" (Blaster Hulk).
        _ if matches!(
            amount.unhinted(),
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayerCountersRemoved {
                player: PlayerFilter::You,
                counter_type: Some(crate::object::CounterType::Energy),
            })
        ) =>
        {
            (
                "{1}".to_string(),
                Some("for each {E} you've paid or lost this turn".to_string()),
            )
        }
        // "costs {1} less to cast for each opponent you have" (undaunted,
        // CR 702.125a).
        Value::CountPlayers(PlayerFilter::Opponent) => {
            ("{1}".to_string(), Some("for each opponent you have".to_string()))
        }
        Value::CountPlayers(PlayerFilter::Any) => {
            ("{1}".to_string(), Some("for each player".to_string()))
        }
        _ => ("{X}".to_string(), None),
    }
}

fn describe_cost_modifier_mana_cost(cost: &ManaCost) -> String {
    cost.to_oracle()
}

fn describe_cost_modifier_condition_prefix(condition: &crate::ConditionExpr) -> String {
    match condition {
        crate::ConditionExpr::YourTurn => "During your turn".to_string(),
        crate::ConditionExpr::Not(inner)
            if matches!(inner.as_ref(), crate::ConditionExpr::YourTurn) =>
        {
            "During turns other than yours".to_string()
        }
        crate::ConditionExpr::SourceIsTapped => format!("As long as {this_perm} is tapped", this_perm = ironsmith_core::filter_model::this_perm()).to_string(),
        crate::ConditionExpr::SourceIsUntapped => {
            format!("As long as {this_perm} is untapped", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
        }
        crate::ConditionExpr::SourceIsEquipped => {
            format!("As long as {this_perm} is equipped", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
        }
        crate::ConditionExpr::SourceIsEnchanted => {
            format!("As long as {this_perm} is enchanted", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
        }
        crate::ConditionExpr::SourceIsMonstrous => {
            format!("As long as {this_perm} is monstrous", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
        }
        crate::ConditionExpr::PlayerCardsInHandOrMore { player, count } => {
            let subject = match player {
                PlayerFilter::You => "you",
                PlayerFilter::Opponent => "an opponent",
                PlayerFilter::Any => "a player",
                _ => "that player",
            };
            let verb = if *player == PlayerFilter::You {
                "have"
            } else {
                "has"
            };
            format!("As long as {subject} {verb} {count} or more cards in hand")
        }
        crate::ConditionExpr::PlayerCardsInHandOrFewer { player, count } => {
            let subject = match player {
                PlayerFilter::You => "you",
                PlayerFilter::Opponent => "an opponent",
                PlayerFilter::Any => "a player",
                _ => "that player",
            };
            let verb = if *player == PlayerFilter::You {
                "have"
            } else {
                "has"
            };
            if *count == 0 {
                return format!("As long as {subject} {verb} no cards in hand");
            }
            format!("As long as {subject} {verb} {count} or fewer cards in hand")
        }
        crate::ConditionExpr::CountComparison {
            display: Some(display),
            ..
        }
        | crate::ConditionExpr::CountParity {
            display: Some(display),
            ..
        } => format!("As long as {display}"),
        // Eminence (The Ur-Dragon): "As long as <this> is in the command zone
        // or on the battlefield" (the eminence ability word, CR 207.2c).
        crate::ConditionExpr::Or(left, right)
            if matches!(
                (left.as_ref(), right.as_ref()),
                (
                    crate::ConditionExpr::SourceIsInZone(Zone::Command),
                    crate::ConditionExpr::SourceIsInZone(Zone::Battlefield)
                ) | (
                    crate::ConditionExpr::SourceIsInZone(Zone::Battlefield),
                    crate::ConditionExpr::SourceIsInZone(Zone::Command)
                )
            ) =>
        {
            format!("As long as {this_src} is in the command zone or on the battlefield", this_src = ironsmith_core::filter_model::this_src()).to_string()
        }
        // "As long as Kaervek's Torch is on the stack, spells that target it
        // cost {2} more to cast."
        crate::ConditionExpr::SourceIsInZone(Zone::Stack) => {
            "As long as this spell is on the stack".to_string()
        }
        _ => "As long as the stated condition is true".to_string(),
    }
}

fn describe_cost_modifier_with_condition(
    body: String,
    condition: &Option<crate::ConditionExpr>,
) -> String {
    if let Some(crate::ConditionExpr::SourceChosenOption(option)) = condition {
        let mut chars = option.chars();
        let display_option = chars
            .next()
            .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default();
        return format!("• {display_option} — {}", capitalize_first(&body));
    }
    if let Some(condition) = condition {
        let mut chars = body.chars();
        let body = chars
            .next()
            .map(|first| first.to_lowercase().collect::<String>() + chars.as_str())
            .unwrap_or_default();
        format!(
            "{}, {}",
            describe_cost_modifier_condition_prefix(condition),
            body
        )
    } else {
        body
    }
}

fn cost_modifier_condition_is_active(
    condition: &Option<crate::ConditionExpr>,
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
) -> bool {
    let Some(condition) = condition else {
        return true;
    };
    let Some(source_obj) = game.object(source) else {
        return false;
    };
    let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
        controller: game.controller_of(source_obj),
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
    crate::condition_eval::evaluate_condition_external(game, condition, &eval_ctx)
}

fn is_anywhere_other_than_hand_filter(filter: &ObjectFilter) -> bool {
    const NON_HAND_ORIGIN_ZONES: [Zone; 6] = [
        Zone::Library,
        Zone::Battlefield,
        Zone::Graveyard,
        Zone::Exile,
        Zone::Command,
        Zone::OutsideGame,
    ];

    filter.zone.is_none()
        && filter.any_of.len() == NON_HAND_ORIGIN_ZONES.len() + 1
        && NON_HAND_ORIGIN_ZONES.iter().all(|expected_zone| {
            filter.any_of.iter().any(|branch| {
                let mut stripped = branch.clone();
                let zone = stripped.zone.take();
                zone == Some(*expected_zone) && stripped == ObjectFilter::default()
            })
        })
        && filter.any_of.iter().any(|branch| {
            let mut stripped = branch.clone();
            let zone = stripped.zone.take();
            let owner = stripped.owner.take();
            zone == Some(Zone::Hand)
                && owner == Some(PlayerFilter::NotYou)
                && stripped == ObjectFilter::default()
        })
}

/// The singular subject of "The first <spell> you cast each turn": a union
/// of card types reads "instant or sorcery spell" once it names one spell.
fn describe_single_spell_filter(filter: &ObjectFilter) -> String {
    let subject = describe_spell_filter(filter).replacen("spells", "spell", 1);
    if filter.card_types.len() >= 2 {
        subject.replacen(" and ", " or ", 1)
    } else {
        subject
    }
}

pub(super) fn describe_spell_filter(filter: &ObjectFilter) -> String {
    // A disjunction of otherwise-unqualified spell origins shares the outer
    // spell characteristics and caster. Render those facts once.
    if filter.zone.is_none() && !filter.any_of.is_empty() {
        let origins: Option<Vec<String>> = filter
            .any_of
            .iter()
            .map(|branch| {
                let zone = branch.zone?;
                if *branch != ObjectFilter::spell().in_zone(zone) {
                    return None;
                }
                let zone = match zone {
                    Zone::Graveyard => "graveyards",
                    Zone::Exile => "exile",
                    Zone::Hand => "hands",
                    Zone::Library => "libraries",
                    Zone::Command => "the command zone",
                    Zone::Battlefield => "the battlefield",
                    Zone::Ante => "ante",
                    Zone::OutsideGame => "outside the game",
                    Zone::Stack => return None,
                };
                Some(format!("from {zone}"))
            })
            .collect();
        if let Some(origins) = origins {
            let mut common = filter.clone();
            common.any_of.clear();
            return format!(
                "{} {}",
                describe_spell_filter(&common),
                join_with_or(&origins)
            );
        }
    }
    if filter
        .ability_markers
        .iter()
        .any(|marker| marker == ironsmith_core::keyword_forms::KICKED)
    {
        let mut base = filter.clone();
        base.ability_markers.retain(|marker| marker != ironsmith_core::keyword_forms::KICKED);
        return format!("kicked {}", describe_spell_filter(&base));
    }
    if filter.source {
        return "this spell".to_string();
    }
    fn is_permanent_card_type_set(types: &[CardType]) -> bool {
        types.len() == 6
            && types.contains(&CardType::Artifact)
            && types.contains(&CardType::Creature)
            && types.contains(&CardType::Enchantment)
            && types.contains(&CardType::Land)
            && types.contains(&CardType::Planeswalker)
            && types.contains(&CardType::Battle)
    }

    let authored_permanent_with_adventure = is_permanent_card_type_set(&filter.card_types)
        && filter.subtypes.as_slice() == [Subtype::Adventure];
    let mut qualifiers = Vec::<String>::new();
    // "Face-down creature spells you cast cost {1} less" (Dream Chisel).
    if filter.face_down == Some(true) {
        qualifiers.push("face-down".to_string());
    }
    for supertype in &filter.supertypes {
        qualifiers.push(supertype.to_string());
    }
    if filter.historic {
        qualifiers.push("historic".to_string());
    }
    if filter.nonhistoric {
        qualifiers.push("nonhistoric".to_string());
    }
    if filter.multicolored {
        qualifiers.push("multicolored".to_string());
    }
    if filter.monocolored {
        qualifiers.push("monocolored".to_string());
    }
    if filter.colorless {
        qualifiers.push("colorless".to_string());
    }
    if let Some(colors) = filter.colors {
        let color_text = describe_colors(colors);
        if !color_text.is_empty() {
            qualifiers.push(color_text);
        }
    }
    for card_type in &filter.excluded_card_types {
        qualifiers.push(format!("non{}", describe_card_type(*card_type)));
    }
    for subtype in &filter.excluded_subtypes {
        qualifiers.push(format!("non-{subtype}"));
    }
    if !filter.subtypes.is_empty() && !authored_permanent_with_adventure {
        let subtypes = filter
            .subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>();
        qualifiers.push(join_with_and(&subtypes));
    }
    if !filter.card_types.is_empty() {
        if is_permanent_card_type_set(&filter.card_types) {
            qualifiers.push("permanent".to_string());
        } else {
            let types = filter
                .card_types
                .iter()
                .map(|card_type| describe_card_type(*card_type).to_string())
                .collect::<Vec<_>>();
            qualifiers.push(join_with_and(&types));
        }
    }

    if filter.is_commander {
        qualifiers.push("commander".to_string());
    }
    let mut description = if qualifiers.is_empty() {
        "spells".to_string()
    } else {
        format!("{} spells", qualifiers.join(" "))
    };
    // "other Sphinx spells you cast" (The Ur-Sphinx).
    if filter.other {
        description = format!("other {description}");
    }
    let keyword_labels = filter
        .static_abilities
        .iter()
        .filter_map(|ability| match ability {
            StaticAbilityId::Flash => Some("flash"),
            StaticAbilityId::Flying => Some("flying"),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !keyword_labels.is_empty() {
        description.push_str(" with ");
        description.push_str(&keyword_labels.join(" and "));
    }
    if filter.name.as_deref() == Some("{chosen name}") {
        description.push_str(" with the chosen name");
    }
    match filter.cast_by.as_ref() {
        Some(PlayerFilter::You) => description.push_str(" you cast"),
        Some(PlayerFilter::Opponent) => description.push_str(" your opponents cast"),
        Some(PlayerFilter::TaggedPlayer(tag)) if tag.as_str() == "enchanted" => {
            description.push_str(" enchanted player casts")
        }
        _ => {}
    }
    if authored_permanent_with_adventure {
        description.push_str(" that have an Adventure");
    }
    if filter.chosen_creature_type || filter.chosen_card_type {
        description.push_str(" of the chosen type");
    }
    if matches!(filter.owner, Some(PlayerFilter::NotYou)) {
        if matches!(filter.cast_by, Some(PlayerFilter::You)) {
            description.push_str(" but don't own");
        } else {
            description.push_str(" you don't own");
        }
    }
    if filter.shares_creature_type_with_source {
        description.push_str(" that share a creature type with this creature");
    }
    for constraint in &filter.tagged_constraints {
        match constraint.relation {
            TaggedOpbjectRelation::SharesCardType => {
                if constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG {
                    description.push_str(" that share a card type with the exiled card");
                } else {
                    description.push_str(" that share a card type with that object");
                }
            }
            TaggedOpbjectRelation::SharesColorWithTagged => {
                if constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG {
                    description.push_str(" that share a color with the exiled card");
                } else {
                    description.push_str(" that share a color with that object");
                }
            }
            TaggedOpbjectRelation::SharesSubtypeWithTagged => {
                description.push_str(" that share a creature type with that object");
            }
            TaggedOpbjectRelation::SharesSubtypeWithEachTagged => {
                description
                    .push_str(" that share a creature type with each creature tapped this way");
            }
            _ => {}
        }
    }
    if is_anywhere_other_than_hand_filter(filter) {
        description.push_str(" from anywhere other than your hand");
    } else if let Some(zone_suffix) = match filter.zone {
        Some(Zone::Hand) => Some(match filter.owner.as_ref() {
            Some(PlayerFilter::You) => "from your hand".to_string(),
            Some(owner) => format!("from {} hand", owner.description()),
            None => "from your hand".to_string(),
        }),
        Some(Zone::Graveyard) => Some(match filter.owner.as_ref() {
            Some(PlayerFilter::You) => "from your graveyard".to_string(),
            Some(owner) => format!("from {} graveyard", owner.description()),
            None => "from a graveyard".to_string(),
        }),
        Some(Zone::Exile) => Some(match filter.owner.as_ref() {
            Some(PlayerFilter::You) => "from exile you own".to_string(),
            Some(owner) => format!("from exile {}", owner.description()),
            None => "from exile".to_string(),
        }),
        Some(Zone::Library) => Some(match filter.owner.as_ref() {
            Some(PlayerFilter::You) => "from your library".to_string(),
            Some(owner) => format!("from {} library", owner.description()),
            None => "from a library".to_string(),
        }),
        Some(Zone::Command) => Some("from the command zone".to_string()),
        _ => None,
    } {
        description.push(' ');
        description.push_str(&zone_suffix);
    }
    if let Some(power) = &filter.power {
        description.push_str(" with power ");
        description.push_str(&describe_comparison(power));
    }
    if let Some(toughness) = &filter.toughness {
        description.push_str(" with toughness ");
        description.push_str(&describe_comparison(toughness));
    }
    // "with toughness greater than their power" (Doran, Besieged by Time).
    match filter.power_toughness_relation {
        Some(crate::filter::PowerToughnessRelation::ToughnessGreaterThanPower) => {
            description.push_str(" with toughness greater than their power");
        }
        Some(crate::filter::PowerToughnessRelation::PowerGreaterThanToughness) => {
            description.push_str(" with power greater than their toughness");
        }
        Some(crate::filter::PowerToughnessRelation::NotEqual) => {
            description.push_str(" with power and toughness that aren't equal");
        }
        None => {}
    }
    if let Some(mana_value) = &filter.mana_value {
        description.push_str(" with mana value ");
        description.push_str(&describe_comparison(mana_value));
    }
    if filter.has_x_in_cost {
        description.push_str(" with {X} in its mana cost");
    }
    let mut target_descriptions = Vec::new();
    if let Some(player_filter) = &filter.targets_player {
        target_descriptions.push(describe_player_filter_for_spell_target(player_filter));
    }
    if let Some(object_filter) = &filter.targets_object {
        target_descriptions.push(object_filter.description());
    }
    if !target_descriptions.is_empty() {
        description.push_str(" that target ");
        if filter.targets_any_of {
            description.push_str(&join_with_or(&target_descriptions));
        } else {
            description.push_str(&join_with_and(&target_descriptions));
        }
    }
    if let Some(kind) = filter.alternative_cast {
        description.push_str(" with ");
        description.push_str(describe_alternative_cast_kind(kind));
    }

    description
}

fn describe_alternative_cost_subject(filter: &ObjectFilter) -> Option<String> {
    let kind = filter.alternative_cast?;
    if !matches!(
        kind,
        AlternativeCastKind::Blitz
            | AlternativeCastKind::Dash
            | AlternativeCastKind::Flashback
            | AlternativeCastKind::JumpStart
            | AlternativeCastKind::Escape
            | AlternativeCastKind::Madness
            | AlternativeCastKind::Miracle
            | AlternativeCastKind::Suspend
            | AlternativeCastKind::Foretell
    ) || !filter.card_types.is_empty()
        || !filter.excluded_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || filter.colors.is_some()
        || filter.required_colors.is_some()
        || filter.sticker.is_some()
        || filter.power.is_some()
        || filter.toughness.is_some()
        || filter.mana_value.is_some()
        || filter.targets_player.is_some()
        || filter.targets_object.is_some()
    {
        return None;
    }

    let subject = match kind {
        AlternativeCastKind::Blitz => "Blitz",
        AlternativeCastKind::Dash => "Dash",
        AlternativeCastKind::Flashback => "Flashback",
        AlternativeCastKind::JumpStart => "Jump-start",
        AlternativeCastKind::Escape => "Escape",
        AlternativeCastKind::Madness => "Madness",
        AlternativeCastKind::Miracle => "Miracle",
        AlternativeCastKind::Suspend => "Suspend",
        AlternativeCastKind::Foretell => "Foretell",
    };

    match filter.cast_by.as_ref() {
        Some(PlayerFilter::You) => Some(format!("{subject} costs you pay")),
        Some(PlayerFilter::Opponent) => Some(format!("{subject} costs your opponents pay")),
        None | Some(PlayerFilter::Any) => Some(format!("{subject} costs")),
        _ => None,
    }
}

/// Affinity for artifacts - This spell costs {1} less to cast for each artifact you control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AffinityForArtifacts;

impl StaticAbilityKind for AffinityForArtifacts {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AffinityForArtifacts
    }

    fn display(&self) -> String {
        "Affinity for artifacts".to_string()
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn has_affinity(&self) -> bool {
        true
    }
}

/// Delve - Each card you exile from your graveyard while casting this spell pays for {1}.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Delve;

impl StaticAbilityKind for Delve {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Delve
    }

    fn display(&self) -> String {
        "Delve".to_string()
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn has_delve(&self) -> bool {
        true
    }
}

/// Convoke - Your creatures can help cast this spell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Convoke;

impl StaticAbilityKind for Convoke {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Convoke
    }

    fn display(&self) -> String {
        "Convoke".to_string()
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn has_convoke(&self) -> bool {
        true
    }
}

/// Improvise - Your artifacts can help cast this spell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Improvise;

impl StaticAbilityKind for Improvise {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Improvise
    }

    fn display(&self) -> String {
        "Improvise".to_string()
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn has_improvise(&self) -> bool {
        true
    }
}

/// One cast-origin branch of a cost-reduction union: a spell filter that only
/// names the zone the spell was cast from ("from your graveyard").
fn cost_reduction_cast_origin_phrase(branch: &ObjectFilter) -> Option<&'static str> {
    let mut rest = branch.clone();
    let zone = rest.zone.take()?;
    let owner = rest.owner.take();
    rest.stack_kind = None;
    if rest != ObjectFilter::default() {
        return None;
    }
    match (zone, owner) {
        (Zone::Graveyard, Some(PlayerFilter::You)) => Some("from your graveyard"),
        (Zone::Hand, Some(PlayerFilter::You)) => Some("from your hand"),
        (Zone::Library, Some(PlayerFilter::You)) => Some("from your library"),
        (Zone::Exile, None) => Some("from exile"),
        _ => None,
    }
}

/// Cost reduction: "Spells cost {N} less to cast"
#[derive(Debug, Clone, PartialEq)]
pub struct CostReduction {
    pub filter: ObjectFilter,
    pub reduction: Value,
    pub condition: Option<crate::ConditionExpr>,
    pub per_target: bool,
    pub characteristic_intersection:
        Option<ironsmith_core::CostReductionCharacteristicIntersection>,
}

impl CostReduction {
    pub fn new(filter: ObjectFilter, reduction: Value) -> Self {
        Self {
            filter,
            reduction,
            condition: None,
            per_target: false,
            characteristic_intersection: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }

    pub fn with_characteristic_intersection(
        mut self,
        intersection: ironsmith_core::CostReductionCharacteristicIntersection,
    ) -> Self {
        self.characteristic_intersection = Some(intersection);
        self
    }
}

impl StaticAbilityKind for CostReduction {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostReduction
    }

    fn display(&self) -> String {
        let (amount_text, tail) = describe_cost_modifier_amount(&self.reduction);
        if let Some(subject) = describe_alternative_cost_subject(&self.filter) {
            let mut line = format!("{subject} cost {amount_text} less");
            if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            }
            return describe_cost_modifier_with_condition(line, &self.condition);
        }
        if self.filter.first_spell_cast_each_turn
            && self.characteristic_intersection.is_none()
            && !self.per_target
            && matches!(
                self.condition.as_ref(),
                None | Some(crate::ConditionExpr::YourTurn)
            )
        {
            let mut base = self.filter.clone();
            base.first_spell_cast_each_turn = false;
            let subject = describe_single_spell_filter(&base);
            let turn_window = if self.condition.is_some() {
                "during each of your turns"
            } else {
                "each turn"
            };
            let mut line =
                format!("The first {subject} {turn_window} costs {amount_text} less to cast");
            if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            }
            return line;
        }
        if let Some(ordinal) = self.filter.spell_cast_ordinal_each_turn
            && self.characteristic_intersection.is_none()
            && !self.per_target
            && self.condition.is_none()
        {
            let mut base = self.filter.clone();
            base.spell_cast_ordinal_each_turn = None;
            let subject = describe_spell_filter(&base).replacen("spells", "spell", 1);
            let ordinal = match ordinal {
                1 => "first".to_string(),
                2 => "second".to_string(),
                3 => "third".to_string(),
                other => format!("{other}th"),
            };
            let mut line =
                format!("The {ordinal} {subject} each turn costs {amount_text} less to cast");
            if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            }
            return line;
        }
        if self
            .filter
            .has_trailing_candidate_ability_condition_surface()
            && self.condition.is_none()
            && !self.filter.ability_markers.is_empty()
            && self.filter.static_abilities.is_empty()
            && self.filter.excluded_static_abilities.is_empty()
            && self.filter.excluded_ability_markers.is_empty()
            && self.characteristic_intersection.is_none()
            && !self.per_target
            && tail.is_none()
        {
            let mut base = self.filter.clone();
            let abilities = std::mem::take(&mut base.ability_markers);
            base.set_trailing_candidate_ability_condition_surface(false);
            let subject = describe_spell_filter(&base)
                .to_ascii_lowercase()
                .replacen("spells", "spell", 1);
            return format!(
                "Each {subject} costs {amount_text} less to cast if it has {}",
                abilities.join(" or ")
            );
        }
        // "Spells you cast from your graveyard or from exile cost {2} less to
        // cast": a union whose branches differ only by the cast-origin zone.
        if self.condition.is_none()
            && self.characteristic_intersection.is_none()
            && !self.per_target
            && tail.is_none()
            && self.filter.any_of.len() >= 2
            && let Some(origins) = self
                .filter
                .any_of
                .iter()
                .map(cost_reduction_cast_origin_phrase)
                .collect::<Option<Vec<_>>>()
        {
            let mut base = self.filter.clone();
            base.any_of.clear();
            let subject = describe_spell_filter(&base);
            let origins = match origins.as_slice() {
                [first, second] => format!("{first} or {second}"),
                [init @ .., last] => format!("{}, or {last}", init.join(", ")),
                [] => return format!("{subject} cost {amount_text} less to cast"),
            };
            return format!("{subject} {origins} cost {amount_text} less to cast");
        }
        // "Each spell you cast that's red or green costs {1} less to cast"
        // (Goblin Anarchomancer): a color disjunction with no other spell
        // qualifier reads as a relative clause on one spell.
        if self.condition.is_none()
            && self.characteristic_intersection.is_none()
            && !self.per_target
            && tail.is_none()
            && let Some(colors) = self.filter.colors
            && colors.count() >= 2
            && self.filter.union_surface.relative_characteristic_list()
            && matches!(self.filter.cast_by, Some(PlayerFilter::You))
            && {
                let mut rest = self.filter.clone();
                rest.colors = None;
                describe_spell_filter(&rest) == "spells you cast"
            }
        {
            return format!(
                "Each spell you cast that's {} costs {amount_text} less to cast",
                describe_colors(colors)
            );
        }
        // "Your commander costs {1} less to cast for each time it's been cast
        // from the command zone this game." (Myth Unbound)
        if self.filter.is_commander
            && self.condition.is_none()
            && self.characteristic_intersection.is_none()
            && !self.per_target
        {
            let mut rest = self.filter.clone();
            rest.is_commander = false;
            rest.cast_by = None;
            if rest == ObjectFilter::default() {
                let mut line = format!("Your commander costs {amount_text} less to cast");
                if let Some(tail) = tail {
                    append_cost_modifier_tail(&mut line, &tail);
                }
                return line;
            }
        }
        let mut line = format!(
            "{} cost {} less to cast",
            describe_spell_filter(&self.filter),
            amount_text
        );
        if let Some(intersection) = &self.characteristic_intersection
            && intersection.against_source_chosen_colors
        {
            line.push_str(" for each of the chosen colors it is");
        } else if let Some(intersection) = &self.characteristic_intersection
            && intersection.count_matching_objects
            && intersection.characteristic == crate::ObjectCharacteristic::Name
        {
            let comparison = intersection
                .comparison_surface
                .clone()
                .unwrap_or_else(|| intersection.comparison.description());
            let (noun, location) = match comparison.split_once(" in ") {
                Some((noun, location)) => (noun.to_string(), format!(" in {location}")),
                None => (comparison, String::new()),
            };
            line.push_str(&format!(
                " for each {noun} with the same name as that spell{location}"
            ));
        } else if let Some(intersection) = &self.characteristic_intersection {
            let characteristic = intersection.characteristic.sharing_phrase();
            let characteristic = characteristic.strip_prefix("a ").unwrap_or(&characteristic);
            let comparison = intersection
                .comparison_surface
                .clone()
                .unwrap_or_else(|| intersection.comparison.description());
            line.push_str(&format!(
                " for each {characteristic} they share with {comparison}"
            ));
        } else if self.per_target {
            append_cost_modifier_tail(&mut line, "for each target");
        } else if let Some(tail) = tail {
            append_cost_modifier_tail(&mut line, &tail);
        }
        describe_cost_modifier_with_condition(line, &self.condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_reduction(&self) -> Option<&CostReduction> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }
}

/// Activated-ability cost reduction:
/// "Activated abilities of <objects> cost {N} less to activate."
#[derive(Debug, Clone, PartialEq)]
pub struct ActivatedAbilityCostReduction {
    pub optional: bool,
    pub filter: ObjectFilter,
    pub reduction: u32,
    pub replacement_mana_cost: Option<crate::mana::ManaCost>,
    pub display: Option<String>,
    pub minimum_total_mana: Option<u32>,
    pub per_matching_objects: Option<ObjectFilter>,
    pub per_basic_land_types_among: Option<ObjectFilter>,
    pub multiplier: Option<crate::effect::Value>,
    pub condition: Option<ActivatedAbilityCostCondition>,
    pub static_condition: Option<crate::ConditionExpr>,
}

impl ActivatedAbilityCostReduction {
    pub fn new(filter: ObjectFilter, reduction: u32) -> Self {
        Self {
            optional: false,
            filter,
            reduction,
            replacement_mana_cost: None,
            display: None,
            minimum_total_mana: None,
            per_matching_objects: None,
            per_basic_land_types_among: None,
            multiplier: None,
            condition: None,
            static_condition: None,
        }
    }

    pub fn replacement_mana_cost(
        filter: ObjectFilter,
        replacement_mana_cost: crate::mana::ManaCost,
        display: impl Into<String>,
    ) -> Self {
        Self {
            optional: false,
            filter,
            reduction: 0,
            replacement_mana_cost: Some(replacement_mana_cost),
            display: Some(display.into()),
            minimum_total_mana: None,
            per_matching_objects: None,
            per_basic_land_types_among: None,
            multiplier: None,
            condition: None,
            static_condition: None,
        }
    }

    pub fn with_minimum_total_mana(mut self, minimum_total_mana: u32) -> Self {
        self.minimum_total_mana = Some(minimum_total_mana);
        self
    }

    pub fn with_per_matching_objects(mut self, filter: ObjectFilter) -> Self {
        self.per_matching_objects = Some(filter);
        self
    }

    pub fn with_per_basic_land_types_among(mut self, filter: ObjectFilter) -> Self {
        self.per_basic_land_types_among = Some(filter);
        self
    }

    pub fn with_condition(mut self, condition: ActivatedAbilityCostCondition) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn with_display(mut self, display: impl Into<String>) -> Self {
        self.display = Some(display.into());
        self
    }

    pub fn with_static_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.static_condition = Some(match self.static_condition {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }
}

/// Activated-ability cost increase:
/// "Activated abilities of <objects> cost an additional <cost> to activate."
#[derive(Debug, Clone, PartialEq)]
pub struct ActivatedAbilityCostIncrease {
    pub filter: ObjectFilter,
    pub increase: crate::cost::TotalCost,
    pub activator: Option<PlayerFilter>,
    pub non_mana_only: bool,
    pub condition: Option<crate::ConditionExpr>,
    pub ability_condition: Option<ActivatedAbilityCostCondition>,
    pub display: Option<String>,
}

impl ActivatedAbilityCostIncrease {
    /// An activator-qualified surcharge ("abilities your opponents
    /// activate that target a ...") describes the qualifying ability, not
    /// an exact count or a price per target. Its filter is relative to the
    /// modifier, not the player activating the ability.
    pub(crate) fn targeting_qualifier(&self) -> Option<&ObjectFilter> {
        self.activator.as_ref()?;
        match &self.ability_condition {
            Some(ActivatedAbilityCostCondition::TargetsExactly { count: 1, filter }) => Some(filter),
            _ => None,
        }
    }

    pub fn new(filter: ObjectFilter, increase: crate::cost::TotalCost) -> Self {
        Self {
            filter,
            increase,
            activator: None,
            non_mana_only: false,
            condition: None,
            ability_condition: None,
            display: None,
        }
    }

    pub fn for_activator(
        activator: PlayerFilter,
        increase: crate::cost::TotalCost,
        non_mana_only: bool,
    ) -> Self {
        Self {
            filter: ObjectFilter::default(),
            increase,
            activator: Some(activator),
            non_mana_only,
            condition: None,
            ability_condition: None,
            display: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ActivatedAbilityCostCondition {
    TargetsExactly { count: usize, filter: ObjectFilter },
    /// The ability being activated is an equip ability (CR 702.6), optionally
    /// one with a target matching `targeting`, evaluated relative to the cost
    /// modifier's source ("that target this creature").
    EquipAbility { targeting: Option<ObjectFilter> },
    /// "This ability costs ... less": only the activated ability at
    /// `ability_index` of the source (CR 602.2b); unbound applies to all.
    ThisAbility { ability_index: Option<usize> },
    All(Vec<ActivatedAbilityCostCondition>),
    /// The actual selected activation carries this gameplay keyword.
    Keyword(ironsmith_core::ActivatedAbilityKeyword),
    NonManaAbility,
    LoyaltyAbility,
    /// The activator, relative to the modifier's controller; not source ownership.
    Activator(PlayerFilter),
    /// The activator has activated no other ability with this keyword this
    /// turn ("the first equip ability you activate each turn"); with
    /// `during_your_turn`, only on the activator's own turn.
    FirstKeywordAbilityThisTurn {
        keyword: ironsmith_core::ActivatedAbilityKeyword,
        during_your_turn: bool,
    },
    /// The selected activation is a mana ability.
    ManaAbility,
    /// The activator has activated no ability of a source matching `filter`
    /// earlier this turn.
    FirstActivationOfMatchingSourceThisTurn { filter: ObjectFilter },
    /// The first activation during the activator's turn that targets an
    /// object matching `filter`.
    FirstTargetingActivationDuringYourTurn { filter: ObjectFilter },
    /// The exact name on the original selected activation program.
    Named(String),
}

/// "Activated abilities of a permanent cost {2} less to activate if it's a
/// cycling ability and if you activate it" names the keyword abilities:
/// "Cycling abilities you activate cost {2} less to activate"; another
/// permanent you control: "Exhaust abilities of other permanents you control
/// cost {2} less to activate".
fn keyword_ability_cost_line(line: &str) -> Option<String> {
    let rest = line.strip_prefix("Activated abilities of ")?;
    let (objects, rest) = rest.split_once(" cost ")?;
    let (amount, condition) = rest.split_once(" less to activate if it's a")?;
    let condition = condition.strip_prefix('n').unwrap_or(condition);
    let (keyword, tail) = condition.trim_start().split_once(" ability")?;
    if keyword.contains(' ') || !keyword.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
        return None;
    }
    let keyword = format!("{}{}", keyword[..1].to_ascii_uppercase(), &keyword[1..]);
    match (objects, tail) {
        ("permanent" | "a permanent" | "permanents", " and if you activate it") => {
            Some(format!("{keyword} abilities you activate cost {amount} less to activate"))
        }
        ("another permanent you control" | "other permanents you control", "") => Some(format!(
            "{keyword} abilities of other permanents you control cost {amount} less to activate"
        )),
        _ => None,
    }
}

fn describe_activated_ability_cost_condition(condition: &ActivatedAbilityCostCondition) -> String {
    fn count_word(count: usize) -> String {
        match count {
            0 => "zero".to_string(),
            1 => "one".to_string(),
            2 => "two".to_string(),
            3 => "three".to_string(),
            4 => "four".to_string(),
            5 => "five".to_string(),
            6 => "six".to_string(),
            7 => "seven".to_string(),
            8 => "eight".to_string(),
            9 => "nine".to_string(),
            10 => "ten".to_string(),
            _ => count.to_string(),
        }
    }

    fn pluralize_filter_description(description: &str) -> String {
        let without_article = description
            .strip_prefix("a ")
            .or_else(|| description.strip_prefix("an "))
            .unwrap_or(description);
        let Some((head, tail)) = without_article.split_once(' ') else {
            return format!("{without_article}s");
        };
        format!("{head}s {tail}")
    }

    match condition {
        ActivatedAbilityCostCondition::Keyword(keyword) => {
            let keyword = match keyword {
                ironsmith_core::ActivatedAbilityKeyword::Equip => "equip",
                ironsmith_core::ActivatedAbilityKeyword::PowerUp => "power-up",
                ironsmith_core::ActivatedAbilityKeyword::ClassLevel(level) => {
                    return format!("if it's a level {level} ability");
                }
                ironsmith_core::ActivatedAbilityKeyword::Cycling => "cycling",
                ironsmith_core::ActivatedAbilityKeyword::Ninjutsu => "ninjutsu",
                ironsmith_core::ActivatedAbilityKeyword::Boast => "boast",
                ironsmith_core::ActivatedAbilityKeyword::Exhaust => "exhaust",
                ironsmith_core::ActivatedAbilityKeyword::Craft => "craft",
                ironsmith_core::ActivatedAbilityKeyword::Encore => "encore",
                ironsmith_core::ActivatedAbilityKeyword::Fortify => "fortify",
                ironsmith_core::ActivatedAbilityKeyword::Grouped { family, group, step, rule } => return format!("if it's the {rule:?} ability in family {family}, group {group}, at step {step}"),
            };
            format!("if it's a {keyword} ability")
        }
        ActivatedAbilityCostCondition::Named(label) => format!("if it's named \"{label}\""),
        ActivatedAbilityCostCondition::NonManaAbility => "unless it's a mana ability".into(),
        ActivatedAbilityCostCondition::ManaAbility => "if it's a mana ability".into(),
        ActivatedAbilityCostCondition::FirstActivationOfMatchingSourceThisTurn { filter } => {
            format!(
                "if it's the first activated ability of {} activated this turn",
                filter.description()
            )
        }
        ActivatedAbilityCostCondition::FirstTargetingActivationDuringYourTurn { filter } => {
            format!(
                "if it's the first activated ability activated during your turn that targets {}",
                filter.description()
            )
        }
        ActivatedAbilityCostCondition::LoyaltyAbility => "if it's a loyalty ability".into(),
        ActivatedAbilityCostCondition::FirstKeywordAbilityThisTurn {
            keyword,
            during_your_turn,
        } => {
            let turn = if *during_your_turn { "during your turn" } else { "this turn" };
            let keyword = match keyword {
                ironsmith_core::ActivatedAbilityKeyword::Equip => "equip",
                ironsmith_core::ActivatedAbilityKeyword::PowerUp => "power-up",
                ironsmith_core::ActivatedAbilityKeyword::ClassLevel(_) => "level",
                ironsmith_core::ActivatedAbilityKeyword::Cycling => "cycling",
                ironsmith_core::ActivatedAbilityKeyword::Ninjutsu => "ninjutsu",
                ironsmith_core::ActivatedAbilityKeyword::Boast => "boast",
                ironsmith_core::ActivatedAbilityKeyword::Exhaust => "exhaust",
                ironsmith_core::ActivatedAbilityKeyword::Craft => "craft",
                ironsmith_core::ActivatedAbilityKeyword::Encore => "encore",
                ironsmith_core::ActivatedAbilityKeyword::Fortify => "fortify",
                ironsmith_core::ActivatedAbilityKeyword::Grouped { family, group, step, rule } => return format!("if it's the first {rule:?} ability in family {family}, group {group}, at step {step} activated {turn}"),
            };
            format!("if it's the first {keyword} ability activated {turn}")
        }
        ActivatedAbilityCostCondition::Activator(PlayerFilter::You) => "if you activate it".to_string(),
        ActivatedAbilityCostCondition::Activator(player) => {
            format!("if {} activates it", player.description())
        }
        ActivatedAbilityCostCondition::TargetsExactly { count, filter } => {
            if *count == 1 {
                format!("if it targets {}", filter.description())
            } else {
                format!(
                    "if it targets {} {}",
                    count_word(*count),
                    pluralize_filter_description(&filter.description())
                )
            }
        }
        ActivatedAbilityCostCondition::EquipAbility { targeting: None } => {
            "if it's an equip ability".to_string()
        }
        ActivatedAbilityCostCondition::EquipAbility {
            targeting: Some(filter),
        } => format!("if it's an equip ability that targets {}", filter.description()),
        ActivatedAbilityCostCondition::ThisAbility { .. } => String::new(),
        ActivatedAbilityCostCondition::All(conditions) => conditions.iter()
            .map(describe_activated_ability_cost_condition).filter(|text| !text.is_empty())
            .collect::<Vec<_>>().join(" and "),
    }
}

/// How many abilities with `keyword` `activator` has activated this turn,
/// counted from the turn's activation events (a cycled card has left its
/// zone by then, so the events' ability snapshots carry the keyword).
pub(crate) fn keyword_abilities_activated_this_turn(
    game: &crate::game_state::GameState,
    activator: crate::ids::PlayerId,
    keyword: ironsmith_core::ActivatedAbilityKeyword,
) -> usize {
    game.turn_store
        .turn_history
        .projected_records()
        .filter_map(|record| record.event.downcast::<crate::events::AbilityActivatedEvent>())
        .filter(|event| event.activator == activator)
        .filter(|event| {
            matches!(
                event.activated_ability.as_ref().map(|ability| &ability.kind),
                Some(crate::ability::AbilityKind::Activated(activated))
                    if activated.keyword == Some(keyword)
            )
        })
        .count()
}

/// Whether `condition` holds for activating an ability of `source`.
/// `modifier_source` is the permanent whose static ability carries the
/// condition; `ability` describes the selected activation. New keyword,
/// loyalty, nonmana and activator gates do not match absent facts. Legacy
/// equip/this-ability checks still allow an unbound estimation call.
pub fn activated_ability_cost_condition_is_active_for_activation(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    modifier_source: crate::ids::ObjectId,
    condition: &ActivatedAbilityCostCondition,
    chosen_targets: &[crate::game_state::Target],
    ability: Option<&crate::decision::ActivationCostAbility>,
) -> bool {
    let Some(source_obj) = game.object(source) else {
        return false;
    };
    let controller = game.controller_of(source_obj);
    match condition {
        ActivatedAbilityCostCondition::Named(label) => ability.is_some_and(|facts|
            facts.activation_label.as_deref() == Some(label.as_str())),
        // Kind-scoped prices require facts from the selected activation. An
        // absent context must not grant another ability's discount or tax.
        ActivatedAbilityCostCondition::Keyword(keyword) => {
            ability.is_some_and(|ability| ability.keyword == Some(*keyword))
        }
        ActivatedAbilityCostCondition::NonManaAbility => {
            ability.is_some_and(|ability| !ability.mana_ability)
        }
        ActivatedAbilityCostCondition::ManaAbility => {
            ability.is_some_and(|ability| ability.mana_ability)
        }
        ActivatedAbilityCostCondition::FirstActivationOfMatchingSourceThisTurn { filter } => {
            // Earlier activations this turn are recorded as
            // AbilityActivatedEvents once their costs are paid (CR 602.2), so
            // the activation being priced is never among them.
            let Some(activator) = ability.and_then(|ability| ability.activator) else {
                return false;
            };
            let Some(modifier) = game.object(modifier_source) else {
                return false;
            };
            let context =
                game.filter_context_for(game.controller_of(modifier), Some(modifier_source));
            !game
                .turn_store
                .turn_history
                .projected_records()
                .filter_map(|record| record.event.downcast::<crate::events::AbilityActivatedEvent>())
                .filter(|event| event.activator == activator)
                .any(|event| {
                    event
                        .snapshot
                        .as_ref()
                        .is_some_and(|snapshot| filter.matches_snapshot(snapshot, &context, game))
                })
        }
        ActivatedAbilityCostCondition::FirstTargetingActivationDuringYourTurn { filter } => {
            let Some(activator) = ability.and_then(|ability| ability.activator) else {
                return false;
            };
            if game.turn.active_player != activator {
                return false;
            }
            let Some(modifier) = game.object(modifier_source) else {
                return false;
            };
            let context =
                game.filter_context_for(game.controller_of(modifier), Some(modifier_source));
            let targets_match = |targets: &[crate::game_state::Target]| {
                targets.iter().any(|target| match target {
                    crate::game_state::Target::Object(object_id) => game
                        .object(*object_id)
                        .is_some_and(|object| filter.matches(object, &context, game)),
                    crate::game_state::Target::Player(_) => false,
                })
            };
            // Before targets are chosen the price is only an estimate; it is
            // recomputed once they are (CR 601.2f, 602.2b).
            if !chosen_targets.is_empty() && !targets_match(chosen_targets) {
                return false;
            }
            // Earlier activations this turn are recorded once their costs
            // are paid (CR 602.2), so the priced activation is not among them.
            !game
                .turn_store
                .turn_history
                .projected_records()
                .filter_map(|record| record.event.downcast::<crate::events::AbilityActivatedEvent>())
                .filter(|event| event.activator == activator && !event.is_mana_ability)
                .any(|event| targets_match(&event.targets))
        }
        ActivatedAbilityCostCondition::LoyaltyAbility => {
            ability.is_some_and(|ability| ability.loyalty_ability)
        }
        ActivatedAbilityCostCondition::FirstKeywordAbilityThisTurn {
            keyword,
            during_your_turn,
        } => {
            // "The first equip ability you activate each turn": the
            // activator's earlier activations this turn are recorded as
            // AbilityActivatedEvents once their costs are paid, so the
            // activation being priced is never among them (CR 602.2).
            let Some(activator) = ability.and_then(|ability| ability.activator) else {
                return false;
            };
            if *during_your_turn && game.turn.active_player != activator {
                return false;
            }
            ability.is_some_and(|ability| ability.keyword == Some(*keyword))
                && keyword_abilities_activated_this_turn(game, activator, *keyword) == 0
        }
        ActivatedAbilityCostCondition::Activator(player) => {
            let Some(activator) = ability.and_then(|ability| ability.activator) else {
                return false;
            };
            let Some(modifier) = game.object(modifier_source) else { return false; };
            let context = game.filter_context_for(game.controller_of(modifier), Some(modifier_source));
            crate::filter::player_filter_matches_game(player, activator, game, &context)
        }
        ActivatedAbilityCostCondition::All(conditions) => conditions.iter().all(|condition| {
            activated_ability_cost_condition_is_active_for_activation(
                game, source, modifier_source, condition, chosen_targets, ability,
            )
        }),
        ActivatedAbilityCostCondition::ThisAbility { ability_index } => {
            // Without the priced ability's identity the reduction is assumed
            // to apply, as with the ability-kind conditions.
            match (ability_index, ability.and_then(|ability| ability.ability_index)) {
                (Some(expected), Some(actual)) => expected == &actual,
                _ => true,
            }
        }
        ActivatedAbilityCostCondition::EquipAbility { targeting } => {
            if ability.is_some_and(|ability| !ability.equip) {
                return false;
            }
            let Some(filter) = targeting else {
                return true;
            };
            // Before targets are chosen the price is only an estimate; it is
            // recomputed once they are (CR 601.2f, 602.2b).
            if chosen_targets.is_empty() {
                return true;
            }
            let Some(modifier) = game.object(modifier_source) else {
                return false;
            };
            let modifier_controller = game.controller_of(modifier);
            let filter_ctx = game.filter_context_for(modifier_controller, Some(modifier_source));
            chosen_targets.iter().any(|target| match target {
                crate::game_state::Target::Object(object_id) => game
                    .object(*object_id)
                    .is_some_and(|object| filter.matches(object, &filter_ctx, game)),
                crate::game_state::Target::Player(_) => false,
            })
        }
        ActivatedAbilityCostCondition::TargetsExactly { count, filter } => {
            let opponents = game
                .turn_store
                .turn_order
                .iter()
                .copied()
                .filter(|player_id| *player_id != controller)
                .collect::<Vec<_>>();
            let filter_ctx = crate::filter::FilterContext::new(controller)
                .with_source(source)
                .with_active_player(game.turn.active_player)
                .with_opponents(opponents);
            let matches = chosen_targets
                .iter()
                .filter(|target| match target {
                    crate::game_state::Target::Object(object_id) => game
                        .object(*object_id)
                        .is_some_and(|object| filter.matches(object, &filter_ctx, game)),
                    crate::game_state::Target::Player(_) => false,
                })
                .count();
            matches == *count
        }
    }
}

impl StaticAbilityKind for ActivatedAbilityCostReduction {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ActivatedAbilityCostReduction
    }

    fn display(&self) -> String {
        // An audit always takes the structural reading of the fields below.
        let display = ironsmith_core::semantic_audit::authored(self.display.as_deref());
        let named = if self.replacement_mana_cost.is_none() && self.multiplier.is_none() {
            if let Some(ActivatedAbilityCostCondition::Named(label)) = &self.condition {Some(label)} else {None}
        } else {None};
        let mut line = if let Some(label) = named {
            format!("Activated abilities named \"{label}\" of {} cost {}{{{}}} less to activate", self.filter.description(), if self.optional {"up to "} else {""}, self.reduction)
        } else if let Some(display) = display {
            display.to_string()
        } else if let Some(replacement) = &self.replacement_mana_cost {
            if self.filter == ObjectFilter::source() {
                // An empty replacement cost is the whole mana cost waived.
                let replacement = replacement.to_oracle();
                format!(
                    "You may pay {} rather than pay this ability's mana cost",
                    if replacement.is_empty() { "{0}" } else { replacement.as_str() }
                )
            } else {
                format!(
                    "You may pay {} rather than pay activated ability costs of {}",
                    replacement.to_oracle(),
                    self.filter.description()
                )
            }
        } else if self.filter == ObjectFilter::source()
            && let Some(multiplier) = &self.multiplier
            && self.per_matching_objects.is_none()
            && self.per_basic_land_types_among.is_none()
        {
            // The reduction scales with a counted value: "{1} less ... for
            // each +1/+1 counter on creatures you control", "{X} less ...,
            // where X is the number of differently named lands you control".
            let (amount, tail) = describe_cost_modifier_amount(multiplier);
            // No dedicated phrasing: the value itself names X.
            let tail = match tail {
                None if amount == "{X}" => Some(format!("where X is {}", describe_value(multiplier))),
                tail => tail,
            };
            let amount = if self.reduction == 1 {
                amount
            } else {
                format!("{{{}}}", self.reduction)
            };
            let mut line = format!(
                "This ability costs {}{amount} less to activate",
                if self.optional { "up to " } else { "" }
            );
            if let Some(tail) = tail {
                if tail.starts_with("where ") {
                    line.push_str(", ");
                } else {
                    line.push(' ');
                }
                line.push_str(&tail);
            }
            line
        } else if self.filter == ObjectFilter::source() {
            format!("This ability costs {}{{{}}} less to activate", if self.optional { "up to " } else { "" }, self.reduction)
        } else if self.multiplier.is_none() {
            format!(
                "Activated abilities of {} cost {}{{{}}} less to activate",
                self.filter.description(),
                if self.optional { "up to " } else { "" },
                self.reduction
            )
        } else {
            // A set of objects reads in the plural ("Activated abilities of
            // creatures you control"), as in the cost-increase reading below.
            let subject = super::continuous::grant_subject_with_set_quantifier(
                &self.filter,
                self.filter.set_quantifier_surface(),
            )
            .0;
            let subject = subject.strip_prefix("All ").unwrap_or(&subject).to_string();
            // "{X} less to activate, where X is Agatha's power": a scaled
            // reduction reads its multiplier, as the source-only branch does.
            let (amount, tail) = match &self.multiplier {
                Some(multiplier) => {
                    let (amount, tail) = describe_cost_modifier_amount(multiplier);
                    let tail = match tail {
                        None if amount == "{X}" => {
                            Some(format!("where X is {}", describe_value(multiplier)))
                        }
                        tail => tail,
                    };
                    let amount =
                        if self.reduction == 1 { amount } else { format!("{{{}}}", self.reduction) };
                    (amount, tail)
                }
                None => (format!("{{{}}}", self.reduction), None),
            };
            let mut line = format!(
                "Activated abilities of {subject} cost {}{amount} less to activate",
                if self.optional { "up to " } else { "" },
            );
            if let Some(tail) = tail {
                line.push_str(if tail.starts_with("where ") { ", " } else { " " });
                line.push_str(&tail);
            }
            line
        };
        if let Some(filter) = &self.per_matching_objects {
            // "for each other artifact you control": the counted set is a
            // quantified noun phrase, with no article of its own.
            line.push_str(&format!(" for each {}", filter.quantified_description()));
        } else if let Some(filter) = &self.per_basic_land_types_among {
            line.push_str(&format!(
                " for each basic land type among {}",
                describe_types_among_scope(filter)
            ));
        }
        // An authored display already states the equip-ability scope
        // ("Equip abilities you activate that target ...").
        if let Some(condition) = &self.condition
            && display.is_none()
            && !matches!(condition, ActivatedAbilityCostCondition::ThisAbility { .. })
            && !(named.is_some() && matches!(condition,ActivatedAbilityCostCondition::Named(_)))
        {
            line.push(' ');
            line.push_str(&describe_activated_ability_cost_condition(condition));
        }
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && let Some(keyworded) = keyword_ability_cost_line(&line)
        {
            line = keyworded;
        }
        // "Abilities you activate that aren't mana abilities cost {2} less
        // to activate" (Zirda): every activated ability, gated on its
        // activator and on not being a mana ability.
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && !self.optional
            && self.filter == ObjectFilter::default()
            && self.replacement_mana_cost.is_none()
            && self.per_matching_objects.is_none()
            && self.per_basic_land_types_among.is_none()
            && self.multiplier.is_none()
            && let Some(ActivatedAbilityCostCondition::All(conditions)) = &self.condition
            && let [
                ActivatedAbilityCostCondition::Activator(PlayerFilter::You),
                ActivatedAbilityCostCondition::NonManaAbility,
            ] = conditions.as_slice()
        {
            line = format!(
                "Abilities you activate that aren't mana abilities cost {{{}}} less to activate",
                self.reduction
            );
        }
        // "Equip abilities you activate cost {1} less to activate" (Bureau
        // Headmaster, Nahiri); "Equip costs you pay cost {1} less" (Auriok
        // Steelshaper) when the filter retains that authored head.
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && !self.optional
            && self.replacement_mana_cost.is_none()
            && self.per_matching_objects.is_none()
            && self.per_basic_land_types_among.is_none()
            && self.multiplier.is_none()
            && let Some(ActivatedAbilityCostCondition::EquipAbility { targeting }) = &self.condition
            && self.filter.controller == Some(PlayerFilter::You)
            && {
                let mut rest = self.filter.clone();
                rest.controller = None;
                rest == ObjectFilter::default()
            }
        {
            line = if let Some(target) = targeting {
                // "Equip abilities you activate that target this creature
                // cost {2} less to activate" (Cloud, Planet's Champion).
                format!(
                    "Equip abilities you activate that target {} cost {{{}}} less to activate",
                    target.description(),
                    self.reduction
                )
            } else if self.filter.has_equip_costs_paid_surface() {
                format!("Equip costs you pay cost {{{}}} less", self.reduction)
            } else {
                format!(
                    "Equip abilities you activate cost {{{}}} less to activate",
                    self.reduction
                )
            };
        }
        if let Some(minimum) = self.minimum_total_mana
            && minimum == 1
            && !line
                .to_ascii_lowercase()
                .contains("this effect can't reduce the mana")
        {
            line.push_str(". This effect can't reduce the mana in that cost to less than one mana");
        }
        describe_cost_modifier_with_condition(line, &self.static_condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(
            self.clone().with_static_condition(condition),
        ))
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.static_condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.static_condition.is_some()
    }

    fn activated_ability_cost_reduction(&self) -> Option<&ActivatedAbilityCostReduction> {
        Some(self)
    }
}

impl StaticAbilityKind for ActivatedAbilityCostIncrease {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ActivatedAbilityCostIncrease
    }

    fn display(&self) -> String {
        // An audit always takes the structural reading below.
        if let Some(display) = ironsmith_core::semantic_audit::authored(self.display.as_deref()) {
            return describe_cost_modifier_with_condition(display.to_string(), &self.condition);
        }

        // "Planeswalkers' loyalty abilities you activate cost an additional
        // [+1] to activate" (Carth the Lion): a loyalty counter put on the
        // source is the loyalty-cost symbol (CR 606.4), and the you-activate
        // loyalty-ability subset names the abilities possessively.
        if let Some(ActivatedAbilityCostCondition::All(conditions)) = &self.ability_condition
            && conditions.len() == 2
            && conditions.contains(&ActivatedAbilityCostCondition::LoyaltyAbility)
            && conditions.contains(&ActivatedAbilityCostCondition::Activator(PlayerFilter::You))
            && self.activator.is_none()
            && !self.non_mana_only
            && !self.filter.source
            && self.filter.card_types.as_slice() == [CardType::Planeswalker]
            && let Some([cost]) = self.increase.as_all()
            && let Some(effect) = cost.effect_ref()
            && let Some(put) = effect
                .downcast_ref::<crate::effects::WithIdEffect>()
                .map_or(effect, |observed| &observed.effect)
                .downcast_ref::<crate::effects::PutCountersEffect>()
            && put.counter_type == crate::object::CounterType::Loyalty
            && matches!(put.target.base(), crate::target::ChooseSpec::Source)
            && let Value::Fixed(amount) = &put.amount
            && *amount > 0
        {
            let subject = super::continuous::grant_subject_with_set_quantifier(
                &self.filter,
                self.filter.set_quantifier_surface(),
            )
            .0;
            let subject = subject.strip_prefix("All ").unwrap_or(&subject).to_string();
            let possessive = if subject.ends_with('s') {
                format!("{subject}'")
            } else {
                format!("{subject}'s")
            };
            return describe_cost_modifier_with_condition(
                format!(
                    "{} loyalty abilities you activate cost an additional [+{amount}] to activate",
                    capitalize_first(&possessive)
                ),
                &self.condition,
            );
        }
        let increase = self.increase.display();
        let increase = if self.increase.has_non_mana_costs() {
            format!("\"{increase}\"")
        } else {
            increase
        };
        if let Some(activator) = &self.activator {
            // "Abilities your opponents activate that target a Merfolk you
            // control cost {2} more to activate." (Kopala)
            let targeting = match &self.ability_condition {
                Some(ActivatedAbilityCostCondition::TargetsExactly { count: 1, filter }) => {
                    let described = filter.description();
                    let article = if described
                        .chars()
                        .next()
                        .is_some_and(|ch| "aeiouAEIOU".contains(ch))
                    {
                        "an"
                    } else {
                        "a"
                    };
                    format!(" that target {article} {described}")
                }
                _ => String::new(),
            };
            let mut line = match activator {
                PlayerFilter::Opponent => format!(
                    "abilities your opponents activate{targeting} cost {} more to activate",
                    increase
                ),
                PlayerFilter::You => {
                    format!("abilities you activate{targeting} cost {} more to activate", increase)
                }
                _ => format!(
                    "abilities {} activate{targeting} cost {} more to activate",
                    describe_player_filter_for_spell_target(activator),
                    increase
                ),
            };
            if self.non_mana_only {
                line.push_str(" unless they're mana abilities");
            }
            return describe_cost_modifier_with_condition(line, &self.condition);
        }

        // A mana increase reads "cost {3} more"; a non-mana one is "an
        // additional" quoted cost.
        let mana_only = !self.increase.has_non_mana_costs();
        let mut line = if self.filter == ObjectFilter::source() {
            if mana_only {
                format!("This ability costs {} more to activate", increase)
            } else {
                format!("This ability costs an additional {} to activate", increase)
            }
        } else {
            // A zone-unrestricted subject taxes sources in every zone
            // ("sources with the chosen name"), not only permanents.
            let describe_subject = || {
                super::continuous::grant_subject_with_set_quantifier(
                    &self.filter,
                    self.filter.set_quantifier_surface(),
                )
                .0
            };
            let subject = if self.filter.zone.is_none() {
                ironsmith_core::filter_model::with_untyped_filter_default_noun(
                    "source",
                    describe_subject,
                )
            } else {
                describe_subject()
            };
            let subject = subject.strip_prefix("All ").unwrap_or(&subject);
            if mana_only {
                format!("Activated abilities of {} cost {} more to activate", subject, increase)
            } else {
                format!(
                    "Activated abilities of {} cost an additional {} to activate",
                    subject, increase
                )
            }
        };
        if self.non_mana_only
            || matches!(self.ability_condition, Some(ActivatedAbilityCostCondition::NonManaAbility))
        {
            line.push_str(" unless they're mana abilities");
        } else if matches!(self.ability_condition, Some(ActivatedAbilityCostCondition::LoyaltyAbility))
            && let Some(rest) = line.strip_prefix("Activated abilities of ")
        {
            // CR 606.3: the loyalty-ability condition names the subset of
            // abilities the increase applies to.
            line = format!("Loyalty abilities of {rest}");
        } else if let Some(condition) = &self.ability_condition {
            line.push(' ');
            line.push_str(&describe_activated_ability_cost_condition(condition));
        }
        describe_cost_modifier_with_condition(line, &self.condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn activated_ability_cost_increase(&self) -> Option<&ActivatedAbilityCostIncrease> {
        Some(self)
    }
}

pub use ironsmith_core::ThisSpellCostCondition;

fn describe_singular_spell_target(filter: &ObjectFilter) -> String {
    let description = filter.description();
    if ["a ", "an ", "the ", "that ", "this "]
        .iter()
        .any(|article| description.starts_with(article))
    {
        return description;
    }
    let article = if description
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {description}")
}

pub fn describe_this_spell_cost_condition(condition: &ThisSpellCostCondition) -> Option<String> {
    match condition {
        ThisSpellCostCondition::Always => None,
        ThisSpellCostCondition::YourTurn => Some("it's your turn".to_string()),
        ThisSpellCostCondition::NotYourTurn => Some("it isn't your turn".to_string()),
        ThisSpellCostCondition::YouLifeTotalOrLess(n) => Some(format!("you have {n} or less life")),
        ThisSpellCostCondition::OpponentHasNoCardsInHand => {
            Some("an opponent has no cards in hand".to_string())
        }
        ThisSpellCostCondition::OpponentControlsLandsOrMore(n) => {
            Some(format!("an opponent controls {n} or more lands"))
        }
        ThisSpellCostCondition::OpponentControlsAtLeastNMoreCreaturesThanYou(n) => Some(format!(
            "an opponent controls at least {n} more creatures than you"
        )),
        ThisSpellCostCondition::TotalCreatureCardsInAllGraveyardsOrMore(n) => Some(format!(
            "there are {n} or more creature cards total in all graveyards"
        )),
        ThisSpellCostCondition::OpponentCastSpellsThisTurnOrMore(n) => {
            Some(format!("an opponent cast {n} or more spells this turn"))
        }
        ThisSpellCostCondition::OpponentDrewCardsThisTurnOrMore(n) => {
            Some(format!("an opponent has drawn {n} or more cards this turn"))
        }
        ThisSpellCostCondition::OpponentHadCardsPutIntoGraveyardThisTurnOrMore(n) => Some(format!(
            "an opponent had {n} or more cards put into their graveyard from anywhere this turn"
        )),
        ThisSpellCostCondition::YouWereDealtDamageByCreaturesThisTurnOrMore(n) => Some(format!(
            "you've been dealt damage by {n} or more creatures this turn"
        )),
        ThisSpellCostCondition::FirstSpellYouCastThisGame => {
            Some("this spell is the first spell you've cast this game".to_string())
        }
        ThisSpellCostCondition::ConditionExpr { display, condition }
        | ThisSpellCostCondition::AsLongAsConditionExpr { display, condition } => Some(
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                ironsmith_core::semantic_audit::audited_condition("ThisSpellCostCondition", condition)
            } else {
                display.clone()
            },
        ),
        ThisSpellCostCondition::TargetsPlayer(player) => Some(format!(
            "it targets {}",
            describe_player_filter_for_spell_target(player)
        )),
        ThisSpellCostCondition::TargetsObject(filter) => {
            Some(format!("it targets {}", filter.description()))
        }
        ThisSpellCostCondition::TargetsObjectWhoseControllerHasCardsInGraveyardOrMore {
            filter,
            count,
        } => {
            let count = number_word_u32(*count).unwrap_or_else(|| count.to_string());
            Some(format!(
                "it targets {} whose controller has {count} or more cards in their graveyard",
                describe_singular_spell_target(filter)
            ))
        }
        ThisSpellCostCondition::YouCastSpellsThisTurnOrMore { count, card_types } => {
            let type_prefix = if card_types.is_empty() {
                String::new()
            } else {
                let names = card_types
                    .iter()
                    .map(|card_type| describe_card_type(*card_type).to_string())
                    .collect::<Vec<_>>();
                format!("{} ", join_with_or(&names))
            };
            let amount = if *count <= 1 {
                if !card_types.is_empty()
                    && matches!(
                        card_types.first(),
                        Some(CardType::Artifact | CardType::Enchantment | CardType::Instant)
                    )
                {
                    "an".to_string()
                } else {
                    "a".to_string()
                }
            } else {
                format!("{count} or more")
            };
            Some(format!(
                "you've cast {amount} {type_prefix}spell{} this turn",
                if *count <= 1 { "" } else { "s" }
            ))
        }
        ThisSpellCostCondition::YouGainedLifeThisTurnOrMore(n) => Some(if *n <= 1 {
            "you gained life this turn".to_string()
        } else {
            format!("you've gained {n} or more life this turn")
        }),
        ThisSpellCostCondition::OpponentHasPoisonCountersOrMore(n) => {
            Some(format!("an opponent has {n} or more poison counters"))
        }
        ThisSpellCostCondition::OpponentHasCardsInGraveyardOrMore(n) => Some(format!(
            "an opponent has {n} or more cards in their graveyard"
        )),
        ThisSpellCostCondition::DistinctCardTypesInYourGraveyardOrMore(n) => Some(format!(
            "there are {n} or more card types among cards in your graveyard"
        )),
        ThisSpellCostCondition::LifeTotalLessThanStarting => {
            Some("your life total is less than your starting life total".to_string())
        }
        ThisSpellCostCondition::IsNight => Some("it's night".to_string()),
        ThisSpellCostCondition::YouSacrificedArtifactThisTurn => {
            Some("you've sacrificed an artifact this turn".to_string())
        }
        ThisSpellCostCondition::YouCommittedCrimeThisTurn => {
            Some("you've committed a crime this turn".to_string())
        }
        ThisSpellCostCondition::CreatureLeftBattlefieldUnderYourControlThisTurn => {
            Some("a creature left the battlefield under your control this turn".to_string())
        }
        ThisSpellCostCondition::YouHaveCardsInYourGraveyardOrMore(n) => {
            Some(format!("you have {n} or more cards in your graveyard"))
        }
        ThisSpellCostCondition::YouHaveCardsOfTypesInYourGraveyardOrMore { count, card_types } => {
            let type_text = card_types
                .iter()
                .map(|card_type| describe_card_type(*card_type).to_string())
                .collect::<Vec<_>>();
            Some(format!(
                "you have {count} or more {} cards in your graveyard",
                join_with_and_or(&type_text)
            ))
        }
        ThisSpellCostCondition::OnlyCreatureCardsInHandNamed(name) => Some(format!(
            "the only other creature cards in your hand are named {name}"
        )),
        ThisSpellCostCondition::NoCardsInHandMatching { display, filter } => Some(
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                format!("you have no {} in hand", filter.description())
            } else {
                display.clone()
            },
        ),
        ThisSpellCostCondition::CardInYourGraveyardMatching { display, filter } => Some(
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                {
                    // "there is a land card in your graveyard" (Igneous
                    // Elemental): the graveyard is named once.
                    let mut kind = filter.clone();
                    kind.zone = None;
                    kind.owner = None;
                    format!(
                        "there is {} in your graveyard",
                        super::continuous::with_indefinite_article_unless_present(
                            kind.description()
                        )
                    )
                }
            } else {
                display.clone()
            },
        ),
        ThisSpellCostCondition::NotStartingPlayer => {
            Some("you weren't the starting player".to_string())
        }
        ThisSpellCostCondition::CreatureCardPutIntoYourGraveyardThisTurn => {
            Some("a creature card was put into your graveyard from anywhere this turn".to_string())
        }
        ThisSpellCostCondition::CreatureIsAttackingYou => {
            Some("a creature is attacking you".to_string())
        }
        ThisSpellCostCondition::Any(conditions) => {
            let parts = conditions.iter().map(describe_this_spell_cost_condition).collect::<Option<Vec<_>>>()?;
            (!parts.is_empty()).then(|| parts.join(" or "))
        }
        ThisSpellCostCondition::All(conditions) => {
            let parts = conditions
                .iter()
                .filter_map(describe_this_spell_cost_condition)
                .collect::<Vec<_>>();
            (!parts.is_empty()).then(|| parts.join(" and "))
        }
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeThisTurn(subtype) => {
            Some(format!(
                "you dealt combat damage to a player this turn with a {}",
                subtype.to_string().to_ascii_lowercase()
            ))
        }
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerSharingCreatureTypeThisTurn => {
            Some(
                "you dealt combat damage to a player this turn with a source that shares a creature type with this spell"
                    .to_string(),
            )
        }
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeOrCommanderThisTurn(
            subtype,
        ) => Some(format!(
            "you dealt combat damage to a player this turn with a {} or commander",
            subtype.to_string().to_ascii_lowercase()
        )),
    }
}

fn this_spell_condition_eval_ctx<'a>(
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
) -> crate::condition_eval::ExternalEvaluationContext<'a> {
    crate::condition_eval::ExternalEvaluationContext {
        controller,
        source,
        defending_player: None,
        attacking_player: None,
        filter_source: Some(source),
        iterated_player: None,
        triggering_event: None,
        trigger_identity: None,
        ability_index: None,
        options: Default::default(),
    }
}

fn condition_expr_matches_for_cast(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    expr: &crate::effect::Condition,
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> bool {
    let eval_ctx = this_spell_condition_eval_ctx(source, controller);
    match crate::condition_eval::evaluate_condition_external_checked(game, expr, &eval_ctx, optional_costs_paid) {
        Ok(value) => value,
        Err(error) => { game.record_token_resource_failure(&error); false }
    }

}

fn chosen_targets_match(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    chosen_targets: &[crate::game_state::Target],
    player_filter: Option<&PlayerFilter>,
    object_filter: Option<&ObjectFilter>,
) -> bool {
    if chosen_targets.is_empty() {
        return false;
    }
    let opponents = game
        .turn_store
        .turn_order
        .iter()
        .copied()
        .filter(|player_id| *player_id != controller)
        .collect::<Vec<_>>();
    let filter_ctx = crate::filter::FilterContext::new(controller)
        .with_source(source)
        .with_active_player(game.turn.active_player)
        .with_opponents(opponents);
    let matches_player = player_filter.is_none_or(|filter| {
        chosen_targets.iter().any(|target| match target {
            crate::game_state::Target::Player(player_id) => {
                filter.matches_player(*player_id, &filter_ctx)
            }
            _ => false,
        })
    });
    let matches_object = object_filter.is_none_or(|filter| {
        chosen_targets.iter().any(|target| match target {
            crate::game_state::Target::Object(object_id) => {
                // An ability on the stack is named by its own id; the filter
                // reads its source's characteristics for that particular stack
                // object (Not of This World targeting a triggered ability).
                if let Some(entry) = game.stack_ability_entry(*object_id) {
                    let mut entry_ctx = filter_ctx.clone();
                    entry_ctx.stack_entry = Some(*object_id);
                    return match game.object(entry.object_id) {
                        Some(source) => filter.matches(source, &entry_ctx, game),
                        None => entry.source_snapshot.as_ref().is_some_and(|snapshot| {
                            filter.matches_snapshot(snapshot, &entry_ctx, game)
                        }),
                    };
                }
                game.object(*object_id)
                    .is_some_and(|object| filter.matches(object, &filter_ctx, game))
            }
            _ => false,
        })
    });
    matches_player && matches_object
}

fn normalize_name_for_match(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn names_match(lhs: &str, rhs: &str) -> bool {
    lhs.eq_ignore_ascii_case(rhs) || normalize_name_for_match(lhs) == normalize_name_for_match(rhs)
}

pub fn this_spell_cost_condition_is_active_for_cast(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    condition: &ThisSpellCostCondition,
    chosen_targets: &[crate::game_state::Target],
) -> bool {
    this_spell_cost_condition_is_active_for_cast_with_optional_costs_paid(
        game,
        source,
        condition,
        chosen_targets,
        None,
    )
}

pub fn this_spell_cost_condition_is_active_for_cast_with_optional_costs_paid(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    condition: &ThisSpellCostCondition,
    chosen_targets: &[crate::game_state::Target],
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> bool {
    let Some(object) = game.object(source) else { return false; };
    this_spell_cost_condition_is_active_for_player_with_optional_costs_paid(
        game, source, game.controller_of(object), condition, chosen_targets, optional_costs_paid,
    )
}

/// Announcement-time conditions use the prospective caster, who need not own
/// or currently control the card in the permitted source zone.
pub fn this_spell_cost_condition_is_active_for_player(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    caster: crate::ids::PlayerId,
    condition: &ThisSpellCostCondition,
    chosen_targets: &[crate::game_state::Target],
) -> bool {
    this_spell_cost_condition_is_active_for_player_with_optional_costs_paid(
        game, source, caster, condition, chosen_targets, None,
    )
}

fn completed_combat_qualification(
    game: &crate::game_state::GameState,
    result: Result<bool, crate::effects::ExecutionError>,
) -> bool {
    match result {
        Ok(qualified) => qualified,
        Err(error) => { game.record_token_resource_failure(&error); false }
    }
}

pub fn this_spell_cost_condition_is_active_for_player_with_optional_costs_paid(
    game: &crate::game_state::GameState,
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    condition: &ThisSpellCostCondition,
    chosen_targets: &[crate::game_state::Target],
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
) -> bool {
    if matches!(condition, ThisSpellCostCondition::Always) {
        return true;
    }
    let Some(source_obj) = game.object(source) else {
        return false;
    };

    match condition {
        ThisSpellCostCondition::Any(conditions) => conditions.iter().any(|condition| {
            this_spell_cost_condition_is_active_for_player_with_optional_costs_paid(
                game, source, controller, condition, chosen_targets, optional_costs_paid,
            )
        }),
        ThisSpellCostCondition::All(conditions) => conditions.iter().all(|condition| {
            this_spell_cost_condition_is_active_for_player_with_optional_costs_paid(
                game,
                source,
                controller,
                condition,
                chosen_targets,
                optional_costs_paid,
            )
        }),
        ThisSpellCostCondition::Always => true,
        ThisSpellCostCondition::YourTurn => game.is_active_player(controller),
        ThisSpellCostCondition::NotYourTurn => !game.is_active_player(controller),
        ThisSpellCostCondition::YouLifeTotalOrLess(n) => game
            .player(controller)
            .is_some_and(|player| player.life_for_rules() <= *n),
        ThisSpellCostCondition::OpponentHasNoCardsInHand => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| player.hand.is_empty()),
        ThisSpellCostCondition::OpponentControlsLandsOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| {
                let lands = game
                    .battlefield
                    .iter()
                    .filter_map(|&object_id| game.object(object_id))
                    .filter(|object| {
                        game.controller_of(object) == player.id
                            && game.object_has_card_type(object.id, CardType::Land)
                    })
                    .count();
                lands >= *n as usize
            }),
        ThisSpellCostCondition::OpponentControlsAtLeastNMoreCreaturesThanYou(n) => {
            let your_creatures = game
                .battlefield
                .iter()
                .filter_map(|&object_id| game.object(object_id))
                .filter(|object| {
                    game.controller_of(object) == controller
                        && game.object_has_card_type(object.id, CardType::Creature)
                })
                .count();
            game.opponents_in_source_range(controller, Some(source))
                .any(|player| {
                    let opponent_creatures = game
                        .battlefield
                        .iter()
                        .filter_map(|&object_id| game.object(object_id))
                        .filter(|object| {
                            game.controller_of(object) == player.id
                                && game.object_has_card_type(object.id, CardType::Creature)
                        })
                        .count();
                    opponent_creatures >= your_creatures.saturating_add(*n as usize)
                })
        }
        ThisSpellCostCondition::TotalCreatureCardsInAllGraveyardsOrMore(n) => {
            let total_creatures = game
                .players
                .iter()
                .filter(|player| player.is_in_game() && game.player_is_within_source_range(controller, player.id, Some(source)))
                .flat_map(|player| player.graveyard.iter().copied())
                .filter(|card_id| game.object_has_card_type(*card_id, CardType::Creature))
                .count();
            total_creatures >= *n as usize
        }
        ThisSpellCostCondition::OpponentCastSpellsThisTurnOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| {
                game.turn_store
                    .turn_history
                    .spells_cast_by_player(player.id)
                    >= *n
            }),
        ThisSpellCostCondition::OpponentDrewCardsThisTurnOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| {
                game.turn_store
                    .turn_history
                    .cards_drawn_by_player(player.id)
                    >= *n
            }),
        ThisSpellCostCondition::OpponentHadCardsPutIntoGraveyardThisTurnOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| {
                game.turn_store
                    .turn_history
                    .cards_put_into_graveyard_count_this_turn(player.id)
                    >= *n
            }),
        ThisSpellCostCondition::FirstSpellYouCastThisGame => {
            game.turn_store
                .turn_history
                .spells_cast_by_player_this_game(controller)
                == 0
        }
        ThisSpellCostCondition::YouWereDealtDamageByCreaturesThisTurnOrMore(n) => {
            game.turn_store
                .turn_history
                .distinct_creatures_that_dealt_damage_to_player(controller)
                >= *n
        }
        ThisSpellCostCondition::ConditionExpr {
            condition: expr, ..
        }
        | ThisSpellCostCondition::AsLongAsConditionExpr {
            condition: expr, ..
        } => condition_expr_matches_for_cast(game, source, controller, expr, optional_costs_paid),
        ThisSpellCostCondition::TargetsPlayer(filter) => {
            chosen_targets_match(game, source, controller, chosen_targets, Some(filter), None)
        }
        ThisSpellCostCondition::TargetsObject(filter) => {
            chosen_targets_match(game, source, controller, chosen_targets, None, Some(filter))
        }
        ThisSpellCostCondition::TargetsObjectWhoseControllerHasCardsInGraveyardOrMore {
            filter,
            count,
        } => {
            let opponents = game
                .turn_store
                .turn_order
                .iter()
                .copied()
                .filter(|player_id| *player_id != controller)
                .collect::<Vec<_>>();
            let filter_ctx = crate::filter::FilterContext::new(controller)
                .with_source(source)
                .with_active_player(game.turn.active_player)
                .with_opponents(opponents);
            chosen_targets.iter().any(|target| {
                let crate::game_state::Target::Object(object_id) = target else {
                    return false;
                };
                let Some(object) = game.object(*object_id) else {
                    return false;
                };
                filter.matches(object, &filter_ctx, game)
                    && game
                        .player(game.controller_of(object))
                        .is_some_and(|player| player.graveyard.len() >= *count as usize)
            })
        }
        ThisSpellCostCondition::YouCastSpellsThisTurnOrMore { count, card_types } => {
            if card_types.is_empty() {
                game.turn_store
                    .turn_history
                    .spells_cast_by_player(controller)
                    >= *count
            } else {
                let matching = game
                    .turn_store
                    .turn_history
                    .spell_cast_snapshot_history()
                    .iter()
                    .filter(|snapshot| snapshot.controller == controller)
                    .filter(|snapshot| {
                        card_types
                            .iter()
                            .any(|card_type| snapshot.card_types.contains(card_type))
                    })
                    .count();
                matching >= *count as usize
            }
        }
        ThisSpellCostCondition::YouGainedLifeThisTurnOrMore(n) => {
            game.turn_store
                .turn_history
                .total_life_gained_for_players(&[controller])
                >= *n
        }
        ThisSpellCostCondition::OpponentHasPoisonCountersOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| player.poison_counters >= *n),
        ThisSpellCostCondition::OpponentHasCardsInGraveyardOrMore(n) => game
            .opponents_in_source_range(controller, Some(source))
            .any(|player| player.graveyard.len() >= *n as usize),
        ThisSpellCostCondition::LifeTotalLessThanStarting => game
            .player(controller)
            .is_some_and(|player| player.life_for_rules() < player.starting_life),
        ThisSpellCostCondition::IsNight => game.is_night(),
        ThisSpellCostCondition::YouSacrificedArtifactThisTurn => game
            .turn_store
            .turn_history
            .player_sacrificed_artifact_this_turn(controller),
        ThisSpellCostCondition::YouCommittedCrimeThisTurn => game
            .turn_store
            .turn_history
            .player_committed_crime_this_turn(controller),
        ThisSpellCostCondition::CreatureLeftBattlefieldUnderYourControlThisTurn => {
            game.turn_store
                .turn_history
                .creatures_left_battlefield_under_controller(controller)
                > 0
        }
        ThisSpellCostCondition::DistinctCardTypesInYourGraveyardOrMore(n) => {
            crate::condition_eval::count_distinct_card_types_in_graveyard(game, controller) >= *n as usize
        }
        ThisSpellCostCondition::YouHaveCardsInYourGraveyardOrMore(n) => game
            .player(controller)
            .is_some_and(|player| player.graveyard.len() >= *n as usize),
        ThisSpellCostCondition::YouHaveCardsOfTypesInYourGraveyardOrMore { count, card_types } => {
            let Some(player) = game.player(controller) else {
                return false;
            };
            let matching = player
                .graveyard
                .iter()
                .filter(|card_id| {
                    game.object(**card_id).is_some_and(|object| {
                        card_types
                            .iter()
                            .any(|card_type| object.card_types.contains(card_type))
                    })
                })
                .count();
            matching >= *count as usize
        }
        ThisSpellCostCondition::OnlyCreatureCardsInHandNamed(name) => {
            let Some(player) = game.player(controller) else {
                return false;
            };
            player
                .hand
                .iter()
                .filter_map(|card_id| game.object(*card_id))
                .filter(|object| object.has_card_type(CardType::Creature))
                .all(|object| {
                    names_match(&object.name, name)
                        || object
                            .split_other_half_name()
                            .is_some_and(|other| names_match(other, name))
                })
        }
        ThisSpellCostCondition::NoCardsInHandMatching { filter, .. } => {
            let Some(player) = game.player(controller) else {
                return false;
            };
            let opponents = game
                .turn_store
                .turn_order
                .iter()
                .copied()
                .filter(|player_id| *player_id != controller)
                .collect::<Vec<_>>();
            let filter_ctx = crate::filter::FilterContext::new(controller)
                .with_source(source)
                .with_active_player(game.turn.active_player)
                .with_opponents(opponents);
            !player.hand.iter().any(|card_id| {
                game.object(*card_id)
                    .is_some_and(|object| filter.matches(object, &filter_ctx, game))
            })
        }
        ThisSpellCostCondition::CardInYourGraveyardMatching { filter, .. } => {
            let Some(player) = game.player(controller) else {
                return false;
            };
            let opponents = game
                .turn_store
                .turn_order
                .iter()
                .copied()
                .filter(|player_id| *player_id != controller)
                .collect::<Vec<_>>();
            let filter_ctx = crate::filter::FilterContext::new(controller)
                .with_source(source)
                .with_active_player(game.turn.active_player)
                .with_opponents(opponents);
            player.graveyard.iter().any(|card_id| {
                game.object(*card_id)
                    .is_some_and(|object| filter.matches(object, &filter_ctx, game))
            })
        }
        ThisSpellCostCondition::NotStartingPlayer => game
            .turn_store
            .turn_order
            .first()
            .is_some_and(|starting_player| *starting_player != controller),
        ThisSpellCostCondition::CreatureCardPutIntoYourGraveyardThisTurn => {
            let Some(player) = game.player(controller) else {
                return false;
            };
            player.graveyard.iter().any(|card_id| {
                game.object(*card_id).is_some_and(|object| {
                    game.object_has_card_type(object.id, CardType::Creature)
                        && game
                            .turn_store
                            .turn_history
                            .object_was_put_into_graveyard_this_turn(object.stable_id)
                })
            })
        }
        ThisSpellCostCondition::CreatureIsAttackingYou => {
            game.combat_lanes().any(|combat| crate::combat_state::is_defending_player(combat, controller))
        }
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeThisTurn(subtype) =>
            completed_combat_qualification(game, game.turn_store.turn_history
                .player_dealt_combat_damage_to_player_with_subtype_this_turn(controller, *subtype, game)),
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerSharingCreatureTypeThisTurn => {
            // The spell's current creature types (changeling counts, CR 702.73a).
            let creature_types = crate::filter::object_creature_subtypes_for_cost(source_obj, game);
            !creature_types.is_empty()
                && completed_combat_qualification(game, game.turn_store.turn_history
                    .player_dealt_combat_damage_to_player_with_any_subtype_this_turn(controller, &creature_types, game))
        }
        ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeOrCommanderThisTurn(
            subtype,
        ) => completed_combat_qualification(game, game.turn_store.turn_history
            .player_dealt_combat_damage_to_player_with_subtype_or_commander_this_turn(controller, *subtype, game)),
    }
}

/// Cost reduction: "If <condition>, this spell costs {N} less to cast."
#[derive(Debug, Clone, PartialEq)]
pub struct ThisSpellCostReduction {
    pub reduction: Value,
    pub condition: ThisSpellCostCondition,
    pub affinity_filter: Option<ObjectFilter>,
    pub alternative_cast: Option<AlternativeCastKind>,
}

impl ThisSpellCostReduction {
    pub fn new(reduction: Value, condition: ThisSpellCostCondition) -> Self {
        Self {
            reduction,
            condition,
            affinity_filter: None,
            alternative_cast: None,
        }
    }

    pub fn with_affinity_filter(mut self, filter: ObjectFilter) -> Self {
        self.affinity_filter = Some(filter);
        self
    }

    pub fn with_alternative_cast(mut self, kind: AlternativeCastKind) -> Self {
        self.alternative_cast = Some(kind);
        self
    }
}

impl StaticAbilityKind for ThisSpellCostReduction {
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn id(&self) -> StaticAbilityId {
        if self.affinity_filter.is_some() {
            return StaticAbilityId::Affinity;
        }
        StaticAbilityId::ThisSpellCostReduction
    }

    fn display(&self) -> String {
        if let Some(filter) = &self.affinity_filter {
            return format!("Affinity for {}", describe_affinity_filter(filter));
        }
        let mut line = if self.alternative_cast.is_none() {
            describe_compound_for_each_cost_reduction(&self.reduction)
        } else {
            None
        }
        .unwrap_or_else(|| {
            let (amount_text, tail) = describe_cost_modifier_amount(&self.reduction);
            let mut line = format!("This spell costs {amount_text} less to cast");
            if self.alternative_cast.is_some() {
                line.push_str(" this way");
            }
            if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            } else if matches!(self.reduction, Value::X)
                && matches!(
                    self.condition,
                    ThisSpellCostCondition::LifeTotalLessThanStarting
                )
            {
                line.push_str(", where X is the difference");
            }
            line
        });
        if is_domain_cost_reduction(&self.reduction, &self.condition) {
            line = format!("Domain — {line}");
        }
        // "This spell costs {1} less to cast during your turn" (Mental
        // Modulation): the turn gate is a timing window.
        if matches!(self.condition, ThisSpellCostCondition::YourTurn) {
            return format!("{line} during your turn");
        }
        let Some(condition_text) = describe_this_spell_cost_condition(&self.condition) else {
            return line;
        };

        let connective = if matches!(
            self.condition,
            ThisSpellCostCondition::AsLongAsConditionExpr { .. }
        ) {
            "as long as"
        } else {
            "if"
        };
        format!("{line} {connective} {condition_text}")
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn has_affinity(&self) -> bool {
        self.affinity_filter.is_some()
    }

    fn this_spell_cost_reduction(&self) -> Option<&ThisSpellCostReduction> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        this_spell_cost_condition_is_active_for_cast(game, source, &self.condition, &[])
    }
}

/// Cost reduction with mana symbols for this spell:
/// "If <condition>, this spell costs {U}{U} less to cast."
#[derive(Debug, Clone, PartialEq)]
pub struct ThisSpellCostReductionManaCost {
    pub reduction: ManaCost,
    pub repetitions: Option<Value>,
    pub condition: ThisSpellCostCondition,
    /// "This effect reduces only the amount of colored mana you pay." When
    /// false, colored mana the cost doesn't require reduces generic mana
    /// instead (CR 118.7b-c).
    pub colored_only: bool,
    pub one_mana_of_any_color: bool,
}

impl ThisSpellCostReductionManaCost {
    pub fn new(reduction: ManaCost, condition: ThisSpellCostCondition) -> Self {
        Self {
            reduction,
            repetitions: None,
            condition,
            colored_only: false,
            one_mana_of_any_color: false,
        }
    }

    pub fn with_colored_only(mut self, colored_only: bool) -> Self {
        self.colored_only = colored_only;
        self
    }

    pub fn with_repetitions(mut self, repetitions: Option<Value>) -> Self {
        self.repetitions = repetitions;
        self
    }
}

impl StaticAbilityKind for ThisSpellCostReductionManaCost {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ThisSpellCostReductionManaCost
    }

    fn display(&self) -> String {
        let amount_text = if self.one_mana_of_any_color { "one mana of any color".to_string() } else { describe_cost_modifier_mana_cost(&self.reduction) };
        let tail = self.repetitions.as_ref().and_then(|repetitions| {
            let (_, tail) = describe_cost_modifier_amount(repetitions);
            tail
        });
        if matches!(self.condition, ThisSpellCostCondition::YourTurn) {
            let mut line = format!("This spell costs {amount_text} less to cast");
            if let Some(tail) = tail {
                line.push(' ');
                line.push_str(&tail);
            }
            return format!("{line} during your turn");
        }
        let Some(condition_text) = describe_this_spell_cost_condition(&self.condition) else {
            let mut line = format!("This spell costs {amount_text} less to cast");
            if let Some(tail) = tail {
                line.push(' ');
                line.push_str(&tail);
            }
            return line;
        };

        let mut line = format!("This spell costs {amount_text} less to cast");
        if let Some(tail) = tail {
            line.push(' ');
            line.push_str(&tail);
        }
        let connective = if matches!(
            self.condition,
            ThisSpellCostCondition::AsLongAsConditionExpr { .. }
        ) {
            "as long as"
        } else {
            "if"
        };
        format!("{line} {connective} {condition_text}")
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn this_spell_cost_reduction_mana_cost(&self) -> Option<&ThisSpellCostReductionManaCost> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        this_spell_cost_condition_is_active_for_cast(game, source, &self.condition, &[])
    }
}

/// "You may activate abilities of <objects> as though those creatures had
/// haste." (Tyvar, Jubilant Brawler): {T}/{Q} costs of matching summoning-sick
/// creatures may be paid.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivateAbilitiesAsThoughHaste {
    pub filter: ObjectFilter,
    pub display: String,
}

impl ActivateAbilitiesAsThoughHaste {
    pub fn new(filter: ObjectFilter, display: impl Into<String>) -> Self {
        Self {
            filter,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for ActivateAbilitiesAsThoughHaste {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ActivateAbilitiesAsThoughHaste
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("ActivateAbilitiesAsThoughHaste", &self.display, self)
    }

    fn activate_abilities_as_though_haste(&self) -> Option<&ActivateAbilitiesAsThoughHaste> {
        Some(self)
    }
}

/// Life surcharge on matching spells: "Spells your opponents cast that
/// target this creature cost an additional 3 life to cast." (Terror of the Peaks)
#[derive(Debug, Clone, PartialEq)]
pub struct CostIncreaseLife {
    pub filter: ObjectFilter,
    pub amount: u32,
    pub display: String,
}

impl CostIncreaseLife {
    pub fn new(filter: ObjectFilter, amount: u32, display: impl Into<String>) -> Self {
        Self {
            filter,
            amount,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for CostIncreaseLife {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostIncreaseLife
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CostIncreaseLife", &self.display, self)
    }

    fn cost_increase_life(&self) -> Option<&CostIncreaseLife> {
        Some(self)
    }
}

/// Cost increase: "Spells cost {N} more to cast"
#[derive(Debug, Clone, PartialEq)]
pub struct CostIncrease {
    pub filter: ObjectFilter,
    pub increase: Value,
    pub condition: Option<crate::ConditionExpr>,
    pub per_target: bool,
}

impl CostIncrease {
    pub fn new(filter: ObjectFilter, increase: Value) -> Self {
        Self {
            filter,
            increase,
            condition: None,
            per_target: false,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

impl StaticAbilityKind for CostIncrease {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostIncrease
    }

    fn display(&self) -> String {
        let (amount_text, tail) = describe_cost_modifier_amount(&self.increase);
        if self.filter.has_except_during_controller_turn_surface() {
            let mut display_filter = self.filter.clone();
            display_filter.cast_by = None;
            let (subject, verb) = if display_filter == ObjectFilter::default() {
                ("Each spell".to_string(), "costs")
            } else {
                (describe_spell_filter(&display_filter), "cost")
            };
            let mut line = format!("{subject} {verb} {amount_text} more to cast");
            if self.per_target {
                append_cost_modifier_tail(&mut line, "for each target");
            } else if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            }
            line.push_str(" except during its controller's turn");
            return line;
        }

        if self.filter.source {
            let subject = if self.condition.is_some() {
                "this spell"
            } else {
                "This spell"
            };
            let mut line = format!("{subject} costs {amount_text} more to cast");
            if self.per_target {
                append_cost_modifier_tail(&mut line, "for each target");
            } else if let Some(tail) = tail {
                append_cost_modifier_tail(&mut line, &tail);
            }

            let mut target_descriptions = Vec::new();
            if let Some(player_filter) = &self.filter.targets_player {
                target_descriptions.push(describe_player_filter_for_spell_target(player_filter));
            }
            if let Some(object_filter) = &self.filter.targets_object {
                target_descriptions.push(describe_object_filter_for_spell_target(object_filter));
            }
            if !target_descriptions.is_empty() {
                line.push_str(" if it targets ");
                line.push_str(&join_with_or(&target_descriptions));
            }
            return describe_cost_modifier_with_condition(line, &self.condition);
        }
        if let Some(subject) = describe_alternative_cost_subject(&self.filter) {
            let mut line = format!("{subject} cost {amount_text} more");
            if let Some(tail) = tail {
                line.push(' ');
                line.push_str(&tail);
            }
            return describe_cost_modifier_with_condition(line, &self.condition);
        }
        let mut line = format!(
            "{} cost {} more to cast",
            describe_spell_filter(&self.filter),
            amount_text
        );
        if self.per_target {
            append_cost_modifier_tail(&mut line, "for each target");
        } else if let Some(tail) = tail {
            append_cost_modifier_tail(&mut line, &tail);
        }
        describe_cost_modifier_with_condition(line, &self.condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_increase(&self) -> Option<&CostIncrease> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }
}

/// Mana-symbol cost reduction: "Spells cost {B} less to cast"
#[derive(Debug, Clone, PartialEq)]
pub struct CostReductionManaCost {
    pub filter: ObjectFilter,
    pub reduction: ManaCost,
    pub condition: Option<crate::ConditionExpr>,
    pub per_target: bool,
    pub optional_life_additional_cost: Option<ironsmith_core::OptionalLifeAdditionalCost>,
    /// "This effect reduces only the amount of colored mana you pay." When
    /// false, colored mana the cost doesn't require reduces generic mana
    /// instead (CR 118.7b-c).
    pub colored_only: bool,
    pub one_mana_of_any_color: bool,
    /// Apply the reduction once per unit of this count ("{U} less to cast
    /// for each land you control with a flood counter on it").
    pub repetitions: Option<Value>,
}

impl CostReductionManaCost {
    pub fn new(filter: ObjectFilter, reduction: ManaCost) -> Self {
        Self {
            filter,
            reduction,
            condition: None,
            per_target: false,
            optional_life_additional_cost: None,
            colored_only: false,
            one_mana_of_any_color: false,
            repetitions: None,
        }
    }

    pub fn with_repetitions(mut self, count: Value) -> Self {
        self.repetitions = Some(count);
        self
    }

    pub fn with_colored_only(mut self, colored_only: bool) -> Self {
        self.colored_only = colored_only;
        self
    }

    pub fn with_optional_life_additional_cost(
        mut self,
        label: impl Into<String>,
        life_cost: u32,
    ) -> Self {
        self.optional_life_additional_cost = Some(ironsmith_core::OptionalLifeAdditionalCost::new(
            label, life_cost,
        ));
        self
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

impl StaticAbilityKind for CostReductionManaCost {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostReductionManaCost
    }

    fn display(&self) -> String {
        if let Some(optional) = &self.optional_life_additional_cost {
            let mut subject_filter = self.filter.clone();
            subject_filter.cast_by = None;
            let subject = describe_spell_filter(&subject_filter);
            let mut line = format!(
                "As an additional cost to cast {subject}, you may pay {} life. Those spells cost {} less to cast if you paid life this way",
                optional.life_cost,
                if self.one_mana_of_any_color { "one mana of any color".to_string() } else { describe_cost_modifier_mana_cost(&self.reduction) }
            );
            if self.per_target {
                line.push_str(" for each target");
            }
            if (!self.one_mana_of_any_color || self.colored_only)
                && mana_cost_contains_colored_symbol(&self.reduction) {
                if let Some(color) = single_colored_mana_word(&self.reduction) {
                    line.push_str(&format!(
                        ". This effect reduces only the amount of {color} mana you pay"
                    ));
                } else {
                    line.push_str(". This effect reduces only the amount of colored mana you pay");
                }
            }
            return describe_cost_modifier_with_condition(line, &self.condition);
        }
        let mut line = if self.filter.first_spell_cast_each_turn
            && !self.per_target
            && self.condition.is_none()
        {
            let mut base = self.filter.clone();
            base.first_spell_cast_each_turn = false;
            format!(
                "The first {} each turn costs {} less to cast",
                describe_single_spell_filter(&base),
                if self.one_mana_of_any_color { "one mana of any color".to_string() } else { describe_cost_modifier_mana_cost(&self.reduction) }
            )
        } else {
            format!(
                "{} cost {} less to cast",
                describe_spell_filter(&self.filter),
                if self.one_mana_of_any_color { "one mana of any color".to_string() } else { describe_cost_modifier_mana_cost(&self.reduction) }
            )
        };
        if let Some((_, Some(tail))) =
            self.repetitions.as_ref().map(describe_cost_modifier_amount)
        {
            line.push(' ');
            line.push_str(&tail);
        }
        if self.per_target {
            line.push_str(" for each target");
        }
        if (self.colored_only
            || (!self.one_mana_of_any_color && self.condition.is_none()
                && (!self.filter.subtypes.is_empty()
                    || !self.filter.supertypes.is_empty()
                    || self.filter.chosen_creature_type
                    || self.filter.chosen_card_type)))
            && mana_cost_contains_colored_symbol(&self.reduction)
        {
            line.push_str(". This effect reduces only the amount of colored mana you pay");
        }
        describe_cost_modifier_with_condition(line, &self.condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_reduction_mana_cost(&self) -> Option<&CostReductionManaCost> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }
}

fn mana_cost_contains_colored_symbol(cost: &ManaCost) -> bool {
    cost.pips().iter().flatten().any(|symbol| {
        matches!(
            symbol,
            ManaSymbol::White
                | ManaSymbol::Blue
                | ManaSymbol::Black
                | ManaSymbol::Red
                | ManaSymbol::Green
        )
    })
}

fn single_colored_mana_word(cost: &ManaCost) -> Option<&'static str> {
    let pips = cost.pips();
    let [pip] = pips else {
        return None;
    };
    let [symbol] = pip.as_slice() else {
        return None;
    };
    match symbol {
        ManaSymbol::White => Some("white"),
        ManaSymbol::Blue => Some("blue"),
        ManaSymbol::Black => Some("black"),
        ManaSymbol::Red => Some("red"),
        ManaSymbol::Green => Some("green"),
        _ => None,
    }
}

/// Mana-symbol cost increase: "Spells cost {B} more to cast"
#[derive(Debug, Clone, PartialEq)]
pub struct CostIncreaseManaCost {
    pub filter: ObjectFilter,
    pub increase: ManaCost,
    pub condition: Option<crate::ConditionExpr>,
    pub per_target: bool,
}

impl CostIncreaseManaCost {
    pub fn new(filter: ObjectFilter, increase: ManaCost) -> Self {
        Self {
            filter,
            increase,
            condition: None,
            per_target: false,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

impl StaticAbilityKind for CostIncreaseManaCost {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostIncreaseManaCost
    }

    fn display(&self) -> String {
        let mut line = format!(
            "{} cost {} more to cast",
            describe_spell_filter(&self.filter),
            describe_cost_modifier_mana_cost(&self.increase)
        );
        if self.per_target {
            line.push_str(" for each target");
        }
        describe_cost_modifier_with_condition(line, &self.condition)
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_increase_mana_cost(&self) -> Option<&CostIncreaseManaCost> {
        Some(self)
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &crate::game_state::GameState, source: crate::ids::ObjectId) -> bool {
        cost_modifier_condition_is_active(&self.condition, game, source)
    }

    // The condition reads the game beyond this object ("if you control a
    // legendary creature"), so an effect-free characteristics entry for its
    // source cannot be reused (and re-validating one would re-enter the very
    // calculation that asked for it).
    fn has_own_activity_condition(&self) -> bool {
        self.condition.is_some()
    }
}

/// Cost increase per additional target:
/// "This spell costs {N} more to cast for each target beyond the first."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CostIncreasePerAdditionalTarget {
    pub amount: u32,
}

impl CostIncreasePerAdditionalTarget {
    pub fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for CostIncreasePerAdditionalTarget {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostIncreasePerAdditionalTarget
    }

    fn display(&self) -> String {
        format!(
            "This spell costs {{{}}} more to cast for each target beyond the first",
            self.amount
        )
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_increase_per_additional_target(&self) -> Option<u32> {
        Some(self.amount)
    }
}

/// Mana-symbol cost increase per additional target:
/// "This spell costs {W} more to cast for each target beyond the first."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostIncreaseManaCostPerAdditionalTarget {
    pub cost: ManaCost,
}

impl CostIncreaseManaCostPerAdditionalTarget {
    pub fn new(cost: ManaCost) -> Self {
        Self { cost }
    }
}

impl StaticAbilityKind for CostIncreaseManaCostPerAdditionalTarget {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CostIncreaseManaCostPerAdditionalTarget
    }

    fn display(&self) -> String {
        format!(
            "This spell costs {} more to cast for each target beyond the first",
            describe_cost_modifier_mana_cost(&self.cost)
        )
    }

    fn modifies_costs(&self) -> bool {
        true
    }

    fn cost_increase_mana_cost_per_additional_target(&self) -> Option<&ManaCost> {
        Some(&self.cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::Value;
    use crate::static_abilities::ThisSpellCostCondition::Always;
    use crate::target::PlayerFilter;

    /// "the first <keyword> ability you activate each turn" (Bruenor, Gavi):
    /// the activator's earlier activation of that keyword this turn ends the
    /// alternative; other players' activations don't (CR 118.9, 602.2b).
    #[test]
    fn first_keyword_ability_this_turn_reads_the_activators_history() {
        use crate::ids::{CardId, PlayerId};
        use crate::types::CardType;
        let definition =
            crate::cards::builders::CardDefinitionBuilder::new(CardId::new(), "Ninjutsu Source")
                .card_types(vec![CardType::Creature])
                .ninjutsu(crate::mana::ManaCost::from_pips(vec![vec![
                    crate::mana::ManaSymbol::Blue,
                ]]))
                .build();
        let ability = definition
            .abilities
            .iter()
            .find(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_)))
            .cloned()
            .expect("ninjutsu builder adds an activated ability");
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.create_object_from_definition(&definition, alice, Zone::Hand);
        let keyword = ironsmith_core::ActivatedAbilityKeyword::Ninjutsu;
        let condition = ActivatedAbilityCostCondition::FirstKeywordAbilityThisTurn {
            keyword,
            during_your_turn: false,
        };
        let facts = |activator| crate::decision::ActivationCostAbility {
            keyword: Some(keyword),
            activator: Some(activator),
            ..Default::default()
        };
        let active = |game: &crate::game_state::GameState, activator| {
            activated_ability_cost_condition_is_active_for_activation(
                game,
                source,
                source,
                &condition,
                &[],
                Some(&facts(activator)),
            )
        };
        assert!(active(&game, alice));
        game.record_turn_history_event(&crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::AbilityActivatedEvent::new(source, alice, false)
                .with_activated_ability(Some(ability)),
            crate::provenance::ProvNodeId::default(),
        ));
        assert!(!active(&game, alice), "alice already activated one this turn");
        assert!(active(&game, bob), "bob's first activation is unaffected");
        // Without the activation's facts the alternative never applies.
        assert!(!activated_ability_cost_condition_is_active_for_activation(
            &game, source, source, &condition, &[], None,
        ));
    }

    #[test]
    fn test_affinity() {
        let affinity = AffinityForArtifacts;
        assert_eq!(affinity.id(), StaticAbilityId::AffinityForArtifacts);
        assert!(affinity.modifies_costs());
    }

    #[test]
    fn affinity_uses_irregular_subtype_plural() {
        let affinity = ThisSpellCostReduction::new(Value::Fixed(1), Always)
            .with_affinity_filter(ObjectFilter::default().with_subtype(Subtype::Elf));

        assert_eq!(affinity.display(), "Affinity for Elves");
    }

    #[test]
    fn test_delve() {
        let delve = Delve;
        assert_eq!(delve.id(), StaticAbilityId::Delve);
        assert!(delve.modifies_costs());
    }

    #[test]
    fn test_convoke() {
        let convoke = Convoke;
        assert_eq!(convoke.id(), StaticAbilityId::Convoke);
        assert!(convoke.modifies_costs());
    }

    #[test]
    fn activated_nonmana_cost_increase_is_one_quoted_action_with_plural_subject() {
        let mut rebels = ObjectFilter::default()
            .in_zone(Zone::Battlefield)
            .with_subtype(Subtype::Rebel);
        rebels.nontoken = true;
        let sacrifice_land = crate::costs::Cost::validated_effect(crate::effect::Effect::new(
            crate::effects::SacrificeEffect::you(
                ObjectFilter::default()
                    .with_type(CardType::Land)
                    .controlled_by(PlayerFilter::You),
                1,
            ),
        ));
        let increase = ActivatedAbilityCostIncrease::new(
            rebels,
            crate::cost::TotalCost::from_cost(sacrifice_land),
        );

        assert_eq!(
            increase.display(),
            "Activated abilities of nontoken Rebels cost an additional \"Sacrifice a land\" to activate"
        );

        let mana_increase = ActivatedAbilityCostIncrease::new(
            ObjectFilter::artifact(),
            crate::cost::TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)])),
        );
        assert_eq!(
            mana_increase.display(),
            "Activated abilities of artifacts cost {1} more to activate"
        );
    }

    #[test]
    fn controller_turn_exception_cost_increase_preserves_typed_surface() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::excluding(
            PlayerFilter::Any,
            PlayerFilter::Active,
        ));
        filter.set_except_during_controller_turn_surface(true);
        let increase = CostIncrease::new(filter, Value::Fixed(3));

        assert_eq!(
            increase.display(),
            "Each spell costs {3} more to cast except during its controller's turn"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_keeps_dynamic_tail() {
        let reduction =
            ThisSpellCostReduction::new(Value::CardTypesInGraveyard(PlayerFilter::You), Always);

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each card type among cards in your graveyard"
        );
    }

    #[test]
    fn commander_cast_count_cost_reduction_names_command_zone_history() {
        let filter = ObjectFilter::default()
            .with_type(CardType::Instant)
            .with_type(CardType::Sorcery)
            .cast_by(PlayerFilter::You);
        let reduction = CostReduction::new(filter, Value::CommanderCastCount(PlayerFilter::You));

        assert_eq!(
            reduction.display(),
            "instant and sorcery spells you cast cost {1} less to cast for each time you've cast your commander from the command zone this game"
        );
    }

    #[test]
    fn greatest_power_cost_reduction_keeps_the_controlled_creature_scope() {
        let amount =
            Value::GreatestPower(ObjectFilter::creature().controlled_by(PlayerFilter::You));
        let reduction = ThisSpellCostReduction::new(amount.clone(), Always);

        assert_eq!(reduction.reduction, amount);
        assert_eq!(reduction.condition, Always);
        assert_eq!(
            reduction.display(),
            "This spell costs {X} less to cast, where X is the greatest power among creatures you control"
        );
    }

    #[test]
    fn player_counter_cost_reduction_keeps_player_and_counter_type() {
        let amount = Value::PlayerCounters(PlayerFilter::You, crate::CounterType::Experience);
        let reduction = ThisSpellCostReduction::new(amount.clone(), Always);

        assert_eq!(
            reduction.reduction,
            Value::PlayerCounters(PlayerFilter::You, crate::CounterType::Experience)
        );
    }

    #[test]
    fn attacking_player_cost_reduction_uses_attack_destination_surface() {
        let mut attacking_you = ObjectFilter::creature();
        attacking_you.attacking = true;
        attacking_you.attacking_player_only = true;
        attacking_you.attacking_player_or_planeswalker_controlled_by = Some(PlayerFilter::You);
        let reduction = ThisSpellCostReduction::new(
            Value::Count(attacking_you)
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each creature attacking you"
        );
    }

    #[test]
    fn attacked_opponent_cost_reduction_uses_player_count_surface() {
        let reduction = ThisSpellCostReduction::new(
            Value::PlayersBeingAttacked
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each opponent you're attacking"
        );
    }

    #[test]
    fn owned_multi_zone_characteristic_union_cost_reduction_is_compact() {
        let zone_branches = vec![
            ObjectFilter::default().in_zone(Zone::Exile),
            ObjectFilter::default().in_zone(Zone::Graveyard),
        ];

        let mut instant_or_sorcery = ObjectFilter::default();
        instant_or_sorcery.owner = Some(PlayerFilter::You);
        instant_or_sorcery.card_types = vec![CardType::Instant, CardType::Sorcery];
        instant_or_sorcery.any_of = zone_branches.clone();

        let mut adventure = ObjectFilter::default();
        adventure.owner = Some(PlayerFilter::You);
        adventure.subtypes = vec![Subtype::Adventure];
        adventure.any_of = zone_branches;

        let mut owned_union = ObjectFilter::default();
        owned_union.any_of = vec![instant_or_sorcery, adventure];
        let reduction = ThisSpellCostReduction::new(
            Value::Count(owned_union).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each card you own in exile and in your graveyard that's an instant card, a sorcery card, or a card that has an Adventure"
        );
    }

    #[test]
    fn shared_multi_zone_characteristic_union_cost_reduction_is_compact() {
        let mut shared = ObjectFilter::default();
        shared.owner = Some(PlayerFilter::You);
        shared.card_types = vec![CardType::Instant, CardType::Sorcery];
        shared.subtypes = vec![Subtype::Adventure];
        shared.type_or_subtype_union = true;
        shared.any_of = vec![
            ObjectFilter::default().in_zone(Zone::Exile),
            ObjectFilter::default().in_zone(Zone::Graveyard),
        ];
        let reduction = ThisSpellCostReduction::new(
            Value::Count(shared).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each card you own in exile and in your graveyard that's an instant card, a sorcery card, or a card that has an Adventure"
        );
    }

    #[test]
    fn parser_elided_shared_characteristic_union_cost_reduction_is_compact() {
        let mut shared = ObjectFilter::default();
        shared.owner = Some(PlayerFilter::You);
        shared.card_types = vec![CardType::Instant, CardType::Sorcery];
        shared.subtypes = vec![Subtype::Adventure];
        shared.set_explicit_card_noun(true);
        shared.set_explicit_card_type_noun(Some(CardType::Sorcery));
        shared.any_of = vec![
            ObjectFilter::default().in_zone(Zone::Exile),
            ObjectFilter::default().in_zone(Zone::Graveyard),
        ];
        let reduction = ThisSpellCostReduction::new(
            Value::Count(shared).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each card you own in exile and in your graveyard that's an instant card, a sorcery card, or a card that has an Adventure"
        );
    }

    #[test]
    fn permanent_spells_with_adventure_keep_the_typed_characteristics() {
        let mut filter = ObjectFilter::default();
        filter.card_types = vec![
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Land,
            CardType::Planeswalker,
            CardType::Battle,
        ];
        filter.subtypes = vec![Subtype::Adventure];
        filter.cast_by = Some(PlayerFilter::You);

        let permanent = CostReduction::new(filter.clone(), Value::Fixed(1));
        assert_eq!(permanent.filter, filter);
        assert_eq!(permanent.reduction, Value::Fixed(1));

        let mut adventure_only = ObjectFilter::default();
        adventure_only.subtypes = vec![Subtype::Adventure];
        adventure_only.cast_by = Some(PlayerFilter::You);
        let adventure = CostReduction::new(adventure_only.clone(), Value::Fixed(1));
        assert_eq!(adventure.filter, adventure_only);
        assert_eq!(adventure.reduction, Value::Fixed(1));
    }

    #[test]
    fn this_spell_cost_reduction_display_keeps_compound_for_each_clauses() {
        fn twice(value: Value) -> Value {
            let hinted = value.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach);
            Value::Add(Box::new(hinted.clone()), Box::new(hinted))
        }

        let reduction = ThisSpellCostReduction::new(
            Value::Add(
                Box::new(twice(Value::Count(ObjectFilter::artifact()))),
                Box::new(twice(Value::Count(ObjectFilter::creature()))),
            ),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {2} less to cast for each artifact and {2} less to cast for each creature"
        );
    }

    #[test]
    fn compound_sacrifice_reduction_keeps_each_typed_basis() {
        fn twice(value: Value) -> Value {
            let hinted = value.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach);
            Value::Add(Box::new(hinted.clone()), Box::new(hinted))
        }

        let sacrificed_this_way = Value::PendingPriorEffectMetric(
            ironsmith_core::PriorEffectMetricQuery::new(
                ironsmith_core::EffectMetricSource::AffectedObjects,
                ironsmith_core::EffectMetric::Count,
            )
            .with_filter(ObjectFilter::permanent())
            .with_action(ironsmith_core::PriorEffectAction::Sacrificed),
        );
        let mut other_artifact_or_creature = ObjectFilter::default();
        other_artifact_or_creature.card_types = vec![CardType::Artifact, CardType::Creature];
        other_artifact_or_creature.set_explicit_card_type_noun(Some(CardType::Creature));
        other_artifact_or_creature.other = true;
        let sacrificed_this_turn =
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::Sacrificed {
                player: PlayerFilter::You,
                filter: other_artifact_or_creature,
            });
        let amount = Value::Add(
            Box::new(twice(sacrificed_this_way)),
            Box::new(twice(sacrificed_this_turn)),
        );
        let reduction = ThisSpellCostReduction::new(amount.clone(), Always);

        assert_eq!(reduction.reduction, amount);
        assert_eq!(reduction.condition, Always);
    }

    #[test]
    fn shared_characteristic_cost_reduction_display_keeps_intersection_surface() {
        let mut spells_you_cast = ObjectFilter::default();
        spells_you_cast.cast_by = Some(PlayerFilter::You);
        let intersection = ironsmith_core::CostReductionCharacteristicIntersection::new(
            crate::ObjectCharacteristic::CardType,
            ObjectFilter::default().in_zone(Zone::Exile),
        )
        .with_comparison_surface("cards exiled with this creature");
        let reduction = CostReduction::new(spells_you_cast, Value::Fixed(1))
            .with_characteristic_intersection(intersection);

        assert_eq!(
            reduction.display(),
            "spells you cast cost {1} less to cast for each card type they share with cards exiled with this creature"
        );
    }

    #[test]
    fn first_non_subtype_spell_own_turn_reduction_keeps_authored_surface() {
        let mut filter = ObjectFilter::creature();
        filter.excluded_subtypes.push(Subtype::Lemur);
        filter.static_abilities.push(StaticAbilityId::Flying);
        filter.cast_by = Some(PlayerFilter::You);
        filter.first_spell_cast_each_turn = true;
        let reduction = CostReduction::new(filter, Value::Fixed(1))
            .with_condition(crate::ConditionExpr::YourTurn);

        assert_eq!(
            reduction.display(),
            "The first non-Lemur creature spell with flying you cast during each of your turns costs {1} less to cast"
        );
    }

    #[test]
    fn first_x_spell_reduction_keeps_x_qualifier_and_dynamic_amount() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::You);
        filter.first_spell_cast_each_turn = true;
        filter.has_x_in_cost = true;
        let amount = Value::CountersOn(
            Box::new(crate::target::ChooseSpec::Source),
            Some(crate::CounterType::PlusOnePlusOne),
        )
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach);
        let reduction = CostReduction::new(filter.clone(), amount.clone());

        assert_eq!(reduction.filter, filter);
        assert!(reduction.filter.first_spell_cast_each_turn);
        assert!(reduction.filter.has_x_in_cost);
        assert_eq!(reduction.reduction, amount);

        let ordinary = CostReduction::new(ObjectFilter::default(), Value::Fixed(1));
        assert_eq!(ordinary.filter, ObjectFilter::default());
        assert_eq!(ordinary.reduction, Value::Fixed(1));
    }

    #[test]
    fn second_spell_cost_reduction_renders_exact_ordinal() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::You);
        filter.spell_cast_ordinal_each_turn = Some(2);
        let reduction = CostReduction::new(filter, Value::Fixed(2));

        assert_eq!(
            reduction.display(),
            "The second spell you cast each turn costs {2} less to cast"
        );
    }

    #[test]
    fn candidate_spell_ability_condition_keeps_if_it_has_surface() {
        let mut filter = ObjectFilter::creature().with_ability_marker("mutate");
        filter.cast_by = Some(PlayerFilter::You);
        filter.set_trailing_candidate_ability_condition_surface(true);
        let reduction = CostReduction::new(filter, Value::Fixed(1));

        assert_eq!(
            reduction.display(),
            "Each creature spell you cast costs {1} less to cast if it has mutate"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_keeps_typed_card_types_among_scope() {
        let reduction = ThisSpellCostReduction::new(
            Value::CardTypesAmong(
                ObjectFilter::default()
                    .in_zone(crate::zone::Zone::Graveyard)
                    .owned_by(PlayerFilter::You)
                    .single_graveyard(),
            ),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each card type among cards in your graveyard"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_preserves_domain_ability_word() {
        let reduction = ThisSpellCostReduction::new(
            Value::BasicLandTypesAmong(ObjectFilter::land().you_control()),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "Domain — This spell costs {1} less to cast for each basic land type among lands you control"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_handles_colors_among() {
        let reduction = ThisSpellCostReduction::new(
            Value::ColorsAmong(ObjectFilter::permanent().you_control()),
            Always,
        );

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each color among permanents you control"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_uses_instant_and_sorcery_card_template() {
        let mut filter = ObjectFilter::default().in_zone(Zone::Graveyard);
        filter.owner = Some(PlayerFilter::You);
        filter.card_types = vec![CardType::Instant, CardType::Sorcery];
        let reduction = ThisSpellCostReduction::new(Value::Count(filter), Always);

        assert_eq!(
            reduction.display(),
            "This spell costs {1} less to cast for each instant and sorcery card in your graveyard"
        );
    }

    #[test]
    fn this_spell_cost_reduction_display_uses_dynamic_adventure_tail() {
        let mut filter = ObjectFilter::default().in_zone(Zone::Graveyard);
        filter.owner = Some(PlayerFilter::You);
        filter.card_types = vec![CardType::Instant, CardType::Sorcery];
        filter.subtypes = vec![Subtype::Adventure];
        filter.type_or_subtype_union = true;
        let reduction = ThisSpellCostReduction::new(Value::Count(filter), Always);

        assert_eq!(
            reduction.display(),
            "This spell costs {X} less to cast, where X is the number of cards in your graveyard that are instant cards, sorcery cards, and/or have an Adventure"
        );
    }

    #[test]
    fn global_cost_reduction_display_preserves_generic_chosen_type_filter() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::You);
        filter.chosen_creature_type = true;
        let reduction = CostReduction::new(filter, Value::Fixed(1));

        assert_eq!(
            reduction.display(),
            "spells you cast of the chosen type cost {1} less to cast"
        );
    }

    #[test]
    fn chosen_option_cost_increase_uses_modal_label_and_target_union() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::Opponent);
        filter.targets_player = Some(PlayerFilter::You);
        filter.targets_object = Some(Box::new(ObjectFilter::permanent().you_control()));
        filter.targets_any_of = true;
        let increase = CostIncrease::new(filter, Value::Fixed(2)).with_condition(
            crate::ConditionExpr::SourceChosenOption("dragons".to_string()),
        );

        assert_eq!(
            increase.display(),
            "• Dragons — Spells your opponents cast that target you or a permanent you control cost {2} more to cast"
        );
    }

    #[test]
    fn colored_chosen_type_reduction_display_keeps_colored_only_rule() {
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::You);
        filter.chosen_creature_type = true;
        let reduction = CostReductionManaCost::new(
            filter,
            ManaCost::from_symbols(vec![
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Red,
                ManaSymbol::Green,
            ]),
        );

        assert_eq!(
            reduction.display(),
            "spells you cast of the chosen type cost {W}{U}{B}{R}{G} less to cast. This effect reduces only the amount of colored mana you pay"
        );
    }

    #[test]
    fn mana_symbol_cost_modifiers_preserve_per_target_surface() {
        let reduction = CostReductionManaCost::new(
            ObjectFilter::default(),
            ManaCost::from_symbols(vec![ManaSymbol::White]),
        )
        .with_per_target();
        let increase = CostIncreaseManaCost::new(
            ObjectFilter::default(),
            ManaCost::from_symbols(vec![ManaSymbol::Blue]),
        )
        .with_per_target();

        assert!(
            reduction
                .display()
                .contains("{W} less to cast for each target")
        );
        assert!(
            increase
                .display()
                .contains("{U} more to cast for each target")
        );
    }

    #[test]
    fn flashback_scoped_commander_reduction_uses_canonical_surface() {
        let mut battlefield = ObjectFilter::default();
        battlefield.zone = Some(Zone::Battlefield);
        battlefield.owner = Some(PlayerFilter::You);
        battlefield.is_commander = true;
        let mut command_zone = battlefield.clone();
        command_zone.zone = Some(Zone::Command);
        let mut commanders = ObjectFilter::default();
        commanders.any_of = vec![battlefield, command_zone];

        let reduction = ThisSpellCostReduction::new(
            Value::GreatestManaValue(commanders),
            ThisSpellCostCondition::Always,
        )
        .with_alternative_cast(AlternativeCastKind::Flashback);

        assert_eq!(
            reduction.display(),
            "This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone"
        );
    }
}

#[cfg(test)]
mod alternative_payment_cost_gate_tests {
    use super::*;
    #[test]
    fn prospective_receipt_condition_does_not_erase_unknown_dates() {
        let mut game = crate::GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = crate::PlayerId::from_index(0);
        let definition = crate::cards::CardDefinitionBuilder::new(crate::CardId::new(), "Payment gate")
            .card_types(vec![crate::CardType::Sorcery]).build();
        let source = game.create_object_from_definition(&definition, alice, crate::Zone::Hand);
        let reference = crate::cost::OptionalCostRef::new(crate::cost::OptionalCostKind::AlternativeCast(
            ironsmith_core::AlternativeCostReference::by_name("Sneak", None)));
        for negated in [false, true] {
            let mut branch = game.clone();
            let mut paid = crate::cost::OptionalCostsPaid::default();
            paid.mark_label_paid(reference.clone());
            let mut condition = crate::effect::Condition::ThisSpellPaidLabel(reference.clone().this_turn());
            if negated { condition = crate::effect::Condition::Not(Box::new(condition)); }
            let (root, meter) = branch.begin_token_resource_scope();
            assert!(!condition_expr_matches_for_cast(&branch, source, alice, &condition, Some(&paid)));
            assert!(matches!(branch.token_resource_failure(), Some(crate::effects::ExecutionError::IncompleteEvidence(_))));
            branch.end_token_resource_scope(root, &meter);
        }
    }
}
