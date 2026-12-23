use super::*;

pub(super) fn strip_render_heading(line: &str) -> String {
    let Some((prefix, rest)) = line.split_once(':') else {
        return line.trim().to_string();
    };
    if is_render_heading_prefix(prefix) {
        rest.trim().to_string()
    } else {
        line.trim().to_string()
    }
}

pub(super) fn is_keyword_phrase(phrase: &str) -> bool {
    let lower = phrase.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if is_landwalk_keyword_phrase(&lower) {
        return true;
    }
    if lower.starts_with("protection from ") {
        return true;
    }
    if lower.starts_with("hexproof from ") {
        return true;
    }
    if lower.starts_with("partner with ") || lower.starts_with("partner\u{2014}") {
        return true;
    }
    if lower.starts_with("ward ") {
        return true;
    }
    if lower == "sunburst"
        || lower.starts_with("bushido ")
        || lower.starts_with("cleave ")
        || lower.starts_with("frenzy ")
        || lower.starts_with("fading ")
        || lower.starts_with("fabricate ")
        || lower.starts_with("graft ")
        || lower.starts_with("modular ")
        || lower.starts_with("poisonous ")
        || lower.starts_with("rampage ")
        || lower.starts_with("renown ")
        || lower.starts_with("transfigure ")
        || lower.starts_with("transmute ")
        || lower.starts_with("toxic ")
    {
        return true;
    }
    matches!(
        lower.as_str(),
        "cascade"
            | "exalted"
            | "flying"
            | "first strike"
            | "double strike"
            | "deathtouch"
            | "defender"
            | "flash"
            | "haste"
            | "hexproof"
            | "indestructible"
            | "intimidate"
            | "lifelink"
            | "menace"
            | "reach"
            | "skulk"
            | "shroud"
            | "trample"
            | "trample over planeswalkers"
            | "devoid"
            | "vigilance"
            | "fear"
            | "flanking"
            | "shadow"
            | "horsemanship"
            | "phasing"
            | "wither"
            | "infect"
            | "changeling"
            | "battle cry"
            | "daybound"
            | "dethrone"
            | "enlist"
            | "extort"
            | "evolve"
            | "ingest"
            | "melee"
            | "myriad"
            | "nightbound"
            | "prowess"
            | "provoke"
            | "riot"
            | "training"
            | "station"
            | "persist"
            | "undying"
            | "partner"
            | "assist"
            | "doctor's companion"
    )
}

fn is_landwalk_keyword_phrase(lower: &str) -> bool {
    if matches!(
        lower,
        "landwalk" | "nonbasic landwalk" | "artifact landwalk" | "legendary landwalk"
    ) {
        return true;
    }

    is_landwalk_subtype_compound(lower)
}

fn is_landwalk_subtype_compound(lower: &str) -> bool {
    matches!(
        lower,
        "plainswalk" | "islandwalk" | "swampwalk" | "mountainwalk" | "forestwalk" | "desertwalk"
    )
}

pub(super) fn split_have_clause(clause: &str) -> Option<(String, String)> {
    let trimmed = clause.trim();
    for verb in [" have ", " has "] {
        if let Some(idx) = trimmed.to_ascii_lowercase().find(verb) {
            let subject = trimmed[..idx].trim();
            let keyword = trimmed[idx + verb.len()..].trim();
            let keyword = keyword.trim_end_matches('.');
            if !subject.is_empty()
                && (is_keyword_phrase(keyword)
                    || normalize_keyword_list_phrase(keyword).is_some()
                    || normalize_keyword_and_phrase(keyword).is_some())
            {
                return Some((subject.to_string(), keyword.to_string()));
            }
        }
    }
    None
}

pub(super) fn split_lose_all_abilities_clause(clause: &str) -> Option<String> {
    let trimmed = clause.trim().trim_end_matches('.');
    for verb in [" loses all abilities", " lose all abilities"] {
        if let Some(subject) = trimmed.strip_suffix(verb) {
            let subject = subject.trim();
            if !subject.is_empty() {
                return Some(subject.to_string());
            }
        }
    }
    None
}

pub(super) fn extract_base_pt_tail_for_subject(line: &str, subject: &str) -> Option<String> {
    for verb in ["has", "have"] {
        let prefix = format!("{subject} {verb} base power and toughness ");
        if let Some(pt) = line.strip_prefix(&prefix) {
            return Some(pt.trim().to_string());
        }
    }
    None
}

pub(super) fn subject_is_plural(subject: &str) -> bool {
    let lower = subject.trim().to_ascii_lowercase();
    lower.ends_with('s')
}

pub(super) fn split_subject_predicate_clause(line: &str) -> Option<(&str, &str, &str)> {
    let mut candidates = Vec::new();
    for verb in [
        " gets ",
        " get ",
        " has ",
        " have ",
        " gains ",
        " gain ",
        " is ",
        " are ",
        " can't be ",
    ] {
        for (idx, _) in line.match_indices(verb) {
            candidates.push((idx, verb));
        }
    }
    candidates.sort_by_key(|(idx, _)| *idx);
    let (idx, verb) = candidates.iter().copied().find(|(idx, _)| {
        let subject_prefix = line[..*idx].trim().to_ascii_lowercase();
        let is_relative_characteristic = subject_prefix.ends_with(" that");
        !is_relative_characteristic
    })?;
    let subject = line[..idx].trim();
    let rest = line[idx + verb.len()..].trim();
    // A verb in a later sentence is not a predicate of the whole line.
    // In particular, linked reveal groups retain separate producer/trigger
    // identities even when their sentence prefixes happen to be identical.
    if !subject.is_empty() && !subject.contains(". ") && !rest.is_empty() {
        Some((subject, verb.trim(), rest))
    } else {
        None
    }
}

/// [`split_subject_predicate_clause`], also reading a loss predicate
/// ("... controls lose all creature types") as the clause's verb.
fn split_subject_predicate_or_loss_clause(line: &str) -> Option<(&str, &str, &str)> {
    if let Some(split) = split_subject_predicate_clause(line)
    {
        return Some(split);
    }
    let (idx, verb) = [" loses ", " lose "]
        .into_iter()
        .filter_map(|verb| line.find(verb).map(|idx| (idx, verb)))
        .min_by_key(|(idx, _)| *idx)?;
    let subject = line[..idx].trim();
    let rest = line[idx + verb.len()..].trim();
    // A trigger or condition head ("Whenever you lose life, ...") is not an
    // object subject.
    let lower_subject = subject.to_ascii_lowercase();
    if ["whenever ", "when ", "at ", "if ", "as long as "]
        .iter()
        .any(|head| lower_subject.starts_with(head))
        || subject.contains(',')
    {
        return None;
    }
    (!subject.is_empty() && !rest.is_empty()).then_some((subject, verb.trim(), rest))
}

fn split_attack_or_block_restriction_clause(line: &str) -> Option<(&str, &str)> {
    let line = line.trim().trim_end_matches('.');
    for tail in [
        " attacks each combat if able",
        " attack each combat if able",
        " attacks each turn if able",
        " attack each turn if able",
        " blocks each combat if able",
        " block each combat if able",
        " attacks or blocks each combat if able",
        " attack or block each combat if able",
    ] {
        if let Some(subject) = line.strip_suffix(tail)
            && !subject.trim().is_empty()
        {
            return Some((subject.trim(), tail.trim()));
        }
    }
    None
}

#[derive(Debug, Clone)]
struct ConditionalSubjectPredicate {
    condition: String,
    condition_precedes_subject: bool,
    subject: String,
    verb: String,
    predicate: String,
}

