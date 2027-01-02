//! Pure re-phrasings of semantic-audit lines for triggered and activated
//! abilities and modes: the same typed reading in Oracle's words. Every
//! rewrite keys on the structure of the audit reading itself (never on
//! retained prose) and keeps its meaning; each was checked against the
//! Oracle phrasing used by the cards that reach it.

use crate::CardDefinition;

pub(super) fn audit_ability_line_rephrasings(line: String, def: &CardDefinition) -> String {
    let mut line = delve_exiled_keyword_holder(line, def);
    // A decayed grant to the returned set continues its entry rider, as
    // printed (Ghouls' Night Out).
    line = line
        .to_string();
    line = display_oracle_line_rephrasings(line);
    line = shared_trigger_subject(&line);
    for (from, to) in [
        ("if you haven't cast a spell this turn", "if you didn't cast a spell this turn"),
        (
            "if you haven't cast a creature spell this turn",
            "if you didn't cast a creature spell this turn",
        ),
        (
            "if that player hasn't cast a spell this turn",
            "if that player didn't cast a spell this turn",
        ),
        (
            "if that player hasn't cast a creature spell this turn",
            "if that player didn't cast a creature spell this turn",
        ),
    ] {
        line = line.replace(from, to);
    }
    line = bare_self_reference(&line, def);
    line = reanimation_aura_surface(&line);
    line = trailing_where_x(&line);
    line = dangling_where_x(&line);
    // A state of the referenced permanent is an adjective predicate: "if
    // it's suspected", not a reclassified noun ("a suspected permanent").
    for state in ["suspected", "equipped", "tapped", "untapped", "attacking", "blocking", "enchanted"] {
        for article in ["a", "an"] {
            line = line
                .replace(
                    &format!("if it's {article} {state} permanent "),
                    &format!("if it's {state} "),
                )
                .replace(
                    &format!("if it's {article} {state} permanent,"),
                    &format!("if it's {state},"),
                )
                .replace(
                    &format!("If it's {article} {state} permanent,"),
                    &format!("If it's {state},"),
                )
                .replace(
                    &format!("If it's {article} {state} permanent "),
                    &format!("If it's {state} "),
                );
        }
    }
    line = audit_ability_line_rephrasings_r5t(line);
    line = audit_resync_line_rephrasings(line);
    line = revealed_hand_choice_from_it_r5f(&line);
    line = damage_dealt_to_this_r5f(&line);
    line = trigger_event_gerunds_r5f(&line);
    line = serial_predicate_list_r5f(&line);
    line = keyword_non_mana_cost_dash_r5f(&line);

    // Basic land types are proper subtypes (CR 205.3i): "are Plains",
    // "control no Islands", "a snow Mountain".
    for basic in ["Plains", "Islands", "Swamps", "Mountains", "Forests", "Island", "Swamp", "Mountain", "Forest"] {
        let lower = basic.to_ascii_lowercase();
        for lead in [" are ", " no ", " snow "] {
            for end in [".", " ", ","] {
                line = line.replace(&format!("{lead}{lower}{end}"), &format!("{lead}{basic}{end}"));
            }
        }
    }
    // A card-type setting plus an added Vehicle subtype and crew grant
    // (Swift Reconfiguration): the set type replaces the other card types
    // (CR 205.1a); only the subtype is added.
    if let Some((head, tail)) = line.split_once(" has Crew ")
        && let Some((amount, rest)) = tail.split_once(" and is an artifact and is a Vehicle in addition to its other types")
        && !amount.is_empty()
        && amount.chars().all(|ch| ch.is_ascii_digit())
    {
        line = format!("{head} is a Vehicle artifact with crew {amount} and it loses all other card types{rest}");
    }
    line
}

/// A keyword cost with a non-mana part follows an em dash (CR 702 keyword
/// costs): "Squad\u{2014}Exile four cards from your graveyard.",
/// "Eternalize\u{2014}{3}{U}{U}, Discard a card."
/// Oracle-wording rewrites shared by the display and the audit: each keys on
/// one rendered shape whose meaning it keeps.
pub(super) fn display_oracle_line_rephrasings(line: String) -> String {
    let mut line = line;
    line = shared_trigger_wording(line);
    line = shared_object_references(line);
    line = shared_ability_conditions(line);
    line = shared_effect_wording(line);
    line = shared_action_references(line);
    line = also_gain_after_group_pump_r5t(&line).unwrap_or(line);
    line = basic_land_or_type_card(&line);
    line = each_of_several_targets_get(&line);
    line = remove_those_counters(&line);
    if line.contains(" counters on it, remove all of them and transform this creature") {
        line = line.replace("remove all of them and transform this creature", "remove all of them and transform it");
    }
    line = you_may_have(&line);
    // "Only a player" can be a type restriction. A lone object
    // target gets the explicit cardinality, including a union of types.
    if !line.contains("targets only a player") {
        line = targets_only_a_single(&line);
    } else {
        line = line.replace("targets only a player or a permanent", "targets only a single permanent or player");
    }
    line = mana_value_at_most_count(&line);
    line = chosen_name_r5t(&line);
    line = dangling_where_x(&line);
    // "Target opponent reveals their hand. You may choose a nonland card
    // from it." (Specter's Shriek): one revealed hand.
    if line.contains("Target opponent reveals their hand. ") {
        line = revealed_hand_choice_from_it_r5f(&line);
    }
    line
}

