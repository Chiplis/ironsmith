//! Rules text for keyword abilities whose optional choice is written only in
//! their reminder text.
//!
//! A printed keyword line says "Exploit" or "Modular 1"; the "you may" its
//! ability offers lives in the reminder text, which official cards drop before
//! they are compiled. Optional-offer prompts quote the sentence an offer came
//! from, so for these keywords the sentence to quote is the keyword's own
//! rules text, reconstructed here from the printed keyword line.
//!
//! Only keywords whose offer is asked while an ability resolves are listed.
//! Casting permissions (flash, kicker, flashback, ...) are chosen through
//! their own casting flow, and listing them would only give an unrelated
//! "cast" offer a sentence to borrow.
//!
//! `{N}` stands for the keyword's number and `{COST}` for its cost; a template
//! that needs one the printed line does not supply is not used.

use ironsmith_core::keyword_forms::official_keyword_ability_prefix;

/// Templates use the most common official reminder wording for each keyword.
const RULES: &[(&str, &str)] = &[
    (
        "cipher",
        "Then you may exile this spell card encoded on a creature you control. Whenever that creature deals combat damage to a player, its controller may cast a copy of the encoded card without paying its mana cost.",
    ),
    (
        "demonstrate",
        "When you cast this spell, you may copy it. If you do, choose an opponent to also copy it.",
    ),
    (
        "devour",
        "As this creature enters, you may sacrifice any number of creatures. It enters with {N} times that many +1/+1 counters on it.",
    ),
    (
        "dredge",
        "If you would draw a card, you may mill {N} cards instead. If you do, return this card from your graveyard to your hand.",
    ),
    (
        "enlist",
        "As this creature attacks, you may tap a nonattacking creature you control without summoning sickness. When you do, add its power to this creature's until end of turn.",
    ),
    ("exploit", "When this creature enters, you may sacrifice a creature."),
    (
        "extort",
        "Whenever you cast a spell, you may pay {W/B}. If you do, each opponent loses 1 life and you gain that much life.",
    ),
    (
        "graft",
        "This creature enters with {N} +1/+1 counters on it. Whenever another creature enters, you may move a +1/+1 counter from this creature onto it.",
    ),
    (
        "modular",
        "This creature enters with {N} +1/+1 counters on it. When it dies, you may put its +1/+1 counters on target artifact creature.",
    ),
    (
        "myriad",
        "Whenever this creature attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.",
    ),
    (
        "provoke",
        "Whenever this creature attacks, you may have target creature defending player controls untap and block it if able.",
    ),
    (
        "rebound",
        "If you cast this spell from your hand, exile it as it resolves. At the beginning of your next upkeep, you may cast this card from exile without paying its mana cost.",
    ),
    (
        "recover",
        "When a creature is put into your graveyard from the battlefield, you may pay {COST}. If you do, return this card from your graveyard to your hand. Otherwise, exile this card.",
    ),
    (
        "soulbond",
        "You may pair this creature with another unpaired creature when either enters. They remain paired for as long as you control both of them.",
    ),
    (
        "soulshift",
        "When this creature dies, you may return target Spirit card with mana value {N} or less from your graveyard to your hand.",
    ),
    (
        "suspend",
        "Rather than cast this card from your hand, you may pay {COST} and exile it with {N} time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost.",
    ),
    (
        "unleash",
        "You may have this creature enter with a +1/+1 counter on it. It can't block as long as it has a +1/+1 counter on it.",
    ),
    (
        "warp",
        "You may cast this card from your hand for its warp cost. Exile this creature at the beginning of the next end step, then you may cast it from exile on a later turn.",
    ),
];

/// The rules text of every listed keyword on a printed line, in order.
///
/// A line of comma-separated keywords ("Flying, exploit") is read keyword by
/// keyword. Any other line is read for the keywords it grants ("Equipped
/// creature has myriad.", "... gain exploit until end of turn").
pub(crate) fn keyword_rules_text(line: &str) -> Vec<String> {
    let line = strip_reminder(line);
    if official_keyword_ability_prefix(line).is_none() {
        return granted_keyword_rules(line);
    }
    let parts: Vec<&str> = if line.contains(',') {
        line.split(',').map(str::trim).collect()
    } else {
        vec![line.trim()]
    };
    parts.into_iter().filter_map(rules_for_keyword_part).collect()
}