fn parse_conditional_subject_predicate(line: &str) -> Option<ConditionalSubjectPredicate> {
    let trimmed = line.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }

    // The first comma may introduce a legendary title rather than
    // the consequent. Prefer the boundary after a tapped-state clause.
    let state_boundary = [" is tapped, ", " is untapped, "]
        .into_iter()
        .find_map(|marker| trimmed.find(marker).map(|i| i + marker.len() - 2));
    if let Some((condition, body)) = state_boundary
        .map(|i| (&trimmed[..i], &trimmed[i + 2..]))
        .or_else(|| trimmed.split_once(", "))
    {
        let condition = condition.trim();
        let normalized_condition = if condition.to_ascii_lowercase().starts_with("as long as ") {
            condition.to_string()
        } else {
            String::new()
        };
        if !normalized_condition.is_empty() {
            let (subject, verb, predicate) = split_subject_predicate_clause(body)?;
            return Some(ConditionalSubjectPredicate {
                condition: normalized_condition,
                condition_precedes_subject: true,
                subject: subject.trim().to_string(),
                verb: verb.trim().to_string(),
                predicate: predicate.trim().to_string(),
            });
        }
    }

    let (subject, verb, predicate_with_condition) = split_subject_predicate_clause(trimmed)?;
    let (predicate, condition) = predicate_with_condition.rsplit_once(" as long as ")?;
    Some(ConditionalSubjectPredicate {
        condition: format!("As long as {}", condition.trim()),
        condition_precedes_subject: false,
        subject: subject.trim().to_string(),
        verb: verb.trim().to_string(),
        predicate: predicate.trim().to_string(),
    })
}

fn is_creature_addition_predicate(predicate: &str) -> bool {
    let lower = predicate.trim().to_ascii_lowercase();
    lower == "a creature in addition to its other types"
        || lower == "creature in addition to its other types"
        || lower == "creatures in addition to their other types"
}

fn subtype_addition_predicate(predicate: &str) -> Option<String> {
    let trimmed = predicate.trim();
    let lower = trimmed.to_ascii_lowercase();
    // "Creatures you control are the chosen type. The same is true for ..."
    // (Conspiracy): a replacing chosen-type change shares the same surface.
    // The audit names the chosen kind ("the chosen creature type"); Maskwood
    // Nexus: "Creatures you control are every creature type. The same is
    // true for ...".
    if matches!(lower.as_str(), "the chosen type" | "the chosen creature type" | "every creature type") {
        return Some(lower);
    }
    for suffix in [
        " in addition to its other types",
        " in addition to their other types",
        " in addition to its other creature types",
        " in addition to their other creature types",
    ] {
        if lower.ends_with(suffix) {
            let subtype = trimmed[..trimmed.len() - suffix.len()].trim();
            if subtype.is_empty() || is_creature_addition_predicate(trimmed) {
                return None;
            }
            return Some(singularize_terminal_subject_word(subtype));
        }
    }
    None
}

#[derive(Debug, Clone)]
struct TypeAdditionLine {
    subject: String,
    verb: String,
    type_phrase: String,
}

fn normalize_owned_card_subject(subject: &str) -> String {
    let subject = subject.trim();
    let lower = subject.to_ascii_lowercase();
    let Some((noun, _)) = lower.split_once(" in your ") else {
        return subject.to_string();
    };
    // Only fold a complete set of off-battlefield card zones with the same
    // qualification on every arm. Partial lists must keep their locations.
    let zones = ["hand", "library", "graveyard", "exile", "command zone"];
    if noun.ends_with(" cards")
        && lower.split(" or ").count() == zones.len()
        && zones.iter().all(|zone| {
            let arm = format!("{noun} in your {zone}");
            lower.split(" or ").any(|part| part == arm)
        })
    {
        return format!(
            "{} you own that aren't on the battlefield",
            &subject[..noun.len()]
        );
    }
    subject.to_string()
}

fn parse_type_addition_line(line: &str) -> Option<TypeAdditionLine> {
    let trimmed = line.trim().trim_end_matches('.');
    let (subject, verb, predicate) = split_subject_predicate_clause(trimmed)?;
    if !matches!(verb, "is" | "are") {
        return None;
    }
    let type_phrase = subtype_addition_predicate(predicate)?;
    Some(TypeAdditionLine {
        subject: normalize_owned_card_subject(subject.trim()),
        verb: verb.trim().to_string(),
        type_phrase,
    })
}

pub(super) fn merge_same_true_type_addition_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut idx = 0usize;

    while idx < lines.len() {
        let Some(first) = parse_type_addition_line(&lines[idx]) else {
            merged.push(lines[idx].clone());
            idx += 1;
            continue;
        };

        let mut same_true_subjects = Vec::new();
        let mut consumed = 1usize;
        while idx + consumed < lines.len() {
            let Some(next) = parse_type_addition_line(&lines[idx + consumed]) else {
                break;
            };
            if !first.type_phrase.eq_ignore_ascii_case(&next.type_phrase)
                || !first.verb.eq_ignore_ascii_case(&next.verb)
            {
                break;
            }
            same_true_subjects.push(lowercase_first(&next.subject));
            consumed += 1;
        }

        if same_true_subjects.len() < 2 {
            merged.push(lines[idx].clone());
            idx += 1;
            continue;
        }

        merged.push(format!(
            "{} The same is true for {}.",
            lines[idx].trim(),
            join_with_and(&same_true_subjects)
        ));
        idx += consumed;
    }

    merged
}

#[derive(Debug, Clone)]
struct ColorLine {
    subject: String,
    verb: String,
    color: String,
}

fn parse_color_line(line: &str) -> Option<ColorLine> {
    let trimmed = line.trim().trim_end_matches('.');
    let (subject, verb, predicate) = split_subject_predicate_clause(trimmed)?;
    if !matches!(verb, "is" | "are") || !is_color_predicate(predicate) {
        return None;
    }

    Some(ColorLine {
        subject: normalize_owned_card_subject(subject),
        verb: verb.trim().to_string(),
        color: predicate.trim().to_string(),
    })
}

fn is_color_predicate(predicate: &str) -> bool {
    matches!(
        predicate.trim().to_ascii_lowercase().as_str(),
        "white" | "blue" | "black" | "red" | "green" | "colorless"
    )
}

pub(super) fn merge_same_true_color_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut idx = 0usize;

    while idx < lines.len() {
        let Some(first) = parse_color_line(&lines[idx]) else {
            merged.push(lines[idx].clone());
            idx += 1;
            continue;
        };

        let mut same_true_subjects = Vec::new();
        let mut consumed = 1usize;
        while idx + consumed < lines.len() {
            let Some(next) = parse_color_line(&lines[idx + consumed]) else {
                break;
            };
            if !first.color.eq_ignore_ascii_case(&next.color)
                || !first.verb.eq_ignore_ascii_case(&next.verb)
            {
                break;
            }
            same_true_subjects.push(lowercase_first(&next.subject));
            consumed += 1;
        }

        if same_true_subjects.len() < 2 {
            merged.push(lines[idx].clone());
            idx += 1;
            continue;
        }

        merged.push(format!(
            "{} The same is true for {}.",
            lines[idx].trim(),
            join_with_and(&same_true_subjects)
        ));
        idx += consumed;
    }

    merged
}

fn singularize_terminal_subject_word(phrase: &str) -> String {
    if let Some((head, tail)) = phrase.rsplit_once(' ') {
        let singular = singularize_subject_word(tail);
        if head.trim().is_empty() {
            singular
        } else {
            format!("{head} {singular}")
        }
    } else {
        singularize_subject_word(phrase)
    }
}

pub(super) fn singularize_subject_word(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    let preserve_cap = word
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_uppercase());
    let make_case = |singular: &str| {
        if preserve_cap {
            capitalize_first(singular)
        } else {
            singular.to_string()
        }
    };

    if lower == "mice" {
        return make_case("mouse");
    }
    if lower == "elves" {
        return make_case("elf");
    }
    if lower == "dwarves" {
        return make_case("dwarf");
    }
    if lower.ends_with('s') && word.len() > 1 {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

fn can_merge_conditional_state_bundle(
    left: &ConditionalSubjectPredicate,
    right: &ConditionalSubjectPredicate,
) -> bool {
    matches!(left.verb.as_str(), "is" | "are")
        && matches!(right.verb.as_str(), "is" | "are")
        && conditioned_subjects_equivalent(&left.subject, &right.subject)
        && conditioned_conditions_equivalent(&left.condition, &right.condition, &left.subject)
}

/// A colon outside quotes is an activated ability's cost boundary; one inside
/// a granted quoted ability ("has \"{R/W}: ...\"") is not.
fn has_unquoted_colon(line: &str) -> bool {
    let mut in_quote = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quote = !in_quote,
            ':' if !in_quote => return true,
            _ => {}
        }
    }
    false
}