fn shared_trigger_wording(mut line: String) -> String {
    if let Some((subject, condition)) = line.split_once(" has hexproof ")
        && (condition == format!("as long as {subject} hasn't dealt combat damage.")
            || condition.eq_ignore_ascii_case(&format!("unless {subject} has dealt combat damage.")))
    {
        line = format!("{subject} has hexproof as long as they haven't dealt combat damage yet.");
    }
    if let Some((set, objects)) = line.split_once(" are on the battlefield, each player sacrifices all ")
        && let Some(selected) = set.strip_prefix("Whenever one or more ")
        && let Some((head, rest)) = objects.trim_end_matches('.').split_once(" they control ")
        && selected.eq_ignore_ascii_case(&format!("{head} {rest}"))
    {
        line = format!("Whenever one or more {head} {rest} are on the battlefield, their controllers sacrifice them.");
    }
    // The actor is unrestricted. Keep the turn restriction and spell
    // description when moving the spell into subject position.
    if let Some(rest) = line.strip_prefix("Whenever a player casts ")
        && let Some((spell, tail)) = rest.split_once(" during your turn, ")
        && spell.ends_with(" spell")
        && !spell.contains([',', '.'])
    {
        line = format!("Whenever {spell} is cast during your turn, {tail}");
    }
    // A mandatory block for the attacking creature, limited to this turn.
    if line.contains(" attacks, all ") && line.contains(" counters on them able to block ") {
        line = line.replace(
            "able to block that creature do so this turn",
            "block that creature this turn if able",
        );
    }
    // After a death, the threshold and the removal count refer to the
    // same last known mana value of the creature that died.
    if let Some((trigger, rest)) = line.split_once(" dies, if that object's mana value is ")
        && let Some((threshold, rest)) = rest.split_once(", you may remove a number of ")
        && let Some((counters, tail)) =
            rest.split_once(" equal to that creature's mana value from ")
        && counters.ends_with(" counters")
        && !threshold.contains(['.', ','])
        && !counters.contains(['.', ','])
    {
        line = format!(
            "{trigger} dies, if its mana value was {threshold}, you may remove that many {counters} from {tail}"
        );
    }
    line
}

fn shared_object_references(mut line: String) -> String {
    // An intervening consequence separates the owner's choice from
    // the fallback. Restate the original action to make the link clear.
    if line.contains("Its owner may put it on top of their library. If they do, ") {
        line = line.replace(
            "If they don't, they put it on the bottom of their library",
            "If they didn't put the card on top of their library, they put it on the bottom",
        );
    }
    for attached in ["equipped", "enchanted"] {
        line = line.replace(
            &format!("on {attached} creature if {attached} creature is "),
            &format!("on {attached} creature if it's "),
        );
    }
    // Quoted negative loyalty costs use a minus sign, like standalone costs.
    if line.contains("Planeswalkers you control have ") {
        line = line.replace("\"[-", "\"[−");
    }
    if line.contains("damage to that player")
        && (line.contains("where X is ") || line.contains(" attacks you "))
    {
        line = line.replace(
            "number of cards in that player's hand",
            "number of cards in their hand",
        );
    }
    if line.contains("target ") {
        for zone in ["from your graveyard", "to its owner's hand"] {
            line = line.replace(
                &format!("with lesser mana value than it {zone}"),
                &format!("with lesser mana value {zone}"),
            );
        }
    }
    line
}

fn shared_ability_conditions(mut line: String) -> String {
    if line.starts_with("As long as there is this card in your graveyard") {
        line = line.replacen("there is this card in", "this card is in", 1);
    }
    if let Some((grant, card)) = line.split_once(" as long as there is ")
        && grant.starts_with("This creature has ")
        && let Some(kind) = card.strip_suffix(" card in your graveyard.")
        && let Some((article, noun)) = kind.split_once(' ')
        && matches!(article, "a" | "an")
        && noun.chars().all(char::is_alphabetic)
    {
        line = format!("{grant} as long as {kind} card is in your graveyard.");
    }
    if line.contains("each opponent loses life equal to ") {
        line = line.replace(
            "creatures that are attacking that player",
            "creatures attacking them",
        );
    }
    // The destroyed creatures are the antecedent of the total.
    if line.contains("Destroy all creatures ") {
        line = line.replace(
            "the total power of the permanents destroyed this way",
            "their total power",
        );
    }
    if line.starts_with("At the beginning of each opponent's upkeep, ")
        && (line.contains("that player loses X life, where X is ")
            || line.contains("damage to that player equal to "))
    {
        line = line.replace(
            "number of cards in their hand",
            "number of cards in that player's hand",
        );
    }
    if line.contains("Choose any number of target creatures. Each of them ") {
        line = line.replace("Each of them ", "Each of those creatures ");
    }
    if let Some(cost) = line.strip_prefix("Creature cards in your graveyard have unearth ") {
        line = format!("Each creature card in your graveyard has unearth {cost}");
    }
    line = shared_tapped_duration(&line).unwrap_or(line);
    line = repeated_token_replacement(&line).unwrap_or(line);
    line
}

fn shared_effect_wording(mut line: String) -> String {
    if let Some(cost) = line.strip_prefix("Spells cost ").and_then(|s| {
        s.strip_suffix(" more to cast for each other spell that player has cast this turn.")
    }) && !cost.contains(' ')
    {
        line = format!(
            "Each spell a player casts costs {cost} more to cast for each other spell that player has cast this turn."
        );
    }
    if line.starts_with("Whenever spell deals damage ") {
        line = line
            .replacen("Whenever spell", "Whenever a spell", 1)
            .replacen("that object's controller", "that spell's controller", 1);
    } else if line.starts_with("Whenever creature deals damage ") {
        line = line.replacen("Whenever creature", "Whenever a creature", 1);
    }
    // Keep a long, qualified collection after the destination of a mass return.
    if let Some((objects, followup)) = line
        .strip_prefix("Put all ")
        .and_then(|rest| rest.split_once(" onto the battlefield under your control. They're "))
        && objects.contains(" graveyards that were put there ")
        && !objects.contains('.')
    {
        line = format!(
            "Put onto the battlefield under your control all {objects}. They are {followup}"
        );
    }
    if let Some((prefix, rolls)) = line.split_once("Roll the number of ")
        && let Some((count, outcome)) = rolls.split_once(" six-sided dice. For each ")
        && let Some((parity, action)) = outcome.split_once(" result, ")
        && let Some((action, win)) = action.split_once(". You win the game if ")
        && let Some(win) = win.strip_suffix('.')
    {
        line = format!(
            "{prefix}Roll X six-sided dice, where X is the number of {count}. {} for each {parity} result. If {win}, you win the game.",
            super::capitalize_first(action),
        );
    }
    if line.contains("deals damage equal to its power to X target ") {
        line = line.replace("its power to X target ", "its power to each of X target ");
    }
    if line.contains("Destroy target creature blocked by this creature") {
        line = line.replace(
            "target creature blocked by this creature",
            "target creature this creature is blocking",
        );
    }
    if line.to_ascii_lowercase().contains("target opponent mills ")
        && line.contains("from target opponent's graveyard")
    {
        let graveyard = if line.contains(" cards. Put ") {
            "from their graveyard"
        } else {
            "from that player's graveyard"
        };
        line = line.replace("from target opponent's graveyard", graveyard);
        if line.contains(" cards. Exile ") {
            line = line.replace("you may cast that card during your turn", "you may cast the exiled card during your turn");
        }
    }
    // An artifact creature animation retains prior types (CR 205.1b).
    if line.contains("That artifact becomes ") && line.contains(" artifact creature with ") {
        line = line.replace(" in addition to its other types.", ".");
    }
    if line.contains("Nonland creature can't attack during that combat") {
        line = line.replace(
            "Nonland creature can't attack during that combat",
            "Only land creatures can attack during that combat",
        );
    }
    if line.starts_with("At the beginning of ") {
        for stat in ["power", "toughness"] {
            line = line.replace(
                &format!(", this creature has base {stat} "),
                &format!(", this creature's base {stat} becomes equal to "),
            );
        }
    }
    if let Some(grants) = shared_color_hexproof(&line) {
        line = grants;
    }
    line
}

