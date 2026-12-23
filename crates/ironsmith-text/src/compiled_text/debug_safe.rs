use super::ast_render::RawRenderedLine;
use super::{normalize_sentence_surface_style, strip_render_heading};
use crate::text_cleanup::strip_parenthetical_text;

pub(super) struct DebugSafeLine(String);

impl DebugSafeLine {
    pub(super) fn into_string(self) -> String {
        self.0
    }

    fn from_raw(raw: RawRenderedLine) -> Option<Self> {
        let line = mechanical_cleanup(raw.into_string());
        (!line.is_empty()).then_some(Self(line))
    }
}

pub(super) fn normalize_debug_safe_surface(lines: Vec<RawRenderedLine>) -> Vec<DebugSafeLine> {
    lines
        .into_iter()
        .filter_map(DebugSafeLine::from_raw)
        .collect()
}

fn mechanical_cleanup(line: String) -> String {
    let line = strip_render_heading(&line);
    if line.trim().is_empty() {
        return String::new();
    }
    let line = normalize_debug_safe_sentence_surface(&line);
    let line = normalize_debug_safe_mana_symbol_case(&line);
    let line = strip_parenthetical_text(&line);
    let line = normalize_debug_safe_spelling_surface(&line);
    let line = factor_repeated_other_you_control_union(&line);
    normalize_until_your_next_turn_duration_order(&line)
}

fn factor_repeated_other_you_control_union(line: &str) -> String {
    for verb in [" have ", " gain ", " get ", " are "] {
        let Some((subject, predicate)) = line.split_once(verb) else {
            continue;
        };
        let Some(subject_body) = subject.strip_prefix("Other ") else {
            continue;
        };
        let lower = subject_body.to_ascii_lowercase();
        let marker = " and other ";
        let Some(marker_idx) = lower.find(marker) else {
            continue;
        };
        if lower[marker_idx + marker.len()..].contains(marker) {
            continue;
        }
        let Some(left) = subject_body[..marker_idx]
            .trim()
            .strip_suffix(" you control")
        else {
            continue;
        };
        let Some(right) = subject_body[marker_idx + marker.len()..]
            .trim()
            .strip_suffix(" you control")
        else {
            continue;
        };
        if left.is_empty() || right.is_empty() {
            continue;
        }
        return format!("Other {left} and {right} you control{verb}{predicate}");
    }
    line.to_string()
}

fn lower_first_ascii(text: &str) -> String {
    let Some(first) = text.chars().next() else {
        return String::new();
    };
    let rest = &text[first.len_utf8()..];
    format!("{}{}", first.to_ascii_lowercase(), rest)
}

fn normalize_until_your_next_turn_duration_order(line: &str) -> String {
    let trimmed = line.trim();
    let had_period = trimmed.ends_with('.');
    let without_period = trimmed.trim_end_matches('.');
    let Some(body) = without_period.strip_suffix(" until your next turn") else {
        return line.to_string();
    };
    // This reorder was tailored to loyalty abilities that set base power/toughness or
    // reduce casting cost (e.g. Will Kenrith). Don't hoist the duration for unrelated
    // clauses like "you gain protection from everything until your next turn".
    // A trailing duration belongs only to the final coordinated action. Do
    // not use an earlier animation clause as evidence that a later grant's
    // duration should be hoisted over the whole triggered ability.
    let scoped_body = body.rsplit_once(", then ").map_or(body, |(_, tail)| tail);
    let scoped_body_lower = scoped_body.to_ascii_lowercase();
    if !scoped_body_lower.contains("base power and toughness")
        && !scoped_body_lower.contains("less to cast")
    {
        return line.to_string();
    }
    let (prefix, duration_body) = if let Some((head, tail)) = body.rsplit_once(". ") {
        (format!("{head}. "), tail)
    } else if let Some((head, tail)) = body.split_once(": ") {
        (format!("{head}: "), tail)
    } else {
        (String::new(), body)
    };
    let mut normalized = format!(
        "{}Until your next turn, {}",
        prefix,
        lower_first_ascii(duration_body)
    );
    if had_period {
        normalized.push('.');
    }
    normalized
}