fn conditioned_subjects_equivalent(left: &str, right: &str) -> bool {
    conditioned_subject_key(left) == conditioned_subject_key(right)
}

fn conditioned_subject_key(subject: &str) -> String {
    let lower = subject.trim().to_ascii_lowercase();
    if lower == "this source" {
        return "this creature".to_string();
    }
    // A noncreature source's own noun and the generic "this source" name the
    // same object (The Aetherspark: "this Equipment" / "this source").
    if matches!(lower.as_str(), "this equipment" | "this artifact") {
        return "this creature".to_string();
    }
    if let Some(rest) = lower.strip_prefix("each creature ") {
        return format!("creatures {rest}");
    }
    lower
}

fn conditioned_conditions_equivalent(left: &str, right: &str, subject: &str) -> bool {
    if left.eq_ignore_ascii_case(right) {
        return true;
    }

    let subject = conditioned_subject_key(subject);
    let attached_subject = if subject.starts_with("enchanted ") {
        Some("enchanted creature")
    } else {
        None
    };

    let condition_key = |condition: &str| {
        let mut key = condition.trim().to_ascii_lowercase();
        if let Some(attached_subject) = attached_subject {
            for source_phrase in [
                "the permanent this source is attached to",
                "the permanent this aura is attached to",
                "the permanent this equipment is attached to",
            ] {
                key = key.replace(source_phrase, attached_subject);
            }
        }
        // Different producers also disagree on the source reference noun
        // ("this" vs "this creature"); the key is only compared, never shown.
        for source_form in ["as long as this is ", "as long as this source is "] {
            key = key.replace(source_form, "as long as this creature is ");
        }
        // Threshold-style producers word the same graveyard census two ways.
        key = key.to_string();
        // Producers disagree on whether "and/or" keeps its slash.
        key = key.to_string();
        // "the permanent this source is attached to is a red permanent" and
        // "enchanted creature is red" test the same color (Scourge of the
        // Nobilis).
        if attached_subject.is_some() {
            for color in ["white", "blue", "black", "red", "green"] {
                key = key.replace(&format!(" is a {color} permanent"), &format!(" is {color}"));
            }
        }
        key
    };

    if condition_key(left) == condition_key(right) {
        return true;
    }

    false
}

pub(super) fn can_merge_subject_predicates(left_verb: &str, right_verb: &str) -> bool {
    let is_get = |verb: &str| matches!(verb, "gets" | "get");
    let is_trait = |verb: &str| matches!(verb, "has" | "have" | "gains" | "gain");
    let is_state = |verb: &str| matches!(verb, "is" | "are");
    let is_cant_be = |verb: &str| verb == "can't be";
    let is_lose = |verb: &str| matches!(verb, "loses" | "lose");

    // "have base power and toughness 3/3 and lose all creature types"
    // (Curse of Conformity): a trailing loss shares the subject.
    (is_lose(right_verb) && (is_trait(left_verb) || is_get(left_verb) || is_state(left_verb)))
        || (is_get(left_verb) && is_trait(right_verb))
        || (is_trait(left_verb) && is_get(right_verb))
        || (is_trait(left_verb) && is_trait(right_verb))
        || (is_trait(left_verb) && is_state(right_verb))
        || (is_state(left_verb) && is_trait(right_verb))
        || ((left_verb == "gets" && right_verb == "is")
            || (left_verb == "is" && right_verb == "gets"))
        || (is_state(left_verb) && is_state(right_verb))
        || (is_cant_be(left_verb) && (is_get(right_verb) || is_trait(right_verb)))
        || (is_cant_be(right_verb) && (is_get(left_verb) || is_trait(left_verb)))
}

fn format_conditioned_subject_predicate_merge(
    left: &ConditionalSubjectPredicate,
    left_predicate: &str,
    right_verb: &str,
    right_predicate: &str,
) -> String {
    // A gate that leads the sentence leaves the last granted quote at its
    // end, so that quote closes with the ability's period; the engine
    // reading left it open because its own gate followed it.
    let closed_right = close_sentence_final_granted_quote(right_predicate);
    let right_last = closed_right.as_str();
    let condition = left
        .condition
        .trim_start_matches("As long as ")
        .trim();
    let is_get = |verb: &str| matches!(verb, "gets" | "get");
    let is_trait = |verb: &str| matches!(verb, "has" | "have" | "gains" | "gain");
    let is_cant_be_blocked = |verb: &str, predicate: &str| {
        verb == "can't be" && predicate.eq_ignore_ascii_case("blocked")
    };
    if is_cant_be_blocked(right_verb, right_predicate) {
        return format!(
            "As long as {condition}, {} {} {} and can't be blocked",
            lowercase_first(&left.subject),
            left.verb,
            left_predicate,
        );
    }
    if is_cant_be_blocked(&left.verb, left_predicate) {
        return format!(
            "As long as {condition}, {} {right_verb} {right_predicate} and can't be blocked",
            lowercase_first(&left.subject),
        );
    }
    if is_get(&left.verb) && is_trait(right_verb) {
        if let Some((pump, granted_keywords)) = left_predicate.rsplit_once(" and has ") {
            return format!(
                "As long as {condition}, {} {} {pump} and has {granted_keywords} and {right_last}",
                lowercase_first(&left.subject),
                left.verb,
            );
        }
        return format!(
            "As long as {condition}, {} {} {} and {} {}",
            lowercase_first(&left.subject),
            left.verb,
            left_predicate,
            have_verb_for_subject(&left.subject),
            right_last
        );
    }
    if is_trait(&left.verb) && is_trait(right_verb) {
        // A trailing condition cannot follow a quoted ability's own period.
        if !left.condition_precedes_subject && !right_predicate.trim_end().ends_with('"') {
            return format!(
                "{} {} {} and {} as long as {condition}",
                left.subject,
                have_verb_for_subject(&left.subject),
                left_predicate,
                right_predicate
            );
        }
        return format!(
            "As long as {condition}, {} {} {} and {}",
            lowercase_first(&left.subject),
            have_verb_for_subject(&left.subject),
            left_predicate,
            right_last
        );
    }
    // "As long as The Aetherspark is attached to a creature, The Aetherspark
    // can't be attacked and has \"...\"": a trailing condition cannot follow
    // the quoted grant, so it leads.
    if left.verb == "can't be" && is_trait(right_verb) && right_predicate.trim_end().ends_with('"') {
        return format!(
            "As long as {condition}, {} can't be {} and {} {}",
            lowercase_first(&left.subject),
            left_predicate,
            have_verb_for_subject(&left.subject),
            right_last
        );
    }
    let is_state = |verb: &str| matches!(verb, "is" | "are");
    if (is_trait(&left.verb) && is_state(right_verb))
        || (is_state(&left.verb) && is_trait(right_verb))
    {
        return format!(
            "As long as {condition}, {} {} {} and {} {}",
            lowercase_first(&left.subject),
            left.verb,
            left_predicate,
            right_verb,
            right_last
        );
    }
    format!(
        "{} {} {} and {} {} as long as {}",
        left.subject, left.verb, left_predicate, right_verb, right_predicate, condition
    )
}

/// The sentence-final granted quote of a predicate, re-rendered through the
/// engine's granted-ability quoting as terminal: `has "X"` -> `has "X."`.
fn close_sentence_final_granted_quote(predicate: &str) -> String {
    let Some(open) = predicate.strip_suffix('"') else {
        return predicate.to_string();
    };
    let Some(at) = open.rfind('"') else {
        return predicate.to_string();
    };
    let quoted =
        crate::static_abilities::quote_granted_ability_reading_within(open[at + 1..].to_string(), true, false);
    if !quoted.starts_with('"') {
        return predicate.to_string();
    }
    format!("{}{quoted}", &open[..at])
}