fn shared_action_references(mut line: String) -> String {
    if line.contains("reveals their hand. You may copy ") {
        line = line.replace(
            " card revealed this way. If you do, you may cast the copy",
            " card in it. If you do, you may cast the copy",
        );
    }
    if line.contains("equal to the exiled card's mana value. If you don't, ") {
        line = line.replace(
            "you may play that card this turn",
            "you may play that card until end of turn",
        );
    }
    // A nested disjunction of three actions is still a single trigger.
    if line.contains("scries or surveils") && line.contains("or searches their library") {
        line = line
            .replace(
                "scries or surveils, or searches",
                "scries, surveils, or searches",
            )
            .replace(
                "deals damage equal to its power to that player",
                "deals damage to that player equal to its power",
            );
    }
    if let Some((lead, rest)) = line.split_once(", if the amount of damage dealt by ")
        && let Some((source, rest)) =
            rest.split_once(" to another creature this turn is greater than 0, ")
        && !source.contains([',', '.'])
    {
        line = format!("{lead}, if {source} dealt damage to another creature this turn, {rest}");
    }
    if line
        .starts_with("Whenever another creature you control enters, if its power is greater than ")
    {
        line = line.replace(
            "if its power is greater than this creature's power,",
            "if it has greater power than this creature,",
        );
    }
    // Repeated counter additions to the same object, gated on the
    // creature which triggered the first addition.
    if let Some((lead, rest)) = line.split_once(", put a ")
        && let Some((counter, rest)) = rest.split_once(" counter on this creature. Then if its power is greater than this creature's power, put a ")
        && rest == format!("{counter} counter on this creature.")
    {
        line = format!("{lead}, put a {counter} counter on this creature. Then if that creature's power is greater than this creature's power, put another {counter} counter on this creature.");
    }
    if line.contains("exile up to one target creature. Its controller ") {
        line = line.replace(
            "exile up to one target creature. Its controller ",
            "exile up to one target creature. That creature's controller ",
        );
    }
    if line.starts_with("Whenever another creature is put into exile from the battlefield, ") {
        line = line
            .replace(
                "another creature is put into exile",
                "a creature other than this creature is exiled",
            )
            .replace(", gain life ", ", you gain life ");
    }
    if line.contains("Reveal the top card of your library. Then if there is a card with the same name as it in your graveyard, ") {
        line = line.replace("Then if there is a card with the same name as it in your graveyard", "If it has the same name as a card in your graveyard")
            .replace("Otherwise, you draw", "Otherwise, draw");
    }
    line
}

/// Two grants to a player and one to their permanents name a shared
/// pair of colors only when the colors and durations match on both sides.
fn shared_color_hexproof(line: &str) -> Option<String> {
    let (lead, colors) = line.split_once("You have hexproof from ")?;
    let (first, colors) = colors.split_once(" this turn, you have hexproof from ")?;
    let (second, granted) = colors
        .split_once(" this turn and permanents you control gain ")
        .or_else(|| colors.split_once(" this turn, and permanents you control gain "))?;
    if granted != format!("hexproof from {first} and hexproof from {second} until end of turn.") {
        return None;
    }
    let lead = lead
        .replace("if an opponent cast a ", "if an opponent has cast a ")
        .replace(
            "A spell you control can't be countered this turn.",
            "Spells you control can't be countered this turn.",
        );
    Some(format!(
        "{lead}You and permanents you control gain hexproof from {first} and from {second} until end of turn."
    ))
}

/// A continuous restriction and a recurring trigger with the same
/// duration can share a single introductory clause.
fn shared_tapped_duration(line: &str) -> Option<String> {
    let (prefix, choice) = line.split_once("Choose target ")?;
    let (subject, restriction) = choice.split_once(", that creature ")?;
    if !subject.ends_with("creature") || subject.contains(['.', ',']) {
        return None;
    }
    let (restriction, recurring) = restriction.split_once(" for as long as ")?;
    let (duration, recurring) = recurring.split_once(", and for as long as ")?;
    let source = duration.strip_suffix(" remains tapped")?;
    if source.contains([',', '.']) || !restriction.starts_with("doesn't untap ") {
        return None;
    }
    let recurring = recurring
        .strip_prefix(duration)?
        .strip_prefix(", at the beginning of your ")?;
    let (step, action) = recurring.split_once(" step, ")?;
    if step.contains(' ') || !action.contains("on that creature") {
        return None;
    }
    let action = action
        .replace(
            &format!("When {source} leaves the battlefield or {source} becomes untapped"),
            &format!("When {source} leaves the battlefield or becomes untapped"),
        )
        .replace(" counters from it.", " counters from the creature.");
    Some(format!(
        "{prefix}For as long as {duration}, target {subject} {restriction}, and at the beginning of each of your {step} steps, {action}"
    ))
}

/// A replacement that changes only the quantity can refer to the
/// previously described tokens. Compare the entire token description.
fn repeated_token_replacement(line: &str) -> Option<String> {
    let (lead, rest) = line.split_once("Create a ")?;
    let (token, rest) = rest.split_once(" token. If ")?;
    if token.contains('.') || !token.contains(" creature") {
        return None;
    }
    let (condition, replacement) = rest.split_once(", create ")?;
    let (count, repeated) = replacement.split_once(' ')?;
    if repeated.strip_suffix(" tokens instead.")? != token {
        return None;
    }
    Some(format!(
        "{lead}Create a {token} token. If {condition}, create {count} of those tokens instead."
    ))
}

