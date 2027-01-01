//! Sentence boundaries and anaphora shared by both compiled text surfaces.
use super::*;

// The declaration and the first action sometimes share their grammatical
// subject. Keep later references to the already declared target.
fn shared_subject(s: &str) -> Option<String> {
    if let Some((cost, rest)) = s.split_once(": Choose target ")
        && let Some((object, action)) = rest.split_once(" and this turn, when target ")
        && !object.contains('.')
        && action.starts_with(&format!("{object} attacks "))
    {
        return Some(format!(
            "{cost}: This turn, when target {}",
            action.replace("this turn and put ", "this turn and you put ")
        ));
    }
    None
}

fn alternatives(s: &str) -> Option<String> {
    // Factor a shared destination out of two independent optional returns.
    if let Some((start, rest)) = s.split_once("return up to one ")
        && let Some((first, second)) =
            rest.split_once(" from your graveyard to your hand. Return up to one ")
        && first.ends_with(" card")
        && !first.contains('.')
        && second.contains(" card from your graveyard to your hand")
    {
        return Some(format!(
            "{start}return up to one {first} and up to one {second}"
        ));
    }
    if let Some((start, rest)) = s.split_once("you gain life equal to ")
        && let Some((amount, loss)) = rest.split_once(". Otherwise, you lose life equal to ")
        && !amount.contains('.')
        && let Some(end) = loss.strip_prefix(amount)
        && end.starts_with('.')
    {
        return Some(format!(
            "{}you gain life equal to {amount}. Otherwise, you lose that much life{end}",
            start.replace(". Then if ", ". If ")
        ));
    }
    if s.contains("search your library for a card.")
        && s.contains("you may put that card onto the battlefield.")
        && s.contains("If you don't put the card onto the battlefield, put it into your hand.")
    {
        return Some(s
            .replace("If you don't put the card onto the battlefield, put it into your hand.",
                "Otherwise, put that card into your hand.")
            .replace("You search your library", "Search your library")
            .replace("you may put that card onto", "you may put it onto"));
    }
    if let Some((start, rest)) = s.split_once("If you're the monarch, ")
        && let Some((yes, no)) = rest.split_once(". Otherwise, ")
        && !yes.contains('.')
        && yes.starts_with("you may ")
        && no.starts_with("you may ")
    {
        return Some(format!(
            "{start}If you're the monarch, {yes}. If you're not the monarch, {no}"
        ));
    }
    None
}

fn references(s: &str) -> Option<String> {
    if s.contains("library for a card named ") {
        return Some(
            s.replace(" or a permanent named ", " or ")
                .replace(" Or a Permanent Named ", " or "),
        );
    }
    if s.contains("becomes the target of a spell") && !s.contains("spell or ability") {
        return Some(
            s.replace(
                "counter it unless that source's controller",
                "counter that spell unless its controller",
            )
            .replace("that source's controller", "that spell's controller"),
        );
    }
    if s.contains("Target opponent reveals their hand.") {
        return Some(s.replace(" card in that player's hand onto ", " card from it onto "));
    }
    if let Some((start, rest)) = s.split_once("You may This ")
        && let Some((noun, action)) = rest.split_once(" assigns ")
        && action.starts_with("its combat damage")
        && !noun.contains(' ')
    {
        return Some(format!("{start}You may have this {noun} assign {action}"));
    }
    if let Some((start, rest)) = s.split_once("there is a ")
        && start.contains("casts a spell, counter it if ")
        && let Some((one, rest)) = rest.split_once(" with the same name as that spell in ")
        && let Some((zone, rest)) = rest.split_once(" or there is a ")
        && let Some((two, end)) = rest.split_once(" with the same name as it on ")
    {
        return Some(format!(
            "{start}a {one} with the same name is in {zone} or a {two} with the same name is on {end}"
        ));
    }
    if let Some((lead, rest)) = s.split_once(" cards of your library, then exile one of them ")
        && let Some((how, rest)) = rest.split_once(". Put the rest ")
        && let Some((bottom, rest)) =
            rest.split_once(". You may cast that card for as long as it remains exiled ")
        && !how.contains('.')
        && !bottom.contains('.')
    {
        return Some(format!(
            "{lead} cards of your library. Exile one {how} and put the rest {bottom}. For as long as it remains exiled, you may cast it {rest}"
        ));
    }
    None
}

