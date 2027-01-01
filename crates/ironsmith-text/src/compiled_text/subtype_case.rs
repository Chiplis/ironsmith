//! Restore the spelling of subtype nouns after sentence casing. This uses
//! the rules vocabulary, never the card's original rules text.
use super::{CardDefinition, Subtype, render_effects::pluralize_word};
use ironsmith_core::SubtypeFamily;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Default)]
struct Names {
    words: HashMap<String, String>,
    phrases: HashMap<String, Vec<String>>,
}

fn add(names: &mut Names, kind: Subtype) {
    let name = kind.display_name();
    let plural = pluralize_word(&name);
    for form in [name, plural] {
        if let Some((first, _)) = form.split_once(' ') {
            names
                .phrases
                .entry(first.to_ascii_lowercase())
                .or_default()
                .push(form);
        } else {
            names.words.insert(form.to_ascii_lowercase(), form);
        }
    }
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    use SubtypeFamily::*;
    let mut names = Names::default();
    for family in [
        Land,
        Creature,
        Artifact,
        Enchantment,
        Spell,
        Planeswalker,
        Battle,
        Planar,
    ] {
        for &kind in family.all_subtypes() {
            add(&mut names, kind);
        }
    }
    // A filter can refer to a subtype without a declared card-type family.
    add(&mut names, Subtype::Dimension);
    names
});

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '-' | '\'' | '’')
}

fn name_use(head: &str, word: &str, tail: &str) -> bool {
    // Counter names, dungeon rooms, and ordinary verbs overlap the type
    // vocabulary. The planeswalker Will and enchantment Rooms can also be
    // named explicitly by a type filter.
    if tail.starts_with(" counter") {
        return false;
    }
    match word {
        "time" | "times" => tail.starts_with(" plane"),
        "case" => {
            !(head.ends_with("the ") && tail.starts_with(" that")) && !head.ends_with("in which ")
        }
        "will" => tail.starts_with(" planeswalker") || tail.starts_with(" card"),
        "adventure" => !head.ends_with("on the "),
        "room" | "rooms" => {
            head.ends_with("control a ")
                || head.ends_with("target ")
                || head.ends_with("this ")
                || tail.starts_with(" spell")
                || tail.starts_with(" card")
                || tail.starts_with(" enchantment")
                || tail.starts_with(" you control")
        }
        "gamma" => !tail.starts_with(" sector"),
        "doctor" => !tail.starts_with("'s companion") && !tail.starts_with("’s companion"),
        _ => true,
    }
}

fn restore(mut line: String, extra: &Names) -> String {
    let mut start = 0;
    while let Some(offset) = line[start..].find(word_char) {
        start += offset;
        let end = line[start..]
            .find(|ch| !word_char(ch))
            .map_or(line.len(), |n| start + n);
        let token = &line[start..end];
        let token = token
            .strip_prefix("non-")
            .or_else(|| token.strip_prefix("Non-"))
            .unwrap_or(token);
        let begin = end - token.len();
        let lower;
        let token = if token.starts_with(|c: char| c.is_ascii_uppercase())
            && token.contains(|c: char| c.is_ascii_lowercase())
        {
            lower = token.to_ascii_lowercase();
            lower.as_str()
        } else {
            token
        };
        // Prefer the whole type ("Time Lord") over its component words.
        let phrases = extra
            .phrases
            .get(token)
            .or_else(|| NAMES.phrases.get(token));
        if let Some(name) = phrases.and_then(|forms| {
            forms.iter().find(|name| {
                line[begin..]
                    .get(..name.len())
                    .is_some_and(|part| part.eq_ignore_ascii_case(name))
                    && line[begin + name.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_alphanumeric())
            })
        }) {
            start = begin + name.len();
            line.replace_range(begin..start, name);
            continue;
        }
        let lookup = |text: &str| extra.words.get(text).or_else(|| NAMES.words.get(text));
        let stem = token
            .strip_suffix("'s")
            .or_else(|| token.strip_suffix("’s"))
            .unwrap_or(token);
        let word = if lookup(token).is_some() { token } else { stem };
        if let Some(name) = lookup(word)
            && name != &line[begin..begin + word.len()]
            && name_use(&line[..begin], word, &line[begin + word.len()..])
        {
            // Case-only substitution keeps the original byte offsets.
            line.replace_range(begin..begin + word.len(), name);
        }
        start = end;
    }
    line
}

pub(super) fn ability(line: String) -> String {
    restore(line, &Names::default())
}

pub(super) fn lines(def: &CardDefinition, lines: Vec<String>) -> Vec<String> {
    let mut extra = Names::default();
    for &kind in &def.card.custom_subtypes {
        add(&mut extra, kind);
    }
    lines
        .into_iter()
        .map(|line| restore(line, &extra))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditional_land_preserves_subtypes_in_display_labels_and_audit() {
        let land = crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Temple of Khonshu")
            .parse_text("Type: Land\nThis land enters tapped unless you control a Dimension.\n{T}: Add {W} or {B}.")
            .unwrap();
        let expected = "This land enters tapped unless you control a Dimension.";
        for lines in [
            crate::compiled_text_lines(&land),
            crate::ability_surface_texts(&land),
            crate::semantic_audit_lines(&land),
        ] {
            assert_eq!(lines[0], expected);
            assert_eq!(lines[1], "{T}: Add {W} or {B}.");
        }
    }

    #[test]
    fn subtype_nouns_keep_their_spelling() {
        for (input, expected) in [
            (
                "Time lords and Power-plants.",
                "Time Lords and Power-Plants.",
            ),
            (
                "You control a room and a case that is solved.",
                "You control a Room and a Case that is solved.",
            ),
            ("It's a time lord.", "It's a Time Lord."),
            (
                "If that's the case that matters, draw a card.",
                "If that's the case that matters, draw a card.",
            ),
            ("A forest or a plains.", "A Forest or a Plains."),
            (
                "A clue, food, or treasure token.",
                "A Clue, Food, or Treasure token.",
            ),
            (
                "This land enters tapped unless you control a dimension.",
                "This land enters tapped unless you control a Dimension.",
            ),
            (
                "Elves and non-elf creatures get +1/+1.",
                "Elves and non-Elf creatures get +1/+1.",
            ),
            (
                "A wizard's ability and two wolves.",
                "A Wizard's ability and two Wolves.",
            ),
            (
                "An assembly-worker and a power-plant.",
                "An Assembly-Worker and a Power-Plant.",
            ),
            (
                "Put a blood counter on a blood token.",
                "Put a blood counter on a Blood token.",
            ),
            (
                "It will enter the next room this time.",
                "It will enter the next room this time.",
            ),
        ] {
            assert_eq!(restore(input.into(), &Names::default()), expected);
        }
    }
}