/// "spells with mana value the number of Officers you control or less from
/// among them" reads "with mana value less than or equal to the number of
/// Officers you control from among those cards" (Captain Benjamin Sisko).
fn mana_value_at_most_count(line: &str) -> String {
    const HEAD: &str = "with mana value the number of ";
    const TAIL: &str = " or less from among them ";
    let Some(at) = line.find(HEAD) else {
        return line.to_string();
    };
    let start = at + HEAD.len();
    let Some(offset) = line[start..].find(TAIL) else {
        return line.to_string();
    };
    let counted = &line[start..start + offset];
    if counted.contains(['.', ',']) {
        return line.to_string();
    }
    format!(
        "{}with mana value less than or equal to the number of {counted} from among those cards {}",
        &line[..at],
        &line[start + offset + TAIL.len()..]
    )
}

fn keyword_non_mana_cost_dash_r5f(line: &str) -> String {
    const KEYWORDS: [&str; 20] = [
        "Squad", "Eternalize", "Embalm", "Bestow", "Escape", "Unearth", "Disturb", "Encore",
        "Plot", "Foretell", "Madness", "Buyback", "Kicker", "Flashback", "Echo", "Cycling",
        "Evoke", "Blitz", "Dash", "Ninjutsu",
    ];
    let Some((keyword, cost)) = line.split_once(' ') else {
        return line.to_string();
    };
    if !KEYWORDS.contains(&keyword) || cost.contains(['\u{2014}', '(', '"', ':']) {
        return line.to_string();
    }
    let cost = cost.trim_end_matches('.');
    let non_mana = cost.chars().next().is_some_and(|ch| ch.is_ascii_uppercase())
        || cost
            .split(", ")
            .skip(1)
            .any(|part| part.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()));
    if !non_mana || cost.is_empty() {
        return line.to_string();
    }
    format!("{keyword}\u{2014}{cost}.")
}

/// Three or more predicates of one subject read as Oracle's serial list:
/// "Enchanted creature gets +1/+1, has deathtouch, and is goaded."
fn serial_predicate_list_r5f(line: &str) -> String {
    const VERBS: [&str; 15] = [
        "gets", "get", "has", "have", "is", "are", "can't", "loses", "lose", "must", "doesn't",
        "don't", "attacks", "blocks", "can",
    ];
    let Some(body) = line.strip_suffix('.') else {
        return line.to_string();
    };
    if body.contains(['"', ':', '\u{27e6}'])
        || ["When", "At ", "If ", "{", "\u{2022}"].iter().any(|head| body.starts_with(head))
    {
        return line.to_string();
    }
    let parts = body.split(" and ").collect::<Vec<_>>();
    if parts.len() < 3 {
        return line.to_string();
    }
    let Some(first_verb) = VERBS
        .iter()
        .filter_map(|verb| parts[0].find(&format!(" {verb} ")).map(|at| (at, *verb)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, verb)| verb)
    else {
        return line.to_string();
    };
    let mut verbs = vec![first_verb];
    for part in &parts[1..] {
        let Some(verb) = VERBS.iter().find(|verb| part.split(' ').next() == Some(**verb)) else {
            return line.to_string();
        };
        if verbs.contains(verb) || part.contains(',') {
            return line.to_string();
        }
        verbs.push(*verb);
    }
    let (last, init) = parts.split_last().unwrap();
    format!("{}, and {last}.", init.join(", "))
}

/// Events that cause abilities to trigger read as gerunds (CR 603.2): "If
/// turning a face-down permanent face up causes ...", "If a legendary
/// permanent or an artifact entering or leaving the battlefield causes ...".
fn trigger_event_gerunds_r5f(line: &str) -> String {
    let mut line = line.to_string();
    if let Some(rest) = line.strip_prefix("If a ")
        && let Some((subject, tail)) = rest.split_once(" entering or a ")
        && let Some(after) = tail.strip_prefix(subject)
        && let Some(after) = after.strip_prefix(" leaves the battlefield causes ")
    {
        let subject = match subject.split_once(" or ") {
            Some((first, second)) if second.starts_with(['a', 'e', 'i', 'o', 'u']) =>
            {
                format!("{first} or an {second}")
            }
            _ => subject.to_string(),
        };
        line = format!("If a {subject} entering or leaving the battlefield causes {after}");
    }
    line
}

/// A replacement of damage dealt to the permanent itself that never refers
/// back to the source names only the damage: "If damage would be dealt to
/// this creature, put that many +1/+1 counters on it instead."
fn damage_dealt_to_this_r5f(line: &str) -> String {
    for subject in ["this creature", "this permanent", "this enchantment", "this artifact"] {
        let Some(rest) = line.strip_prefix(&format!("If a source would deal damage to {subject}, ")) else {
            continue;
        };
        if rest.contains("source") || rest.contains("it deals") {
            return line.to_string();
        }
        let rest = rest
            .replace(&format!(" counters on {subject} instead."), " counters on it instead.");
        return format!("If damage would be dealt to {subject}, {rest}");
    }
    line.to_string()
}

/// "Target opponent reveals their hand. You may choose a nonland card
/// revealed this way." picks from the revealed hand: "... card from it."
fn revealed_hand_choice_from_it_r5f(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find("reveals their hand. ") {
        let split = pos + "reveals their hand. ".len();
        out.push_str(&rest[..split]);
        rest = &rest[split..];
        let sentence_end = rest.find(". ").map(|end| end + 1).unwrap_or(rest.len());
        let sentence = &rest[..sentence_end];
        if (sentence.starts_with("You may choose ") || sentence.starts_with("You choose "))
            && let Some(head) = sentence.strip_suffix(" revealed this way.")
        {
            out.push_str(head);
            out.push_str(" from it");
            if sentence.ends_with('.') {
                out.push('.');
            }
            rest = &rest[sentence_end..];
        }
    }
    out.push_str(rest);
    out
}

fn mentions_x(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.iter().enumerate().any(|(index, &byte)| {
        byte == b'X'
            && (index == 0 || !bytes[index - 1].is_ascii_alphabetic())
            && bytes.get(index + 1).is_none_or(|next| !next.is_ascii_lowercase())
    })
}

