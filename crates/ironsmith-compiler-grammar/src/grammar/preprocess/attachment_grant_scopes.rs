//! Shared source-name ownership across coordinated quoted grants.
#[derive(Debug, Clone, Copy)]
pub struct AttachmentGrantQuote { pub start: usize, pub end: usize, pub labeled: bool }

pub fn attachment_grant_header(words: &[&str]) -> bool {
    if words.len() >= 2 && matches!(words.last(), Some(&"has" | &"have")) {
        return true;
    }
    // `Enchanted creature has haste and "..."`: a keyword list coordinated
    // before the quoted ability shares the same grant verb.
    words.len() >= 4
        && words.last() == Some(&"and")
        && words[..words.len() - 1]
            .iter()
            .rposition(|word| matches!(*word, "has" | "have"))
            .is_some_and(|verb| verb >= 1 && words.len() - verb <= 8)
}

pub fn attachment_grant_quote_scopes(text: &str) -> Vec<AttachmentGrantQuote> {
    let quotes = text.char_indices().filter(|(_, ch)| matches!(ch, '"' | '\u{201c}' | '\u{201d}')).collect::<Vec<_>>();
    let mut scopes = Vec::<AttachmentGrantQuote>::new();
    let mut previous_close = 0;
    let mut previous_grant = None;
    for pair in quotes.chunks_exact(2) {
        let (open, open_char) = pair[0]; let (close, close_char) = pair[1];
        let prefix = &text[previous_close..open];
        let header = prefix.rsplit(['.', ';', '\n']).next().unwrap_or(prefix).trim();
        let (header, labeled) = header.rsplit_once(" — ").map_or((header, false), |(_, rest)| (rest.trim(), true));
        let words = header.split_whitespace().collect::<Vec<_>>();
        let explicit = attachment_grant_header(&words);
        let coordinated = matches!(header.trim_matches(|ch: char| ch == ',' || ch.is_whitespace()), "and" | "");
        let grant = if explicit { Some(labeled) } else if coordinated { previous_grant } else { None };
        if let Some(labeled) = grant { scopes.push(AttachmentGrantQuote { start: open + open_char.len_utf8(), end: close, labeled }); }
        previous_grant = grant; previous_close = close + close_char.len_utf8();
    }
    scopes
}

pub fn attachment_grant_name_is_operand(previous: Option<&str>, before_previous: Option<&str>, colon_follows: bool) -> bool {
    if matches!(previous, Some("on" | "from")) && matches!(before_previous, Some("counter" | "counters")) { return true; }
    match previous {
        // "{15}, Exile The Dominion Bracelet: ..." — an exile cost in the
        // granted ability names the grantor, like a sacrifice cost.
        Some("sacrifice" | "tap" | "untap" | "exile") => true,
        // "Exile it and [name]" has a second, named action operand.
        Some("and") if before_previous == Some("it") => !colon_follows,
        // "... dealt to this creature by Torrent of Lava": the damage source
        // a granted ability names is the grantor, never the holder.
        Some("by") => !colon_follows,
        // "attach Shifting Shadow to it": the Aura moves, never its holder.
        Some("return" | "destroy" | "remove" | "fight" | "fights" | "attach") => !colon_follows,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinated_grants_keep_one_origin_but_a_new_statement_does_not() {
        let text = "equipped creature has \"{t}: put an aim counter on equipment\" and \"{t}, remove all aim counters from equipment: deal damage\". other text \"equipment\"";
        let scopes = attachment_grant_quote_scopes(text); assert_eq!(scopes.len(), 2);
        assert!(text[scopes[1].start..scopes[1].end].contains("from equipment"));
        assert!(attachment_grant_name_is_operand(Some("from"), Some("counters"), true));
        assert!(!attachment_grant_name_is_operand(Some("return"), None, true));
    }
    #[test]
    fn keyword_list_before_a_quoted_grant_keeps_the_grant_scope() {
        let text = "enchanted creature has haste and \"at the beginning of your upkeep, attach shifting shadow to it.\"";
        let scopes = attachment_grant_quote_scopes(text);
        assert_eq!(scopes.len(), 1);
        assert!(attachment_grant_name_is_operand(Some("attach"), Some("and"), false));
        assert!(!attachment_grant_header(&["it", "and"]));
    }
}
