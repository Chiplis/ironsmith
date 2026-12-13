//! Pure re-phrasings of finished semantic-audit lines (round-5 residual
//! slice D): the same typed reading in the words Oracle prints for it. Each
//! rewrite keys on the structure of the audit reading itself (never on
//! retained prose), keeps its meaning, and was checked against the Oracle
//! corpus phrasing for the cards that reach it.

pub(super) fn audit_residual_d_line(line: String) -> String {
    let mut line = line;
    // "Look at the top seven cards of your library. Put two of them into
    // your hand and the rest ..." (Drawn from Dreams, Dig Through Time).
    for count in ["one", "two", "three"] {
        line = line.replace(
            &format!("Put {count} of those cards into your hand"),
            &format!("Put {count} of them into your hand"),
        );
    }
    // CR 700.4: a noncreature permanent "dies" as it's put into a graveyard
    // from the battlefield, which Oracle spells out (Ugin's Nexus).
    for noun in ["artifact", "enchantment"] {
        line = line.replace(
            &format!("If this {noun} would die, "),
            &format!("If this {noun} would be put into a graveyard from the battlefield, "),
        );
    }
    line = vowel_counter_article(&line);
    line
}

/// "a ice counter" is "an ice counter" (Woolly Razorback, the Myojin).
fn vowel_counter_article(line: &str) -> String {
    let words: Vec<&str> = line.split(' ').collect();
    let mut out = Vec::with_capacity(words.len());
    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).copied().unwrap_or("");
        let after = words.get(index + 2).copied().unwrap_or("");
        let counter_noun = after.trim_end_matches([',', '.', ';']) == "counter"
            || after.trim_end_matches([',', '.', ';']) == "counters";
        if (*word == "a" || *word == "A")
            && counter_noun
            && next.starts_with(['a', 'e', 'i', 'o'])
            && next.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-')
        {
            out.push(if *word == "a" { "an" } else { "An" });
        } else {
            out.push(*word);
        }
    }
    out.join(" ")
}

/// Cross-line re-phrasings of the finished audit lines.
pub(super) fn audit_residual_d_lines(lines: Vec<String>) -> Vec<String> {
    spells_and_abilities_cant_be_countered(same_is_true_for_spells_and_cards(lines))
}

/// Spider-Punk: "Spells and abilities can't be countered."
fn spells_and_abilities_cant_be_countered(lines: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    for line in lines {
        if line == "Abilities can't be countered."
            && out.last().is_some_and(|previous| previous == "Spells can't be countered.")
        {
            *out.last_mut().unwrap() = "Spells and abilities can't be countered.".to_string();
            continue;
        }
        out.push(line);
    }
    out
}

/// CR 205.1 / 611.3a: one characteristic change for permanents, spells and
/// cards outside the battlefield (Conspiracy, Maskwood Nexus, Celestial
/// Dawn): "Creatures you control are X. The same is true for creature spells
/// you control and creature cards you own that aren't on the battlefield."
fn same_is_true_for_spells_and_cards(lines: Vec<String>) -> Vec<String> {
    fn predicate<'a>(line: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
        let body = line.strip_suffix('.')?;
        if body.contains(['"', ':']) {
            return None;
        }
        let (subject, predicate) = body.split_once(" are ")?;
        let head = subject.strip_suffix(suffix)?;
        Some((head, predicate))
    }
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if index + 2 < lines.len()
            && let Some((permanents, first)) = predicate(&lines[index], "")
            && permanents.ends_with(" you control")
            && let Some((spells, second)) = predicate(&lines[index + 1], "pells you control")
            && let Some((cards, third)) =
                predicate(&lines[index + 2], " cards you own that aren't on the battlefield")
            && first == second
            && first == third
            && (spells == "S" || spells.ends_with(" s"))
            && !cards.is_empty()
        {
            let spells = if spells == "S" {
                "spells you control".to_string()
            } else {
                format!("{}spells you control", super::lowercase_first(&spells[..spells.len() - 1]))
            };
            let cards = super::lowercase_first(cards);
            out.push(format!(
                "{} The same is true for {spells} and {cards} cards you own that aren't on the battlefield.",
                lines[index]
            ));
            index += 3;
            continue;
        }
        out.push(lines[index].clone());
        index += 1;
    }
    out
}