/// A "where X is ..." definition with no X before it: the comparison already
/// names the value ("with power less than this creature's power"), or the
/// count it defines reads "that many" ("tap up to X target nonland
/// permanents, where X is ...").
fn dangling_where_x(line: &str) -> String {
    const WHERE: &str = ", where X is ";
    let Some(at) = line.find(WHERE) else {
        return line.to_string();
    };
    let head = &line[..at];
    if mentions_x(head) {
        return line.to_string();
    }
    let rest = &line[at + WHERE.len()..];
    let Some(end) = rest.find('.') else {
        return line.to_string();
    };
    if mentions_x(&rest[end..]) {
        return line.to_string();
    }
    if let Some(many) = head.find("that many ") {
        return format!("{}X {}", &head[..many], &line[many + "that many ".len()..]);
    }
    let definition = &rest[..end];
    if definition.is_empty()
        || [" and ", " with ", " then ", " or ", ",", "\""]
            .iter()
            .any(|word| definition.contains(word))
    {
        return line.to_string();
    }
    format!("{head}{}", &rest[end..])
}

/// One X shared by two clauses of a sentence is defined once, after both:
/// "draw X cards, then put up to X land cards ..., where X is the sacrificed
/// creature's power".
fn trailing_where_x(line: &str) -> String {
    const WHERE: &str = ", where X is ";
    const THEN: &str = ", then ";
    let Some(at) = line.find(WHERE) else {
        return line.to_string();
    };
    let rest = &line[at + WHERE.len()..];
    let Some(then_at) = rest.find(THEN) else {
        return line.to_string();
    };
    let definition = &rest[..then_at];
    if definition.contains(',') || definition.contains('.') || definition.is_empty() {
        return line.to_string();
    }
    let after = &rest[then_at + THEN.len()..];
    let Some(end) = after.find('.') else {
        return line.to_string();
    };
    let sentence = &after[..end];
    if !sentence.split(' ').any(|word| word == "X") {
        return line.to_string();
    }
    let clause = format!("{WHERE}{definition}");
    let sentence = if sentence.ends_with(&clause) {
        sentence.to_string()
    } else {
        format!("{sentence}{clause}")
    };
    format!("{}{THEN}{sentence}{}", &line[..at], &after[end..])
}

/// Reanimation Auras (Animate Dead, Dance of the Dead):
/// the enchanted object is still a card in the graveyard when it is
/// returned, and the granted enchant ability is quoted in lower case.
fn reanimation_aura_surface(line: &str) -> String {
    const LOSES: &str = "it loses \"enchant creature card in a graveyard\" and gains \"Enchant creature put onto the battlefield with this Aura.\"";
    if !line.contains(LOSES) {
        return line.to_string();
    }
    line.replace(
        LOSES,
        "it loses \"enchant creature card in a graveyard\" and gains \"enchant creature put onto the battlefield with this Aura.\"",
    )
}

/// The card's own self reference ("this land", "this Spacecraft", a spell's
/// name) where the reading left a bare "this": "As this land enters",
/// "Then this Spacecraft deals 4 damage". Quoted abilities name their own
/// (token) source and are left alone.
fn bare_self_reference(line: &str, def: &CardDefinition) -> String {
    const VERBS: [&str; 5] = ["deals ", "enters", "gets ", "has ", "is on the battlefield"];
    if !line.contains("this ") && !line.contains("This ") {
        return line.to_string();
    }
    let spell = def.card.is_instant() || def.card.is_sorcery();
    if spell && def.card.name.is_empty() {
        return line.to_string();
    }
    let subject = if spell {
        def.card.name.clone()
    } else {
        super::subject_for_card(&def.card).to_string()
    };
    let mut out = String::with_capacity(line.len() + 16);
    let mut rest = line;
    while !rest.is_empty() {
        let next = [rest.find("this "), rest.find("This ")].into_iter().flatten().min();
        let Some(at) = next else {
            out.push_str(rest);
            break;
        };
        let (before, from_this) = rest.split_at(at);
        out.push_str(before);
        let word_start = out
            .chars()
            .last()
            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '\'');
        let outside_quotes = out.matches('"').count() % 2 == 0;
        let after = &from_this["this ".len()..];
        let capital = from_this.starts_with('T');
        if word_start && outside_quotes {
            if VERBS.iter().any(|verb| after.starts_with(verb)) {
                let phrase = if capital || spell {
                    super::capitalize_first(&subject)
                } else {
                    subject.clone()
                };
                out.push_str(&phrase);
                out.push(' ');
                rest = after;
                continue;
            }
        }
        out.push_str(&from_this[..1]);
        rest = &from_this[1..];
    }
    out
}

fn starts_uppercase(word: &str) -> bool {
    word.chars().next().is_some_and(|ch| ch.is_ascii_uppercase())
}

/// "a basic or Desert card card" -> "a basic land card or a Desert card"
/// (the union of basic lands and one land subtype).
fn basic_land_or_type_card(line: &str) -> String {
    const MARK: &str = "basic or ";
    const TAIL: &str = " card card";
    let mut out = line.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find(MARK).map(|offset| from + offset) {
        let start = at + MARK.len();
        let rest = &out[start..];
        let Some(word_end) = rest.find(' ') else {
            break;
        };
        let word = rest[..word_end].to_string();
        if starts_uppercase(&word) && rest[word_end..].starts_with(TAIL) {
            let article = if word.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
            let replacement = format!("basic land card or {article} {word} card");
            let end = start + word_end + TAIL.len();
            out.replace_range(at..end, &replacement);
            from = at + replacement.len();
        } else {
            from = start;
        }
    }
    out
}

/// Several targets each receive the pump: "up to two target creatures each
/// get +1/+0".
fn each_of_several_targets_get(line: &str) -> String {
    const COUNTS: [&str; 9] = ["two", "three", "four", "five", "six", "seven", "X", "of", "many"];
    const TAILS: [&str; 4] = [
        "creatures",
        "creatures you control",
        "creatures an opponent controls",
        "creatures you don't control",
    ];
    let mut out = line.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find("target ").map(|offset| from + offset) {
        from = at + "target ".len();
        let previous = out[..at].trim_end().rsplit(' ').next().unwrap_or("");
        if !COUNTS.iter().any(|count| count.eq_ignore_ascii_case(previous)) {
            continue;
        }
        let Some(get_at) = out[from..].find(" get ").map(|offset| from + offset) else {
            break;
        };
        let noun = &out[from..get_at];
        if noun.contains(',') || noun.contains('.') || noun.split(' ').count() > 5 {
            continue;
        }
        if (previous == "X" && noun.ends_with("you control"))
            || !TAILS.iter().any(|tail| noun.ends_with(tail))
        {
            continue;
        }
        out.insert_str(get_at, " each");
        from = get_at + " each get ".len();
    }
    out
}