pub(super) fn during_your_turn_subject_and_verb(subject: &str, verb: &str) -> (String, String) {
    if subject.eq_ignore_ascii_case("each creature you control") {
        let plural = match verb {
            "gets" => "get",
            "has" => "have",
            "gains" => "gain",
            other => other,
        };
        return ("creatures you control".to_string(), plural.to_string());
    }
    (lowercase_first(subject), verb.to_string())
}

pub(super) fn normalize_keyword_predicate_case(predicate: &str) -> String {
    let trimmed = predicate.trim();
    if is_keyword_phrase(trimmed) {
        return trimmed.to_ascii_lowercase();
    }
    if let Some(joined) = normalize_keyword_list_phrase(trimmed) {
        return joined;
    }
    if let Some(joined) = normalize_keyword_and_phrase(trimmed) {
        return joined;
    }
    if let Some((keyword, condition)) = trimmed.split_once(" as long as ")
        && is_keyword_phrase(keyword)
    {
        return format!("{} as long as {condition}", keyword.to_ascii_lowercase());
    }
    trimmed.to_string()
}

pub(super) fn normalize_keyword_list_phrase(text: &str) -> Option<String> {
    let parts = text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        return None;
    }
    if !parts.iter().all(|part| is_keyword_phrase(part)) {
        return None;
    }
    let repeated = parts.iter().map(|part| part.to_string()).collect::<Vec<_>>();
    if let Some(list) = render_repeated_keyword_list(&repeated) {
        return Some(lowercase_first(&list));
    }
    Some(
        parts
            .iter()
            .map(|part| part.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" and "),
    )
}

pub(super) fn normalize_keyword_and_phrase(text: &str) -> Option<String> {
    let parts = text
        .split(" and ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        return None;
    }
    if !parts.iter().all(|part| is_keyword_phrase(part)) {
        return None;
    }
    let repeated = parts.iter().map(|part| part.to_string()).collect::<Vec<_>>();
    if let Some(list) = render_repeated_keyword_list(&repeated) {
        return Some(lowercase_first(&list));
    }
    Some(
        parts
            .iter()
            .map(|part| part.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" and "),
    )
}

/// "If X is 4 or more, do all of the above." (Multiple Choice): a final
/// conditional line whose bodies repeat, in order, the bodies of every
/// preceding conditional line names them all at once.
pub(super) fn collapse_repeated_conditional_bodies(lines: Vec<String>) -> Vec<String> {
    fn conditional_prefix(line: &str) -> Option<&str> {
        let trimmed = line.trim();
        if !trimmed.starts_with("If ") {
            return None;
        }
        let comma = trimmed.find(", ")?;
        Some(&trimmed[..comma + 2])
    }
    fn body_key(body: &str) -> String {
        body.trim().trim_end_matches('.').trim().to_ascii_lowercase()
    }
    if lines.len() < 3 {
        return lines;
    }
    let Some(prefix) = conditional_prefix(&lines[lines.len() - 1]).map(str::to_string) else {
        return lines;
    };
    // The trailing run of lines sharing that condition.
    let mut last = lines.len() - 1;
    while last > 0 && conditional_prefix(&lines[last - 1]) == Some(prefix.as_str()) {
        last -= 1;
    }
    let separator = format!(". {prefix}");
    let mut bodies = Vec::new();
    for line in &lines[last..] {
        let text = line.trim().trim_end_matches('.');
        bodies.extend(text[prefix.len()..].split(separator.as_str()).map(body_key));
    }
    if bodies.len() < 2 || bodies.len() != last {
        return lines;
    }
    let earlier = lines[..last]
        .iter()
        .map(|line| {
            conditional_prefix(line)
                .filter(|earlier_prefix| *earlier_prefix != prefix.as_str())
                .map(|earlier_prefix| body_key(&line.trim()[earlier_prefix.len()..]))
        })
        .collect::<Option<Vec<_>>>();
    if earlier.as_ref() != Some(&bodies) {
        return lines;
    }
    let mut collapsed = lines[..last].to_vec();
    collapsed.push(format!("{prefix}do all of the above."));
    collapsed
}

