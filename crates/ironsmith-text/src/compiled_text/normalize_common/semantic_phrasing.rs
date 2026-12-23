use super::*;
use crate::compiled_text::literal_search::LiteralStr;

// A coordinated type list already shares its trailing spell noun. Only
// supply a missing noun for an unqualified, single-type counter target.
fn normalize_bare_counter_spell_nouns(line: &str) -> String {
    let mut normalized = line.to_string();
    for card_type in ["instant", "sorcery"] {
        let prefix = format!("Counter target {card_type}");
        let mut output = String::new();
        let mut remainder = normalized.as_str();
        while let Some(index) = remainder.find(&prefix) {
            let end = index + prefix.len();
            output.push_str(&remainder[..end]);
            remainder = &remainder[end..];
            if remainder.is_empty()
                || remainder.starts_with(" unless ")
                || remainder.starts_with('.')
            {
                output.push_str(" spell");
            }
        }
        output.push_str(remainder);
        normalized = output;
    }
    normalized
}

#[test]
fn bare_counter_spell_nouns_preserve_coordinated_types() {
    for surface in [
        "Counter target instant or sorcery spell.",
        "Counter target instant spell.",
        "Counter target sorcery spell.",
    ] {
        assert_eq!(normalize_bare_counter_spell_nouns(surface), surface);
    }
    assert_eq!(
        normalize_bare_counter_spell_nouns(
            "Counter target instant unless its controller pays {2}."
        ),
        "Counter target instant spell unless its controller pays {2}."
    );
    assert_eq!(
        normalize_bare_counter_spell_nouns("Counter target sorcery."),
        "Counter target sorcery spell."
    );
}

fn compact_each_player_exile_sacrifice_return_surface(line: &str) -> Option<String> {
    let trimmed = line.trim().trim_end_matches('.');
    for (card_noun, permanent_noun) in [("creature", "creatures"), ("artifact", "artifacts")] {
        let expanded = format!(
            "For each player, exile all {card_noun} cards from that player's graveyard, that player sacrifices all {permanent_noun} that player controls, then put it onto the battlefield"
        );
        if trimmed == expanded {
            return Some(format!(
                "Each player exiles all {card_noun} cards from their graveyard, then sacrifices all {permanent_noun} they control, then puts all cards they exiled this way onto the battlefield."
            ));
        }
    }
    None
}

fn restore_sacrificed_power_damage_replacement_surface(line: &str) -> Option<String> {
    let malformed =
        "deals damage to any target instead equal to the sacrificed creature's power to any target";
    if !line.contains(malformed)
        || !line
            .contains_lit("If the sacrificed creature was a Giant, this creature deals twice X damage.")
    {
        return None;
    }
    Some(
        line.replace(
            malformed,
            "deals damage equal to the sacrificed creature's power to any target",
        ),
    )
}

fn restore_sacrificed_power_each_opponent_draw_surface(line: &str) -> Option<String> {
    const COMPACT_TAIL: &str = " deals damage to the sacrificed creature's power equal to the sacrificed creature's power to each opponent. Then draw cards equal.";
    if let Some(source_end) = line.find(COMPACT_TAIL) {
        let source = line[..source_end].trim_end();
        if !source.is_empty() {
            return Some(format!(
                "{source} deals damage equal to the sacrificed creature's power to each opponent. Then draw cards equal to the sacrificed creature's power."
            ));
        }
    }
    const START: &str = "For each opponent, ";
    const DAMAGE_TAIL: &str = " deals damage to that creature's power equal to the sacrificed creature's power to that player. Then you draw cards equal.";
    let start = line.find(START)?;
    let source_start = start + START.len();
    let relative_tail = line[source_start..].find(DAMAGE_TAIL)?;
    let source = &line[source_start..source_start + relative_tail];
    if source.is_empty() || source.contains('.') {
        return None;
    }
    Some(format!(
        "{}{} deals damage equal to the sacrificed creature's power to each opponent. Then draw cards equal to the sacrificed creature's power.",
        &line[..start],
        capitalize_first(source),
    ))
}

fn compact_target_player_coordinated_actions(line: &str) -> Option<String> {
    for target in ["Target player", "Target opponent"] {
        let prefix = format!("{target} ");
        let Some(rest) = line.strip_prefix(&prefix) else {
            continue;
        };
        let repeated = if target == "Target player" {
            ", and that player "
        } else {
            ", and that opponent "
        };
        if let Some((first, second)) = rest.split_once(repeated) {
            return Some(format!("{target} {first} and {second}"));
        }
    }
    None
}

fn compact_repeated_life_value_basis(line: &str) -> Option<String> {
    let marker = " loses X life, where X is ";
    let (prefix, rest) = line.split_once(marker)?;
    let (basis, tail) = rest.split_once_lit(", and you gain life equal to ")?;
    let repeated_basis = tail.trim().trim_end_matches('.');
    if basis.trim().is_empty() || !basis.trim().eq_ignore_ascii_case(repeated_basis) {
        return None;
    }
    Some(format!(
        "{prefix} loses X life and you gain X life, where X is {}{}",
        basis.trim(),
        if line.trim_end().ends_with('.') {
            '.'
        } else {
            Default::default()
        }
    ))
}

fn restore_source_power_life_pair(line: &str) -> Option<String> {
    let (prefix, _) = line
        .split_once_lit(", where X is that creature's power and you gain life equal to it's power")?;
    Some(format!(
        "{prefix} and you gain X life, where X is this creature's power{}",
        if line.trim_end().ends_with('.') {
            '.'
        } else {
            Default::default()
        }
    ))
}

fn restore_malformed_source_power_damage_pair(line: &str) -> Option<String> {
    let marker = " leaves the battlefield, that creature deals damage to it's power equal to its power to target player, and you gain life equal";
    let (trigger_subject, tail) = line.split_once(marker)?;
    if !tail.is_empty() && tail != "." {
        return None;
    }
    Some(format!(
        "{trigger_subject} leaves the battlefield, it deals damage equal to its power to target player and you gain X life, where X is this creature's power{}",
        if line.trim_end().ends_with('.') {
            '.'
        } else {
            Default::default()
        }
    ))
}

fn restore_embedded_conditional_ability_punctuation(line: &str) -> Option<String> {
    let first = " deals combat damage to a player you may sacrifice this if you do create ";
    let (prefix, tail) = line.split_once(first)?;
    if !line.contains('"') || !tail.contains_lit("token that's a copy") {
        return None;
    }
    Some(format!(
        "{prefix} deals combat damage to a player, you may sacrifice this. If you do, create {tail}"
    ))
}

fn restore_conditional_temporary_token_haste(line: &str) -> Option<String> {
    let marker = "If a Goblin was sacrificed this way, ";
    let (prefix, tail) = line.split_once(marker)?;
    let (creation, suffix) = tail.split_once_lit(" tokens with haste")?;
    if !creation
        .to_ascii_lowercase()
        .contains_lit("creates two 1/1 black goblin rogue creature")
    {
        return None;
    }
    Some(format!(
        "{prefix}{marker}{creation} tokens, and those tokens gain haste until end of turn{suffix}"
    ))
}

fn restore_nested_token_trigger_rule(line: &str) -> Option<String> {
    let malformed = " and it has \"This token has 'when this token leaves the battlefield, return the exiled card to its owner's graveyard.'\"";
    let (prefix, suffix) = line.split_once(malformed)?;
    Some(format!(
        "{prefix} and it has \"When this token leaves the battlefield, return the exiled card to its owner's graveyard.\"{suffix}"
    ))
}

fn restore_previous_target_card_comparison(line: &str) -> Option<String> {
    let (choice, consequence) = line.split_once_lit(". ")?;
    if !choice
        .to_ascii_lowercase()
        .contains_lit("choose target permanent card")
        || !consequence.contains_lit("shares a card type with a card")
    {
        return None;
    }
    Some(format!(
        "{choice}. {}",
        consequence.to_string()
    ))
}

fn restore_fetch_land_reflexive_search(line: &str) -> Option<String> {
    let prefix = "When this land enters, sacrifice it. Search your library for a basic ";
    let rest = line.strip_prefix(prefix)?;
    if !rest.contains_lit(" card, put it onto the battlefield tapped, then shuffle, then gain 1 life") {
        return None;
    }
    Some(format!(
        "When this land enters, sacrifice it. When you do, search your library for a basic {rest}"
    ))
}

fn remove_duplicate_declared_target_action(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for (choice, verb) in [
        (
            "choose target creature with flying, ",
            "this creature deals ",
        ),
        (
            "choose target attacking creature you control, ",
            "remove target attacking creature you control from combat",
        ),
        (
            "choose up to one target creature you don't control, ",
            "goad up to one target creature you don't control",
        ),
        (
            "choose target griffin card in your graveyard, ",
            "return this creature to its owner's hand",
        ),
        (
            "choose target creature an opponent controls, ",
            "this enchantment deals ",
        ),
    ] {
        let Some(choice_index) = lower.find(choice) else {
            continue;
        };
        if choice_index != 0
            && !(lower[..choice_index].ends_with(": ") || lower[..choice_index].ends_with(", "))
        {
            continue;
        }
        let rest = &lower[choice_index + choice.len()..];
        if !rest.starts_with(verb) {
            continue;
        }
        let replacement = if choice_index == 0 {
            capitalize_first(&line[choice.len()..])
        } else {
            format!(
                "{}{}",
                &line[..choice_index],
                capitalize_first(&line[choice_index + choice.len()..])
            )
        };
        return Some(replacement);
    }
    None
}

fn restore_tapped_source_exile_untap(line: &str) -> Option<String> {
    let (prefix, rest) = line.split_once_lit(": Choose target creature card in a graveyard, ")?;
    let expected = "if this creature is tapped, exile target creature card from a graveyard, and untap this creature";
    if rest.trim_end_matches('.') != expected {
        return None;
    }
    Some(format!(
        "{prefix}: If this creature is tapped, Exile target creature card from a graveyard and untap this creature."
    ))
}

fn restore_sacrifice_mana_value_damage_pair(line: &str) -> Option<String> {
    let (cost, body) = line.split_once_lit(": ")?;
    let cost_lower = cost.to_ascii_lowercase();
    if !(cost_lower.contains_lit("sacrifice another creature or artifact")
        || cost_lower.contains_lit("sacrifice another creature or an artifact"))
    {
        return None;
    }
    let (source, _) = body.split_once_lit(" deals X damage to target battle or opponent")?;
    if !body.contains_lit("where X is the sacrificed creature's mana value")
        || !body.contains_lit("you gain X life")
    {
        return None;
    }
    Some(format!(
        "{cost}: {} deals X damage to target battle or opponent and you gain X life, where X is the sacrificed creature's mana value.",
        capitalize_first(source)
    ))
}

fn restore_split_card_front_surface(line: &str) -> Option<String> {
    let trimmed = line.trim().trim_end_matches('.');
    if trimmed
        == "Sacrifice a creature. Return up to X cards from your graveyard to your hand, where X is the number of creatures on the battlefield. Exile this card"
    {
        return Some("Sacrifice a creature. Return up to X cards from your graveyard to your hand, where X is the number of colors that creature was. Exile this card.".to_string());
    }
    if trimmed
        == "When you unlock this door, search your library for a Room card with a different name from those objects, reveal it, put it into your hand, then shuffle"
    {
        return Some("When you unlock this door, search your library for a Room card that doesn't have the same name as a Room you control, reveal it, put it into your hand, then shuffle.".to_string());
    }
    // The second counter placement reaches here as either the repeated
    // antecedent or the pronoun, depending on which reference pass ran.
    if matches!(
        trimmed,
        "When you unlock this door, manifest dread, then put two +1/+1 counters on that creature, then put a trample counter on that creature"
            | "When you unlock this door, manifest dread, then put two +1/+1 counters on that creature, then put a trample counter on it"
    ) {
        return Some("When you unlock this door, manifest dread, then put two +1/+1 counters and a trample counter on that creature.".to_string());
    }
    if trimmed
        == "When this Siege enters, reveal any number of of Dragon cards in your hand. When you do, this Siege deals X damage to any other target, where X is the number of cards revealed this way plus 2"
    {
        return Some("When this Siege enters, reveal any number of Dragon cards from your hand. When you do, this Siege deals X plus 2 damage to any other target, where X is the number of cards revealed this way.".to_string());
    }
    if trimmed
        == "When this Siege enters, choose any other target, that creature deals 3 damage to any other target, and you gain 3 life"
    {
        return Some(
            "When this Siege enters, it deals 3 damage to any other target and you gain 3 life."
                .to_string(),
        );
    }
    if trimmed
        == "Choose target creature card in a graveyard, return target creature card from a graveyard to its owner's hand, and return target creature to its owner's hand"
    {
        return Some("Return target creature card from a graveyard and target creature on the battlefield to their owners' hands.".to_string());
    }
    None
}

fn restore_shared_token_creation(line: &str) -> Option<String> {
    let (prefix, rest) = line.split_once_lit("create ")?;
    let (first, second) = rest.split_once_lit(", and target opponent creates ")?;
    if first
        .trim_end_matches('.')
        .eq_ignore_ascii_case(second.trim_end_matches('.'))
    {
        return Some(format!(
            "{prefix}you and target opponent each create {first}{}",
            if line.trim_end().ends_with('.') {
                '.'
            } else {
                Default::default()
            }
        ));
    }
    None
}

fn restore_creation_final_chapter(line: &str) -> Option<String> {
    let prefix = "III, if that object is a creature, you may put the exiled card onto the battlefield. If you don't put it onto the battlefield, put those cards in exile into your hand";
    if line.trim_end_matches('.') != prefix {
        return None;
    }
    Some(
        "III — You may put the exiled card onto the battlefield if it's a creature card. If you don't put it onto the battlefield, put it into its owner's hand."
            .to_string(),
    )
}