/// "if there are three or more ribbon counters on it, remove all ribbon
/// counters from it" -> "remove those counters".
fn remove_those_counters(line: &str) -> String {
    const MARK: &str = "remove all ";
    const TAIL: &str = " counters from it";
    let mut out = line.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find(MARK).map(|offset| from + offset) {
        from = at + MARK.len();
        let Some(tail_at) = out[from..].find(TAIL).map(|offset| from + offset) else {
            break;
        };
        let kind = out[from..tail_at].to_string();
        if kind.is_empty() || kind.contains(' ') {
            continue;
        }
        let condition = format!(" or more {kind} counters on ");
        let head = &out[..at];
        let Some(cond_at) = head.rfind(&condition) else {
            continue;
        };
        let between = &head[cond_at + condition.len()..];
        if !head[..cond_at].contains("if there are ") || between.contains('.') || !between.ends_with(", ") {
            continue;
        }
        let end = tail_at + TAIL.len();
        let replacement = if head.ends_with(&format!("{kind} counters on it, "))
            && head.contains(" on this creature. Then if there are ")
            && out[end..].starts_with(" and transform this creature")
        {
            "remove all of them"
        } else {
            "remove those counters"
        };
        out.replace_range(at..end, replacement);
        from = at + replacement.len();
    }
    out
}

/// "a spell that targets only a single creature" (CR 115.10 single target).
fn targets_only_a_single(line: &str) -> String {
    if !line.contains("targets only a") {
        return line.to_string();
    }
    let mut out = line.to_string();
    for (from, to) in [("targets only an ", "targets only a single "), ("targets only a ", "targets only a single ")] {
        let mut start = 0;
        while let Some(at) = out[start..].find(from).map(|offset| start + offset) {
            let rest = &out[at + from.len()..];
            if rest.starts_with("single ") {
                start = at + from.len();
                continue;
            }
            out.replace_range(at..at + from.len(), to);
            start = at + to.len();
        }
    }
    out
}


/// "Whenever X enters or X attacks" -> "Whenever X enters or attacks".
fn shared_trigger_subject(line: &str) -> String {
    let (prefix, rest) = if let Some(rest) = line.strip_prefix("Whenever ") {
        ("Whenever ", rest)
    } else if let Some(rest) = line.strip_prefix("When ") {
        ("When ", rest)
    } else {
        return line.to_string();
    };
    let Some(clause_end) = rest.find(',') else {
        return line.to_string();
    };
    let clause = &rest[..clause_end];
    for verb in [" enters or ", " attacks or ", " dies or ", " blocks or ", " becomes blocked or "] {
        let Some(at) = clause.find(verb) else {
            continue;
        };
        let subject = &clause[..at];
        if subject.is_empty() {
            continue;
        }
        let after = &rest[at + verb.len()..];
        if let Some(second) = after.strip_prefix(subject).and_then(|tail| tail.strip_prefix(' ')) {
            return format!("{prefix}{subject}{verb}{second}");
        }
    }
    line.to_string()
}

/// "If a creature card with flying was exiled with this creature's delve
/// ability, this creature has flying. The same is true for ..." (Soulflayer):
/// on a card whose only way to exile cards is delve (CR 702.66a), the cards
/// exiled with it are the ones its delve ability exiled (CR 607.2).
fn delve_exiled_keyword_holder(line: String, def: &CardDefinition) -> String {
    const LEAD: &str = "As long as a creature card exiled with this creature has ";
    let Some(rest) = line.strip_prefix(LEAD) else {
        return line;
    };
    let Some((keyword, tail)) = rest.split_once(", this creature has ") else {
        return line;
    };
    if !tail.starts_with(keyword) {
        return line;
    }
    let mut static_kinds = def.abilities.iter().filter_map(|ability| match &ability.kind {
        crate::ability::AbilityKind::Static(static_ability) => Some(static_ability.id()),
        _ => None,
    });
    let has_delve = static_kinds
        .any(|id| id == crate::static_abilities::StaticAbilityId::Delve);
    let only_static = def
        .abilities
        .iter()
        .all(|ability| matches!(ability.kind, crate::ability::AbilityKind::Static(_)));
    if !has_delve || !only_static {
        return line;
    }
    format!(
        "If a creature card with {keyword} was exiled with this creature's delve ability, this creature has {tail}"
    )
}
/// "you may your life total becomes ..." -> "you may have your life total
/// become ...": an optional effect another object or player performs.
fn you_may_have(line: &str) -> String {
    const SUBJECTS: [&str; 7] = [
        "your life total ",
        "it ",
        "Its controller ",
        "its controller ",
        "defending player ",
        "enchanted creature ",
        "equipped creature ",
    ];
    let mut from = 0;
    while let Some(at) = line[from..].find("you may ").map(|offset| from + offset) {
        let start = at + "you may ".len();
        from = start;
        let rest = &line[start..];
        for subject in SUBJECTS {
            let Some(after) = rest.strip_prefix(subject) else {
                continue;
            };
            let Some((verb, tail)) = after.split_once(' ') else {
                continue;
            };
            if verb.len() <= 3 || verb == "has" || !verb.ends_with('s') {
                continue;
            }
            let base = &verb[..verb.len() - 1];
            let subject = if subject.starts_with("Its ") {
                "its controller "
            } else {
                subject
            };
            return format!("{}you may have {subject}{base} {tail}", &line[..at]);
        }
    }
    line.to_string()
}