pub(super) fn merge_adjacent_subject_predicate_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::new();
    let mut idx = 0usize;

    while idx < lines.len() {
        // An earlier static-keyword compaction may have attached the first
        // half of a separately authored grant to a count anthem:
        //
        //   enchanted creature gets ... for each ... and has vigilance
        //   enchanted creature has {W}, {T}: ...
        //
        // The typed count surface and keyword/activated pair let us recover
        // the authored boundary without conflating the anthem with the grant.
        if idx + 1 < lines.len()
            && let Some((left_subject, left_verb, left_predicate)) =
                split_subject_predicate_clause(&lines[idx])
            && let Some((right_subject, right_verb, right_predicate)) =
                split_subject_predicate_clause(&lines[idx + 1])
            && matches!(left_verb, "gets" | "get")
            && matches!(right_verb, "has" | "have" | "gains" | "gain")
            && right_predicate.contains(':')
            && conditioned_subjects_equivalent(left_subject, right_subject)
        {
            let grant_marker = if left_verb == "gets" {
                " and has "
            } else {
                " and have "
            };
            let left_predicate = left_predicate.trim_end_matches('.');
            if let Some((count_predicate, keyword)) = left_predicate.rsplit_once(grant_marker)
                && count_predicate.to_ascii_lowercase().contains(" for each ")
                && is_keyword_phrase(keyword.trim_end_matches('.'))
            {
                let period = if lines[idx].trim().ends_with('.') {
                    "."
                } else {
                    ""
                };
                let activated = quote_granted_triggered_ability(&normalize_keyword_predicate_case(
                    right_predicate,
                ));
                merged.push(format!(
                    "{left_subject} {left_verb} {count_predicate}{period}"
                ));
                merged.push(format!(
                    "{left_subject} {} {} and {activated}",
                    have_verb_for_subject(left_subject),
                    normalize_keyword_predicate_case(keyword.trim_end_matches('.'))
                ));
                idx += 2;
                continue;
            }
        }
        if idx + 1 < lines.len()
            && let Some((left_subject, left_verb, left_predicate)) =
                split_subject_predicate_clause(&lines[idx])
            && let Some((right_subject, right_verb, right_predicate)) =
                split_subject_predicate_clause(&lines[idx + 1])
            && matches!(left_verb, "gets" | "get")
            && left_predicate.to_ascii_lowercase().contains(" for each ")
            && matches!(right_verb, "has" | "have" | "gains" | "gain")
            && conditioned_subjects_equivalent(left_subject, right_subject)
            && right_predicate.find(':').is_some_and(|colon| {
                right_predicate[..colon]
                    .split(" and ")
                    .map(|part| part.trim().trim_matches('"'))
                    .any(is_keyword_phrase)
            })
        {
            merged.push(lines[idx].clone());
            idx += 1;
            continue;
        }
        if idx + 1 < lines.len() {
            let left = lines[idx].trim().trim_end_matches('.');
            let right = lines[idx + 1].trim().trim_end_matches('.');
            // "Enchanted creature can't become untapped and can't have
            // counters put on it" (Blossombind): a counter-placement ban on
            // the same subject continues its preceding restriction.
            if let Some((subject, restriction)) = left.split_once(" can't ")
                && !subject.is_empty()
                && !subject.contains(',')
                && !subject.contains(':')
                && right == format!("{subject} can't have counters put on it")
            {
                merged.push(format!(
                    "{subject} can't {restriction} and can't have counters put on it"
                ));
                idx += 2;
                continue;
            }
        }
        // A global grant can author the direct combat restriction before its
        // keyword ("All creatures ... attack ... and have double strike"),
        // while the canonical oracle surface puts the trait first. Keep the
        // two typed grants structural and compact either ordering here.
        if idx + 1 < lines.len()
            && let Some((restriction_subject, restriction_tail)) =
                split_attack_or_block_restriction_clause(&lines[idx])
            && let Some((trait_subject, trait_verb, trait_rest)) =
                split_subject_predicate_clause(&lines[idx + 1])
            && matches!(trait_verb, "has" | "have" | "gains" | "gain")
            // A quoted activated ability on the following line is an authored
            // ability boundary. Compound restriction-and-grant clauses are
            // already preserved structurally by their source-line group.
            && !trait_rest.contains(':')
            && conditioned_subjects_equivalent(restriction_subject, trait_subject)
        {
            let trait_rest =
                normalize_keyword_predicate_case(trait_rest.trim().trim_end_matches('.'));
            merged.push(format!(
                "{trait_subject} {trait_verb} {trait_rest} and {restriction_tail}"
            ));
            idx += 2;
            continue;
        }
        // "Enchanted creature gets +1/+0." + "Enchanted creature can't be
        // blocked." → "Enchanted creature gets +1/+0 and can't be blocked."
        if idx + 1 < lines.len()
            && let Some((left_subject, left_verb, left_rest)) =
                split_subject_predicate_clause(&lines[idx])
            && !left_subject.contains(':')
            && matches!(
                left_verb,
                "gets" | "get" | "has" | "have" | "gains" | "gain"
            )
        {
            let right = lines[idx + 1].trim().trim_end_matches('.');
            let cant_prefix = format!("{left_subject} can't ");
            let plain = |text: &str| {
                let lower = text.to_ascii_lowercase();
                !lower.contains("as long as")
            };
            if let Some(cant_rest) = right.strip_prefix(&cant_prefix)
                && plain(left_rest)
                && plain(cant_rest)
            {
                let left_line = lines[idx].trim().trim_end_matches('.');
                merged.push(format!("{left_line} and can't {cant_rest}"));
                idx += 2;
                continue;
            }
            if let Some((restriction_subject, restriction_tail)) =
                split_attack_or_block_restriction_clause(right)
                && conditioned_subjects_equivalent(left_subject, restriction_subject)
                && plain(left_rest)
            {
                let left_line = lines[idx].trim().trim_end_matches('.');
                merged.push(format!("{left_line} and {restriction_tail}"));
                idx += 2;
                continue;
            }
        }
        if idx + 1 < lines.len()
            && let Some(left_subject) = split_lose_all_abilities_clause(lines[idx].trim())
        {
            let right_trimmed = lines[idx + 1].trim().trim_end_matches('.');
            if let Some(pt) = extract_base_pt_tail_for_subject(right_trimmed, &left_subject) {
                let subject = left_subject.trim().to_string();
                let plural = subject_is_plural(&subject);
                let lose_verb = if plural { "lose" } else { "loses" };
                let have_verb = if plural { "have" } else { "has" };
                merged.push(format!(
                    "{subject} {lose_verb} all abilities and {have_verb} base power and toughness {pt}"
                ));
                idx += 2;
                continue;
            }
            let expected_tail_1 =
                format!("{left_subject} has Doesn't untap during your untap step");
            let expected_tail_2 =
                format!("{left_subject} has doesn't untap during your untap step");
            if right_trimmed.eq_ignore_ascii_case(&expected_tail_1)
                || right_trimmed.eq_ignore_ascii_case(&expected_tail_2)
            {
                merged.push(format!(
                    "{} loses all abilities and doesn't untap during its controller's untap step",
                    left_subject
                ));
                idx += 2;
                continue;
            }
        }
        // A leading-condition line ("As long as this is equipped, Cat
        // creatures you control have double strike") defeats the flat
        // subject split below (its first verb hit is the condition's "is"),
        // so try the conditional pairing on its own first.
        if idx + 1 < lines.len()
            && !has_unquoted_colon(&lines[idx])
            && !has_unquoted_colon(&lines[idx + 1])
            && let (Some(left_conditional), Some(right_conditional)) = (
                parse_conditional_subject_predicate(&lines[idx]),
                parse_conditional_subject_predicate(&lines[idx + 1]),
            )
            && conditioned_subjects_equivalent(
                &left_conditional.subject,
                &right_conditional.subject,
            )
            && conditioned_conditions_equivalent(
                &left_conditional.condition,
                &right_conditional.condition,
                &left_conditional.subject,
            )
            && can_merge_subject_predicates(&left_conditional.verb, &right_conditional.verb)
        {
            let left_predicate = normalize_keyword_predicate_case(&left_conditional.predicate);
            let right_predicate = normalize_keyword_predicate_case(&right_conditional.predicate);
            let right_verb = if matches!(
                right_conditional.verb.as_str(),
                "has" | "have" | "gains" | "gain"
            ) {
                have_verb_for_subject(&left_conditional.subject).to_string()
            } else {
                right_conditional.verb.clone()
            };
            merged.push(format_conditioned_subject_predicate_merge(
                &left_conditional,
                &left_predicate,
                &right_verb,
                &right_predicate,
            ));
            idx += 2;
            continue;
        }
        if idx + 1 < lines.len()
            && let Some((left_subject, left_verb, left_rest)) =
                split_subject_predicate_clause(&lines[idx])
            && let Some((right_subject, right_verb, right_rest)) =
                split_subject_predicate_or_loss_clause(&lines[idx + 1])
            // A top-level colon is the authored boundary between an
            // activated ability's cost and effect. Equal costs do not make
            // separately authored abilities one resolution program.
            && !left_subject.contains(':')
            && !right_subject.contains(':')
            // "If X is 1, ..." / "If X is 3, ...": a leading condition's own
            // verb is not a subject predicate; separately authored
            // conditional lines are separate instructions.
            && !right_subject.starts_with("If ")
            && !right_subject.starts_with("As long as ")
            // A separately authored activated-ability grant must not be
            // absorbed into a neighboring blocking restriction merely
            // because both affect the same attached object.
            && !((left_verb == "can't be" || right_verb == "can't be")
                && (left_rest.contains(':') || right_rest.contains(':')))
            // A non-keyword predicate line ("gets +0/+2 and assigns combat
            // damage ...", Gauntlets of Light) and a following quoted
            // activated-ability grant are separately authored sentences.
            && !(left_rest.contains(" and assigns ")
                && right_rest.trim_start().starts_with('"')
                && right_rest.contains(':'))
            && conditioned_subjects_equivalent(left_subject, right_subject)
            && can_merge_subject_predicates(left_verb, right_verb)
        {
            if let (Some(left_conditional), Some(right_conditional)) = (
                parse_conditional_subject_predicate(&lines[idx]),
                parse_conditional_subject_predicate(&lines[idx + 1]),
            ) {
                if conditioned_subjects_equivalent(
                    &left_conditional.subject,
                    &right_conditional.subject,
                ) && conditioned_conditions_equivalent(
                    &left_conditional.condition,
                    &right_conditional.condition,
                    &left_conditional.subject,
                ) && can_merge_subject_predicates(
                    &left_conditional.verb,
                    &right_conditional.verb,
                ) {
                    let left_predicate =
                        normalize_keyword_predicate_case(&left_conditional.predicate);
                    let right_predicate =
                        normalize_keyword_predicate_case(&right_conditional.predicate);
                    let right_verb = if matches!(
                        right_conditional.verb.as_str(),
                        "has" | "have" | "gains" | "gain"
                    ) {
                        have_verb_for_subject(&left_conditional.subject).to_string()
                    } else {
                        right_conditional.verb.clone()
                    };
                    merged.push(format_conditioned_subject_predicate_merge(
                        &left_conditional,
                        &left_predicate,
                        &right_verb,
                        &right_predicate,
                    ));
                    idx += 2;
                    continue;
                }
                if can_merge_conditional_state_bundle(&left_conditional, &right_conditional) {
                    merged.push(lines[idx].clone());
                    idx += 1;
                    continue;
                }
            }
            if parse_conditional_subject_predicate(&lines[idx]).is_some()
                || parse_conditional_subject_predicate(&lines[idx + 1]).is_some()
            {
                merged.push(lines[idx].clone());
                idx += 1;
                continue;
            }
            let has_sentence_branch = |text: &str| {
                let lower = text.to_ascii_lowercase();
                lower.contains("otherwise")
            };
            if has_sentence_branch(&lines[idx]) || has_sentence_branch(&lines[idx + 1]) {
                merged.push(lines[idx].clone());
                idx += 1;
                continue;
            }
            let left_raw = left_rest.trim_end_matches('.').trim();
            let right_raw = right_rest.trim_end_matches('.').trim();
            let left_rest =
                quote_granted_triggered_ability(&normalize_keyword_predicate_case(left_raw));
            let right_rest =
                quote_granted_triggered_ability(&normalize_keyword_predicate_case(right_raw));
            let singular = have_verb_for_subject(left_subject) == "has";
            let right_verb = match right_verb {
                "has" | "have" => {
                    if singular {
                        "has"
                    } else {
                        "have"
                    }
                }
                "gains" | "gain" => {
                    if singular {
                        "gains"
                    } else {
                        "gain"
                    }
                }
                "gets" | "get" => {
                    if singular {
                        "gets"
                    } else {
                        "get"
                    }
                }
                "is" | "are" => {
                    if singular {
                        "is"
                    } else {
                        "are"
                    }
                }
                other => other,
            }
            .to_string();
            let is_trait = |verb: &str| matches!(verb, "has" | "have" | "gains" | "gain");
            if is_trait(left_verb)
                && is_trait(&right_verb)
                && left_verb.eq_ignore_ascii_case(&right_verb)
                && let (Some(left_quote), Some(right_quote)) = (
                    trim_quoted_ability_sentence_end(&left_rest),
                    quoted_ability_text(&right_rest),
                )
            {
                merged.push(format!(
                    "{left_subject} {left_verb} {left_quote} and {right_quote}"
                ));
                idx += 2;
                continue;
            }
            if is_trait(left_verb)
                && is_trait(&right_verb)
                && left_verb.eq_ignore_ascii_case(&right_verb)
            {
                // The quoted-pair branch above only recognizes abilities with an
                // activation cost. A triggered or static grant reaching here is
                // still the non-final item of an "A" and "B" list, so its
                // sentence-final period has to leave the quote as well —
                // otherwise the line reads as two sentences joined by "And".
                let left_rest =
                    trim_quoted_grant_sentence_end(&left_rest).unwrap_or(left_rest.clone());
                merged.push(format!(
                    "{left_subject} {left_verb} {left_rest} and {right_rest}"
                ));
            } else {
                // A quoted grant that is not the line's last predicate
                // ("has \"…\" and is a Wizard …") also loses its period.
                let left_rest = if is_trait(left_verb) {
                    trim_quoted_grant_sentence_end(&left_rest).unwrap_or(left_rest.clone())
                } else {
                    left_rest
                };
                merged.push(format!(
                    "{left_subject} {left_verb} {left_rest} and {right_verb} {right_rest}"
                ));
            }
            idx += 2;
            continue;
        }
        merged.push(lines[idx].clone());
        idx += 1;
    }

    merged
}