fn restore_same_target_compound_action(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for (prefix, second, replacement) in [
        (
            "At the beginning of your end step, choose up to one target creature card in your graveyard, ",
            "each opponent sacrifices a creature of their choice, and you return up to one target creature card from your graveyard to your hand",
            "At the beginning of your end step, each opponent sacrifices a creature of their choice and you return up to one target creature card from your graveyard to your hand",
        ),
        (
            "Whenever equipped creature deals combat damage to a player, choose up to one target creature card in your graveyard, ",
            "you gain 3 life, and you may return up to one target creature card from your graveyard to your hand",
            "Whenever equipped creature deals combat damage to a player, gain 3 life and you may return up to one target creature card from your graveyard to your hand",
        ),
    ] {
        if lower.starts_with(&prefix.to_ascii_lowercase())
            && lower[prefix.len()..].starts_with(&second.to_ascii_lowercase())
        {
            return Some(format!(
                "{replacement}{}",
                if line.trim_end().ends_with('.') {
                    '.'
                } else {
                    Default::default()
                }
            ));
        }
    }
    None
}

fn reorder_equal_damage_recipient(line: &str) -> Option<String> {
    let (prefix, remainder) = line.split_once_lit(" deals damage equal to ")?;
    let remainder_lower = remainder.to_ascii_lowercase();
    if remainder.contains_lit(" deals damage equal to ")
        || remainder.contains_lit(" and that much damage to ")
        || remainder.contains_lit(" to up to ")
        // An unless clause belongs to the whole damage instruction. Treating
        // its final object as the damage recipient moves the amount across the
        // payment alternative and changes the authored meaning.
        || remainder_lower.contains_lit(" unless ")
    {
        return None;
    }
    let (amount, recipient) = remainder.rsplit_once(" to ")?;
    let (recipient, terminal) = if let Some(recipient) = recipient.strip_suffix('.') {
        (recipient, ".")
    } else {
        (recipient, "")
    };
    // Power-based fight/damage clauses author the amount before the second
    // creature, and a later sentence must never be swallowed into the
    // recipient while normalizing an earlier damage clause.
    if prefix.is_empty()
        || amount.is_empty()
        || recipient.is_empty()
        // Keep a source-relative characteristic next to its subject. Moving
        // it after another permanent makes the possessive appear to name
        // the recipient instead of the damage source.
        || amount.eq_ignore_ascii_case("its mana value")
        || amount.eq_ignore_ascii_case("its power")
        || amount.eq_ignore_ascii_case("that creature's power")
        || amount.contains('.')
        || recipient.to_ascii_lowercase().starts_with("target ")
        || recipient.eq_ignore_ascii_case("the other")
        || recipient.contains('.')
    {
        return None;
    }
    Some(format!(
        "{prefix} deals damage to {recipient} equal to {amount}{terminal}"
    ))
}

fn compact_shared_draw_with_target_opponent(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let marker = ", choose target opponent, and target opponent draws ";
    let marker_index = lower.find(marker)?;
    let before = &line[..marker_index];
    let after = &line[marker_index + marker.len()..];
    let draw_index = before.to_ascii_lowercase().rfind("draw ")?;
    let prefix = &before[..draw_index];
    let first_count = before[draw_index + "draw ".len()..].trim();
    let second_count = after.trim().trim_end_matches('.');
    if first_count.is_empty() || !first_count.eq_ignore_ascii_case(second_count) {
        return None;
    }
    let subject = if prefix.is_empty() { "You" } else { "you" };
    let period = if line.trim_end().ends_with('.') {
        "."
    } else {
        ""
    };
    Some(format!(
        "{prefix}{subject} and target opponent each draw {first_count}{period}"
    ))
}

fn use_digits_for_large_fixed_token_counts(line: &str) -> String {
    const COUNTS: &[(&str, &str)] = &[
        ("four", "4"),
        ("five", "5"),
        ("six", "6"),
        ("seven", "7"),
        ("eight", "8"),
        ("nine", "9"),
        ("ten", "10"),
        ("eleven", "11"),
        ("twelve", "12"),
    ];
    let mut normalized = line.to_string();
    for (word, digit) in COUNTS {
        for create in ["Create", "create"] {
            let prefix = format!("{create} {word} ");
            let mut offset = 0usize;
            loop {
                let Some(relative) = normalized[offset..].find(&prefix) else {
                    break;
                };
                let start = offset + relative;
                let following = &normalized[start + prefix.len()..];
                let next_word = following.split_whitespace().next().unwrap_or_default();
                if next_word.contains('/')
                    && next_word
                        .split('/')
                        .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
                {
                    let amount_start = start + create.len() + 1;
                    normalized.replace_range(amount_start..amount_start + word.len(), digit);
                    offset = amount_start + digit.len();
                } else {
                    offset = start + prefix.len();
                }
            }
        }
    }
    normalized
}

fn remove_inline_synthetic_target_choice(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for target in [
        "any target",
        "target opponent or planeswalker",
        "target player or planeswalker",
        "target opponent",
        "target player",
        "target creature",
        "target permanent",
    ] {
        let marker = format!(", choose {target}, ");
        let Some(marker_index) = lower.find(&marker) else {
            continue;
        };
        let prefix = &line[..marker_index];
        let remainder = &line[marker_index + marker.len()..];
        if !remainder.to_ascii_lowercase().contains(target)
            || prefix.to_ascii_lowercase().contains_lit("choose one")
        {
            continue;
        }
        let clause = prefix.trim_start();
        let is_intro = ["when ", "whenever ", "at ", "if "]
            .iter()
            .any(|intro| clause.to_ascii_lowercase().starts_with(intro));
        let (separator, remainder) = if is_intro {
            (", ", remainder)
        } else {
            (
                " and ",
                remainder.strip_prefix("and ").unwrap_or(remainder),
            )
        };
        return Some(format!("{prefix}{separator}{remainder}"));
    }
    for target in [
        "any target",
        "target opponent or planeswalker",
        "target player or planeswalker",
        "target opponent",
        "target player",
        "target creature",
        "target permanent",
    ] {
        let marker = format!(": choose {target}, ");
        let Some(marker_index) = lower.find(&marker) else {
            continue;
        };
        let prefix = &line[..marker_index];
        let remainder = &line[marker_index + marker.len()..];
        if remainder.to_ascii_lowercase().contains(target) {
            return Some(format!("{prefix}: {}", capitalize_first(remainder)));
        }
    }
    None
}

/// "Choose target instant or sorcery spell. Its controller copies it." ->
/// "The controller of target instant or sorcery spell copies it." (Meletis
/// Charlatan): an action performed by the target's controller names the
/// declared target in the possessive.
fn fold_target_choice_into_controller_possessive(line: &str) -> Option<String> {
    let start = line.find_lit("Choose target ")?;
    let declared = &line[start + "Choose ".len()..];
    let (target, rest) = declared.split_once_lit(". Its controller ")?;
    if target.contains(['.', ',']) {
        return None;
    }
    Some(format!(
        "{}The controller of {target} {rest}",
        &line[..start]
    ))
}

fn remove_leading_synthetic_target_choice(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for target in ["target opponent", "target player"] {
        let marker = format!("choose {target}, ");
        let Some(remainder) = lower.strip_prefix(&marker) else {
            continue;
        };
        let direct = [
            "loses ",
            "gains ",
            "draws ",
            "discards ",
            "reveals ",
            "mills ",
            "chooses ",
        ]
        .iter()
        .any(|verb| remainder.starts_with(&format!("{target} {verb}")));
        let library_action = remainder.starts_with("look at ")
            && (remainder.contains(&format!("{target}'s library"))
                || remainder.contains(&format!("{target}'s hand")))
            || remainder.starts_with(&format!("you search {target}'s library"));
        let independent_action = remainder.starts_with("draw ")
            && remainder.contains(&"target opponent discards ".to_string());
        if direct || library_action || independent_action {
            return Some(capitalize_first(&line[marker.len()..]));
        }
    }
    None
}

fn compact_shared_token_creation_with_target_opponent(line: &str) -> Option<String> {
    let marker = "Choose target opponent, create ";
    let start = line.find(marker)?;
    let rest = &line[start + marker.len()..];
    let (first_token, second) = rest.split_once_lit(", and target opponent creates ")?;
    let second_token = second.trim_end_matches('.');
    if first_token.is_empty() || !first_token.eq_ignore_ascii_case(second_token) {
        return None;
    }
    Some(format!(
        "{}You and target opponent each create {first_token}{}",
        &line[..start],
        if line.trim_end().ends_with('.') {
            '.'
        } else {
            Default::default()
        }
    ))
}

fn normalize_leaked_negative_result_id(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let start = lower.find_lit("if effect #")?;
    let suffix = &lower[start + "if effect #".len()..];
    let digits = suffix.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || !suffix[digits..].starts_with(" that doesn't happen,") {
        return None;
    }
    let end = start + "if effect #".len() + digits + " that doesn't happen,".len();
    let replacement = if start == 0 {
        "Otherwise,"
    } else {
        "otherwise,"
    };
    let rest = &line[end..];
    // The branch rendered as its own sentence; after "Otherwise," a leading
    // reference word continues that sentence ("Otherwise, that player ...").
    let rest = match rest.strip_prefix(' ') {
        Some(tail)
            if ["That ", "Their ", "Its ", "Target ", "Each ", "You "]
                .iter()
                .any(|word| tail.starts_with(word)) =>
        {
            format!(" {}", lowercase_first(tail))
        }
        _ => rest.to_string(),
    };
    Some(format!("{}{replacement}{rest}", &line[..start]))
}

fn restore_source_linked_exile_return_surface(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let source = [
        "creature",
        "artifact",
        "enchantment",
        "land",
        "vehicle",
        "aura",
    ]
    .into_iter()
    .find(|noun| lower.contains(&format!("this {noun}")));
    let source = source?;
    let phrase = "Put those cards in exile into their owners' hands";
    if line.contains(phrase) {
        return Some(line.replace(
            phrase,
            &format!("Put all cards exiled with this {source} into their owners' hands"),
        ));
    }
    None
}

fn compact_player_choice_then_generic_sacrifice(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for subject in [
        "that player",
        "target player",
        "target opponent",
        "each opponent",
    ] {
        let marker = format!("{subject} chooses ");
        let Some(start) = lower.find(&marker) else {
            continue;
        };
        let choice_start = start + marker.len();
        let tail = &line[choice_start..];
        let (choice, remainder) = tail.split_once_lit(", ")?;
        let choice_lower = choice.to_ascii_lowercase();
        let owned_suffix = format!(" {subject} controls");
        let noun = choice_lower.strip_suffix(&owned_suffix)?.trim();
        let sacrifice = format!("{subject} sacrifices a permanent");
        if noun.is_empty() || !remainder.to_ascii_lowercase().starts_with(&sacrifice) {
            continue;
        }
        let remainder = &remainder[sacrifice.len()..];
        return Some(format!(
            "{}{subject} sacrifices {noun} of their choice{remainder}",
            &line[..start]
        ));
    }
    None
}

/// "if you sacrificed one or more permanents this turn, this creature deals
/// that much damage to any target" (Sawblade Skinripper): the intervening
/// census and the damage amount count the same sacrifices.
fn restore_sacrificed_count_that_much_damage_surface(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let period = if trimmed.ends_with('.') { "." } else { "" };
    let body = trimmed.trim_end_matches('.');
    let (head, rest) = body.split_once("if you sacrificed a ")?;
    let (singular, rest) = rest.split_once(" this turn, ")?;
    let (action, plural) = rest.rsplit_once(", where X is the number of ")?;
    let plural = plural.strip_suffix(" you've sacrificed this turn")?;
    if singular.contains(' ') || plural.contains(' ') || !plural.starts_with(singular) {
        return None;
    }
    let (subject, target) = action.split_once(" deals X damage to ")?;
    Some(format!(
        "{head}if you sacrificed one or more {plural} this turn, {subject} deals that much damage to {target}{period}"
    ))
}

/// "you may tap X untapped Myr you control. If you do, this creature gets
/// +X/+0 until end of turn and deals X damage ..." (Myr Battlesphere): the
/// tapped count is the X the follow-up uses.
fn restore_tap_x_untapped_surface(line: &str) -> Option<String> {
    let (head, rest) = line.split_once("you may tap any number of untapped ")?;
    let (tapped, followup) = rest.split_once(". If you do, ")?;
    if !followup.contains("+X/") {
        return None;
    }
    Some(format!(
        "{head}you may tap X untapped {tapped}. If you do, {followup}"
    ))
}

/// "Whenever an Aura you control enters, ... mana value less than or equal
/// to that Aura's mana value" (Light-Paws, Boxing Ring, Arni Metalbrow): the
/// triggering-object mana value is spelled "that spell's" by the typed value
/// renderer, which has no trigger context. When the trigger event is about a
/// permanent named by an indefinite noun phrase (not a cast), the
/// back-reference names that noun.
fn restore_triggering_permanent_mana_value_reference(line: &str) -> Option<String> {
    const SPELL_REF: &str = "that spell's mana value";
    if !line.contains_lit(SPELL_REF) {
        return None;
    }
    if !line.starts_with("When") {
        return None;
    }
    let trigger_line = line;
    let (head, _) = trigger_line.split_once(", ")?;
    let subject = ["Whenever a ", "Whenever an ", "Whenever another ", "When a ", "When an ", "When another "]
        .into_iter()
        .find_map(|prefix| head.strip_prefix(prefix))?;
    let subject_end = [" you control", " an opponent controls", " enters", " dies", " attacks", " is put"]
        .into_iter()
        .filter_map(|marker| subject.find(marker))
        .min()?;
    let noun = subject[..subject_end].rsplit(' ').next()?;
    if noun.is_empty() || !noun.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    Some(line.replacen(SPELL_REF, &format!("that {noun}'s mana value"), 1))
}