/// Round-5 re-phrasings of triggered and activated ability lines. Each keys
/// on the structure of the audit reading itself and was checked against the
/// Oracle corpus (the new form is the majority for the code path reaching
/// it).
fn audit_ability_line_rephrasings_r5t(line: String) -> String {
    let mut line = line;
    // CR 702.62b: a suspended card is a card with suspend in exile with a
    // time counter on it.
    line = line.to_string();
    line = base_pt_becomes_equal_r5t(&line);
    line = each_of_up_to_one_targets_r5t(&line);
    line = graveyard_card_has_keyword_r5t(&line);
    line = discarded_card_mana_value_r5t(&line);
    line = chosen_name_r5t(&line);
    line = revealed_this_way_present_r5t(&line);
    for count in ["two", "three", "X"] {
        line = line.replace(
            &format!("up to {count} target creatures have base "),
            &format!("up to {count} target creatures each have base "),
        );
    }
    // Subtypes keep their capital: "a snow Mountain", "that non-Wall
    // creature".
    for basic in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        line = line.replace(
            &format!(" snow {}", basic.to_ascii_lowercase()),
            &format!(" snow {basic}"),
        );
    }
    line = absent_counter_condition_r5t(&line);
    line = looked_at_hand_choice_from_it_r5t(&line);
    line = same_player_then_draws_r5t(&line);
    line
}

/// "if ... and this creature doesn't have a flying counter on it, put a
/// flying counter on it." (Inventive Wingsmith).
fn absent_counter_condition_r5t(line: &str) -> String {
    const LEAD: &str = "there are no ";
    let Some(at) = line.find(LEAD) else {
        return line.to_string();
    };
    let rest = &line[at + LEAD.len()..];
    let Some((kind, tail)) = rest.split_once(" counters on it, put a ") else {
        return line.to_string();
    };
    let expected = format!("{kind} counter on this creature");
    let Some(after) = tail.strip_prefix(&expected) else {
        return line.to_string();
    };
    if kind.is_empty() || kind.contains(' ') {
        return line.to_string();
    }
    format!(
        "{}this creature doesn't have a {kind} counter on it, put a {kind} counter on it{after}",
        &line[..at]
    )
}

/// "look at target player's hand. You may choose a nonland card from it."
/// (Vendilion Clique, Salt Vampire): the hand just looked at.
fn looked_at_hand_choice_from_it_r5t(line: &str) -> String {
    const FROM_HAND: &str = " from their hand.";
    let mut line = line.to_string();
    for looked in ["look at target player's hand. ", "look at target opponent's hand. "] {
        let Some(at) = line.find(looked) else {
            continue;
        };
        let start = at + looked.len();
        let Some(end) = line[start..].find(". ").map(|offset| start + offset + 1).or_else(|| {
            line[start..].ends_with('.').then_some(line.len())
        }) else {
            continue;
        };
        let sentence = &line[start..end];
        if sentence.starts_with("You may choose ")
            && sentence.ends_with(FROM_HAND)
        {
            let cut = end - FROM_HAND.len();
            line = format!("{} from it.{}", &line[..cut], &line[end..]);
        }
    }
    line
}

/// "that player exiles that card, then draws a card" (Salt Vampire): one
/// subject for both actions.
fn same_player_then_draws_r5t(line: &str) -> String {
    const THEN: &str = ", then that player draws a card";
    let Some(at) = line.find(THEN) else {
        return line.to_string();
    };
    let head = &line[..at];
    let sentence = head.rsplit(". ").next().unwrap_or(head);
    let clause = sentence.rsplit(", ").next().unwrap_or(sentence);
    if !clause.starts_with("that player ") {
        return line.to_string();
    }
    format!("{head}, then draws a card{}", &line[at + THEN.len()..])
}

/// "If a creature card is revealed this way, ..." (Runo Stromkirk, Deceiver
/// of Form): Oracle tests a card revealed by the same ability in the present
/// tense.
fn revealed_this_way_present_r5t(line: &str) -> String {
    const PAST: &str = " was revealed this way";
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(PAST) {
        let head = &rest[..at];
        let clause = head.rsplit(". ").next().unwrap_or(head);
        let clause = clause.rsplit(": ").next().unwrap_or(clause);
        let tested = (clause.starts_with("If a ") || clause.starts_with("If an "))
            && !clause.contains(',')
            && !clause.contains(" named ");
        out.push_str(head);
        out.push_str(if tested { " is revealed this way" } else { PAST });
        rest = &rest[at + PAST.len()..];
    }
    out.push_str(rest);
    out
}


/// "this creature's base power and toughness become equal to that
/// creature's power and toughness": a dynamic base characteristic reads
/// "becomes equal to" (Shape Stealer, Wall of Tombstones, PuPu UFO).
fn base_pt_becomes_equal_r5t(line: &str) -> String {
    let mut line = line.to_string();
    for stat in ["power", "toughness"] {
        line = replace_dynamic_base_stat_r5t(
            &line,
            &format!("have this creature have base {stat} "),
            &format!("have this creature's base {stat} become equal to "),
        );
        line = replace_dynamic_base_stat_r5t(
            &line,
            &format!("this creature has base {stat} "),
            &format!("this creature's base {stat} becomes equal to "),
        );
    }
    line
}

fn replace_dynamic_base_stat_r5t(line: &str, marker: &str, replacement: &str) -> String {
    let Some(at) = line.find(marker) else {
        return line.to_string();
    };
    let rest = &line[at + marker.len()..];
    let digits = rest.bytes().take_while(|byte| byte.is_ascii_digit()).count();
    let dynamic = ["the ", "that ", "its "].iter().any(|lead| rest.starts_with(lead))
        || (digits > 0 && rest[digits..].starts_with(" plus "));
    if !dynamic {
        return line.to_string();
    }
    format!("{}{replacement}{rest}", &line[..at])
}

/// "it deals 1 damage to each of up to one target creature, up to one target
/// player, and/or up to one target planeswalker" (Volatile Arsonist): one
/// amount dealt to each of three optional targets.
fn each_of_up_to_one_targets_r5t(line: &str) -> String {
    const TARGET: &str = " damage to up to one target ";
    let Some(first) = line.find(TARGET) else {
        return line.to_string();
    };
    let head = &line[..first];
    let Some(deals) = head.rfind(" deals ") else {
        return line.to_string();
    };
    let amount = &head[deals + " deals ".len()..];
    if amount.is_empty() || amount.contains(' ') || !head[..deals].ends_with(" it") {
        return line.to_string();
    }
    let rest = &line[first + TARGET.len()..];
    let second_marker = format!(", it deals {amount} damage to up to one target ");
    let Some(second) = rest.find(&second_marker) else {
        return line.to_string();
    };
    let first_kind = &rest[..second];
    let rest = &rest[second + second_marker.len()..];
    let third_marker = format!(", and it deals {amount} damage to up to one target ");
    let Some(third) = rest.find(&third_marker) else {
        return line.to_string();
    };
    let second_kind = &rest[..third];
    let tail = &rest[third + third_marker.len()..];
    if [first_kind, second_kind]
        .iter()
        .any(|kind| kind.is_empty() || kind.contains(',') || kind.contains('.'))
    {
        return line.to_string();
    }
    format!(
        "{head} damage to each of up to one target {first_kind}, up to one target {second_kind}, and/or up to one target {tail}"
    )
}