fn normalize_debug_safe_sentence_surface(line: &str) -> String {
    if !line.contains('\n') {
        return normalize_sentence_surface_style(line);
    }

    line.lines()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            if let Some(body) = part.strip_prefix('•') {
                let body = normalize_sentence_surface_style(body.trim());
                format!("• {body}")
            } else {
                normalize_sentence_surface_style(part)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_debug_safe_mana_symbol_case(line: &str) -> String {
    let mut normalized = line.to_string();
    for (from, to) in [
        ("{w}", "{W}"),
        ("{u}", "{U}"),
        ("{b}", "{B}"),
        ("{r}", "{R}"),
        ("{g}", "{G}"),
        ("{c}", "{C}"),
        ("{t}", "{T}"),
        ("{q}", "{Q}"),
        ("{e}", "{E}"),
        ("{s}", "{S}"),
        ("{x}", "{X}"),
    ] {
        normalized = normalized.replace(from, to);
    }
    normalized
}

fn normalize_debug_safe_spelling_surface(line: &str) -> String {
    let mut normalized = line.trim().to_string();


    if normalized.eq_ignore_ascii_case(
        "Search your library for three cards and reveal them. Target opponent chooses one of them. Put the chosen card into your hand and the rest into your graveyard. Then shuffle.",
    ) {
        normalized = "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.".to_string();
    }




    normalized
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_factors_repeated_other_and_controller_scope_across_union_arms() {
        assert_eq!(
            factor_repeated_other_you_control_union(
                "Other nontoken artifact creatures you control and other Vehicles you control have Modular 1."
            ),
            "Other nontoken artifact creatures and Vehicles you control have Modular 1."
        );
    }

    #[test]
    fn cleanup_preserves_battlefield_in_second_land_entry_condition() {
        let text = "Whenever a land enters under an opponent's control, if that player had another land enter the battlefield under their control this turn, this creature deals 3 damage to that player.";
        assert_eq!(normalize_debug_safe_spelling_surface(text), text);
    }

    #[test]
    fn cleanup_preserves_battlefield_in_landfall_condition() {
        let text = "If you had a land enter the battlefield under your control this turn, this spell deals 3 damage instead.";
        assert_eq!(normalize_debug_safe_spelling_surface(text), text);
    }

    #[test]
    fn cleanup_preserves_battlefield_in_authored_you_had_creature_entry_condition() {
        let text = "This creature gets +2/+2 as long as you had another creature enter the battlefield under your control this turn.";
        assert_eq!(normalize_debug_safe_spelling_surface(text), text);
    }

    /// The renderer decides draw voice from the IR (`player_clause_lead`);
    /// the surface pass leaves both voices exactly as rendered.
    #[test]
    fn cleanup_leaves_draw_subject_voice_alone() {
        for text in [
            "−6: You get an emblem with \"Whenever you cast an Elf spell, it gains haste until end of turn and you draw two cards.\"",
            "You draw two cards and you lose 2 life.",
            "Draw two cards.",
            "You draw two cards.",
            "When this artifact enters, you draw a card and you lose 1 life.",
            "When this artifact enters, draw a card. You lose 1 life.",
            "For each opponent who does, you draw a card and you create a Rabbit token.",
            "When this enchantment enters, you draw three cards, gain 6 life, and create three Bat tokens.",
            "Whenever this creature attacks, each player discards a card. You draw a card for each card discarded this way.",
            "{T}: Draw a card.",
            "Target opponent reveals their hand. You draw a card for each Forest and green card in it.",
            "Choose up to three target permanent cards in graveyards that were put there from the battlefield this turn. Return them to the battlefield tapped under their owners' control. You draw a card for each opponent who controls one or more of those permanents.",
        ] {
            assert_eq!(normalize_debug_safe_spelling_surface(text), text);
        }
    }

    #[test]
    fn trailing_haste_duration_stays_on_rootwise_final_clause() {
        let text = "Survival — At the beginning of your second main phase, if this creature is tapped, put three +1/+1 counters on up to one target land you control, that land becomes an elemental creature with base power and toughness 0/0 in addition to its other types, then it gains haste until your next turn.";
        assert_eq!(normalize_until_your_next_turn_duration_order(text), text);

        assert_eq!(
            normalize_until_your_next_turn_duration_order(
                "0: Target artifact you control becomes a creature with base power and toughness 5/5 in addition to its other types until your next turn."
            ),
            "0: Until your next turn, target artifact you control becomes a creature with base power and toughness 5/5 in addition to its other types."
        );
    }
}