fn trim_quoted_ability_sentence_end(text: &str) -> Option<String> {
    let inner = quoted_ability_inner_text(text)?;
    Some(format!("\"{}\"", inner.trim_end_matches('.')))
}

/// Drop the sentence-final period from inside a fully quoted grant, whether or not
/// it carries an activation cost. Unlike [`trim_quoted_ability_sentence_end`] this
/// does not require a `:` in the ability, so triggered and static grants qualify.
fn trim_quoted_grant_sentence_end(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?;
    let trimmed = inner.trim_end().trim_end_matches('.');
    (!trimmed.is_empty()).then(|| format!("\"{trimmed}\""))
}

fn quoted_ability_text(text: &str) -> Option<String> {
    quoted_ability_inner_text(text).map(|inner| format!("\"{inner}\""))
}

fn quote_granted_triggered_ability(text: &str) -> String {
    let trimmed = text.trim();
    // An ability already quoted keeps its own quotation; a sentence period
    // after it is the line's, not the ability's (Gleam of Authority).
    let body = trimmed.trim_end_matches('.');
    if quoted_ability_text(body).is_some() {
        return body.to_string();
    }
    if trimmed.contains(':') {
        let terminal = if body.ends_with('?') || body.ends_with('!') {
            ""
        } else {
            "."
        };
        return format!("\"{body}{terminal}\"");
    }
    trimmed.to_string()
}

fn quoted_ability_inner_text(text: &str) -> Option<&str> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?.trim();
    if inner.is_empty() || !inner.contains(':') {
        return None;
    }
    Some(inner)
}

pub(super) fn merge_blockability_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut idx = 0usize;
    let block_this_turn_tail = " creatures can't block this turn";
    while idx < lines.len() {
        if idx + 1 < lines.len() {
            let left = lines[idx].trim();
            let right = lines[idx + 1].trim();
            let left_no_period = left.trim_end_matches('.');
            let right_no_period = right.trim_end_matches('.');
            if (left_no_period == "This creature can't block"
                && right_no_period == "This creature can't be blocked")
                || (left_no_period == "Can't block" && right_no_period == "Can't be blocked")
            {
                merged.push("This creature can't block and can't be blocked".to_string());
                idx += 2;
                continue;
            }
            if let Some(subject) = left_no_period.strip_suffix(" can't block")
                && let Some(blockers) = right_no_period
                    .strip_prefix(subject)
                    .and_then(|tail| tail.strip_prefix(" can't be blocked by "))
            {
                merged.push(format!("{subject} can't block or be blocked by {blockers}"));
                idx += 2;
                continue;
            }
            if let Some(game_result_pair) =
                merge_complementary_game_result_restrictions(left_no_period, right_no_period)
            {
                merged.push(game_result_pair);
                idx += 2;
                continue;
            }
            if let (Some(left_subject), Some(right_subject)) = (
                left_no_period.strip_suffix(block_this_turn_tail),
                right_no_period.strip_suffix(block_this_turn_tail),
            ) && !left_subject.is_empty()
                && !right_subject.is_empty()
            {
                merged.push(format!(
                    "{left_subject} creatures and {right_subject} creatures can't block this turn"
                ));
                idx += 2;
                continue;
            }
        }
        merged.push(lines[idx].clone());
        idx += 1;
    }
    merged
}

fn merge_complementary_game_result_restrictions(left: &str, right: &str) -> Option<String> {
    let is_complementary_pair = matches!(
        (left, right),
        (
            "You can't lose the game",
            "Your opponents can't win the game"
        ) | (
            "You can't win the game",
            "Your opponents can't lose the game"
        )
    );
    is_complementary_pair.then(|| format!("{left} and {}", lowercase_first(right)))
}

pub(super) fn have_verb_for_subject(subject: &str) -> &'static str {
    let lower = subject.to_ascii_lowercase();
    if lower.starts_with("all ") {
        "have"
    } else {
        // Check if subject contains a plural noun
        let plural_nouns = [
            "permanents",
            "creatures",
            "artifacts",
            "enchantments",
            "lands",
            "planeswalkers",
            "battles",
            "spells",
            "cards",
            "tokens",
        ];
        if plural_nouns.iter().any(|n| lower.contains(n)) {
            "have"
        } else {
            "has"
        }
    }
}

fn merge_line_conditions_compatible(left: &str, right: &str) -> bool {
    match (
        parse_conditional_subject_predicate(left),
        parse_conditional_subject_predicate(right),
    ) {
        (Some(left_conditional), Some(right_conditional)) => left_conditional
            .condition
            .eq_ignore_ascii_case(&right_conditional.condition),
        (Some(_), None) | (None, Some(_)) => false,
        (None, None) => true,
    }
}