pub(super) fn polish(mut s: String) -> String {
    if let Some(line) = shared_subject(&s)
        .or_else(|| alternatives(&s))
        .or_else(|| references(&s))
    {
        s = line;
    }
    if s.contains("can't be blocked by more than one creature") {
        if let Some(body) = s.strip_prefix("Creatures you control can't be blocked by ") {
            s = format!("Each creature you control can't be blocked by {body}");
        } else if let Some(body) = s.strip_prefix("A creature you control ") {
            s = format!("Each creature you control {body}");
        } else {
            s = s.replace(". A creature you control ", ". Each creature you control ");
        }
    }
    if s.contains("creature") && s.contains(" is put into a graveyard from the battlefield or is put into exile from the battlefield,") {
        s=s.replace(" is put into a graveyard from the battlefield or is put into exile from the battlefield,", " dies or is put into exile,")
            .replace("Whenever creature with ", "Whenever a creature with ");
    }
    if s.starts_with("When ") && s.contains(" dies or this creature is put into exile while its ") {
        s = s.replace(
            " dies or this creature is put into exile while its ",
            " dies or is put into exile while its ",
        );
    }
    if s.contains("If you controlled it, return it to the battlefield tapped under your control.") {
        s = s.replace("tapped under your control.", "tapped.");
    }
    if s.contains("deals combat damage to one of your opponents,") {
        s = s
            .replace(
                "deals combat damage to one of your opponents,",
                "deals combat damage to an opponent,",
            )
            .replace(
                "the top card of their library",
                "the top card of that player's library",
            );
    }

    // An object ceasing to be its own subtype is referred to by its
    // persistent kind, even when the outer ability names that subtype.
    if let Some((before, change)) = s.split_once("this Equipment becomes ")
        && change.contains("that's no longer an Equipment")
    {
        s = format!("{before}this permanent becomes {change}");
    }
    if s.contains("for each opponent, choose the top ") {
        if let Some((pre, rest)) = s.split_once("for each opponent, choose the top ")
            && let Some((what, tail)) = rest.split_once(" in that player's library. Exile it")
            && !what.contains('.')
        {
            s = format!("{pre}exile the top {what} of each opponent's library{tail}");
        }
    }
    if s.contains("return it to the battlefield") && s.contains(" Role token attached to it") {
        s = s.replace(
            ", then for each of those creatures, create ",
            ", then create ",
        );
    }
    if s.contains("An opponent chooses one") {
        s = s
            .replace("• Put ", "• You put ")
            .replace(" and you gain ", " and gain ");
    }
    if s.starts_with("Search your library")
        && s.contains(" cards, reveal it, and for each of those objects, put it ")
    {
        s = s
            .replace(
                " cards, reveal it, and for each of those objects, put it ",
                " cards, reveal them, and put them ",
            )
            .replace("put them into its owner's hand", "put them into your hand");
        if let Some((base, kicked)) = s.split_once(". If this spell was kicked, instead ")
            && let Some((search, shuffle)) = base.split_once("put them into your hand.")
            && let Some((repeat, rest)) = kicked.split_once("put them onto the battlefield.")
            && search.eq_ignore_ascii_case(repeat)
            && shuffle.trim_end_matches('.') == rest.trim_end_matches('.')
        {
            s = format!(
                "{base}. If this spell was kicked, put those cards onto the battlefield instead of putting them into your hand."
            );
        }
    }
    if s.contains("you control") {
        s = s.replace(
            "you control an enchanted creature you control",
            "you control an enchanted creature",
        );
        if s.contains("Each ") && s.contains(" gains ") {
            s = s.replace(
                " you control and an Equipment you control",
                " and Equipment you control",
            );
        }
    }
    if s.contains("that player chooses target ")
        && let Some((before, tail)) = s.split_once("that player chooses target ")
        && let Some((filter, after)) = tail.split_once(" they control. Destroy it.")
        && !filter.contains('.')
    {
        s = format!("{before}destroy target {filter} that player controls of their choice.{after}");
    }
    if let Some((head, choice)) = s.split_once("may that player chooses ")
        && let Some((object, put)) = choice.split_once(" that player controls. Put ")
        && let Some((counters, rest)) = put.split_once(" counters on it.")
        && !object.contains('.')
        && !counters.contains('.')
    {
        s = format!("{head}may put {counters} counters on {object} they control.{rest}");
    }
    if let Some((head, rest)) = s.split_once("Choose a card named ")
        && let Some((name, end)) = rest.split_once(" in exile, Then return it ")
        && !name.contains('.')
    {
        s = format!("{head}Return an exiled card named {name} {end}");
    }
    if let Some((head, rest)) = s.split_once("You put ")
        && let Some((choice, destination)) = rest.split_once(" onto ")
        && choice.contains(" card at random from ")
        && !choice.contains('.')
    {
        s = format!("{head}Choose {choice}. Put that card onto {destination}");
    }
    if (s.contains("reveal the top card") || s.contains("Reveal the top card"))
        && s.contains("creature card,")
    {
        s = s
            .replace("library. Then if ", "library. If ")
            .replace(
                "battlefield, that creature gains ",
                "battlefield. That creature gains ",
            )
            .replace(
                "battlefield, it gains ",
                "battlefield. That creature gains ",
            )
            .replace(
                ", and sacrifice it at the beginning",
                ". Sacrifice it at the beginning",
            )
            .replace(
                ", then sacrifice it at the beginning",
                ". Sacrifice it at the beginning",
            );
    }
    if s.contains("search your library") {
        s = s
            .replace(" card, put them into ", " card. Put those cards into ")
            .replace(
                ". Then if you search your library",
                ". If you search your library",
            );
    }
    if s.contains("for each ")
        && let Some((left, right)) = s.split_once(" and you gain ")
        && let Some((a, group)) = left.rsplit_once(" for each ")
        && let Some((b, same)) = right.trim_end_matches('.').split_once(" for each ")
        && group == same
        && !group.contains('.')
        && let Some((prefix, loss)) = a.rsplit_once(". ")
        && loss.contains(" loses ")
    {
        s = format!(
            "{prefix}. For each {group}, {} and you gain {b}.",
            lowercase_first(loss)
        );
    }
    if let Some((head, amount)) = s
        .trim_end_matches('.')
        .rsplit_once(" and you gain life equal to ")
        && head.ends_with(&format!(" equal to {amount}"))
        && !amount.contains('.')
    {
        s = format!("{head} and you gain that much life.");
    }
    if let Some((head, amount)) = s.trim_end_matches('.').rsplit_once(" loses life equal to ")
        && head.contains(&format!(" lose life equal to {amount} if "))
        && !amount.contains('.')
    {
        s = format!("{head} loses that much life.");
    }
    if let Some((head, count)) = s
        .trim_end_matches('.')
        .split_once(" the number of counters removed this way divided by ")
        && let Some(n) = count
            .strip_suffix(", rounded down times")
            .and_then(|v| v.parse::<u32>().ok())
        && let Some(word) = normalize_common::small_number_word(n)
        && let Some((prefix, action)) = head.split_once(": ")
    {
        s = format!(
            "{prefix}: For each {word} counters removed this way, {}.",
            lowercase_first(action.trim_start_matches("You "))
        );
    }
    if s.contains("that targets this creature, ") {
        s = s.replace(" counter on this creature.", " counter on it.");
    }
    if s.contains("would go from battlefield into graveyard") && s.contains("creature") {
        s = s
            .replace("would go from battlefield into graveyard", "would die")
            .replace("it goes to exile instead", "exile it instead");
    }
    if s.contains("enchanted permanent is put into a graveyard from the battlefield or ") {
        s = s
            .replace(
                "enchanted permanent is put into a graveyard from the battlefield or ",
                "enchanted permanent dies or ",
            )
            .replace(
                "or is put into exile from the battlefield,",
                "or is put into exile,",
            );
    }
    if s.contains("an untapped permanent") {
        for subject in ["enchanted creature", "equipped creature"] {
            if let Some(body) = s.strip_prefix(&format!(
                "As long as {subject} is an untapped permanent, it "
            )) {
                s = format!(
                    "{} {} as long as it's untapped.",
                    capitalize_first(subject),
                    body.trim_end_matches('.')
                );
            }
            if s.starts_with(&capitalize_first(subject)) {
                s = s.replace(
                    &format!("as long as {subject} is an untapped permanent"),
                    "as long as it's untapped",
                );
            }
        }
    }
    if s.contains("same name as it") {
        s = s.replace(
            "there is a permanent with the same name as it on the battlefield",
            "it has the same name as a permanent",
        );
    }
    if s.contains(" its controller may ") {
        s = s
            .replace(". If its controller does", ". If that player does")
            .replace(
                "its controller may have that creature deal",
                "its controller may have it deal",
            );
        if s.contains("enchanted creature attacks") {
            s = s.replace(
                "it assigns no combat damage",
                "the attacking creature assigns no combat damage",
            );
        }
    }
    if s.contains("Then for each player other than that player, that player may ") {
        s = s
            .replace(
                "Then for each player other than that player, that player may ",
                "Then any other player may ",
            )
            .replace(
                "If player other than that player does,",
                "If a player does,",
            );
    }
    if s.matches("If a creature is dealt damage this way, ")
        .count()
        == 2
    {
        s = s.replace(
            ". If a creature is dealt damage this way, if that creature would",
            ". If that creature would",
        );
    }
    if s.contains("Choose target creature ") && s.contains(" and target Equipment.") {
        s = s.replace("Attach it to it.", "Attach it to the chosen creature.");
    }
    if let Some((before, tail)) = s.split_once("Choose this ")
        && let Some((noun, action)) = tail.split_once(", then its controller ")
        && !noun.contains(' ')
        && action.starts_with("sacrifices it")
    {
        s = format!(
            "{before}This {noun}'s controller {}",
            action.replacen(", then its controller ", ", then ", 1)
        );
    }
    if let Some((before, tail)) = s.split_once(". At the beginning of the next end step, return ")
        && let Some((movement, condition)) = tail.split_once(" if it ")
        && before.contains("exile target ")
        && condition.ends_with(" this turn.")
        && !movement.contains('.')
        && !condition.trim_end_matches('.').contains('.')
    {
        s = format!(
            "{before} if it {condition} Return {movement} at the beginning of the next end step."
        );
    }
    if s.contains("any number of of ") {
        s = s
            .replace("any number of of ", "any number of ")
            .replace(" cards in your hand.", " cards from your hand.");
    }
    if let Some((subject, _)) = s
        .strip_prefix("When ")
        .and_then(|v| v.split_once(" enters, reveal "))
    {
        s = s.replace("When succeeded, it ", &format!("When you do, {subject} "));
    }
    if s.starts_with("Whenever a creature blocks an equipped creature,") {
        s = s.replace(
            "a creature blocks an equipped creature,",
            "equipped creature becomes blocked by a creature,",
        );
    }
    s
}