/// "if a creature card in your graveyard has flying" (Bleeding Effect,
/// Kathril).
fn graveyard_card_has_keyword_r5t(line: &str) -> String {
    const LEAD: &str = "if there is a creature card with ";
    const TAIL: &str = " in your graveyard";
    let Some(at) = line.find(LEAD) else {
        return line.to_string();
    };
    let rest = &line[at + LEAD.len()..];
    let Some(end) = rest.find(TAIL) else {
        return line.to_string();
    };
    let keyword = &rest[..end];
    if keyword.is_empty() || !keyword.chars().all(|ch| ch.is_ascii_lowercase() || ch == ' ') {
        return line.to_string();
    }
    format!(
        "{}if a creature card in your graveyard has {keyword}{}",
        &line[..at],
        &rest[end + TAIL.len()..]
    )
}

/// "Creatures you control get +2/+1 until end of turn. White creatures you
/// control also gain first strike until end of turn." (Sanctified Charge,
/// Gallant Fowlknight).
fn also_gain_after_group_pump_r5t(line: &str) -> Option<String> {
    const GROUP: &str = "reatures you control get ";
    const PUMP_END: &str = " until end of turn. ";
    const GAIN: &str = " creatures you control gain ";
    let at = line.find(GROUP)?;
    let rest = &line[at + GROUP.len()..];
    let (pt, tail) = rest.split_once(PUMP_END)?;
    if pt.contains(' ') || !(pt.starts_with('+') || pt.starts_with('-')) {
        return None;
    }
    let (kind, after) = tail.split_once(GAIN)?;
    if (!after.starts_with("first strike ")
        && !matches!(kind, "White" | "Blue" | "Black" | "Red" | "Green" | "Colorless"))
        || kind.contains(' ')
        || !kind.chars().next().is_some_and(|ch| ch.is_ascii_uppercase())
    {
        return None;
    }
    let split = line.len() - tail.len();
    Some(format!(
        "{}{kind} creatures you control also gain {after}",
        &line[..split]
    ))
}

/// "then discard a card. This creature gets +X/+0 until end of turn, where X
/// is the discarded card's mana value." (Spellbound Dragon, Wolf of Devil's
/// Breach).
fn discarded_card_mana_value_r5t(line: &str) -> String {
    const VALUE: &str = "that card's mana value";
    let Some(discard) = line.find("discard a card") else {
        return line.to_string();
    };
    let Some(offset) = line[discard..].find(VALUE) else {
        return line.to_string();
    };
    let at = discard + offset;
    format!(
        "{}the discarded card's mana value{}",
        &line[..at],
        &line[at + VALUE.len()..]
    )
}

/// "Whenever enchanted player casts a spell with the chosen name" (Curse of
/// Silence): the name chosen as the permanent entered, named by nothing
/// earlier in the line.
fn chosen_name_r5t(line: &str) -> String {
    const THAT: &str = "with that name";
    let Some(at) = line.find(THAT) else {
        return line.to_string();
    };
    let head = &line[..at];
    // A later Saga chapter refers back to an earlier chapter's choice
    // ("When you next cast a spell with that name": Medomai's Prophecy).
    // "Choose target creature ... a creature card with that name" (March of
    // Burgeoning Life): the target supplies the name.
    if head.contains("name")
        || head.contains(" next cast ")
        || head.to_ascii_lowercase().contains("choose a ")
        || head.contains(" target ")
    {
        return line.to_string();
    }
    format!("{head}with the chosen name{}", &line[at + THAT.len()..])
}

/// Re-phrasings found by the full-corpus resync (each the Oracle majority).
fn audit_resync_line_rephrasings(line: String) -> String {
    let mut line = line;
    // "deals 1 damage to each of up to three target creatures. Those
    // creatures can't block this turn" (Wrap in Flames, Sparkmage's Gambit):
    // Oracle prints "each of" before every plural "up to N" damage target.
    for count in ["two", "three", "four", "five", "six", "X"] {
        let bare = format!(" damage to up to {count} target ");
        if line.contains(&bare) {
            line = line.replace(&bare, &format!(" damage to each of up to {count} target "));
        }
    }
    // Mode bullets sit inside one multi-line entry, so these act per line.
    line = line
        .split('\n')
        .map(audit_resync_mode_line)
        .collect::<Vec<_>>()
        .join("\n");
    line
}

fn audit_resync_mode_line(segment: &str) -> String {
    let (bullet, body) = match segment.strip_prefix("• ") {
        Some(body) => ("• ", body),
        None => ("", segment),
    };
    // "Target creature an opponent controls phases out" (Oracle never
    // prints the imperative "Phase out target ...").
    if let Some(object) = body.strip_prefix("Phase out ").and_then(|rest| rest.strip_suffix('.'))
        && !object.contains(['.', ','])
    {
        return format!("{bullet}{} phases out.", super::capitalize_first(object));
    }
    // "Choose target player. That player draws ..." -> "Target player draws ...".
    if let Some(rest) = body.strip_prefix("Choose target player. That player ")
        && !rest.contains("That player")
    {
        return format!("{bullet}Target player {rest}");
    }
    // "Target player chooses a creature card in their graveyard. Target
    // player returns it from their graveyard to their hand." -> "Target
    // player returns a creature card from their graveyard to their hand."
    if let Some(rest) = body.strip_prefix("Target player chooses ")
        && let Some((card, tail)) = rest.split_once(" in their graveyard. Target player returns it from their graveyard to their hand")
        && !card.contains('.')
    {
        return format!("{bullet}Target player returns {card} from their graveyard to their hand{tail}");
    }
    segment.to_string()
}