pub(super) fn merge_subject_has_keyword_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut idx = 0usize;
    while idx < lines.len() {
        if idx + 1 < lines.len() {
            let left = lines[idx].trim();
            let right = lines[idx + 1].trim();
            if let (Some(left_conditional), Some(right_conditional)) = (
                parse_conditional_subject_predicate(left),
                parse_conditional_subject_predicate(right),
            ) && conditioned_subjects_equivalent(
                &left_conditional.subject,
                &right_conditional.subject,
            ) && conditioned_conditions_equivalent(
                &left_conditional.condition,
                &right_conditional.condition,
                &left_conditional.subject,
            ) && can_merge_subject_predicates(&left_conditional.verb, &right_conditional.verb)
            {
                let left_predicate = normalize_keyword_predicate_case(&left_conditional.predicate);
                let right_predicate =
                    normalize_keyword_predicate_case(&right_conditional.predicate);
                let right_verb = if matches!(
                    right_conditional.verb.as_str(),
                    "has" | "have" | "gains" | "gain"
                ) {
                    have_verb_for_subject(&left_conditional.subject).to_string()
                } else {
                    right_conditional.verb.clone()
                };
                merged.push(format_conditioned_subject_predicate_merge(
                    &left_conditional,
                    &left_predicate,
                    &right_verb,
                    &right_predicate,
                ));
                idx += 2;
                continue;
            }
            if parse_conditional_subject_predicate(left).is_some()
                || parse_conditional_subject_predicate(right).is_some()
            {
                merged.push(lines[idx].clone());
                idx += 1;
                continue;
            }
            if let Some((left_subject, left_tail)) = split_have_clause(left)
                && let Some((right_subject, right_tail)) = split_have_clause(right)
                && left_subject.eq_ignore_ascii_case(&right_subject)
            {
                let verb = have_verb_for_subject(&left_subject);
                let left_tail =
                    normalize_have_tail_for_merge(&normalize_keyword_predicate_case(&left_tail));
                let right_tail =
                    normalize_have_tail_for_merge(&normalize_keyword_predicate_case(&right_tail));
                let left_key = strip_parenthetical_segments(&left_tail).to_ascii_lowercase();
                let right_key = strip_parenthetical_segments(&right_tail).to_ascii_lowercase();
                if left_key == right_key
                    || left_key.contains(&format!(" and {right_key}"))
                    || left_key.ends_with(&format!(" {right_key}"))
                {
                    merged.push(format!("{left_subject} {verb} {left_tail}"));
                } else {
                    merged.push(format!(
                        "{left_subject} {verb} {left_tail} and {right_tail}"
                    ));
                }
                idx += 2;
                continue;
            }
            if let Some((left_subject, left_rest)) = left
                .split_once(" gets ")
                .or_else(|| left.split_once(" get "))
                && let Some((right_subject, right_tail)) = split_have_clause(right)
                && left_subject.eq_ignore_ascii_case(&right_subject)
                && left_rest.contains(" and has ")
                && merge_line_conditions_compatible(left, right)
            {
                let right_tail = normalize_keyword_predicate_case(&right_tail);
                let left_key = strip_parenthetical_segments(left_rest).to_ascii_lowercase();
                let right_key = strip_parenthetical_segments(&right_tail).to_ascii_lowercase();
                if left_key.contains(&format!(" has {right_key}"))
                    || left_key.contains(&format!(" and {right_key}"))
                    || left_key.ends_with(&format!(" {right_key}"))
                {
                    merged.push(format!("{left_subject} gets {left_rest}"));
                } else {
                    merged.push(format!("{left_subject} gets {left_rest} and {right_tail}"));
                }
                idx += 2;
                continue;
            }
        }
        merged.push(lines[idx].clone());
        idx += 1;
    }
    merged
}

fn normalize_have_tail_for_merge(tail: &str) -> String {
    tail.trim().to_string()
}

pub(super) fn merge_subject_animation_lines(lines: Vec<String>) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut idx = 0usize;

    while idx < lines.len() {
        if idx + 1 < lines.len()
            && let Some((left_subject, left_verb, left_rest)) =
                split_subject_predicate_clause(lines[idx].trim().trim_end_matches('.'))
            && matches!(left_verb, "is" | "are")
            && let Some(pt) = extract_base_pt_tail_for_subject(
                lines[idx + 1].trim().trim_end_matches('.'),
                left_subject,
            )
        {
            let lower_rest = left_rest.trim().to_ascii_lowercase();
            if lower_rest == "a creature in addition to its other types" {
                merged.push(format!(
                    "{left_subject} {left_verb} a {pt} creature in addition to its other types"
                ));
                idx += 2;
                continue;
            }
            if lower_rest == "creatures in addition to their other types" {
                merged.push(format!(
                    "{left_subject} {left_verb} {pt} creatures in addition to their other types"
                ));
                idx += 2;
                continue;
            }
        }

        merged.push(lines[idx].clone());
        idx += 1;
    }

    merged
}