fn granted_keyword_rules(line: &str) -> Vec<String> {
    let lowered = line.to_ascii_lowercase();
    let mut rules = Vec::new();
    for verb in ["has ", "have ", "gains ", "gain "] {
        let mut from = 0;
        while let Some(offset) = lowered[from..].find(verb) {
            let at = from + offset;
            from = at + verb.len();
            if at > 0 && lowered.as_bytes()[at - 1].is_ascii_alphanumeric() {
                continue;
            }
            // "has flying and exploit": read each keyword of the granted list.
            let granted = lowered[from..].split(['.', ';']).next().unwrap_or_default();
            for part in granted.split([',']).flat_map(|part| part.split(" and ")) {
                let part = part.trim().trim_start_matches("and ").trim();
                if let Some(text) = rules_for_keyword_part(part)
                    && !rules.contains(&text)
                {
                    rules.push(text);
                }
            }
        }
    }
    rules
}

fn rules_for_keyword_part(part: &str) -> Option<String> {
    let keyword = official_keyword_ability_prefix(part)?;
    let template = RULES
        .iter()
        .find(|(name, _)| *name == keyword)
        .map(|(_, text)| *text)?;
    // The keyword's words are ASCII, so its byte length skips them exactly.
    let rest = part.get(keyword.len()..)?.trim_start_matches([' ', '—', '-', '–']);
    let number = rest
        .split(|ch: char| !ch.is_ascii_digit())
        .next()
        .filter(|digits| !digits.is_empty());
    let cost = mana_cost_in(rest);
    let mut text = template.to_string();
    if text.contains("{N}") {
        text = text.replace("{N}", number?);
    }
    if text.contains("{COST}") {
        text = text.replace("{COST}", &cost?);
    }
    Some(text)
}

/// The first run of mana symbols in a keyword's parameters ("4—{1}{U}" → "{1}{U}").
fn mana_cost_in(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let mut cost = String::new();
    let mut rest = &text[start..];
    while let Some(after_open) = rest.strip_prefix('{') {
        let close = after_open.find('}')?;
        cost.push('{');
        cost.push_str(&after_open[..=close]);
        rest = &after_open[close + 1..];
    }
    (!cost.is_empty()).then_some(cost)
}

fn strip_reminder(line: &str) -> &str {
    line.split_once('(').map_or(line, |(head, _)| head).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_numbered_and_costed_keywords() {
        assert_eq!(keyword_rules_text("Exploit"), vec![RULES[5].1.to_string()]);
        assert_eq!(
            keyword_rules_text("Soulshift 4"),
            vec!["When this creature dies, you may return target Spirit card with mana value 4 or less from your graveyard to your hand.".to_string()]
        );
        assert!(keyword_rules_text("Recover {2}{B}")[0].contains("you may pay {2}{B}."));
        let suspend = &keyword_rules_text("Suspend 4—{1}{U}")[0];
        assert!(suspend.contains("pay {1}{U} and exile it with 4 time counters"), "{suspend}");
    }

    #[test]
    fn reads_each_keyword_of_a_keyword_list() {
        let rules = keyword_rules_text("Flying, exploit");
        assert_eq!(rules.len(), 1);
        assert!(rules[0].contains("you may sacrifice a creature"));
    }

    #[test]
    fn reads_keywords_a_line_grants() {
        assert!(keyword_rules_text("Equipped creature has myriad.")[0].contains("you may create a token copy"));
        assert!(keyword_rules_text("Creatures you control have flying and exploit.")[0].contains("you may sacrifice a creature"));
        assert!(keyword_rules_text("Target creature gains haste until end of turn.").is_empty());
    }

    #[test]
    fn ignores_unlisted_keywords_and_ordinary_sentences() {
        assert!(keyword_rules_text("Flash").is_empty());
        assert!(keyword_rules_text("Kicker {2}{R}").is_empty());
        assert!(keyword_rules_text("When this creature enters, you may draw a card.").is_empty());
        // "exploits" is a verb here, not the keyword.
        assert!(keyword_rules_text("Whenever a creature you control exploits a creature, draw a card.").is_empty());
        // A template whose number the line does not supply is not guessed.
        assert!(keyword_rules_text("Modular—Sunburst").is_empty());
    }
}