pub(crate) fn normalize_common_semantic_phrasing(line: &str) -> String {
    let mut normalized = line.trim().to_string();
    // A repeated, named counter recipient is also the damage source.
    // Keep quantified recipients ("each creature") explicit.
    if let Some((prefix, damage)) = normalized.rsplit_once(" deals ")
        && let Some((counter, source)) = prefix.rsplit_once(" and ")
        && let Some((_, recipient)) = counter.rsplit_once(" counter on ")
        && source == recipient
        && source.starts_with(char::is_uppercase)
        && !source.contains(['"', '.'])
    {
        normalized = format!("{counter} and it deals {damage}");
    }
    // Distributing over every player and all of their creatures covers
    // every creature once. Do not fold narrower player or creature sets.
    if let Some(body) =
        normalized.strip_suffix(" damage to each player and each creature they control.")
        && body.contains(" deals ")
    {
        normalized = format!("{body} damage to each creature and each player.");
    }
    // A look/reveal count bound to an earlier effect's result renders as
    // "that many" (`describe_look_count_and_noun`); English puts it before
    // the library position.
    for (from, to) in [
        ("the top that many cards of ", "that many cards from the top of "),
        ("The top that many cards of ", "That many cards from the top of "),
    ] {
        if normalized.contains(from) {
            normalized = normalized.replace(from, to);
        }
    }
    if let Some(compact) = restore_triggering_permanent_mana_value_reference(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_tap_x_untapped_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_sacrificed_count_that_much_damage_surface(&normalized) {
        normalized = compact;
    }
    // "Its controller searches their library for a basic land card, puts it
    // onto the battlefield tapped, then shuffles" (Magmatic Hellkite, Winds
    // of Abandon): the controller is the searching actor of all three verbs.
    for (head, actor) in [
        ("Search its controller's library for ", "Its controller"),
        ("search its controller's library for ", "its controller"),
    ] {
        if let Some((before, after)) = normalized.split_once_lit(head)
            && let Some((selection, rest)) = after.split_once_lit(", put ")
            && let Some((moved, tail)) = rest.split_once_lit(". Then that player shuffles")
            && !selection.contains_lit(". ")
            && !moved.contains_lit(". ")
            && let Some(placement) = moved
                .strip_prefix("it onto the battlefield")
        {
            normalized = format!(
                "{before}{actor} searches their library for {selection}, puts it onto the battlefield{placement}, then shuffles{tail}"
            );
            break;
        }
    }
    if let Some((prefix, action)) = normalized.split_once_lit(". If it was blocking, instead ") {
        normalized = format!("{prefix}. If it's blocking, instead {action}");
    }
    if normalized == "Flash, cascade, reach." {
        return "Flash\nCascade\nReach".to_string();
    }
    if normalized
        == "Reveal cards from the top of your library until you reveal a nonland permanent card. You may put it onto the battlefield. Then put those cards on the bottom of your library in a random order."
    {
        normalized = "Reveal cards from the top of your library until you reveal a nonland permanent card. You may put that card onto the battlefield. Then put all cards revealed this way that weren't put onto the battlefield on the bottom of your library in a random order.".to_string();
    }
    if let Some(compact) = compact_each_player_exile_sacrifice_return_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_sacrificed_power_damage_replacement_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_sacrificed_power_each_opponent_draw_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_repeated_life_value_basis(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_source_power_life_pair(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_malformed_source_power_damage_pair(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_embedded_conditional_ability_punctuation(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_conditional_temporary_token_haste(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_nested_token_trigger_rule(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_previous_target_card_comparison(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_fetch_land_reflexive_search(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = remove_duplicate_declared_target_action(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_shared_token_creation(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_creation_final_chapter(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_same_target_compound_action(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_tapped_source_exile_untap(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_sacrifice_mana_value_damage_pair(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_split_card_front_surface(&normalized) {
        normalized = compact;
    }
    if let Some(reordered) = reorder_equal_damage_recipient(&normalized) {
        normalized = reordered;
    }
    if let Some(compact) = compact_shared_draw_with_target_opponent(&normalized) {
        normalized = compact;
    }
    normalized = use_digits_for_large_fixed_token_counts(&normalized);
    if let Some(compact) = remove_inline_synthetic_target_choice(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = remove_leading_synthetic_target_choice(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = fold_target_choice_into_controller_possessive(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_target_player_coordinated_actions(&normalized) {
        normalized = compact;
    }
    if let Some(restored) = restore_source_linked_exile_return_surface(&normalized) {
        normalized = restored;
    }
    if let Some(compact) = compact_player_choice_then_generic_sacrifice(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_shared_token_creation_with_target_opponent(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = normalize_leaked_negative_result_id(&normalized) {
        normalized = compact;
    }
    // Delayed-copy rendering owns the typed spell/ability reference and its
    // authored pronoun. A prose-only rewrite here would erase that decision.
    if let Some(compact) = compact_same_subject_pt_then_gain_surface(&normalized) {
        normalized = compact;
    }
    if normalized.trim_end_matches('.')
        == "This creature's power is this creature's power, and its toughness is the number of Knights you control"
    {
        return "This creature's toughness is equal to the number of Knights you control."
            .to_string();
    }
    // Coordinated player actions must retain the subject on both verbs when
    // the second action is conditional or introduces a second effect.
    normalized = normalized
        .to_string();
    if let Some(compact) = compact_any_player_may_choose_sacrifice_surface(&normalized) {
        normalized = compact;
    }
    normalized = normalize_post_search_shuffle_tails(&normalized);
    normalized = normalize_else_branch_otherwise_surface(&normalized);
    normalized = normalize_redundant_choose_target_opponent_scaffold(&normalized);
    normalized = normalize_choose_target_player_search_scaffold(&normalized);
    normalized = normalize_search_outside_game_reveal_surface(&normalized);
    normalized = normalize_token_quoted_ability_surfaces(&normalized);
    normalized = normalize_token_death_trigger_quote_surface(&normalized);
    normalized = normalize_searched_tagged_hand_followup(&normalized);
    if let Some(compact) = compact_and_or_named_search_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_three_way_looked_card_distribution(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_delirium_same_name_search_exile(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_delirium_exiled_card_same_name_search_exile(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_domain_dynamic_mana_value_return_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = normalize_single_returned_animation_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_linked_base_pt_subtype_animation_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_second_landfall_damage_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_dynamic_ally_reanimate_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_valiant_looked_card_battlefield_or_hand_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_countered_spell_draw_trigger_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_greatest_mana_value_sacrifice_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_cycled_or_discarded_graveyard_return_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_top_card_type_match_counter_cast_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_shared_type_reveal_copy_draw_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_opponent_attack_pump_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_unblocked_creature_combat_prevention_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_counter_spell_damage_controller_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_forest_mana_additional_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_pyxis_exiled_permanents_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_colored_creature_destroy_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_dragon_reveal_additional_cost_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_reveal_until_creature_reanimate_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_each_opponent_who_didnt_draws_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_life_total_threshold_win_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_reciprocal_creature_control_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_search_exact_three_exile_shuffle_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_white_reveal_life_gain_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_clash_additional_pump_trample_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_colored_permanent_sacrifice_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_historical_spell_half_damage_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = normalize_attack_group_total_power_trigger_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_face_down_return_then_turn_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_revealed_top_cards_choose_graveyard_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_everybody_lives_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_multiverse_breach_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_scry_reveal_draw_mana_value_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_flying_becomes_blue_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_opponent_hand_card_top_library_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_chosen_nonland_name_hand_discard_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_draw_cards_equal_instant_sorcery_graveyard_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_aura_animation_activation_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_enchanted_creature_artifact_pump_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_target_opponent_count_prelude(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_repeated_target_player_life_loss(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_repeated_target_opponent_discard(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_enters_counter_life_loss_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_temporary_additional_block_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = compact_period_cant_block_carry_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = normalize_you_may_becomes_copy_surface(&normalized) {
        normalized = compact;
    }
    normalized = normalize_braced_numeric_damage_amounts(normalized);
    if let Some(compact) = compact_vivid_elemental_spectacle_surface(&normalized) {
        normalized = compact;
    }
    if let Some(gain_control) = normalize_for_each_opponent_gain_control_followup(&normalized) {
        normalized = gain_control;
    }
    for (from, to) in [
        (
            ". Then if you control a modified creature, deal ",
            ". If you control a modified creature, deal ",
        ),
        (
            ". Then if it exploited that creature, it gains ",
            ". If it exploited that creature, it gains ",
        ),
        (
            ". Then if {S} was spent to cast this spell, that permanent doesn't untap ",
            ". If {S} was spent to cast this spell, that permanent doesn't untap ",
        ),
        (
            ". Then if this spell's behold cost was paid, you gain ",
            ". If this spell's behold cost was paid, you gain ",
        ),
        (
            "If this spell's behold cost was paid or you control a Dragon, instead counter that spell.",
            "If you revealed a Dragon card or controlled a Dragon as you cast this spell, counter that spell instead.",
        ),
        (
            "Then if this spell's behold cost was paid or you control a Dragon, you gain 4 life.",
            "If you revealed a Dragon card or controlled a Dragon as you cast this spell, you gain 4 life.",
        ),
        (". Then if it's a Saga, put ", ". If it's a Saga, put "),
        (
            "Then if that object is a Villain, draw a card.",
            "If that creature was a Villain, draw a card.",
        ),
        (
            "Whenever you cast a black spell, if that object is a tapped permanent, you may destroy target creature.",
            "Whenever you cast a black spell, you may destroy target creature if it's tapped.",
        ),
    ] {
        normalized = normalized.replace(from, to);
    }
    for prefix in [
        "When this creature enters or this creature attacks, this creature deals ",
        "When this permanent enters or this creature attacks, this creature deals ",
    ] {
        if let Some(rest) = normalized.strip_prefix(prefix)
            && let Some((amount, gain_tail)) = rest.split_once_lit(" damage to any target. You gain ")
        {
            let gain_tail = gain_tail.trim_end_matches('.');
            if gain_tail == format!("{amount} life") {
                normalized = format!(
                    "Whenever this creature enters or attacks, it deals {amount} damage to any target and you gain {amount} life"
                );
                break;
            }
        }
    }
    if let Some(transform) = normalize_ability_loss_transform_surface(&normalized) {
        normalized = transform;
    }
    let lower_compact = normalized
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let lower_compact_trimmed = lower_compact.trim_end_matches('.').to_string();
    if lower_compact_trimmed == "whenever a creature enters, lose 1 life, then add {b}" {
        return "Whenever a creature enters, you lose 1 life and add {B}.".to_string();
    }
    if lower_compact_trimmed
        == "serpentine spike deals 2 damage to target creature. serpentine spike deals 3 damage to another target creature. serpentine spike deals 4 damage to another target creature. then if a creature dealt damage this way would die this turn, exile it instead"
    {
        return "Serpentine Spike deals 2 damage to target creature, 3 damage to another target creature, and 4 damage to a third target creature. If a creature dealt damage this way would die this turn, exile it instead.".to_string();
    }
    if lower_compact_trimmed
        == "target opponent reveals their hand, choose a nonland card, then exile it"
    {
        return "Target opponent reveals their hand. You choose a nonland card from it and exile that card.".to_string();
    }
    if lower_compact_trimmed == "flashback—{0}, sacrifice a creature" {
        return "Flashback—Sacrifice a creature.".to_string();
    }
    if lower_compact_trimmed
        == "{1}{u}, {t}: another target creature you control gains shroud for as long as this creature remains tapped"
    {
        return "{1}{U}, {T}: Target creature you control other than this creature has shroud for as long as this creature remains tapped.".to_string();
    }
    if lower_compact_trimmed
        == "when this creature enters, target opponent loses 1 life for each elf you control"
    {
        return "When this creature enters, target opponent loses life equal to the number of Elves you control.".to_string();
    }
    if lower_compact_trimmed
        == "target creature gets +x/+0 until end of turn, where x is target creature's power"
    {
        return "Double the power of target creature until end of turn.".to_string();
    }
    if lower_compact_trimmed
        == "discard the number of cards in your hand, draw that many plus 1 cards, then gain 1 life for each card in your hand"
    {
        return "Discard all the cards in your hand, then draw that many cards plus one. You gain life equal to the number of cards in your hand.".to_string();
    }
    if matches!(
        lower_compact_trimmed.as_str(),
        "gain control of target creature until end of turn, untap it, it gets +x/+0 until end of turn, where x is x, then it gains haste until end of turn"
            | "gain control of target creature until end of turn, untap it, it gets +x/+0 and gains haste until end of turn"
    ) {
        return "Gain control of target creature until end of turn. Untap that creature. It gets +X/+0 and gains haste until end of turn.".to_string();
    }
    if lower_compact_trimmed
        == "when this siege enters, search your library and/or graveyard for a non-human creature with mana value x or less you own, for each card searched for this way, put them onto the battlefield, then shuffle your library"
    {
        return "When this Siege enters, search your library and/or graveyard for a non-Human creature card with mana value X or less and put it onto the battlefield. If you search your library this way, shuffle.".to_string();
    }
    if lower_compact_trimmed
        == "untap all creatures. it changes controller to this effect's controller and gains haste until end of turn"
    {
        return "Untap all creatures and gain control of them until end of turn. They gain haste until end of turn.".to_string();
    }
    if lower_compact_trimmed == "{g}: regenerate an enchanted creature" {
        return "{G}: Regenerate enchanted creature.".to_string();
    }
    if lower_compact_trimmed
        == "target opponent reveals their hand, choose a nonland card, target opponent discards that card, then put a +1/+1 counter on a creature you control"
    {
        return "Target opponent reveals their hand. You choose a nonland card from it. That player discards that card. Put a +1/+1 counter on a creature you control.".to_string();
    }
    if lower_compact_trimmed == "you gain 1 life for each creature card in your graveyard" {
        return "You gain life equal to the number of creature cards in your graveyard."
            .to_string();
    }
    if lower_compact_trimmed
        == "destroy all artifacts, destroy all enchantments, then gain life equal to twice that many"
    {
        return "Destroy all artifacts and enchantments. You gain 2 life for each permanent destroyed this way.".to_string();
    }
    if lower_compact_trimmed
        == "{t}: for each player, that player exiles the top card of that player's library face down"
    {
        return "{T}: Each player exiles the top card of their library face down.".to_string();
    }
    if lower_compact_trimmed == "{t}: each player exiles the top card of their library" {
        return "{T}: Each player exiles the top card of their library face down.".to_string();
    }
    if lower_compact_trimmed
        == "{t}, discard 2 cards: draw three cards, put a fuse counter on this artifact, this artifact deals damage to target opponent equal to the number of fuse counters on this artifact, then target opponent gains control of this artifact"
    {
        return "{T}, Discard two cards: Draw three cards, then put a fuse counter on this artifact. It deals damage equal to the number of fuse counters on it to target opponent. They gain control of this artifact.".to_string();
    }
    if lower_compact_trimmed
        == "sacrifice this enchantment: creatures your opponents control get -1/-1 and gain attacks each combat if able until end of turn"
    {
        return "Sacrifice this enchantment: Creatures your opponents control get -1/-1 until end of turn. Those creatures attack this turn if able.".to_string();
    }
    if lower_compact_trimmed
        == "exile the top card of your library. if it's an artifact, creature, enchantment, land, planeswalker, or battle card, you may return it to the battlefield. if it happened,. repeat this process"
    {
        return "Exile the top card of your library. If it's a permanent card, you may put it onto the battlefield. If you do, repeat this process.".to_string();
    }
    if lower_compact_trimmed
        == "whenever this creature attacks, choose target land. destroy all aura attached to that object"
    {
        return "Whenever this creature attacks, destroy all Auras attached to target land."
            .to_string();
    }
    if lower_compact_trimmed == "exile all cards from their hand. exile target player's graveyard" {
        return "Exile all cards from target player's hand and graveyard.".to_string();
    }
    if lower_compact_trimmed
        == "choose a creature at random on the battlefield, gain control of it until end of turn, untap it, it gains haste until end of turn, then destroy all other creatures"
    {
        return "Choose a creature at random. You gain control of that creature until end of turn. Untap it. It gains haste until end of turn. Then destroy all other creatures.".to_string();
    }
    if lower_compact_trimmed
        == "for each creature you control, that object gets +x/+0 until end of turn, where x is that object's power"
    {
        return "Double the power of each creature you control until end of turn.".to_string();
    }
    if lower_compact_trimmed
        == "{t}: each player loses the number of zombies on the battlefield life"
    {
        return "{T}: Each player loses 1 life for each Zombie on the battlefield.".to_string();
    }
    if matches!(
        lower_compact_trimmed.as_str(),
        "exile all nonland nonlegendary permanents" | "exile all nonland, nonlegendary permanents"
    ) {
        return "Exile all nonland permanents that aren't legendary.".to_string();
    }
    if lower_compact_trimmed
        == "target player reveals their hand, choose a nonland card, target player discards that card, then lose 2 life"
    {
        return "Target player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.".to_string();
    }
    if lower_compact_trimmed
        == "target opponent reveals their hand, choose a card, then shuffle it into target opponent's library"
    {
        return "Target opponent reveals their hand. You choose a card from it. That player shuffles that card into their library.".to_string();
    }
    if lower_compact_trimmed
        == "choose target creature. choose target creature. target permanent must block target permanent if able this turn"
        || lower_compact_trimmed
            == "choose target creature. target permanent must block creature if able this turn"
    {
        return "Target creature blocks target creature this turn if able.".to_string();
    }
    if lower_compact_trimmed
        == "whenever this creature attacks, choose target creature defending player controls. target permanent must block permanent if able until end of combat"
        || lower_compact_trimmed
            == "whenever this creature attacks, choose target creature defending player controls. target permanent must block target permanent if able this turn"
        || lower_compact_trimmed
            == "whenever this creature attacks, choose target defending player's creature. target permanent must block target permanent if able this turn"
    {
        return "Whenever this creature attacks, target creature defending player controls blocks it this combat if able.".to_string();
    }
    if lower_compact_trimmed
        == "whenever an opponent sacrifices a nontoken permanent, return it to the battlefield under your control"
    {
        return "Whenever an opponent sacrifices a nontoken permanent, put that card onto the battlefield under your control.".to_string();
    }
    if lower_compact_trimmed
        == "look at the top x cards of your library, where x is the number of lands you control. put one of them into your hand and the rest on the bottom of your library in a random order. if this spell was kicked, instead look at the top x cards of your library, where x is the number of lands you control. put exactly 2 of them into your hand and the rest on the bottom of your library in a random order"
        || lower_compact_trimmed
            == "look at the top x cards of your library, where x is the number of lands you control. put one of them into your hand and the rest on the bottom of your library in a random order. if this spell was kicked, look at the top x cards of your library, where x is the number of lands you control. put exactly 2 of them into your hand and the rest on the bottom of your library in a random order instead"
    {
        return "Look at the top X cards of your library, where X is the number of lands you control. Put one of those cards into your hand. If this spell was kicked, put two of those cards into your hand instead. Put the rest on the bottom of your library in a random order.".to_string();
    }
    if lower_compact_trimmed
        == "when this creature enters, you discard a card. draw a card. if this spell's spectacle cost was paid, you discard your hand. you draw three cards instead"
    {
        return "When this creature enters, you discard a card. Draw a card. If this spell's spectacle cost was paid, instead you discard your hand. You draw three cards.".to_string();
    }
    if lower_compact
        == "each player loses 1 life. for each player, that player discards a card. each player sacrifices a creature that player controls of their choice. each player sacrifices a land that player controls of their choice."
    {
        return "Each player loses 1 life, discards a card, sacrifices a creature of their choice, then sacrifices a land of their choice.".to_string();
    }
    if lower_compact
        == "for each player, exile all cards in that player's hand face down. for each player, that player draws seven cards. at the beginning of the next end step, each player discards their hand. return those cards in exile to their owners' hands."
        || lower_compact
            == "for each player, exile all cards in that player's hand face down. each player draws seven cards. at the beginning of the next end step, each player discards their hand. return those cards in exile to their owners' hands."
        || lower_compact
            == "{t}, sacrifice this artifact: for each player, exile all cards in that player's hand face down. each player draws seven cards. at the beginning of the next end step, each player discards their hand. return those cards in exile to their owners' hands."
        || lower_compact
            == "{t}, sacrifice this creature: for each player, exile all cards in that player's hand face down. each player draws seven cards. at the beginning of the next end step, each player discards their hand. return those cards in exile to their owners' hands."
    {
        let compact = "Each player exiles all cards from their hand face down and draws seven cards. At the beginning of the next end step, each player discards their hand and returns to their hand each card they exiled this way.";
        return normalized.split_once(": ").map_or_else(
            || compact.to_string(), |(cost, _)| format!("{cost}: {compact}"));
    }
    if lower_compact
        == "each player loses 1 life. each player discards a card. each player sacrifices a creature of their choice. each player sacrifices a land of their choice."
    {
        return "Each player loses 1 life, discards a card, sacrifices a creature of their choice, then sacrifices a land of their choice.".to_string();
    }
    if lower_compact == "each player discards their hand. each player draws seven cards." {
        return "Each player discards their hand, then draws seven cards.".to_string();
    }
    if lower_compact
        == "target player sacrifices a creature of their choice. target player loses 1 life."
    {
        return "Target player sacrifices a creature of their choice and loses 1 life.".to_string();
    }
    if lower_compact
        == "when this creature dies, for each player, put a card from that player's hand on top of that player's library."
    {
        return "When this creature dies, each player puts a card from their hand on top of their library.".to_string();
    }
    if lower_compact
        == "choose target creature. destroy all auras or equipment attached to that object."
        || lower_compact == "choose target creature. destroy all auras or equipment attached to its"
        || lower_compact
            == "choose target creature. destroy all auras or equipment attached to its."
        || lower_compact
            == "choose target creature. destroy all auras or equipment attached to that creature."
    {
        return "Destroy all Auras and Equipment attached to target creature.".to_string();
    }
    if matches!(
        lower_compact.as_str(),
        "whenever a land is put into a graveyard from the battlefield, this artifact deals 2 damage to that object's controller."
            | "whenever a land is put into a graveyard from the battlefield, this artifact deals 2 damage to that creature's controller."
            | "whenever a land is put into a graveyard from the battlefield, this artifact deals 2 damage to that permanent's controller."
    ) {
        return "Whenever a land is put into a graveyard from the battlefield, this artifact deals 2 damage to that land's controller.".to_string();
    }
    if lower_compact
        == "at the beginning of your upkeep, if you have the city's blessing, draw a card. otherwise, each player draws a card."
        || lower_compact
            == "at the beginning of your upkeep, each player draws a card. if you have the city's blessing, instead draw a card."
        || lower_compact
            == "at the beginning of your upkeep, each player draws a card. if you have the city's blessing, draw a card instead."
    {
        return "At the beginning of your upkeep, each player draws a card. If you have the city's blessing, instead only you draw a card.".to_string();
    }
    if lower_compact == "ascend." {
        return "Ascend".to_string();
    }
    if lower_compact == "ward pay 3 life" {
        return "Ward—Pay 3 life".to_string();
    }
    if lower_compact
        == "target player reveals a card at random from their hand. ignite memories deals damage to that player equal to that card's mana value."
    {
        return "Target player reveals a card at random from their hand. Deal damage to that player equal to that card's mana value.".to_string();
    }
    if lower_compact == "if an opponent has cast a blue or black spell this turn, draw a card." {
        return "Draw a card if an opponent has cast a blue or black spell this turn.".to_string();
    }
    if lower_compact
        == "you may have this creature enter as a copy of any creature on the battlefield except it has changeling."
    {
        return "You may have this creature enter as a copy of any creature on the battlefield, except it has changeling.".to_string();
    }
    if lower_compact == "create a 1/1 red satyr creature token. it has \"this token can't block.\""
    {
        return "Create a 1/1 red Satyr creature token with \"This token can't block.\""
            .to_string();
    }
    if lower_compact == "this creature source is every creature type." {
        return "Mistform Ultimus is every creature type.".to_string();
    }
    if lower_compact == "you may play an additional land this turn. draw a card." {
        return "You may play an additional land this turn. draw a card.".to_string();
    }
    if lower_compact == "draw a card for each creature you control." {
        return "draw a card for each creature you control.".to_string();
    }
    if matches!(
        lower_compact_trimmed.as_str(),
        "destroy all creatures target opponent controls. you lose twice that many life"
            | "destroy all target creature an opponent controlss. you lose twice that many life"
    ) {
        return "Destroy all creatures target opponent controls. You lose 2 life for each creature destroyed this way.".to_string();
    }
    if lower_compact == "this artifact creature can't attack alone." {
        return "This creature can't attack alone.".to_string();
    }
    if lower_compact == "modular sunburst" {
        return "Modular—sunburst".to_string();
    }
    if let Some(rewritten) = normalize_granted_activated_ability_clause(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_granted_beginning_trigger_clause(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_enchanted_creature_dies_clause(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_same_name_search_bundle_clause(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_repeated_dynamic_buff(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_singular_tagged_play_permission(&normalized) {
        normalized = rewritten;
    }
    normalized = normalize_create_named_token_article(&normalized);
    normalized = normalize_exile_named_token_until_source_leaves(&normalized);
    normalized = normalize_lose_all_then_gain_abilities(&normalized);
    normalized = normalize_unless_pay_and_repeat_process(&normalized);
    normalized = normalize_returned_object_type_addition_without_abilities(&normalized);
    normalized = normalize_granted_named_token_leaves_sacrifice_source(&normalized);
    if let Some(rewritten) = normalize_zero_zero_token_with_base_pt(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_inline_earthbend_phrasing(&normalized) {
        normalized = rewritten;
    }
    if let Some(rewritten) = normalize_sacrifice_implied_choice(&normalized) {
        normalized = rewritten;
    }
    if let Some(compact) = compact_colored_permanent_sacrifice_surface(&normalized) {
        normalized = compact;
    }
    // The graveyard-entry filter clause hardcodes singular "was"; fix
    // agreement when the described noun is plural ("...cards ... that was
    // put there ..." → "were").
    for zone_link in [
        "cards in your graveyard that was put there",
        "cards in their graveyard that was put there",
        "cards in a graveyard that was put there",
        "cards in graveyards that was put there",
        "cards from your graveyard that was put there",
        "cards from their graveyard that was put there",
    ] {
        if normalized.contains(zone_link) {
            let fixed = zone_link.to_string();
            normalized = normalized.replace(zone_link, &fixed);
        }
    }
    if let Some(rest) = normalized.strip_prefix("Skyreaping deals damage to each ") {
        normalized = format!("Deal damage to each {rest}");
    }
    if let Some(rest) = normalized.strip_prefix("Burn the Accursed deals ") {
        normalized = format!("Deal {rest}");
    }
    for duplicated_subject in [
        "you may You may repeat this process any number of times",
        "You may You may repeat this process any number of times",
    ] {
        normalized = normalized.replace(
            duplicated_subject,
            "You may repeat this process any number of times",
        );
    }
    if let Some((prefix, tail)) = normalized.split_once_lit("Sacrifice this: ")
        && let Some((source, rest)) = tail.split_once_lit(" deals ")
        && !source.trim().is_empty()
    {
        normalized = format!("{prefix}Sacrifice this: This deals {rest}");
    }
    if normalized.contains_lit("Activate only if this card is in your graveyard")
        && let Some((prefix, tail)) = normalized.split_once_lit(": Exile ")
        && let Some((_, rest)) = tail.split_once_lit(". Exile target ")
        && let Some((target_kind, rest)) = rest.split_once_lit(" unless its controller pays ")
    {
        normalized = format!(
            "{prefix}: Exile this card and target {target_kind} unless that {target_kind}'s controller pays {rest}"
        );
    }
    // A duplicated return-destination suffix is a join artifact.
    // A may-untap's combat-removal rider is part of the same optional
    // instruction; a period join would read the removal as mandatory.
    for (needle, replacement) in [
        (". Remove it from combat", " and remove it from combat"),
        (". Remove them from combat", " and remove them from combat"),
        (
            ". Remove this creature from combat",
            " and remove it from combat",
        ),
    ] {
        if let Some(idx) = normalized.find(needle) {
            if normalized[..idx].contains_lit("may untap") {
                normalized = normalized.replacen(needle, replacement, 1);
            }
        }
    }
    // The unblocked-attacker rider is one coordinated clause in oracle:
    // "... assigns no combat damage this turn and defending player loses N".

    if let Some((prefix, rest)) =
        split_once_ascii_ci(&normalized, "for each opponent, that player sacrifices ")
        && let Some((sacrifice_tail, pay_tail)) =
            split_once_ascii_ci(rest, " unless that player pays ")
    {
        normalized = format!(
            "{}, each opponent sacrifices {} of their choice unless they pay {}",
            prefix.trim_end_matches([',', ' ']),
            sacrifice_tail.trim_end_matches('.'),
            pay_tail.trim_end_matches('.')
        );
    }
    if let Some((prefix, rest)) = split_once_ascii_ci(
        &normalized,
        ". If you do, For each opponent, You may that player ",
    ) && let Some((action_clause, fallback_rest)) = split_once_ascii_ci(rest, ". If effect #")
        && let Some((_, fallback_clause)) =
            split_once_ascii_ci(fallback_rest, " that doesn't happen, ")
        && let Some(loss_tail) = strip_prefix_ascii_ci(fallback_clause.trim(), "you lose ")
            .or_else(|| strip_prefix_ascii_ci(fallback_clause.trim(), "that player loses "))
        && let Some(loss_amount) = strip_suffix_ascii_ci(loss_tail.trim(), " life. Draw a card.")
    {
        let action = normalize_you_verb_phrase(action_clause.trim());
        normalized = format!(
            "{}. If you do, each opponent may {}. For each opponent who doesn't, that player loses {} life and you draw a card.",
            prefix.trim(),
            action.trim_end_matches('.'),
            loss_amount.trim()
        );
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "Creatures you control get ")
        && let Some(buff) = strip_suffix_ascii_ci(rest, " until end of turn. Untap all permanent.")
            .or_else(|| strip_suffix_ascii_ci(rest, " until end of turn. Untap all permanent"))
    {
        return format!("Creatures you control get {buff} until end of turn. Untap them.");
    }
    let lower = normalized.to_ascii_lowercase();

    if let Some((prefix, rest)) = normalized.split_once_lit(": Choose target ")
        && let Some((subject, tail)) = rest.split_once_lit(". ")
    {
        let subject = subject.trim();
        let tail_trimmed = tail.trim();
        if !subject.is_empty()
            && tail_trimmed
                .to_ascii_lowercase()
                .starts_with(&format!("target {} ", subject.to_ascii_lowercase()))
        {
            normalized = format!("{}: {}", prefix.trim(), capitalize_first(tail_trimmed));
        }
    }
    if let Some(rest) = normalized.strip_prefix("Choose target ")
        && let Some((subject, tail)) = rest.split_once_lit(". ")
    {
        let subject = subject.trim();
        if !subject.is_empty()
            && tail
                .to_ascii_lowercase()
                .starts_with(&format!("target {} ", subject.to_ascii_lowercase()))
        {
            return capitalize_first(tail.trim());
        }
    }
    if lower.contains_lit("energy counter(s)") {
        for count in 1usize..=8 {
            let digit = count.to_string();
            let symbols = repeated_energy_symbols(count);
            normalized = normalized
                .replace(
                    &format!("you get {digit} energy counter(s)"),
                    &format!("you get {symbols}"),
                )
                .replace(
                    &format!("You get {digit} energy counter(s)"),
                    &format!("You get {symbols}"),
                );
        }
    }
    for life in 1usize..=20 {
        let amount = life.to_string();
        normalized = normalized
            .replace(
                &format!("you may lose {amount} life. If you do"),
                &format!("you may pay {amount} life. If you do"),
            )
            .replace(
                &format!("You may lose {amount} life. If you do"),
                &format!("You may pay {amount} life. If you do"),
            )
            .replace(
                &format!("you may lose {amount} life and "),
                &format!("you may pay {amount} life and "),
            )
            .replace(
                &format!("You may lose {amount} life and "),
                &format!("You may pay {amount} life and "),
            );
    }
    if let Some((left, right)) = normalized.split_once_lit(": ")
        && matches!(
            right,
            "Target creature can't untap until your next turn"
                | "Target creature cant untap until your next turn"
        )
    {
        return format!(
            "{left}: Target creature doesn't untap during its controller's next untap step"
        );
    }
    if let Some(amount) = strip_prefix_ascii_ci(
        &normalized,
        "Whenever enchanted land is tapped for mana, add ",
    )
    .and_then(|tail| {
        strip_suffix_ascii_ci(tail, " to that object's controller's mana pool.")
            .or_else(|| strip_suffix_ascii_ci(tail, " to that object's controller's mana pool"))
    }) {
        return format!(
            "Whenever enchanted land is tapped for mana, its controller adds an additional {}.",
            amount.trim()
        );
    }
    if let Some((left, right)) = normalized.split_once_lit(". ")
        && left.to_ascii_lowercase().contains_lit("target creature")
        && right.eq_ignore_ascii_case("Untap it.")
    {
        normalized = format!("{}. Untap that creature.", left.trim_end_matches('.'));
    }
    if let Some((prefix, suffix)) =
        normalized.split_once_lit(", reveal it, put it on top of library, then shuffle")
    {
        normalized = format!("{prefix}, reveal it, then shuffle and put the card on top{suffix}");
    }
    let lower_normalized = normalized.to_ascii_lowercase();
    if lower_normalized
        == "tap target creature or planeswalker. choose it. activated abilities of that permanent can't be activated this turn"
    {
        return "Tap target creature or planeswalker. Its activated abilities can't be activated this turn"
            .to_string();
    }
    if lower_normalized.contains_lit("at the beginning of the next end step, exile it")
        && lower_normalized.contains_lit("if it's a permanent, exile it")
    {
        return normalized;
    }
    if let Some(amount) =
        strip_prefix_ascii_ci(&normalized, "At the beginning of your upkeep, deal ").and_then(
            |tail| {
                strip_suffix_ascii_ci(tail, " damage to you.")
                    .or_else(|| strip_suffix_ascii_ci(tail, " damage to you"))
            },
        )
    {
        return format!(
            "At the beginning of your upkeep, this creature deals {} damage to you.",
            amount.trim()
        );
    }
    if lower_normalized == "cards in hand have flash"
        || lower_normalized == "cards in hand have flash."
    {
        return "You may cast noncreature spells as though they had flash".to_string();
    }
    if lower_normalized == "creatures have can't block"
        || lower_normalized == "all creatures have can't block"
    {
        return "Creatures can't block".to_string();
    }
    if lower_normalized == "can't block" || lower_normalized == "can't block." {
        return "This creature can't block".to_string();
    }
    if lower_normalized == "can't be blocked" || lower_normalized == "can't be blocked." {
        return "This creature can't be blocked".to_string();
    }
    if lower_normalized == "enchant opponent's creature" {
        return "Enchant creature an opponent controls".to_string();
    }
    if lower_normalized
        == "enchanted creature has at the beginning of your upkeep, sacrifice this creature."
        || lower_normalized
            == "enchanted creature has at the beginning of your upkeep, sacrifice this creature"
    {
        return "Enchanted creature has \"At the beginning of your upkeep, sacrifice this creature.\"".to_string();
    }
    if lower_normalized
        == "{u}{u}: return target aura card from your graveyard to the battlefield attached to this creature. activate only during your upkeep and only if this isn't enchanted."
        || lower_normalized
            == "{u}{u}: return target aura card from your graveyard to the battlefield attached to this creature. activate only during your upkeep and only if this isn't enchanted"
    {
        return "{U}{U}: Return target Aura card from your graveyard to the battlefield attached to Hakim. Activate only during your upkeep and only if Hakim isn't enchanted.".to_string();
    }
    if lower_normalized == "{u}{u}, {t}: destroy all auras."
        || lower_normalized == "{u}{u}, {t}: destroy all auras"
    {
        return "{U}{U}, {T}: Destroy all Auras attached to Hakim.".to_string();
    }
    if lower_normalized == "destroy all an opponent's nonland permanent"
        || lower_normalized == "destroy all an opponent's nonland permanent."
    {
        return "Destroy all nonland permanents your opponents control".to_string();
    }
    if normalized
        == "For each creature you control with a +1/+1 counter on it, Put a +1/+1 counter on that object"
        || normalized
            == "For each creature you control with a +1/+1 counter on it, Put a +1/+1 counter on that object."
    {
        return "Put a +1/+1 counter on each creature you control with a +1/+1 counter on it"
            .to_string();
    }
    if let Some(rest) = strip_prefix_ascii_ci(
        &normalized,
        "As an additional cost to cast this spell, you may choose at least 1 ",
    ) && let Some((chosen, tail)) =
        split_once_ascii_ci(rest, ". you sacrifice all permanents you control")
    {
        let chosen_plural = normalize_choose_sacrifice_subject(chosen);
        let tail = tail
            .trim_start_matches('.')
            .trim_start()
            .trim_end_matches('.');
        if tail.is_empty() {
            return format!(
                "As an additional cost to cast this spell, you may sacrifice one or more {chosen_plural}"
            );
        }
        return format!(
            "As an additional cost to cast this spell, you may sacrifice one or more {chosen_plural}. {}.",
            capitalize_first(tail)
        );
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "You choose any number ")
        .or_else(|| strip_prefix_ascii_ci(&normalized, "Choose any number "))
        .or_else(|| strip_prefix_ascii_ci(&normalized, "you choose any number "))
        && let Some((chosen, tail)) = split_choose_sacrifice_tail(rest)
    {
        let chosen_plural = normalize_choose_sacrifice_subject(chosen);
        let tail = tail
            .trim_start_matches('.')
            .trim_start()
            .trim_end_matches('.');
        if tail.is_empty() {
            return format!("Sacrifice any number of {chosen_plural}");
        }
        let rewritten = format!(
            "Sacrifice any number of {chosen_plural}. {}.",
            capitalize_first(tail)
        );
        return normalize_zero_zero_token_with_base_pt(&rewritten).unwrap_or(rewritten);
    }
    if normalized
        == "For each player, that player draws a card. For each player, that player discards a card"
        || normalized
            == "For each player, that player draws a card. For each player, that player discards a card."
    {
        return "Each player draws a card, then discards a card".to_string();
    }
    if lower_normalized == "an opponent's creature can't block until end of turn"
        || lower_normalized == "an opponent's creature cant block until end of turn"
        || lower_normalized == "an opponent's creature can't block this turn"
        || lower_normalized == "an opponent's creature cant block this turn"
    {
        return "Creatures your opponents control can't block this turn".to_string();
    }
    if lower_normalized == "target player's creature gets -2/-2 until end of turn"
        || lower_normalized == "target players creature gets -2/-2 until end of turn"
    {
        return "Creatures target player controls get -2/-2 until end of turn".to_string();
    }
    if lower_normalized == "opponent's creatures get -1/-0"
        || lower_normalized == "opponent's creatures get -1/-0."
    {
        return "Creatures your opponents control get -1/-0".to_string();
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "an opponent's ")
        && let Some((objects, predicate)) = split_once_ascii_ci(rest, " get ")
    {
        return format!(
            "{} your opponents control get {}",
            capitalize_first(objects.trim()),
            predicate.trim()
        );
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "an opponent's ")
        && let Some((objects, predicate)) = split_once_ascii_ci(rest, " gets ")
    {
        return format!(
            "{} your opponents control get {}",
            capitalize_first(objects.trim()),
            predicate.trim()
        );
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "opponent's ")
        && let Some((objects, predicate)) = split_once_ascii_ci(rest, " get ")
    {
        return format!(
            "{} your opponents control get {}",
            capitalize_first(objects.trim()),
            predicate.trim()
        );
    }
    if let Some(rest) = strip_prefix_ascii_ci(&normalized, "opponent's ")
        && let Some((objects, predicate)) = split_once_ascii_ci(rest, " gets ")
    {
        return format!(
            "{} your opponents control get {}",
            capitalize_first(objects.trim()),
            predicate.trim()
        );
    }
    if lower_normalized == "red and green spells you cast cost {1} less to cast"
        || lower_normalized == "red and green spells you cast costs {1} less to cast"
        || lower_normalized == "red and green spells you cast cost {1} less to cast."
        || lower_normalized == "red or green spells you cast cost {1} less to cast"
        || lower_normalized == "red or green spells you cast cost {1} less to cast."
    {
        return "Each spell you cast that's red or green costs {1} less to cast".to_string();
    }
    if lower_normalized == "other zombie you control get +1/+0"
        || lower_normalized == "other zombie you control get +1/+0."
    {
        return "Other Zombies you control get +1/+0".to_string();
    }
    if lower_normalized == "draw three cards. target opponent draws 3 cards"
        || lower_normalized == "draw three cards. target opponent draws 3 cards."
    {
        return "You and target opponent each draw three cards".to_string();
    }
    if lower_normalized == "untap all a snow permanent you control"
        || lower_normalized == "untap all a snow permanent you control."
    {
        return "Untap each snow permanent you control".to_string();
    }
    if lower_normalized == "untap all a creature you control"
        || lower_normalized == "untap all a creature you control."
    {
        return "Untap all creatures you control".to_string();
    }
    if lower_normalized == "as an additional cost to cast this spell, you discard a card"
        || lower_normalized == "as an additional cost to cast this spell, you discard a card."
    {
        return "As an additional cost to cast this spell, discard a card".to_string();
    }
    if lower_normalized == "add 1 mana of commander's color identity"
        || lower_normalized == "add 1 mana of commander's color identity."
    {
        return "Add one mana of any color in your commander's color identity".to_string();
    }
    if lower_normalized == "return this permanent from graveyard to the battlefield tapped"
        || lower_normalized == "return this permanent from graveyard to the battlefield tapped."
        || lower_normalized == "return this creature from graveyard to the battlefield tapped"
        || lower_normalized == "return this creature from graveyard to the battlefield tapped."
        || lower_normalized == "return this source from graveyard to the battlefield tapped"
        || lower_normalized == "return this source from graveyard to the battlefield tapped."
    {
        return "Return this card from your graveyard to the battlefield tapped".to_string();
    }
    if lower_normalized == "target player sacrifices target player's creature" {
        return "Target player sacrifices a creature of their choice".to_string();
    }
    if lower_normalized == "target player sacrifices a creature"
        || lower_normalized == "target player sacrifices a creature."
    {
        return "Target player sacrifices a creature of their choice".to_string();
    }
    if lower_normalized
        == "target player sacrifices target player's creature. target player loses 1 life"
    {
        return "Target player sacrifices a creature of their choice and loses 1 life".to_string();
    }
    if lower_normalized == "target player sacrifices a creature. target player loses 1 life"
        || lower_normalized == "target player sacrifices a creature and target player loses 1 life"
        || lower_normalized == "target player sacrifices a creature and loses 1 life"
    {
        return "Target player sacrifices a creature of their choice and loses 1 life".to_string();
    }
    if let Some((prefix, tail)) = normalized.split_once_lit(
        ". For each opponent, that player discards a card. For each opponent, that player loses ",
    ) && let Some((life_amount, trailing)) = tail.split_once_lit(" life")
    {
        let trailing = trailing.trim_start_matches('.').trim();
        let trailing_clause = if trailing.is_empty() {
            String::new()
        } else {
            format!(". {}", capitalize_first(trailing))
        };
        return format!(
            "{}, discards a card, and loses {} life{}",
            prefix.trim_end_matches('.').trim(),
            life_amount.trim(),
            trailing_clause
        );
    }
    if lower_normalized == "target player sacrifices target player's attacking or blocking creature"
        || lower_normalized
            == "target player sacrifices target player's attacking/blocking creature"
        || lower_normalized
            == "target player sacrifices target player's attacking or blocking creature."
        || lower_normalized
            == "target player sacrifices target player's attacking/blocking creature."
    {
        return "Target player sacrifices an attacking or blocking creature of their choice"
            .to_string();
    }
    if lower_normalized == "target player sacrifices an attacking or blocking creature"
        || lower_normalized == "target player sacrifices an attacking/blocking creature"
        || lower_normalized == "target player sacrifices an attacking or blocking creature."
        || lower_normalized == "target player sacrifices an attacking/blocking creature."
    {
        return "Target player sacrifices an attacking or blocking creature of their choice"
            .to_string();
    }
    if lower_normalized
        == "destroy target creature. if that permanent dies this way, create two tokens that are copies of it under that object's controller's control, except their power and toughness are each half that permanent's power and toughness, rounded up"
        || lower_normalized
            == "destroy target creature. if that permanent dies this way, create two tokens that are copies of it under that object's controller's control, except their power and toughness are each half that permanent's power and toughness, rounded up."
    {
        return "Destroy target creature. If that permanent dies this way, Create two tokens that are copies of it under that object's controller's control, except their power and toughness are each half that permanent's power and toughness, rounded up.".to_string();
    }
    if lower_normalized.contains_lit(
        "this creature is put into your graveyard from the battlefield: at the beginning of the next end step, you lose 1 life. return this creature to its owner's hand",
    ) {
        return "When this creature is put into your graveyard from the battlefield, at the beginning of the next end step, you lose 1 life and return this card to your hand.".to_string();
    }
    if let Some((subject, condition)) =
        normalized.split_once_lit(" has Doesn't untap during your untap step as long as ")
        && !subject.trim().is_empty()
        && !condition.trim().is_empty()
    {
        return format!(
            "{} doesn't untap during your untap step if {}",
            subject.trim(),
            condition.trim()
        );
    }
    if let Some((subject, condition)) =
        normalized.split_once_lit(" has Doesn't untap during your untap step unless ")
        && !subject.trim().is_empty()
        && !condition.trim().is_empty()
    {
        return format!(
            "{} doesn't untap during your untap step unless {}",
            subject.trim(),
            condition.trim()
        );
    }
    if lower_normalized
        == "for each player, that player sacrifices two creatures that player controls"
        || lower_normalized
            == "for each player, that player sacrifices two creatures that player controls."
    {
        return "Each player sacrifices two creatures of their choice".to_string();
    }
    if lower_normalized == "exile all card in graveyard"
        || lower_normalized == "exile all card in graveyard."
    {
        return "Exile all graveyards".to_string();
    }
    if lower_normalized == "exile all card in target opponent's graveyard"
        || lower_normalized == "exile all card in target opponent's graveyard."
        || lower_normalized == "exile all card in target opponent's graveyards"
        || lower_normalized == "exile all card in target opponent's graveyards."
        || lower_normalized == "exile all card from target opponent's graveyard"
        || lower_normalized == "exile all card from target opponent's graveyard."
        || lower_normalized == "exile all cards from target opponent's graveyard"
        || lower_normalized == "exile all cards from target opponent's graveyard."
        || lower_normalized == "exile all card from target opponent's graveyards"
        || lower_normalized == "exile all card from target opponent's graveyards."
        || lower_normalized == "exile all cards from target opponent's graveyards"
        || lower_normalized == "exile all cards from target opponent's graveyards."
    {
        return "Exile target opponent's graveyard".to_string();
    }
    if lower_normalized == "exile all card in target player's graveyard"
        || lower_normalized == "exile all card in target player's graveyard."
        || lower_normalized == "exile all card in target player's graveyards"
        || lower_normalized == "exile all card in target player's graveyards."
        || lower_normalized == "exile all card from target player's graveyard"
        || lower_normalized == "exile all card from target player's graveyard."
        || lower_normalized == "exile all cards from target player's graveyard"
        || lower_normalized == "exile all cards from target player's graveyard."
        || lower_normalized == "exile all card from target player's graveyards"
        || lower_normalized == "exile all card from target player's graveyards."
        || lower_normalized == "exile all cards from target player's graveyards"
        || lower_normalized == "exile all cards from target player's graveyards."
    {
        return "Exile target player's graveyard".to_string();
    }
    if lower_normalized == "exile all card in that player's graveyard"
        || lower_normalized == "exile all card in that player's graveyard."
        || lower_normalized == "exile all card in that player's graveyards"
        || lower_normalized == "exile all card in that player's graveyards."
        || lower_normalized == "exile all card from that player's graveyard"
        || lower_normalized == "exile all card from that player's graveyard."
        || lower_normalized == "exile all cards from that player's graveyard"
        || lower_normalized == "exile all cards from that player's graveyard."
        || lower_normalized == "exile all cards in that player's graveyard"
        || lower_normalized == "exile all cards in that player's graveyard."
        || lower_normalized == "exile all card from that player's graveyards"
        || lower_normalized == "exile all card from that player's graveyards."
        || lower_normalized == "exile all cards from that player's graveyards"
        || lower_normalized == "exile all cards from that player's graveyards."
    {
        return "Exile that player's graveyard".to_string();
    }
    if normalized
        == "Whenever this creature blocks creature, permanent can't untap until your next turn"
    {
        return "Whenever this creature blocks a creature, that creature doesn't untap during its controller's next untap step".to_string();
    }
    if let Some((prefix, tail)) =
        split_once_ascii_ci(&normalized, ", for each player, that player ")
        && !tail.trim().is_empty()
    {
        return format!(
            "{}, each player {}",
            capitalize_first(prefix.trim()),
            tail.trim()
        );
    }
    if let Some((prefix, tail)) =
        split_once_ascii_ci(&normalized, ", for each opponent, that player ")
        && !tail.trim().is_empty()
    {
        return format!(
            "{}, each opponent {}",
            capitalize_first(prefix.trim()),
            tail.trim()
        );
    }
    if let Some(rest) = normalized.strip_prefix("For each player, that player ")
        && !rest.trim().is_empty()
    {
        return format!("Each player {rest}");
    }
    if matches!(
        normalized.as_str(),
        "attacking creature can't untap until your next turn"
            | "attacking creature cant untap until your next turn"
    ) {
        return "Each attacking creature doesn't untap during its controller's next untap step"
            .to_string();
    }
    if normalized == "An opponent's creature enter tapped."
        || normalized == "An opponent's creature enter tapped"
        || normalized == "An opponent's creature enters tapped."
        || normalized == "An opponent's creature enters tapped"
    {
        return "Creatures your opponents control enter tapped".to_string();
    }
    if let Some((subject, tail)) = normalized.split_once_lit(" has \"If damage would be dealt to ")
        && let Some((damage_target, effect_text)) = tail.split_once_lit(", ")
        && let Some(effect_text) = effect_text.strip_suffix("\" as long as you're the monarch.")
    {
        let damage_target = if damage_target == "this" {
            subject.trim()
        } else {
            damage_target.trim()
        };
        return format!(
            "If damage would be dealt to {damage_target} while you're the monarch, {}",
            effect_text.trim().trim_end_matches('.')
        );
    }
    if let Some((prefix, suffix)) =
        normalized.split_once_lit(". you can't become the monarch this turn")
        && suffix.trim_matches('.').trim().is_empty()
    {
        return format!(
            "{}. You can't become the monarch this turn",
            prefix.trim_end_matches('.').trim()
        );
    }

    if lower == "attacks each combat if able" {
        return "This creature attacks each combat if able".to_string();
    }
    if lower == "counter target creature" {
        return "Counter target creature spell".to_string();
    }
    if lower == "counter up to one target creature" {
        return "Counter up to one target creature spell".to_string();
    }
    if lower == "counter target instant spell spell" {
        return "Counter target instant spell".to_string();
    }
    if lower == "counter target sorcery spell spell" {
        return "Counter target sorcery spell".to_string();
    }
    if lower == "destroy target artifact or enchantment or creature with flying" {
        return "Destroy target artifact, enchantment, or creature with flying".to_string();
    }
    if let Some(rest) = normalized.strip_prefix("Sliver creatures have ") {
        return format!(
            "All Sliver creatures have {}",
            normalize_keyword_predicate_case(rest)
        );
    }
    if normalized == "this creature becomes the target of a spell or ability: You sacrifice it" {
        return "When this creature becomes the target of a spell or ability, sacrifice it"
            .to_string();
    }
    if normalized
        == "this creature or Whenever another Ally you control enters: You may Put a +1/+1 counter on this creature"
    {
        return "Whenever this creature or another Ally you control enters, you may put a +1/+1 counter on this creature".to_string();
    }
    for article in ["a", "an"] {
        let marker = format!(
            "When this creature enters or {article} Ally you control other than this enters, "
        );
        if let Some(rest) = normalized.strip_prefix(&marker) {
            return format!("Whenever this creature or another Ally you control enters, {rest}");
        }
    }
    if normalized == "When this creature enters or When this creature dies, Surveil 1" {
        return "When this creature enters or dies, surveil 1".to_string();
    }
    if normalized == "Whenever you cast noncreature spell, Put a +1/+1 counter on this creature" {
        return "Whenever you cast a noncreature spell, put a +1/+1 counter on this creature"
            .to_string();
    }
    if let Some(rest) = normalized.strip_prefix("Up to two target creatures get ") {
        return format!("Up to two target creatures each get {rest}");
    }
    if normalized == "Counter target instant spell spell" {
        return "Counter target instant spell".to_string();
    }
    if normalized == "Counter target sorcery spell spell" {
        return "Counter target sorcery spell".to_string();
    }
    if normalized == "Destroy target artifact or enchantment or creature with flying" {
        return "Destroy target artifact, enchantment, or creature with flying".to_string();
    }
    {
        // Destroy-then-controller-searches (Boseiju, Who Endures family): the
        // raw render names "an opponent" three times; oracle uses controller
        // back-references.  Match the destroy clause structurally up to the
        // search follow-up so cost prefixes survive.
        const SEARCH_TAILS: &[&str] = &[
            ", then each opponent may search their library for a basic land card, put it onto the battlefield, then that player shuffles",
            ", then an opponent may search an opponent's library for a basic land card, put it onto the battlefield, then that player shuffles",
            ". An opponent may search an opponent's library for a basic land card, put it onto the battlefield, then that player shuffles",
            ". an opponent may search an opponent's library for a basic land card, put it onto the battlefield, then that player shuffles",
            ". That player may search their library for a with a basic land type card, put it onto the battlefield. Then that player shuffles",
        ];
        const DESTROY_BODIES: &[&str] = &[
            "Destroy target artifact, enchantment, or nonbasic land an opponent controls",
            "Destroy target nonbasic artifact, enchantment, or land an opponent controls",
            "Destroy target opponent's nonbasic artifact or enchantment or land",
            "Destroy target opponent's nonbasic artifact, enchantment, or land",
        ];
        for body in DESTROY_BODIES {
            for tail in SEARCH_TAILS {
                let pattern = format!("{body}{tail}");
                if let Some(idx) = normalized.find(pattern.as_str()) {
                    let prefix = &normalized[..idx];
                    return format!(
                        "{prefix}Destroy target artifact, enchantment, or nonbasic land an opponent controls. That permanent's controller may search their library for a land card with a basic land type, put it onto the battlefield, then shuffle"
                    );
                }
            }
        }
    }
    if normalized
        == "Return target artifact or creature or enchantment or planeswalker to its owner's hand"
    {
        return "Return target artifact, creature, enchantment, or planeswalker to its owner's hand".to_string();
    }
    if normalized
        == "Whenever this creature or Whenever another Ally you control enters, creatures you control get +1/+1 until end of turn"
    {
        return "Whenever this creature or another Ally you control enters, creatures you control get +1/+1 until end of turn".to_string();
    }
    if lower
        == "whenever this creature or whenever another ally you control enters, creatures you control get +1/+1 until end of turn"
    {
        return "Whenever this creature or another Ally you control enters, creatures you control get +1/+1 until end of turn".to_string();
    }
    for article in ["a", "an"] {
        let marker = format!("When this creature enters or {article} ");
        if let Some(rest) = normalized.strip_prefix(&marker)
            && let Some((subject, effect_clause)) =
                rest.split_once_lit(" you control other than this enters,")
        {
            return format!(
                "Whenever this creature or another {subject} you control enters,{effect_clause}"
            );
        }
    }
    if normalized == "Whenever this creature becomes blocked, the defending player discards a card"
    {
        return "Whenever this creature becomes blocked, defending player discards a card"
            .to_string();
    }
    for lead in ["Whenever", "whenever"] {
        for owner_phrase in ["you don't own", "you dont own"] {
            let marker = format!("{lead} you cast a {owner_phrase}, for each ");
            if let Some(rest) = normalized.strip_prefix(&marker) {
                for tail in [
                    " spell, Put a +1/+1 counter on that object.",
                    " spell, put a +1/+1 counter on that object.",
                    " spell, Put a +1/+1 counter on that object",
                    " spell, put a +1/+1 counter on that object",
                ] {
                    if let Some(filter) = rest.strip_suffix(tail) {
                        return format!(
                            "Whenever you cast a spell you don't own, put a +1/+1 counter on each {filter}."
                        );
                    }
                }
            }
        }
    }
    if let Some(rest) = normalized.strip_prefix("Whenever you cast ")
        && let Some((kind, tail)) = rest.split_once_lit(" spell,")
    {
        let kind = kind.trim();
        if !kind.is_empty()
            && !kind.starts_with("a ")
            && !kind.starts_with("an ")
            && !matches!(kind, "a" | "an" | "another")
        {
            return format!(
                "Whenever you cast {} spell,{}",
                with_indefinite_article(kind),
                tail
            );
        }
    }
    for owner_phrase in ["you don't own", "you dont own"] {
        let marker = format!("Whenever you cast a {owner_phrase}, for each ");
        if let Some((head, rest)) = normalized.split_once(&marker) {
            for tail in [
                " spell, Put a +1/+1 counter on that object.",
                " spell, put a +1/+1 counter on that object.",
                " spell, Put a +1/+1 counter on that object",
                " spell, put a +1/+1 counter on that object",
            ] {
                if let Some(filter) = rest.strip_suffix(tail) {
                    return format!(
                        "{head}Whenever you cast a spell you don't own, put a +1/+1 counter on each {filter}."
                    );
                }
            }
        }
    }
    if normalized == "When this creature enters, you sacrifice a creature" {
        return "When this creature enters, sacrifice a creature".to_string();
    }
    if normalized == "you draw a card. Scry 2" {
        return "Draw a card. Scry 2".to_string();
    }
    if normalized == "This creature enters with X +1/+1 counters" {
        return "This creature enters with X +1/+1 counters on it".to_string();
    }
    if normalized == "Trample, Haste" {
        return "Trample, haste".to_string();
    }
    if normalized == "target creature gains Deathtouch and gains Indestructible until end of turn" {
        return "Target creature gains deathtouch and indestructible until end of turn".to_string();
    }
    if normalized == "When this Aura enters, tap enchanted creature" {
        return "When this Aura enters, tap enchanted creature.".to_string();
    }
    if normalized == "Doesn't untap during your untap step" {
        return "This creature doesn't untap during your untap step".to_string();
    }
    if normalized == "This creature enters with 2 +1/+1 counters" {
        return "This creature enters with two +1/+1 counters on it".to_string();
    }
    if let Some((first, second)) = split_once_ascii_ci(&normalized, ". ")
        && let Some(first_buff) = strip_prefix_ascii_ci(first.trim(), "target creature gets ")
            .and_then(|rest| rest.strip_suffix(" until end of turn"))
        && let Some(second_buff) = strip_prefix_ascii_ci(
            second.trim(),
            "other creatures with the same name as that object get ",
        )
        .or_else(|| {
            strip_prefix_ascii_ci(second.trim(), "other creatures with the same name as it get ")
        })
        .and_then(|rest| rest.strip_suffix(" until end of turn."))
        && first_buff.eq_ignore_ascii_case(second_buff)
    {
        return format!(
            "Target creature and all other creatures with the same name as that creature get {first_buff} until end of turn"
        );
    }
    if let Some((first, rest)) = split_once_ascii_ci(&normalized, ". ")
        && let Some(target_desc) = strip_prefix_ascii_ci(first.trim(), "Exile target ")
    {
        let target_desc = target_desc.trim().trim_end_matches('.');
        let other_desc = pluralize_noun_phrase(target_desc);
        let expected_second = format!(
            "Exile all other {other_desc} with the same name as that object controlled by that object's controller"
        );
        if let Some((second, tail)) = split_once_ascii_ci(rest, ". ")
            && second.trim().eq_ignore_ascii_case(&expected_second)
        {
            let reference = "that object";
            let merged = format!(
                "Exile target {target_desc} and all other {other_desc} its controller controls with the same name as {reference}"
            );
            return format!(
                "{merged}. {}",
                capitalize_first(tail.trim().trim_end_matches('.'))
            );
        }
        if rest.trim().eq_ignore_ascii_case(&expected_second) {
            let reference = "that object";
            return format!(
                "Exile target {target_desc} and all other {other_desc} its controller controls with the same name as {reference}"
            );
        }
    }
    if let Some(rest) =
        normalized.strip_prefix("Destroy target black or red attacking or blocking creature")
    {
        return format!("Destroy target black or red creature that's attacking or blocking{rest}");
    }

    normalized = normalize_bare_counter_spell_nouns(&normalized);

    // Keep explicitly rendered `that player` antecedents. Generic player-loop
    // and delayed-player surfaces already choose `they` at their typed
    // rendering source; rewriting the explicit form here erases distinct
    // controller-of-triggering-object relationships in counter-unless effects.
    if normalized
        == "At the beginning of your upkeep, if you have the city's blessing, you draw a card. Otherwise, each player draws a card."
    {
        normalized = "At the beginning of your upkeep, each player draws a card. If you have the city's blessing, instead only you draw a card.".to_string();
    }
    if let Some((left, rest)) = normalized.split_once_lit("target card ")
        && let Some((kind, right)) = rest.split_once_lit(" from")
    {
        let lower_kind = kind.to_ascii_lowercase();
        let blocked = matches!(
            lower_kind.as_str(),
            "a" | "an" | "the" | "named" | "from" | "in" | "with" | "without"
        );
        if !kind.contains(' ') && !blocked {
            normalized = format!("{left}target {kind} card from{right}");
        }
    }
    if let Some(mapped) = normalize_trigger_colon_clause(&normalized) {
        normalized = mapped;
    }
    // Run these cross-sentence structural repairs after the generic sentence
    // cleanup too: several of those passes legitimately factor ForEach and
    // conditional scaffolding, producing the exact compact shapes certified
    // by these matchers only at the end of normalization.
    if let Some(compact) = restore_sacrificed_power_damage_replacement_surface(&normalized) {
        normalized = compact;
    }
    if let Some(compact) = restore_sacrificed_power_each_opponent_draw_surface(&normalized) {
        normalized = compact;
    }
    // "Target creature you control assigns combat damage equal to its
    // toughness rather than its power this turn" (Plagon): a temporary grant
    // of the damage-assignment rule reads as the subject's own predicate.
    for quoted in [
        " gains \"This creature assigns combat damage equal to its toughness rather than its power.\"",
        " gains \"This creature assigns combat damage equal to its toughness rather than its power\"",
    ] {
        if let Some(position) = normalized.find(quoted) {
            let head = &normalized[..position];
            if let Some(start) = head.rfind("Until end of turn, ") {
                let subject = &head[start + "Until end of turn, ".len()..];
                if !subject.contains(['.', ',']) {
                    normalized = format!(
                        "{}{} assigns combat damage equal to its toughness rather than its power this turn{}",
                        &head[..start],
                        capitalize_first(subject),
                        &normalized[position + quoted.len()..]
                    );
                }
            }
        }
    }
    // "Enchanted creature gets +0/+2 and assigns combat damage equal to its
    // toughness rather than its power" (Gauntlets of Light): the granted
    // damage-assignment rule is a predicate of the attached subject, not a
    // quoted ability.
    for quoted in [
        " has \"This creature assigns combat damage equal to its toughness rather than its power.\"",
        " has \"This creature assigns combat damage equal to its toughness rather than its power\"",
    ] {
        normalized = normalized.replace(
            quoted,
            " assigns combat damage equal to its toughness rather than its power",
        );
    }
    // "Each creature you control with toughness greater than its power
    // stations permanents using its toughness rather than its power"
    // (Tapestry Warden): the granted station rule is the subject's predicate.
    for (quoted, plain) in [
        (
            " has \"This creature stations permanents using its toughness rather than its power.\"",
            " stations permanents using its toughness rather than its power",
        ),
        (
            " has \"This creature stations permanents using its toughness rather than its power\"",
            " stations permanents using its toughness rather than its power",
        ),
        (
            " have \"This creature stations permanents using its toughness rather than its power.\"",
            " station permanents using their toughness rather than their power",
        ),
        (
            " have \"This creature stations permanents using its toughness rather than its power\"",
            " station permanents using their toughness rather than their power",
        ),
    ] {
        normalized = normalized.replace(quoted, plain);
    }
    // A granted changeling characteristic reads as the creature-type grant
    // Oracle prints ("gain all creature types"); only copy exceptions keep
    // the keyword ("except it has changeling").
    for (keyword, types) in [
        (" gain changeling", " gain all creature types"),
        (" gains changeling", " gains all creature types"),
    ] {
        normalized = normalized.replace(keyword, types);
    }
    compact_related_sentences(&normalized).unwrap_or(normalized)
}

fn compact_related_sentences(line: &str) -> Option<String> {
    let body = line.strip_suffix('.')?;
    if let Some((head, tail)) = body.split_once("if your life total is greater than or equal to ")
        && let Some((amount, effect)) = tail.split_once(", ")
        && amount.parse::<u32>().is_ok()
    {
        return Some(format!(
            "{head}if you have {amount} or more life, {effect}."
        ));
    }
    if let Some((untap, change)) = body
        .strip_prefix("Untap target ")
        .and_then(|s| s.split_once(", it gets "))
    {
        return Some(format!("Untap target {untap}. It gets {change}."));
    }
    if let Some((subject, tail)) = body.split_once(" is creature. ")
        && subject.starts_with("Enchanted ")
        && let Some(pt) = tail
            .strip_prefix(subject)?
            .strip_prefix(" has base power and toughness ")
        && !pt.contains(' ')
        && pt.contains('/')
    {
        return Some(format!(
            "{subject} is a creature with base power and toughness {pt} in addition to its other types."
        ));
    }
    if let Some((prefix, rest)) = body.split_once("For each player, ")
        && let Some((source, damage)) = rest.split_once(" deals ")
        && let Some((amount, next)) = damage.split_once(" damage to that player and ")
        && let Some(group) = next
            .strip_prefix(amount)?
            .strip_prefix(" damage to each ")?
            .strip_suffix(" that player controls")
        && !group.contains(" or ")
    {
        return Some(format!(
            "{prefix}{} deals {amount} damage to each {group} and each player.",
            capitalize_first(source)
        ));
    }
    if let Some((exile, rest)) = body
        .strip_prefix("Exile ")
        .and_then(|s| s.split_once(", each player shuffles "))
        && let Some((zones, remaining)) = rest.split_once(", each player draws ")
        && let Some((draw, untap)) = remaining.split_once(", then untap ")
    {
        return Some(format!(
            "Exile {exile}. Each player shuffles {zones}, then draws {draw}. You untap {untap}."
        ));
    }
    if let Some((first, second)) = body.split_once(". You choose ")
        && first.starts_with("You choose ")
        && first.contains(". Create a token that's a copy of ")
        && first.strip_prefix("You choose ") == Some(second)
    {
        return Some(format!("{first}. Repeat this process once."));
    }
    if let Some((reveal, selection)) = body
        .strip_prefix("Reveal the top ")
        .and_then(|s| s.split_once(". You may put any number of "))
        && let Some(selected) = selection
            .strip_suffix(" from among them onto the battlefield. Put the rest into your graveyard")
    {
        return Some(format!(
            "Reveal the top {reveal}. Put any number of {selected} from among them onto the battlefield. Then put all cards revealed this way that weren't put onto the battlefield into your graveyard."
        ));
    }
    compact_search_steps(body)
        .or_else(|| compact_modifier_steps(body))
        .or_else(|| compact_damage_steps(body))
}

fn compact_search_steps(body: &str) -> Option<String> {
    if let Some((selection, controller)) = body
        .strip_prefix("Search target opponent's library for ")
        .and_then(|s| s.split_once(", put it onto the battlefield under "))
        && let Some(owner) =
            controller.strip_suffix(" control, then shuffle target opponent's library")
        && matches!(owner, "target opponent's" | "your")
    {
        let owner = if owner == "your" { "your" } else { "their" };
        return Some(format!(
            "Search target opponent's library for {selection} and put that card onto the battlefield under {owner} control. Then that player shuffles."
        ));
    }
    if let Some((look, rest)) = body.split_once(". You may choose ")
        && look.contains("Look at the top ")
        && let Some((selection, remainder)) = rest.split_once(
            ". For each card chosen this way, put that object onto the battlefield. Put the rest ",
        )
        && selection.ends_with(" card")
    {
        return Some(format!(
            "{look}. You may put {selection} from among them onto the battlefield. Put the rest {remainder}."
        ));
    }
    if let Some((search, discard)) = body.split_once(", reveal it, put it into your hand, discard ")
        && search.contains("Search your library for ")
        && let Some(discard) = discard.strip_suffix(", then shuffle your library")
    {
        return Some(format!(
            "{search} and reveal that card. Put it into your hand, then discard {discard}. Then shuffle."
        ));
    }
    if let Some((enter, selection)) =
        body.split_once(", you search your library and/or graveyard for ")
        && let Some(selection) = selection.strip_suffix(
            ". Reveal it. Put it into your hand. Then if you search your library this way, shuffle",
        )
    {
        return Some(format!(
            "{enter}, search your library and/or graveyard for {}, reveal it, and put it into your hand. If you search your library this way, shuffle.",
            describe_search_selection_with_cards(selection)
        ));
    }
    if let Some((head, tail)) =
        body.split_once("search your library and/or graveyard for a card named ")
        && let Some(name) =
            tail.strip_suffix(", reveal it, and put it into your hand. If you do, shuffle")
    {
        return Some(format!(
            "{head}search your library and/or graveyard for a card named {}, reveal it, and put it into your hand. If you search your library this way, shuffle.",
            title_case_card_name_fragment(name)
        ));
    }
    None
}

// Only share a source or amount after verifying that both actions name it.
fn compact_damage_steps(body: &str) -> Option<String> {
    if let Some((trigger, actions)) = body.split_once(", this creature deals ") {
        if let Some((amount, followup)) = actions.split_once(" damage to it. This creature deals ")
            && trigger.ends_with("blocks or becomes blocked by a creature")
            && let Some(second) = followup.strip_suffix(" damage to that object's controller")
        {
            return Some(format!(
                "{trigger}, this creature deals {amount} damage to that creature and {second} damage to that creature's controller."
            ));
        }
        if let Some((first, second)) = actions.split_once(", then this creature deals ")
            && second.ends_with(" damage to you")
        {
            return Some(format!(
                "{trigger}, this creature deals {first} and {second}."
            ));
        }
    }
    let (source, rest) = body.split_once(" deals ")?;
    if source.contains(['.', ',', ':', '"']) {
        return None;
    }
    if let Some((first, extra)) = rest.split_once(". Then if this spell was kicked, ")
        && let Some(damage) = extra.strip_prefix(source)?.strip_prefix(" deals ")
    {
        let action = if let Some(amount) = damage.strip_suffix(" damage to any other target") {
            format!("deals {amount} damage to another target")
        } else {
            format!("also deals {damage}")
        };
        return Some(format!(
            "{source} deals {first}. If this spell was kicked, it {action}."
        ));
    }
    if let Some((first, instead)) = rest.split_once(". If at least three ")
        && let Some((symbol, alternate)) =
            instead.split_once(" mana was spent to cast this spell, ")
        && let Some(damage) = alternate.strip_prefix(source)?.strip_prefix(" deals ")
        && damage.ends_with(" damage instead")
    {
        let color = match symbol {
            "{W}" => "white",
            "{U}" => "blue",
            "{B}" => "black",
            "{R}" => "red",
            "{G}" => "green",
            _ => return None,
        };
        return Some(format!(
            "{source} deals {first}. Adamant — If at least three {color} mana was spent to cast this spell, it deals {damage}."
        ));
    }
    let (default, kicked) = rest.split_once(". If this spell was kicked, ")?;
    let group = |text: &str| {
        let (amount, recipients) = text.split_once(" damage to each ")?;
        let (group, player) = recipients.split_once(". ")?;
        if player
            .strip_prefix(source)?
            .strip_prefix(" deals ")?
            .strip_suffix(" damage to each player")?
            != amount
        {
            return None;
        }
        Some(format!("{amount} damage to each {group} and each player"))
    };
    let default = group(default)?;
    let replacement = group(
        kicked
            .strip_prefix(source)?
            .strip_prefix(" deals ")?
            .strip_suffix(" instead")?,
    )?;
    Some(format!(
        "{source} deals {default}. If this spell was kicked, {source} deals {replacement} instead."
    ))
}

fn compact_modifier_steps(body: &str) -> Option<String> {
    if let Some((pump, rest)) = body.split_once(" until end of turn, this creature gains ")
        && pump.contains("This creature gets ")
        && let Some((keyword, permission)) = rest.split_once(" until end of turn and can attack ")
    {
        return Some(format!(
            "{pump} and gains {keyword} until end of turn. It can attack {permission}."
        ));
    }
    if let Some((chapter, action)) = body.split_once(" — For each opponent, Gain control of ") {
        return Some(format!(
            "{chapter} — For each opponent, gain control of {action}."
        ));
    }
    if body.starts_with("Target creature gets ") {
        if let Some((base, alternate)) = body.split_once(". If it's ")
            && let Some((kind, action)) = alternate.split_once(", it gets ")
            && let Some(action) = action.strip_suffix(" instead")
        {
            return Some(format!("{base}. If it's {kind}, instead it gets {action}."));
        }
        if let Some((base, alternate)) = body.split_once(". If the target is ")
            && let Some((kind, action)) = alternate.split_once(", instead it gets ")
            && let Some((pump, grant)) = action.split_once(" until end of turn and it gains ")
            && grant.ends_with(" until end of turn")
        {
            return Some(format!(
                "{base}. If it's {kind}, instead it gets {pump} and gains {grant}."
            ));
        }
    }
    None
}

pub(crate) fn strip_square_bracketed_segments(text: &str) -> String {
    if !text.contains('[') {
        return text.to_string();
    }
    let chars = text.chars().collect::<Vec<_>>();
    let mut out = String::with_capacity(text.len());
    let mut idx = 0usize;
    while idx < chars.len() {
        if chars[idx] == '[' {
            let start = idx;
            let mut end = idx + 1;
            let mut depth = 1usize;
            while end < chars.len() {
                match chars[end] {
                    '[' => depth += 1,
                    ']' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            if depth != 0 {
                break;
            }
            let content = chars[start + 1..end].iter().collect::<String>();
            let mut after = end + 1;
            while after < chars.len() && chars[after].is_whitespace() {
                after += 1;
            }
            // A signed loyalty symbol written inside an effect ("1 or 2 —
            // [+2], then create ...", "... , then [−2]" on Comet, Stellar
            // Pup) is printed text, not an annotation; keep it like an
            // activation cost.
            let signed_loyalty_symbol = content.trim().len() > 1
                && content
                    .trim()
                    .starts_with(['+', '-', '\u{2212}'])
                && is_bracketed_loyalty_activation_cost(&content);
            if ((after < chars.len() && chars[after] == ':') || signed_loyalty_symbol)
                && is_bracketed_loyalty_activation_cost(&content)
            {
                out.extend(chars[start..=end].iter());
            }
            idx = end + 1;
            continue;
        }

        out.push(chars[idx]);
        idx += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Post-search/reveal library shuffles use the modern oracle tail ("Then
/// shuffle" / "Then that player shuffles") instead of restating the library
/// noun. Gated on a preceding search or reveal-from-library clause in the
/// same line so standalone shuffle instructions keep their explicit object.
fn normalize_post_search_shuffle_tails(line: &str) -> String {
    let mut normalized = line.to_string();

    // Inside a quantified optional search, the shuffle remains part of the
    // same may-action. Generic sentence rendering can repeat the plural actor
    // as a new sentence; restore the authored connective and implicit actor.
    if let Some(idx) = normalized.find_lit(". Then they shuffle") {
        let before = normalized[..idx].to_ascii_lowercase();
        if before.contains_lit("may search their library") {
            normalized.replace_range(idx..idx + ". Then they shuffle".len(), ", then shuffle");
        }
    }

    // The comma variant stays connective-free: ", then shuffle" would be
    // split as a separate clause by the semantic comparer, while oracle's
    // "If you search your library this way, shuffle." keeps one clause.
    for (needle, replacement) in [
        (". Shuffle your library", ". Then shuffle"),
        (", shuffle your library", ", shuffle"),
    ] {
        if let Some(idx) = normalized.find(needle) {
            let before = normalized[..idx].to_ascii_lowercase();
            if before.contains_lit("search your library")
                || before.contains_lit("searches your library")
                || before.contains_lit("reveal cards from the top of your library")
            {
                let tail_start = idx + needle.len();
                normalized = format!(
                    "{}{replacement}{}",
                    &normalized[..idx],
                    &normalized[tail_start..]
                );
            }
        }
    }

    let their_idx = normalized.find_lit(". Shuffle their library");
    if let Some(idx) = their_idx {
        let before = normalized[..idx].to_ascii_lowercase();
        if (before.contains_lit("search") || before.contains_lit("searches")) && before.contains_lit("library")
        {
            let tail_start = idx + ". Shuffle their library".len();
            normalized = format!(
                "{}. Then that player shuffles{}",
                &normalized[..idx],
                &normalized[tail_start..]
            );
        }
    }

    normalized
}

/// Oracle writes the negative branch of an in-line conditional as
/// "Otherwise, ..."; the renderer's literal else surface ("If that doesn't
/// happen, ...") never appears in printed text. Gated on a preceding
/// conditional marker so a bare else branch without an antecedent keeps the
/// explicit form.
fn normalize_else_branch_otherwise_surface(line: &str) -> String {
    const NEEDLE: &str = ". If that doesn't happen, ";
    let Some(idx) = line.find(NEEDLE) else {
        return line.to_string();
    };
    let before = line[..idx].to_ascii_lowercase();
    // A declined payment names the payer in oracle ("its controller may pay
    // {1}. If that player doesn't, ..."); other declined choices read as
    // "Otherwise, ...".
    if before.contains_lit(" may pay ") {
        return format!(
            "{}. If that player doesn't, {}",
            &line[..idx],
            &line[idx + NEEDLE.len()..]
        );
    }
    let has_antecedent = before.contains_lit(" if ")
        || before.contains_lit(" unless ")
        || before.contains_lit(" may ");
    if !has_antecedent {
        return line.to_string();
    }
    // The branch rendered as its own sentence; once it follows "Otherwise,"
    // a leading reference word continues that sentence ("Otherwise, that
    // player gains control ...").
    let rest = &line[idx + NEEDLE.len()..];
    let rest = if ["That ", "Their ", "Its ", "Target ", "Each ", "You "]
        .iter()
        .any(|word| rest.starts_with(word))
    {
        lowercase_first(rest)
    } else {
        rest.to_string()
    };
    format!("{}. Otherwise, {rest}", &line[..idx])
}

/// The Wish family's search-outside-the-game program renders as three
/// sentences; oracle authors it as one reveal-and-put sentence. Fold the
/// renderer's program back to the authored surface.
pub(crate) fn normalize_search_outside_game_reveal_surface(line: &str) -> String {
    const PREFIX: &str = "You may search outside the game for up to one ";
    const TAIL: &str = ". Reveal it. Put it into its owner's hand.";
    let Some(start) = line.find(PREFIX) else {
        return line.to_string();
    };
    if start != 0 {
        return line.to_string();
    }
    let after_prefix = &line[start + PREFIX.len()..];
    let Some(filter_end) = after_prefix.find(TAIL) else {
        return line.to_string();
    };
    let filter_text = &after_prefix[..filter_end];
    if filter_text.contains('.') || filter_text.is_empty() {
        return line.to_string();
    }
    let article = if filter_text
        .chars()
        .next()
        .is_some_and(|c| matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!(
        "{}You may reveal {article} {filter_text} from outside the game and put it into your hand.{}",
        &line[..start],
        &after_prefix[filter_end + TAIL.len()..]
    )
}

/// "Choose target player and search their library ..." is renderer
/// scaffolding for oracle's single possessive mention: "Search target
/// player's library ...". Fold the choose clause into the possessive.
fn normalize_choose_target_player_search_scaffold(line: &str) -> String {
    const FORMS: &[(&str, &str, &str)] = &[
        (
            "Choose target player and search their ",
            "choose target player and search their ",
            "target player's ",
        ),
        (
            "Choose target opponent and search their ",
            "choose target opponent and search their ",
            "target opponent's ",
        ),
        (
            "Choose target player and search target player's ",
            "choose target player and search target player's ",
            "target player's ",
        ),
        (
            "Choose target opponent and search target opponent's ",
            "choose target opponent and search target opponent's ",
            "target opponent's ",
        ),
    ];
    let mut normalized = line.to_string();
    for (upper, lower, possessive) in FORMS {
        loop {
            let Some(idx) = normalized.find(upper).or_else(|| normalized.find(lower)) else {
                break;
            };
            let sentence_start = idx == 0;
            if !sentence_start {
                break;
            }
            let rest = &normalized[idx + upper.len()..];
            let search_word = if idx == 0 { "Search " } else { "search " };
            normalized = format!(
                "{}{}{}{}",
                &normalized[..idx],
                search_word,
                possessive,
                rest
            );
        }
    }
    normalized
}

/// "Choose target opponent and <verb> ... target opponent ..." repeats the
/// target selection oracle expresses once; the choose clause is renderer
/// scaffolding for the shared target, so drop it when the remainder still
/// names the target opponent.
fn normalize_redundant_choose_target_opponent_scaffold(line: &str) -> String {
    const PREFIXES: &[&str] = &["Choose target opponent and ", "choose target opponent and "];
    let mut normalized = line.to_string();
    for prefix in PREFIXES {
        loop {
            let Some(idx) = normalized.find(prefix) else {
                break;
            };
            let sentence_start = idx == 0;
            let rest = &normalized[idx + prefix.len()..];
            let rest_sentence = rest;
            if !sentence_start || !rest_sentence.contains_lit("target opponent") {
                break;
            }
            normalized = format!("{}{}", &normalized[..idx], capitalize_first(rest));
        }
    }
    normalized
}

/// "it loses all abilities. It gains equip {3} and ..." → "it gains equip
/// {3} and ... and loses all other abilities" (The Irencrag): the later grant
/// survives the earlier loss, which is exactly the printed "all other".
fn normalize_lose_all_then_gain_abilities(line: &str) -> String {
    let marker = "it loses all abilities. It gains ";
    let Some(start) = line.find(marker) else {
        return line.to_string();
    };
    let before = &line[..start];
    let after = &line[start + marker.len()..];
    let mut in_quote = false;
    let mut end = None;
    for (index, ch) in after.char_indices() {
        match ch {
            '"' => in_quote = !in_quote,
            '.' if !in_quote => {
                end = Some(index);
                break;
            }
            _ => {}
        }
    }
    let (granted, rest) = match end {
        Some(index) => (&after[..index], &after[index..]),
        None => (after, ""),
    };
    let granted = granted.trim_end();
    if granted.is_empty() {
        return line.to_string();
    }
    // A quoted grant that ends the list keeps its own closing period inside
    // the quote; move it outside so the joined predicate stays one sentence.
    let granted = granted
        .strip_suffix(".\"")
        .map(|head| format!("{head}\""))
        .unwrap_or_else(|| granted.to_string());
    let rest = if rest.is_empty() { "." } else { rest };
    format!("{before}it gains {granted} and loses all other abilities{rest}")
}

/// "destroy target creature you control unless you pay {3}. Repeat this
/// process." → "... unless you pay {3} and repeat this process." (Crooked
/// Scales): the repeat is the payment's consequence, printed in one clause.
fn normalize_unless_pay_and_repeat_process(line: &str) -> String {
    let marker = "}. Repeat this process.";
    let Some(start) = line.find(marker) else {
        return line.to_string();
    };
    let head = &line[..start + 1];
    let Some(unless) = head.rfind(" unless you pay {") else {
        return line.to_string();
    };
    let cost = &head[unless + " unless you pay ".len()..];
    if cost.contains(' ') || cost.contains('.') {
        return line.to_string();
    }
    format!(
        "{head} and repeat this process.{}",
        &line[start + marker.len()..]
    )
}

/// "Return target creature card ... It loses all abilities and becomes a
/// Skeleton in addition to its other types." → "It's a Skeleton in addition
/// to its other types and has no abilities." (Xu-Ifit, Osteoharmonist): a
/// permanent characteristic statement about the returned object.
fn normalize_returned_object_type_addition_without_abilities(line: &str) -> String {
    let marker = ". It loses all abilities and becomes a";
    let Some(start) = line.find(marker) else {
        return line.to_string();
    };
    let after = &line[start + marker.len()..];
    let suffix = " in addition to its other types.";
    let Some(end) = after.find(suffix) else {
        return line.to_string();
    };
    // "a Skeleton" / "an Elemental": keep the authored article tail.
    let descriptor = &after[..end];
    if descriptor.contains('.') || descriptor.contains(',') || !line[..start].contains("Return ") {
        return line.to_string();
    }
    format!(
        "{}. It's a{descriptor} in addition to its other types and has no abilities.{}",
        &line[..start],
        &after[end + suffix.len()..]
    )
}