pub(super) fn is_keyword_style_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Haunt is a standalone keyword line whose structural ability includes a
    // target choice. Spree is a standalone typed modal-block header. Both use
    // keyword punctuation rather than sentence punctuation.
    if matches!(lower.as_str(), "cipher" | "haunt" | "spree" | "tiered") {
        return true;
    }
    let grouped_cost_keywords = {
        let parts = lower.split(',').map(str::trim).collect::<Vec<_>>();
        parts.len() >= 2
            && parts.iter().all(|part| matches!(*part, "convoke" | "delve" | "improvise"))
    };
    if grouped_cost_keywords {
        return true;
    }
    if is_keyword_phrase(&lower) || normalize_keyword_list_phrase(&lower).is_some() {
        return true;
    }
    [
        "enchant ",
        "equip ",
        "crew ",
        "casualty ",
        "dash ",
        "echo ",
        "echo—",
        "echo-",
        "ward ",
        "kicker ",
        "bloodthirst ",
        "foretell ",
        "gift ",
        "flashback ",
        "ninjutsu ",
        "cycling ",
        "landcycling ",
        "basic landcycling ",
        "madness ",
        "morph ",
        "megamorph ",
        "disguise ",
        "mutate ",
        "suspend ",
        "prototype ",
        "bestow ",
        "affinity ",
        "ascend",
        "soulbond",
        "undaunted",
        "vanishing",
        "reinforce ",
        "scavenge ",
        "fuse",
        "adventure",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gift_headers_use_keyword_line_punctuation() {
        assert!(is_keyword_style_line("Gift an extra turn"));
        assert!(is_keyword_style_line("Gift an Octopus"));
        assert!(!is_keyword_style_line("Give an opponent a card"));
    }

    #[test]
    fn cipher_uses_standalone_keyword_punctuation() {
        assert!(is_keyword_style_line("Cipher"));
    }

    #[test]
    fn repeated_keywords_use_keyword_line_punctuation() {
        assert!(is_keyword_style_line("Cascade, cascade"));
        assert!(is_keyword_style_line("Exalted, exalted"));
        assert!(is_keyword_style_line("Prowess, prowess, prowess"));
        assert!(is_keyword_style_line("Rampage 2, rampage 2"));
        assert!(!is_keyword_style_line("Cascade, draw a card"));
    }

    #[test]
    fn ward_action_costs_use_sentence_punctuation() {
        assert!(!is_keyword_style_line("Ward—Pay 3 life"));
        assert!(!is_keyword_style_line("Ward—Sacrifice a permanent"));
        assert!(is_keyword_style_line("Ward {2}"));
    }

    #[test]
    fn merge_blockability_lines_compacts_punctuated_adjacent_pair() {
        let merged = merge_blockability_lines(vec![
            "This creature can't block.".to_string(),
            "This creature can't be blocked.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec!["This creature can't block and can't be blocked".to_string()]
        );
    }

    #[test]
    fn merge_blockability_lines_preserves_a_qualified_blocker_tail() {
        let merged = merge_blockability_lines(vec![
            "This creature can't block.".to_string(),
            "This creature can't be blocked by creatures with power 2 or greater.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec![
                "This creature can't block or be blocked by creatures with power 2 or greater"
                    .to_string()
            ]
        );

        let different_subjects = merge_blockability_lines(vec![
            "This creature can't block.".to_string(),
            "Target creature can't be blocked by creatures with power 2 or greater.".to_string(),
        ]);
        assert_eq!(
            different_subjects,
            vec![
                "This creature can't block.".to_string(),
                "Target creature can't be blocked by creatures with power 2 or greater."
                    .to_string()
            ],
            "unrelated restrictions must remain separate"
        );
    }

    #[test]
    fn merge_blockability_lines_compacts_complementary_game_result_pairs() {
        let cant_lose = merge_blockability_lines(vec![
            "You can't lose the game.".to_string(),
            "Your opponents can't win the game.".to_string(),
        ]);
        let cant_win = merge_blockability_lines(vec![
            "You can't win the game.".to_string(),
            "Your opponents can't lose the game.".to_string(),
        ]);

        assert_eq!(
            cant_lose,
            vec!["You can't lose the game and your opponents can't win the game".to_string()]
        );
        assert_eq!(
            cant_win,
            vec!["You can't win the game and your opponents can't lose the game".to_string()]
        );
    }

    #[test]
    fn merge_blockability_lines_keeps_noncomplementary_game_result_lines_separate() {
        for lines in [
            vec![
                "You can't lose the game.".to_string(),
                "Your opponents can't lose the game.".to_string(),
            ],
            vec![
                "As long as you control an Angel, you can't lose the game.".to_string(),
                "Your opponents can't win the game.".to_string(),
            ],
            vec![
                "Your opponents can't win the game.".to_string(),
                "You can't lose the game.".to_string(),
            ],
            vec![
                "You can't lose the game.".to_string(),
                "Creatures you control have flying.".to_string(),
                "Your opponents can't win the game.".to_string(),
            ],
        ] {
            assert_eq!(merge_blockability_lines(lines.clone()), lines);
        }
    }

    #[test]
    fn merge_subject_has_keyword_lines_compacts_multiple_conditioned_grants() {
        let first_pass = merge_subject_has_keyword_lines(vec![
            "that creature gets +2/+0 as long as you control exactly one creature".to_string(),
            "as long as you control exactly one creature, that creature has deathtouch".to_string(),
            "as long as you control exactly one creature, that creature has lifelink".to_string(),
        ]);
        let merged = merge_subject_has_keyword_lines(first_pass);

        assert_eq!(
            merged,
            vec![
                "As long as you control exactly one creature, that creature gets +2/+0 and has deathtouch and lifelink"
                    .to_string()
            ]
        );
    }

    #[test]
    fn merge_subject_has_keyword_lines_preserves_trailing_shared_condition() {
        let merged = merge_subject_has_keyword_lines(vec![
            "This creature has first strike as long as an instant card and a sorcery card are in your graveyard."
                .to_string(),
            "This creature has trample as long as an instant card and a sorcery card are in your graveyard."
                .to_string(),
        ]);

        assert_eq!(
            merged,
            vec![
                "This creature has first strike and trample as long as an instant card and a sorcery card are in your graveyard"
                    .to_string()
            ]
        );
    }

    #[test]
    fn adjacent_subject_merge_conjugates_for_the_retained_each_subject() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "Each creature you control gets +1/+0.".to_string(),
            "Creatures you control have haste.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec!["Each creature you control gets +1/+0 and has haste".to_string()]
        );
    }

    #[test]
    fn merge_adjacent_subject_predicate_lines_does_not_merge_otherwise_branch() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "Equipped creature gets +1/+1.".to_string(),
            "Equipped creature has deathtouch during your turn. Otherwise, it has reach."
                .to_string(),
        ]);
        assert_eq!(
            merged,
            vec![
                "Equipped creature gets +1/+1.".to_string(),
                "Equipped creature has deathtouch during your turn. Otherwise, it has reach."
                    .to_string(),
            ]
        );
    }

    #[test]
    fn activated_subject_predicate_lines_preserve_ability_boundaries() {
        let lines = vec![
            "{1}{G}: This creature gains reach until end of turn.".to_string(),
            "{1}{G}: This creature gains deathtouch until end of turn.".to_string(),
        ];

        assert_eq!(merge_adjacent_subject_predicate_lines(lines.clone()), lines);
    }

    #[test]
    fn ordinary_subject_predicate_lines_still_merge() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "This creature gains reach.".to_string(),
            "This creature gains deathtouch.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec!["This creature gains reach and deathtouch".to_string()]
        );
    }

    #[test]
    fn incomplete_or_mixed_zone_unions_keep_their_restrictions() {
        for subject in [
            "Nonland cards in your hand or nonland cards in your library",
            "Nonland cards in your hand or nonland cards in your library or nonland cards in your graveyard or nonland cards in your exile or creature cards in your command zone",
        ] {
            assert_eq!(normalize_owned_card_subject(subject), subject);
        }
    }

    #[test]
    fn opposed_tapped_conditions_with_a_comma_name_stay_separate() {
        let lines = vec![
            "As long as Archelos, Lagoon Mystic is tapped, other permanents enter tapped."
                .to_string(),
            "As long as Archelos, Lagoon Mystic is untapped, other permanents enter untapped."
                .to_string(),
        ];

        assert_eq!(merge_adjacent_subject_predicate_lines(lines.clone()), lines);
        assert_eq!(merge_subject_predicate_surface_lines(lines.clone()), lines);
    }

    #[test]
    fn global_combat_restriction_before_keyword_compacts_to_one_oracle_line() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "All creatures attack each combat if able.".to_string(),
            "All creatures have double strike.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec!["All creatures have double strike and attack each combat if able".to_string()]
        );
    }

    #[test]
    fn attached_block_restriction_does_not_absorb_separate_quoted_activation() {
        let lines = vec![
            "Equipped creature can't be blocked by Vampires or Zombies.".to_string(),
            "Equipped creature has \"{T}, Sacrifice this Equipment: It deals 2 damage to any target.\""
                .to_string(),
        ];

        assert_eq!(merge_adjacent_subject_predicate_lines(lines.clone()), lines);
    }

    #[test]
    fn count_anthem_stays_separate_from_a_compound_granted_ability_line() {
        let lines = vec![
            "Enchanted creature gets +1/+1 for each counter on another creature.".to_string(),
            "Enchanted creature has vigilance.".to_string(),
            "Enchanted creature has {W}, {T}: Bolster 1.".to_string(),
        ];
        let merged = merge_subject_predicate_surface_lines(lines);

        assert_eq!(
            merged,
            vec![
                "Enchanted creature gets +1/+1 for each counter on another creature".to_string(),
                "Enchanted creature has vigilance and \"{W}, {T}: Bolster 1.\"".to_string(),
            ]
        );
    }

    #[test]
    fn count_anthem_recovers_a_keyword_precompacted_into_the_wrong_line() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "Enchanted creature gets +1/+1 for each counter on another creature and has vigilance."
                .to_string(),
            "Enchanted creature has {W}, {T}: Bolster 1.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec![
                "Enchanted creature gets +1/+1 for each counter on another creature.".to_string(),
                "Enchanted creature has vigilance and \"{W}, {T}: Bolster 1.\"".to_string(),
            ]
        );
    }

    #[test]
    fn count_anthem_merges_with_a_lone_granted_activated_ability() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "Equipped creature gets +1/+0 for each blood counter on this Equipment.".to_string(),
            "Equipped creature has {T}, Sacrifice a creature: Put a blood counter on this Equipment."
                .to_string(),
        ]);

        assert_eq!(
            merged,
            vec![
                "Equipped creature gets +1/+0 for each blood counter on this Equipment and has \"{T}, Sacrifice a creature: Put a blood counter on this Equipment.\""
                    .to_string(),
            ]
        );
    }

    #[test]
    fn relative_characteristic_copula_stays_inside_the_merged_subject() {
        let merged = merge_adjacent_subject_predicate_lines(vec![
            "Creatures you control that are Zombies and/or tokens get +1/+1.".to_string(),
            "Creatures you control that are Zombies and/or tokens have flying.".to_string(),
        ]);

        assert_eq!(
            merged,
            vec![
                "Creatures you control that are Zombies and/or tokens get +1/+1 and have flying"
                    .to_string()
            ]
        );
    }
}
