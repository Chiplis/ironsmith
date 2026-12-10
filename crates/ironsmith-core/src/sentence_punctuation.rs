//! Sentence-final punctuation after a nested quotation.
//!
//! A sentence that ends with a quoted rule ends with that rule's own period,
//! inside the closing quotation mark: `it has "At end of combat, exile this
//! token."`. The producer that writes that quotation knows it closed the
//! sentence and says so with [`SentenceEnding::ClosedQuote`]; a sentence
//! closed after it then adds no period of its own.

/// How a rendered reading ends, as its producer built it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SentenceEnding {
    /// The reading still needs its sentence-final period.
    #[default]
    Open,
    /// The reading ends with a quoted rule whose own sentence-final period
    /// sits inside the closing quotation mark (`."`, `.'"`, `.""`).
    ClosedQuote,
}

/// `body` closed as a sentence: one period.
pub fn close_sentence(body: &str) -> String {
    format!("{}.", body.trim_end().trim_end_matches('.'))
}

/// `body` closed as a sentence, unless its producer already closed it with
/// a quoted rule (`ending`).
pub fn close_sentence_ending(body: &str, ending: SentenceEnding) -> String {
    match ending {
        SentenceEnding::ClosedQuote => body.trim_end().to_string(),
        SentenceEnding::Open => close_sentence(body),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_plain_and_quoted_sentences() {
        assert_eq!(close_sentence("Draw a card"), "Draw a card.");
        assert_eq!(close_sentence("Draw a card."), "Draw a card.");
        assert_eq!(
            close_sentence_ending(
                "it has \"At end of combat, exile this token.\"",
                SentenceEnding::ClosedQuote
            ),
            "it has \"At end of combat, exile this token.\""
        );
        assert_eq!(close_sentence("named \"Fido\""), "named \"Fido\".");
    }
}
