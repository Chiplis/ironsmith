use super::*;

/// A "for each ..." count. A count whose consumed words include the
/// prior-result marker "this way" ("for each creature destroyed this way")
/// read that marker: it is what binds the count to the producer's result.
pub fn parse_for_each_count_value_words(words: &[&str]) -> Option<(Value, usize)> {
    let (value, used) = parse_for_each_count_value_words_inner(words)?;
    let consumed = &words[..used.min(words.len())];
    if let Some(at) = crate::word_claims::probe_only(|| {
        permission_shapes::find_words(consumed, &["this", "way"])
    }) {
        crate::word_claims::claim_words(&consumed[at..at + 2]);
    }
    Some((value, used))
}

fn parse_for_each_count_value_words_inner(words: &[&str]) -> Option<(Value, usize)> {
    if matches!(words,
        ["for", "each", "dilemma", "youve" | "you've", "faced", "this", "turn"]
        | ["for", "each", "dilemma", "you", "have", "faced", "this", "turn"])
    {
        crate::word_claims::claim_words(words);
        return Some((Value::TurnHistoryCount(
            ironsmith_core::TurnHistoryCount::KeywordActionsPerformed {
                player: PlayerFilter::You,
                actions: vec![ironsmith_core::KeywordActionKind::FaceDilemma],
            },
        ).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), words.len()));
    }
    // "for each color of mana spent to cast that spell" (Magmablood
    // Archaic): the distinct colors paid for the spell whose cast triggered
    // this ability, not the colors paid for the ability's source.
    if let ["for", "each", "color", "of", "mana", "spent" | "used", "to", "cast", "that", "spell", ..] =
        words
    {
        // The matched phrase is ten words ("for each color of mana spent to
        // cast that spell").
        crate::word_claims::claim_words(&words[..10]);
        return Some((
            Value::ColorsOfManaSpentToCastTriggeringObject
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            10,
        ));
    }
    // "for each 1 damage dealt to you this turn" (Discordant Spirit): the
    // total damage dealt to that player this turn, one per point.
    if let ["for", "each", "1", "damage", "dealt", "to", recipient @ .., "this", "turn"] = words {
        let players = match recipient {
            ["you"] => Some(crate::target::PlayerFilter::You),
            ["your", "opponents"] => Some(crate::target::PlayerFilter::Opponent),
            _ => None,
        };
        if let Some(players) = players {
            crate::word_claims::claim_words(words);
            return Some((
                Value::DamageDealtToPlayersThisTurn(players)
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                words.len(),
            ));
        }
    }
    // "for each spell or ability that caused one or more players to guess or
    // to group cards or permanents into a pile this turn" (The Celestial
    // Toymaker): distinct resolving spells/abilities recorded by the guess and
    // pile programs (CR 700.3).
    if let ["for", "each", "spell", "or", "ability", "that", "caused", "one", "or", "more", "players", "to", activities @ .., "this", "turn"] =
        words
        && matches!(
            activities,
            ["guess", "or", "to", "group", "cards", "or", "permanents", "into", "a", "pile"]
                | ["group", "cards", "or", "permanents", "into", "a", "pile", "or", "to", "guess"]
        )
    {
        crate::word_claims::claim_words(words);
        return Some((
            Value::SpellsOrAbilitiesThatMadePilesOrGuessesThisTurn,
            words.len(),
        ));
    }
    // "for each name sticker on it that begins with the chosen letter"
    // (_____ _____ Rocketship): name stickers on the source whose name starts
    // with the source's chosen letter.
    if let ["for", "each", "name", "sticker", "on", source @ .., "that", "begins" | "begin", "with", "the", "chosen", "letter"] =
        words
        && (source == ["it"] || crate::util::is_source_reference_words(source))
    {
        crate::word_claims::claim_words(words);
        return Some((
            Value::NameStickersOnSourceStartingWithChosenLetter {
                surface: crate::util::source_reference_surface_for_words(source),
            }
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            words.len(),
        ));
    }
    // "for each {E} you've paid or lost this turn" (Blaster Hulk): energy
    // removed from you this turn, whether paid or lost.
    if let ["for", "each", "e", "youve" | "you've", "paid" | "lost", rest @ ..] = words
        && matches!(rest, ["or", "lost" | "paid", "this", "turn"] | ["this", "turn"])
    {
        crate::word_claims::claim_words(words);
        return Some((
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayerCountersRemoved {
                player: PlayerFilter::You,
                counter_type: Some(crate::object::CounterType::Energy),
            })
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            words.len(),
        ));
    }
    // "for each kind of counter on it" (Blitzball Stadium's granted trigger):
    // the number of distinct counter kinds on the source object.
    if let ["for", "each", "kind", "of", "counter", "on", source @ ..] = words
        && !source.is_empty()
        && (source == ["it"] || crate::util::is_source_reference_words(source))
    {
        crate::word_claims::claim_words(words);
        return Some((
            Value::DistinctCounterTypesAmong(ObjectFilter::source())
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            words.len(),
        ));
    }
    // "for each name sticker on it" (_____ _____ _____ Trespasser): stickers
    // of one kind on the source object.
    if let ["for", "each", tail @ ..] = words
        && let Some(sticker_idx) = tail.iter().position(|word| *word == "sticker")
        && sticker_idx <= 1
        && tail.get(sticker_idx + 1) == Some(&"on")
        && tail.len() > sticker_idx + 2
        && (tail[sticker_idx + 2..] == ["it"]
            || crate::util::is_source_reference_words(&tail[sticker_idx + 2..]))
    {
        let source = &tail[sticker_idx + 2..];
        let kind = &tail[..sticker_idx];
        let action = match kind {
            [] => Some(crate::events::KeywordActionKind::Sticker),
            ["name"] => Some(crate::events::KeywordActionKind::NameSticker),
            ["art"] => Some(crate::events::KeywordActionKind::ArtSticker),
            ["ability"] => Some(crate::events::KeywordActionKind::AbilitySticker),
            _ => None,
        };
        if let Some(action) = action {
            crate::word_claims::claim_words(words);
            return Some((
                Value::StickersOnSource {
                    action,
                    surface: crate::util::source_reference_surface_for_words(source),
                }
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                words.len(),
            ));
        }
    }
    // "for each poison counter its controller has" (Phyresis Outbreak): the
    // counters on the controller of the object an enclosing per-object
    // effect is iterating (bound to the `it` reference).
    if let ["for", "each", counter_words @ .., "counter", "its", "controller", "has"] = words
        && !counter_words.is_empty()
    {
        let mut kind_words = counter_words.to_vec();
        kind_words.push("counter");
        if let Some(counter_type) = crate::grammar::filters::parse_counter_type_words(&kind_words) {
            crate::word_claims::claim_words(words);
            return Some((
                Value::PlayerCounters(
                    PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(
                        crate::tag::CompilerReferenceTag::It.bind().into(),
                    )),
                    counter_type,
                )
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                words.len(),
            ));
        }
    }
    if let ["for","each","time","that","spell's"|"spells","additional",tail @ ..] = words
        && let Some(label)=tail.strip_suffix(&["cost","was","paid"])
        && !label.is_empty()
    {
        let mut reference=ironsmith_core::OptionalCostRef::from("Additional");
        reference.custom_keyword=Some(label.join(" "));
        crate::word_claims::claim_words(words);
        return Some((Value::TimesPaidLabelOf {object:Box::new(crate::target::ChooseSpec::Tagged(crate::tag::CompilerReferenceTag::It.key())),reference}.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),words.len()));
    }
    if matches!(words, ["for", "each", "time", "this", "spell's" | "spells", "additional", "cost", "was", "paid"]) {
        crate::word_claims::claim_words(words);
        return Some((Value::TimesPaidLabel(ironsmith_core::OptionalCostRef::from("Additional"))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), words.len()));
    }
    if let Some(tail) = words.strip_prefix(&["for", "each", "additional"])
        && let Some(mana_words) = tail.strip_suffix(&["you", "paid"])
        && !mana_words.is_empty()
    {
        let raw = mana_words.iter().map(|word| format!("{{{}}}", word.to_ascii_uppercase())).collect::<String>();
        if let Ok(mana) = crate::util::parse_scryfall_mana_cost(&raw) {
            crate::word_claims::claim_words(words);
            return Some((Value::TimesPaidLabel(crate::util::additional_mana_payment_reference(&mana))
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), words.len()));
        }
    }

    if matches!(words,
        ["for", "each", "opponent" | "player", "you", "attacked"]
        | ["for", "each", "opponent" | "player", "you", "attacked", "this", "combat"])
    {
        crate::word_claims::claim_words(words);
        return Some((Value::TurnHistoryCount(
            ironsmith_core::TurnHistoryCount::PlayersAttackedThisCombat(PlayerFilter::You),
        ).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), words.len()));
    }
    // "for each opponent you attacked this turn" (Rite of Ascension, Fast
    // Forward): distinct opponents attacked this turn.
    if matches!(words, ["for", "each", "opponent" | "player", "you", "attacked", "this", "turn"]) {
        crate::word_claims::claim_words(words);
        return Some((Value::TurnHistoryCount(
            ironsmith_core::TurnHistoryCount::OpponentsAttacked(PlayerFilter::You),
        ).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), words.len()));
    }
    // "Whenever one or more Pirates you control deal damage to your
    // opponents, you create a Treasure token for each opponent dealt damage"
    // (Malcolm, Keen-Eyed Navigator): with no "this turn", the players the
    // triggering damage was dealt to: every player the grouped damage batch
    // damaged (a lone damage event is a batch of its one damaged player).
    if matches!(words, ["for", "each", "opponent" | "player", "dealt", "damage"]) {
        crate::word_claims::claim_words(words);
        return Some((
            Value::CountPlayers(PlayerFilter::TaggedPlayer(
                ironsmith_core::tag::DAMAGE_BATCH_PLAYERS_TAG.into(),
            ))
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            words.len(),
        ));
    }
    // "for each of the chosen colors it is" (Tablet of the Guilds): the
    // referenced object's colors among the source's chosen colors.
    if let ["for", "each", "of", "the", "chosen", "colors", "it", "is", ..] = words {
        crate::word_claims::claim_words(&words[..8]);
        return Some((
            Value::ChosenColorsOf(Box::new(ChooseSpec::Tagged(
                (crate::tag::CompilerReferenceTag::It.bind()).into(),
            )))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            8,
        ));
    }
    // "for each player being attacked" / "for each opponent you're attacking"
    // (Apothecary White, Amber Gristle O'Maul): the defending players of the
    // current combat (CR 506.2), not every player in the game.
    if let Some(len) = players_being_attacked_len(words) {
        // The complete count phrase is read.
        crate::word_claims::claim_words(&words[..len]);
        return Some((
            Value::PlayersBeingAttacked.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            len,
        ));
    }
    if let ["for", "each", player_words @ ..] = words
        && let Some(filter) = crate::grammar::shared_util::reference_shapes::parse_hand_advantage_player(player_words)
    {
        return Some((Value::CountPlayers(filter), words.len()));
    }
    if let ["for", "each", noun @ ("opponent" | "player"), tail @ ..] = words {
        let plural = if *noun == "opponent" {
            "opponents"
        } else {
            "players"
        };
        let mut counted = vec!["number", "of", plural];
        counted.extend_from_slice(tail);
        if let Some((value, used)) =
            crate::grammar::shared_util::value_expr::parse_life_total_quantity_words(&counted)
        {
            // "for each opponent who lost life this turn": the counted player
            // noun and its qualifier. The rewritten `counted` words are not
            // source views, so the qualifier is claimed here by position
            // (both slices share the three-word head).
            crate::word_claims::claim_words(&words[..used.clamp(3, words.len())]);
            return Some((value, used));
        }
    }
    // "You gain 1 life for each player" (Benediction of Moons): the number
    // of players in the game (CR 102.1).
    if let ["for", "each", noun @ ("player" | "opponent")] = words {
        let filter = if *noun == "player" {
            PlayerFilter::Any
        } else {
            PlayerFilter::Opponent
        };
        crate::word_claims::claim_words(words);
        return Some((
            Value::CountPlayers(filter).with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            3,
        ));
    }
    if let ["for", "each" | "every", number, "life", rest @ ..] = words
        && let Some(group) = crate::util::parse_number_word_u32(number)
        && group > 0
    {
        let (player, verb, used) = match rest {
            ["you", verb @ ("gained" | "lost"), ..] => (PlayerFilter::You, *verb, 2),
            ["they", verb @ ("gained" | "lost"), ..] => (PlayerFilter::IteratedPlayer, *verb, 2),
            ["that", "player", verb @ ("gained" | "lost"), ..] => (PlayerFilter::IteratedPlayer, *verb, 3),
            _ => return None,
        };
        let metric = if verb == "gained" { ironsmith_core::EffectMetric::LifeGained } else { ironsmith_core::EffectMetric::LifeLost };
        let mut query = ironsmith_core::PriorEffectMetricQuery::new(ironsmith_core::EffectMetricSource::Outcome, metric);
        query.player = Some(player);
        let value = Value::PendingPriorEffectMetric(query);
        let value = if group == 1 { value } else { Value::DividedRoundedDown(Box::new(value), i32::try_from(group).ok()?) };
        // "for each 1 life you lost": the unit, noun, player and verb.
        crate::word_claims::claim_words(&words[..used + 4]);
        return Some((value.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach), used + 4));
    }
    // "for every three cards in your graveyard" (Recursive Recruitment): one
    // per complete group of N counted objects (CR 107.1a rounds down).
    if let ["for", "every" | "each", number, noun, rest @ ..] = words
        && let Some(group) = crate::util::parse_number_word_u32(number)
        && group >= 2
        && let Some(singular) = noun.strip_suffix('s')
    {
        let mut counted = vec!["for", "each", singular];
        counted.extend_from_slice(rest);
        if let Some((value, used)) = parse_for_each_count_value_words(&counted)
            && used >= 3
        {
            // The rewritten head reads copies; its authored words are the
            // group size and the plural noun, and the rest reads itself.
            crate::word_claims::claim_words(&words[..4]);
            return Some((
                Value::DividedRoundedDown(Box::new(value.unhinted().clone()), group as i32),
                used + 1,
            ));
        }
    }
    let head = parse_for_each_head(words)?;
    let idx = head.item_start;

    // "for each counter put on a creature this way" (Kathril, Aspect
    // Warper): the counters the preceding placement instruction actually put
    // (of the named kind, on recipients matching the filter), not a count of
    // the recipients' current objects.
    if !head.other
        && let Some(counter_rel) = first_counter_word(&words[idx..])
        && counter_rel <= 2
        && words.get(idx + counter_rel + 1..idx + counter_rel + 3) == Some(&["put", "on"][..])
        && let Some(way_rel) =
            permission_shapes::find_words(&words[idx + counter_rel + 3..], &["this", "way"])
    {
        let counter_idx = idx + counter_rel;
        let descriptor_start = if words.get(idx).is_some_and(|word| is_article(word)) {
            idx + 1
        } else {
            idx
        };
        let counter_type = (counter_idx > descriptor_start)
            .then(|| parse_counter_type_words(&words[descriptor_start..=counter_idx]))
            .flatten();
        let recipient_start = counter_idx + 3;
        let mut recipient = &words[recipient_start..recipient_start + way_rel];
        if recipient.first().is_some_and(|word| is_article(word)) {
            recipient = &recipient[1..];
        }
        let filter = if recipient.is_empty() {
            None
        } else {
            Some(parse_for_each_object_filter_words(recipient, false)?)
        };
        if counter_idx == descriptor_start || counter_type.is_some() {
            let mut query = ironsmith_core::PriorEffectMetricQuery::new(
                ironsmith_core::EffectMetricSource::Outcome,
                ironsmith_core::EffectMetric::CountersPut,
            )
            .with_action(ironsmith_core::PriorEffectAction::CountersPut)
            .with_counter_type(counter_type);
            if let Some(filter) = filter {
                query = query.with_filter(filter);
            }
            crate::word_claims::claim_words(&words[idx..recipient_start + way_rel + 2]);
            return Some((
                Value::PendingPriorEffectMetric(query)
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                recipient_start + way_rel + 2,
            ));
        }
    }

    // A surviving reference reads the exact current object incarnations,
    // rather than the captured characteristics of the original result set.
    for suffix in [
        &["that", "are", "still", "exiled"][..],
        &["that", "is", "still", "exiled"][..],
    ] {
        if let Some(subject) = words[idx..].strip_suffix(suffix)
            && matches!(subject.first(), Some(&"those" | &"that"))
            && subject.len() > 1
            && let Some(mut filter) = parse_for_each_object_filter_words(subject, head.other)
        {
            filter.zone = Some(crate::zone::Zone::Exile);
            filter.match_current_state = true;
            crate::word_claims::claim_words(&words[idx + subject.len()..]);
            return Some((Value::Count(filter), words.len()));
        }
    }

    // "for each creature put into your graveyard from the battlefield this
    // turn" (Asmira, Fresh Meat) and "for each creature that left the
    // battlefield under your control this turn" (Kutzil's Flanker) count the
    // zone-change events of the turn, read from last-known information, so
    // dead tokens and cards that have since left the graveyard still count.
    if !head.other {
        let moved = match &words[idx..] {
            [
                "creature" | "creatures",
                "put",
                "into",
                "your",
                "graveyard",
                "from",
                "the",
                "battlefield",
                "this",
                "turn",
                ..,
            ] => Some((
                ObjectFilter::creature().owned_by(PlayerFilter::You),
                Some(crate::zone::Zone::Graveyard),
                10,
            )),
            [
                "creature" | "creatures",
                "that",
                "left",
                "the",
                "battlefield",
                "under",
                "your",
                "control",
                "this",
                "turn",
                ..,
            ] => Some((
                ObjectFilter::creature().controlled_by(PlayerFilter::You),
                None,
                10,
            )),
            _ => None,
        };
        if let Some((filter, to, len)) = moved {
            crate::word_claims::claim_words(&words[idx..idx + len]);
            return Some((
                Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::MovedZones {
                    filter,
                    from: Some(crate::zone::Zone::Battlefield),
                    to,
                })
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                idx + len,
            ));
        }
    }

    // "for each of its colors" (Breathe Your Last): the colors of the object
    // the sentence's antecedent names, read through its tagged snapshot.
    if let ["its", "colors", ..] = &words[idx..] {
        crate::word_claims::claim_words(&words[idx..idx + 2]);
        return Some((
            Value::ColorsOf(Box::new(
                ChooseSpec::Tagged((crate::tag::CompilerReferenceTag::It.bind()).into())
                    .with_surface_hint(crate::target::ChooseSpecSurfaceHint::SourceReference(
                        crate::target::SourceReferenceSurface::ThisPermanentType("it".to_string()),
                    )),
            ))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            idx + 2,
        ));
    }
    // "for each of that spell's colors" (Ancient Cornucopia, Moonveil Regent,
    // Ramos): the colors of the referenced spell.
    if let ["that", "spell's" | "spells", "colors", ..] = &words[idx..] {
        crate::word_claims::claim_words(&words[idx..idx + 3]);
        return Some((
            Value::ColorsOf(Box::new(ChooseSpec::Tagged(
                (crate::tag::CompilerReferenceTag::It.bind()).into(),
            )))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            idx + 3,
        ));
    }
    // "gets +2/+2 until end of turn for each of its colors" (Might of the
    // Nephilim): the colors of the pronoun's object antecedent.
    if let ["its", "colors", ..] = &words[idx..] {
        return Some((
            Value::ColorsOf(Box::new(ChooseSpec::Tagged(
                (crate::tag::CompilerReferenceTag::It.bind()).into(),
            )))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            idx + 2,
        ));
    }

    // "for each creature it devoured" (Tar Fiend, Marrow Chomper): the
    // creatures sacrificed to this permanent's devour ability (CR 702.82b),
    // not the creatures currently on the battlefield.
    if !head.other {
        let devoured_len = match &words[idx..] {
            ["creature" | "creatures", "it", "devoured", ..] => Some(3),
            ["creature" | "creatures", "this", "creature", "devoured", ..] => Some(4),
            _ => None,
        };
        if let Some(len) = devoured_len {
            crate::word_claims::claim_words(&words[idx..idx + len]);
            return Some((
                Value::SourceDevouredCreatureCount
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
                idx + len,
            ));
        }
    }

    // "for each graveyard with seven or more cards in it" (The Master of
    // Lake-town): graveyards, one per player, meeting the size threshold.
    if !head.other
        && let ["graveyard", "with", minimum, "or", "more", "cards", "in", "it", ..] =
            &words[idx..]
        && let Some(minimum) = crate::util::parse_number_word_u32(minimum)
    {
        crate::word_claims::claim_words(&words[idx..idx + 8]);
        return Some((
            Value::CountPlayersWithCardsInGraveyardAtLeast(PlayerFilter::Any, minimum),
            idx + 8,
        ));
    }

    // "for each card fewer than three in their hand" (Stabwhisker the
    // Odious): the shortfall below the threshold, never negative.
    if !head.other
        && let ["card", "fewer" | "less", "than", threshold, rest @ ..] = &words[idx..]
        && rest.first() == Some(&"in")
        && let Some(threshold) = crate::util::parse_number_word_u32(threshold)
    {
        let mut counted = vec!["for", "each", "card"];
        counted.extend_from_slice(rest);
        if let Some((cards, used)) = parse_for_each_count_value_words(&counted)
            && used > 3
        {
            let shortfall = Value::Scaled(
                Box::new(Value::Min(
                    Box::new(Value::Fixed(0)),
                    Box::new(Value::Add(
                        Box::new(cards),
                        Box::new(Value::Fixed(-(threshold as i32))),
                    )),
                )),
                -1,
            );
            // "card fewer than <n>"; the count reader read the rest.
            crate::word_claims::claim_words(&words[idx..idx + 4]);
            return Some((shortfall, idx + 4 + (used - 3)));
        }
    }

    // "for each unique vowel on that sticker": the sticker just placed.
    if crate::word_primitives::parse_sequence_prefix(
        &words[idx..],
        &["unique", "vowel", "on", "that", "sticker"],
    ) {
        crate::word_claims::claim_words(&words[idx..idx + 5]);
        return Some((
            Value::PendingEffectMetric {
                source: ironsmith_core::EffectMetricSource::Outcome,
                metric: ironsmith_core::EffectMetric::NameStickerUniqueVowels,
            }
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach),
            idx + 5,
        ));
    }

    if let Some(value) = parse_mana_from_source_spent_count(words, idx) {
        return Some(value);
    }

    // Commander products use this count in several otherwise unrelated
    // consumers (spell copies, token creation, P/T changes, and cost
    // reductions).  Recover the history metric before the permissive object
    // filter fallback can reinterpret "commander" as a current object set.
    // The runtime value deliberately counts casts from the command zone, not
    // commanders that happen to exist in a zone now.
    let commander_count_end = value_boundary(&words[idx..]) + idx;
    if let Some(value) = super::super::value_helper_shapes::parse_commander_cast_count_value(
        &words[idx..commander_count_end],
    ) {
        return Some((value, commander_count_end));
    }

    if crate::word_primitives::first_is_any(&words[idx..], &["counter", "counters"])
        && crate::word_primitives::parse_sequence_prefix(
            &words[idx + 1..],
            &["removed", "this", "way"],
        )
    {
        return Some((
            Value::PendingPriorEffectMetric(
                ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::Outcome,
                    ironsmith_core::EffectMetric::Count,
                )
                .with_action(ironsmith_core::PriorEffectAction::Removed),
            )
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::CountersRemovedThisWay),
            idx + 4,
        ));
    }
    let mut removed_counter_descriptor_start = idx;
    if words
        .get(removed_counter_descriptor_start)
        .is_some_and(|word| is_article(word))
        || permission_shapes::starts_at_words(words, removed_counter_descriptor_start, &["one"])
    {
        removed_counter_descriptor_start += 1;
    }
    if let Some(counter_idx) = first_counter_word(&words[removed_counter_descriptor_start..])
        .map(|relative_idx| removed_counter_descriptor_start + relative_idx)
        .filter(|counter_idx| counter_idx.saturating_sub(removed_counter_descriptor_start) <= 2)
        && crate::word_primitives::parse_sequence_prefix(
            &words[counter_idx + 1..],
            &["removed", "this", "way"],
        )
    {
        let counter_type = (counter_idx > removed_counter_descriptor_start)
            .then(|| {
                parse_counter_type_words(&words[removed_counter_descriptor_start..=counter_idx])
            })
            .flatten();
        return Some((
            Value::PendingPriorEffectMetric(
                ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::Outcome,
                    ironsmith_core::EffectMetric::Count,
                )
                .with_action(ironsmith_core::PriorEffectAction::Removed)
                .with_counter_type(counter_type),
            )
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::CountersRemovedThisWay),
            counter_idx + 4,
        ));
    }

    if let Some(value) = super::super::value_expr::colored_mana_symbols_in_costs(words) {
        return Some(value);
    }

    let history_end = value_boundary(&words[idx..]) + idx;
    let history_tokens = synthetic_word_tokens(&words[..history_end]);
    if permission_shapes::find_words(&words[idx..history_end], &["this", "way"]).is_none()
        && let Some(value) =
            super::super::value_semantics::parse_turn_history_count_value(&history_tokens)
    {
        return Some((value, history_end));
    }

    let mut counter_descriptor_start = idx;
    if words
        .get(counter_descriptor_start)
        .is_some_and(|word| is_article(word))
        || permission_shapes::starts_at_words(words, counter_descriptor_start, &["one"])
    {
        counter_descriptor_start += 1;
    }
    if let Some(counter_idx) = first_counter_word(&words[counter_descriptor_start..])
        .map(|relative_idx| counter_descriptor_start + relative_idx)
        .filter(|counter_idx| counter_idx.saturating_sub(counter_descriptor_start) <= 2)
    {
        let parsed_counter_type = if counter_idx > counter_descriptor_start {
            parse_counter_type_words(&words[counter_descriptor_start..=counter_idx])
        } else {
            None
        };
        if let Some(counter_type) = parsed_counter_type
            && words
                .get(counter_idx + 1..counter_idx + 3)
                .is_some_and(|tail| exact_one_of(tail, &[&["you", "have"], &["you", "ve"]]))
        {
            crate::word_claims::claim_words(&words[idx..counter_idx + 3]);
            return Some((
                Value::PlayerCounters(PlayerFilter::You, counter_type),
                counter_idx + 3,
            ));
        }
        if let Some(counter_type) = parsed_counter_type
            && permission_shapes::starts_at_words(
                words,
                counter_idx + 1,
                &["your", "opponents", "have"],
            )
        {
            crate::word_claims::claim_words(&words[idx..counter_idx + 4]);
            return Some((
                Value::PlayerCounters(PlayerFilter::Opponent, counter_type),
                counter_idx + 4,
            ));
        }
        if permission_shapes::starts_at_words(words, counter_idx + 1, &["on"]) {
            let reference_start = counter_idx + 2;
            let reference_end = value_boundary(&words[reference_start..]) + reference_start;
            let reference = &words[reference_start..reference_end];
            // The descriptor ("a charge counter on") and, for the fixed
            // references below, the reference itself are read here.
            let claim_read = |through: usize| crate::word_claims::claim_words(&words[idx..through]);
            // "the number of counters on it": a bare `it` names the current object
            // antecedent (an exiled target, a triggering attacker); reference
            // resolution falls back to the source when nothing else is bound.
            if parsed_counter_type.is_none() && reference == ["it"] {
                let value = Value::CountersOn(
                    Box::new(ChooseSpec::Tagged(
                        (crate::tag::CompilerReferenceTag::It.bind()).into(),
                    )),
                    None,
                );
                claim_read(reference_end);
                return Some((value, reference_end));
            }
            if is_source_counter_reference(reference) {
                let value = match parsed_counter_type {
                    Some(counter_type) => match this_source_surface_for_words(reference) {
                        Some(surface) => Value::CountersOn(
                            Box::new(source_choose_spec_for_surface(surface)),
                            Some(counter_type),
                        ),
                        None => Value::CountersOnSource(counter_type),
                    },
                    None => Value::CountersOn(
                        Box::new(
                            this_source_surface_for_words(reference)
                                .map(source_choose_spec_for_surface)
                                .unwrap_or(ChooseSpec::Source),
                        ),
                        None,
                    ),
                };
                claim_read(reference_end);
                return Some((value, reference_end));
            }
            if let Some(surface) = source_reference_surface_for_words(reference) {
                let value = Value::CountersOn(
                    Box::new(source_choose_spec_for_surface(surface)),
                    parsed_counter_type,
                );
                claim_read(reference_end);
                return Some((value, reference_end));
            }
            if is_tagged_counter_reference(reference) {
                let value = Value::CountersOn(
                    Box::new(ChooseSpec::Tagged(
                        (crate::tag::CompilerReferenceTag::It.bind()).into(),
                    )),
                    parsed_counter_type,
                );
                claim_read(reference_end);
                return Some((value, reference_end));
            }
            // The card's own name inside an ability its Aura or Equipment grants
            // (Archery Training's "arrow counters on Archery Training"): the
            // granting permanent, not every permanent.
            if reference == crate::preprocess::GRANTING_SOURCE_SURFACE_WORDS {
                claim_read(reference_end);
                return Some((
                    Value::CountersOn(
                        Box::new(ChooseSpec::Tagged(
                            (crate::tag::CompilerReferenceTag::GrantingSource.bind()).into(),
                        )),
                        parsed_counter_type,
                    ),
                    reference_end,
                ));
            }
            if let Ok(filter) = parse_object_filter_words(reference, false) {
                claim_read(reference_start);
                return Some((
                    Value::CountersOn(Box::new(ChooseSpec::All(filter)), parsed_counter_type),
                    reference_end,
                ));
            }
        }
    }

    let filter_end = value_boundary(&words[idx..]) + idx;
    let count_words = &words[idx..filter_end];
    let exact_event_basis = parse_exact_dynamic_count_basis(count_words, filter_end);
    let prior_result_marker =
        permission_shapes::find_words(&words[idx..filter_end], &["this", "way"]);
    // Resolve both structural facts together. An exact complete event phrase
    // such as `cards looked at while scrying this way` denotes the event's
    // numeric amount; only a remaining generic `this way` marker denotes
    // prior-result object memory.
    if let Some(exact) = exact_event_basis {
        return Some(exact);
    }
    // "for each card type among cards exiled this way": a characteristic
    // metric over the prior result, not a count of those objects.
    if prior_result_marker.is_some()
        && let Some(value) = value_helper_shapes::parse_aggregate_scope_value_words(count_words)
    {
        return Some((value, filter_end));
    }
    if let Some(relative_this_way) = prior_result_marker {
        let this_way_start = idx + relative_this_way;
        let this_way_subject = &words[idx..this_way_start];
        // "... this way": the prior instruction's result, read by every
        // return below.
        let claim_this_way = || {
            crate::word_claims::claim_words(&words[this_way_start..(this_way_start + 2).min(words.len())]);
        };
        let died_filter_words =
            [&["that", "died"][..], &["died"][..]]
                .into_iter()
                .find_map(|suffix| {
                    permission_shapes::suffix_words(this_way_subject, suffix).then(|| {
                        &this_way_subject[..this_way_subject.len().saturating_sub(suffix.len())]
                    })
                });
        if let Some(died_filter_words) = died_filter_words
            && !died_filter_words.is_empty()
            && let Some(filter) = parse_for_each_object_filter_words(died_filter_words, head.other)
        {
            claim_this_way();
            return Some((
                Value::PendingPriorEffectMetric(
                    ironsmith_core::PriorEffectMetricQuery::new(
                        ironsmith_core::EffectMetricSource::AffectedObjects,
                        ironsmith_core::EffectMetric::Count,
                    )
                    .with_filter(filter)
                    .with_action(ironsmith_core::PriorEffectAction::Destroyed),
                )
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::DiedThisWay),
                filter_end,
            ));
        }
        if exact_one_of(
            this_way_subject,
            &[
                &["creature", "card", "put", "into", "your", "graveyard"],
                &["creature", "cards", "put", "into", "your", "graveyard"],
            ],
        ) {
            let mut filter = crate::grammar::primitives::probe_shape(parse_object_filter_words(
                &["creature", "card"],
                false,
            ))?;
            filter.set_explicit_card_noun(true);
            claim_this_way();
            return Some((
                Value::PendingPriorEffectMetric(
                    ironsmith_core::PriorEffectMetricQuery::new(
                        ironsmith_core::EffectMetricSource::AffectedObjects,
                        ironsmith_core::EffectMetric::Count,
                    )
                    .with_filter(filter)
                    .with_action(ironsmith_core::PriorEffectAction::Milled),
                )
                .with_surface_hint(
                    ironsmith_core::ValueSurfaceHint::CardsPutIntoYourGraveyardThisWay,
                ),
                filter_end,
            ));
        }
        // A typed `... this way` object count binds to the exact producer's
        // captured result memory.  Keep the authored action on the query so
        // both runtime evaluation and compiled text distinguish, for example,
        // cards exiled by this instruction from every card currently in exile.
        if let Some((action, action_start)) =
            value_helper_shapes::parse_prior_effect_action(this_way_subject)
        {
            let mut filter_words = &this_way_subject[..action_start];
            // A past-controller qualification applies to the producer's LKI,
            // rather than to ownership in the destination zone.
            let historical_controller =
                if permission_shapes::suffix_words(filter_words, &["they", "controlled"]) {
                    filter_words = &filter_words[..filter_words.len() - 2];
                    Some(PlayerFilter::IteratedPlayer)
                } else if permission_shapes::suffix_words(filter_words, &["you", "controlled"]) {
                    filter_words = &filter_words[..filter_words.len() - 2];
                    Some(PlayerFilter::You)
                } else if permission_shapes::suffix_words(
                    filter_words,
                    &["that", "player", "controlled"],
                ) {
                    filter_words = &filter_words[..filter_words.len() - 3];
                    Some(PlayerFilter::IteratedPlayer)
                } else {
                    None
                };
            let player = if permission_shapes::suffix_words(filter_words, &["they"])
                || permission_shapes::suffix_words(filter_words, &["their"])
            {
                filter_words = &filter_words[..filter_words.len() - 1];
                Some(PlayerFilter::IteratedPlayer)
            } else if permission_shapes::suffix_words(filter_words, &["you"])
                || permission_shapes::suffix_words(filter_words, &["your"])
            {
                filter_words = &filter_words[..filter_words.len() - 1];
                Some(PlayerFilter::You)
            } else if permission_shapes::suffix_words(filter_words, &["that", "player"]) {
                filter_words = &filter_words[..filter_words.len() - 2];
                Some(PlayerFilter::IteratedPlayer)
            } else {
                None
            };
            let coordinated_stack_filter = crate::word_primitives::parse_choice_sequence_complete(
                filter_words,
                &[&["spell", "spells"], &["and"], &["ability", "abilities"]],
            )
            .then(|| {
                let mut filter = ObjectFilter::spell_or_ability();
                filter.set_conjunctive_set_surface(true);
                filter
            });
            if !filter_words.is_empty()
                && let Some(mut filter) = coordinated_stack_filter
                    .or_else(|| parse_for_each_object_filter_words(filter_words, head.other))
            {
                if let Some(controller) = historical_controller {
                    filter.controller = Some(controller);
                }
                let action_words = &this_way_subject[action_start..];
                if action == ironsmith_core::PriorEffectAction::Returned
                    && permission_shapes::suffix_words(
                        action_words,
                        &["returned", "to", "your", "hand"],
                    )
                {
                    filter.owner = Some(PlayerFilter::You);
                } else if action == ironsmith_core::PriorEffectAction::Returned
                    && permission_shapes::suffix_words(
                        action_words,
                        &["returned", "to", "their", "hand"],
                    )
                {
                    filter.owner = Some(PlayerFilter::IteratedPlayer);
                }
                if filter_words
                    .iter()
                    .any(|word| matches!(*word, "card" | "cards"))
                {
                    filter.set_explicit_card_noun(true);
                }
                let mut query = ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::AffectedObjects,
                    ironsmith_core::EffectMetric::Count,
                )
                .with_filter(filter)
                .with_action(action);
                if let Some(player) = player {
                    query = query.with_player(player);
                }
                let value = Value::PendingPriorEffectMetric(query);
                let value = match action {
                    ironsmith_core::PriorEffectAction::Discarded => value
                        .with_surface_hint(ironsmith_core::ValueSurfaceHint::CardsDiscardedThisWay),
                    ironsmith_core::PriorEffectAction::Drawn => {
                        value.with_surface_hint(ironsmith_core::ValueSurfaceHint::CardsDrawnThisWay)
                    }
                    ironsmith_core::PriorEffectAction::Revealed => value
                        .with_surface_hint(ironsmith_core::ValueSurfaceHint::CardsRevealedThisWay),
                    _ => value,
                };
                claim_this_way();
                return Some((value, filter_end));
            }
        }
        let has_explicit_card_noun = this_way_subject
            .iter()
            .any(|word| matches!(*word, "card" | "cards"));
        for candidate_end in (idx + 1..this_way_start).rev() {
            if let Some(mut filter) =
                parse_for_each_object_filter_words(&words[idx..candidate_end], head.other)
            {
                if has_explicit_card_noun {
                    filter.set_explicit_card_noun(true);
                }
                claim_this_way();
                return Some((
                    Value::Count(filter.match_tagged(
                        crate::tag::CompilerReferenceTag::It.bind(),
                        TaggedOpbjectRelation::IsTaggedObject,
                    )),
                    filter_end,
                ));
            }
        }
    }

    if let Some(value) =
        value_helper_shapes::parse_aggregate_scope_value_words(&words[idx..filter_end])
    {
        return Some((value, filter_end));
    }

    if let Some(player) = value_helper_shapes::parse_party_size_player(count_words) {
        return Some((Value::PartySize(player), filter_end));
    }
    if exact_one_of(
        count_words,
        &[
            &["time", "it", "regenerated", "this", "turn"],
            &["times", "it", "regenerated", "this", "turn"],
        ],
    ) {
        return Some((Value::SourceRegeneratedThisTurnCount, filter_end));
    }
    if let Some(value) = parse_cards_drawn_count_words(count_words) {
        return Some((value, filter_end));
    }
    if is_kick_count(count_words) {
        return Some((kick_count_value(count_words), filter_end));
    }
    if let Some(counter_idx) =
        first_counter_word(count_words).filter(|counter_idx| *counter_idx <= 2)
    {
        let counter_tokens = synthetic_word_tokens(count_words);
        if let Some(counter_type) = parse_counter_type_from_tokens(&counter_tokens) {
            if count_words
                .get(counter_idx + 1..counter_idx + 3)
                .is_some_and(|tail| exact_one_of(tail, &[&["you", "have"], &["you", "ve"]]))
            {
                crate::word_claims::claim_words(&count_words[counter_idx + 1..counter_idx + 3]);
                return Some((
                    Value::PlayerCounters(PlayerFilter::You, counter_type),
                    filter_end,
                ));
            }
            // "discards a card for each poison counter they have" (Whispering
            // Specter): the referenced player's own counters.
            if count_words.get(counter_idx + 1..) == Some(&["they", "have"][..])
                || count_words.get(counter_idx + 1..) == Some(&["that", "player", "has"][..])
            {
                crate::word_claims::claim_words(&count_words[counter_idx + 1..]);
                return Some((
                    Value::PlayerCounters(PlayerFilter::IteratedPlayer, counter_type),
                    filter_end,
                ));
            }
            if permission_shapes::starts_at_words(count_words, counter_idx + 1, &["on"]) {
                let reference = &count_words[counter_idx + 2..];
                // "on <reference>": the counted object's preposition and
                // reference, read by whichever reference arm below matches.
                let claim_reference = || crate::word_claims::claim_words(&count_words[counter_idx + 1..]);
                if is_source_counter_reference(reference) {
                    claim_reference();
                    if let Some(surface) = this_source_surface_for_words(reference) {
                        return Some((
                            Value::CountersOn(
                                Box::new(source_choose_spec_for_surface(surface)),
                                Some(counter_type),
                            ),
                            filter_end,
                        ));
                    }
                    return Some((Value::CountersOnSource(counter_type), filter_end));
                }
                if let Some(surface) = source_reference_surface_for_words(reference) {
                    claim_reference();
                    return Some((
                        Value::CountersOn(
                            Box::new(source_choose_spec_for_surface(surface)),
                            Some(counter_type),
                        ),
                        filter_end,
                    ));
                }
                if is_tagged_counter_reference(reference) {
                    claim_reference();
                    return Some((
                        Value::CountersOn(
                            Box::new(ChooseSpec::Tagged(
                                (crate::tag::CompilerReferenceTag::It.bind()).into(),
                            )),
                            Some(counter_type),
                        ),
                        filter_end,
                    ));
                }
                // The card's own name inside an ability its Aura or Equipment grants
                // (Archery Training's "arrow counters on Archery Training"): the
                // granting permanent, not every permanent.
                if reference == crate::preprocess::GRANTING_SOURCE_SURFACE_WORDS {
                    return Some((
                        Value::CountersOn(
                            Box::new(ChooseSpec::Tagged(
                                (crate::tag::CompilerReferenceTag::GrantingSource.bind()).into(),
                            )),
                            Some(counter_type),
                        ),
                        filter_end,
                    ));
                }
                if let Ok(filter) = parse_object_filter_words(reference, false) {
                    return Some((
                        Value::CountersOn(Box::new(ChooseSpec::All(filter)), Some(counter_type)),
                        filter_end,
                    ));
                }
            }
            if permission_shapes::starts_at_words(count_words, counter_idx + 1, &["among"]) {
                let reference = &count_words[counter_idx + 2..];
                if let Ok(filter) = parse_object_filter_words(reference, false) {
                    return Some((
                        Value::CountersOn(Box::new(ChooseSpec::All(filter)), Some(counter_type))
                            .with_surface_hint(ironsmith_core::ValueSurfaceHint::CountersAmong),
                        filter_end,
                    ));
                }
            }
        }
    }

    // The creature referred to by "it" is the blocker, not the candidate.
    // Count current attacking combat partners, not historical blocked objects
    // or the number of blockers of the source. Reference resolution binds the
    // nested pronoun to a source or previously selected creature as appropriate.
    if !head.other && exact_one_of(count_words, &[
        &["creature", "it's", "blocking"], &["creatures", "it's", "blocking"],
        &["creature", "its", "blocking"], &["creatures", "its", "blocking"],
        &["creature", "it", "is", "blocking"], &["creatures", "it", "is", "blocking"],
    ]) {
        let mut filter = ObjectFilter::creature();
        filter.attacking = true;
        filter.in_combat_with = Some(crate::filter::ObjectRef::Tagged(crate::tag::CompilerReferenceTag::It.bind().into()));
        return Some((Value::Count(filter), filter_end));
    }

    let filter = parse_for_each_object_filter_words(&words[idx..filter_end], head.other)?;
    Some((Value::Count(filter), filter_end))
}

pub(super) fn parse_exact_dynamic_count_basis(
    words: &[&str],
    consumed: usize,
) -> Option<(Value, usize)> {
    let value = if exact_one_of(
        words,
        &[
            &["card", "that", "player", "has", "drawn", "this", "turn"],
            &["cards", "that", "player", "has", "drawn", "this", "turn"],
        ],
    ) {
        Value::MaxCardsDrawnThisTurn(PlayerFilter::IteratedPlayer)
    } else if exact_one_of(
        words,
        &[&["opponent", "you", "have"], &["opponents", "you", "have"]],
    ) {
        Value::CountPlayers(PlayerFilter::Opponent)
    } else if exact_one_of(
        words,
        &[
            &[
                "modified",
                "creature",
                "you",
                "controlled",
                "as",
                "you",
                "cast",
                "this",
                "spell",
            ],
            &[
                "modified",
                "creatures",
                "you",
                "controlled",
                "as",
                "you",
                "cast",
                "this",
                "spell",
            ],
        ],
    ) {
        Value::Count(crate::target::ObjectFilter::tagged(
            crate::tag::CompilerReferenceTag::CastModifiedCreatures.bind(),
        ))
    } else if exact_one_of(
        words,
        &[
            &["creature", "chosen", "before", "it"],
            &["creatures", "chosen", "before", "it"],
        ],
    ) {
        Value::Count(crate::target::ObjectFilter::tagged(
            crate::tag::CompilerReferenceTag::PreviousIteratedObjects.bind(),
        ))
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::CreaturesChosenBeforeIt)
    } else if exact_one_of(
        words,
        &[
            &["creature", "blocking", "it"],
            &["creatures", "blocking", "it"],
        ],
    ) {
        Value::EventValueOffset(
            ironsmith_core::EventValueSpec::BlockersBeyondFirst { multiplier: 1 },
            1,
        )
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::CreaturesBlockingIt)
    } else if exact_one_of(
        words,
        &[
            &["creature", "blocking", "it", "beyond", "the", "first"],
            &["creatures", "blocking", "it", "beyond", "the", "first"],
        ],
    ) {
        Value::EventValue(ironsmith_core::EventValueSpec::BlockersBeyondFirst { multiplier: 1 })
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::CreaturesBlockingIt)
    } else if exact_one_of(
        words,
        &[
            &["card", "looked", "at", "while", "scrying", "this", "way"],
            &["cards", "looked", "at", "while", "scrying", "this", "way"],
        ],
    ) {
        Value::EventValue(ironsmith_core::EventValueSpec::Amount)
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::CardsLookedAtWhileScryingThisWay)
    } else {
        return None;
    };
    Some((value, consumed))
}

pub(super) fn parse_for_each_head(words: &[&str]) -> Option<ForEachHead> {
    let mut item_start = if permission_shapes::prefix_words(words, &["for", "each"]) {
        2
    } else if permission_shapes::prefix_words(words, &["each"]) {
        1
    } else {
        return None;
    };
    if permission_shapes::starts_at_words(words, item_start, &["of"]) {
        item_start += 1;
    }
    if item_start >= words.len() {
        return None;
    }

    let other = permission_shapes::starts_at_words(words, item_start, &["other"])
        || permission_shapes::starts_at_words(words, item_start, &["another"]);
    if other {
        item_start += 1;
    }
    (item_start < words.len()).then_some(ForEachHead { item_start, other })
}

pub(super) fn value_boundary(words: &[&str]) -> usize {
    ["plus", "minus"]
        .iter()
        .filter_map(|word| permission_shapes::find_words(words, &[*word]))
        .min()
        .unwrap_or(words.len())
}

pub(super) fn exact_one_of(words: &[&str], alternatives: &[&[&str]]) -> bool {
    alternatives
        .iter()
        .any(|expected| permission_shapes::exact_words(words, expected))
}

/// The kick count of `words` (already proved by [`is_kick_count`]). Name
/// normalization puts a bare "this" where Oracle printed the card's own name
/// ("for each time Spell Contortion was kicked"); Oracle's own self
/// references always carry a noun ("this spell"), so a bare "this" records
/// the named surface.
pub(crate) fn kick_count_value(words: &[&str]) -> Value {
    let source = words.get(1..words.len().saturating_sub(2)).unwrap_or_default();
    if permission_shapes::exact_words(source, &["this"]) {
        Value::KickCount.with_surface_hint(ironsmith_core::ValueSurfaceHint::NamedSourceReference)
    } else {
        Value::KickCount
    }
}

pub(super) fn is_kick_count(words: &[&str]) -> bool {
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    if !permission_shapes::exact_words(&[*first], &["time"])
        && !permission_shapes::exact_words(&[*first], &["times"])
    {
        return false;
    }
    if rest.len() < 2 || !permission_shapes::suffix_words(rest, &["was", crate::keyword_forms::KICKED]) {
        return false;
    }
    let source_words = &rest[..rest.len() - 2];
    exact_one_of(
        source_words,
        &[
            &["this"],
            &["this", "spell"],
            &["this", "creature"],
            &["this", "permanent"],
            &["this", "card"],
            &["it"],
        ],
    ) || source_reference_surface_for_words(source_words).is_some()
}

pub fn parse_cards_drawn_count_words(count_words: &[&str]) -> Option<Value> {
    if exact_one_of(
        count_words,
        &[
            &["card", "youve", "drawn", "this", "turn"],
            &["cards", "youve", "drawn", "this", "turn"],
            &["card", "you've", "drawn", "this", "turn"],
            &["cards", "you've", "drawn", "this", "turn"],
            &["card", "you", "have", "drawn", "this", "turn"],
            &["cards", "you", "have", "drawn", "this", "turn"],
            // Past-tense surface; inside a turn-step trigger "that turn" is
            // the current turn.
            &["card", "you", "drew", "this", "turn"],
            &["cards", "you", "drew", "this", "turn"],
            &["card", "you", "drew", "that", "turn"],
            &["cards", "you", "drew", "that", "turn"],
        ],
    ) {
        return Some(Value::MaxCardsDrawnThisTurn(PlayerFilter::You));
    }
    if exact_one_of(
        count_words,
        &[
            &["card", "an", "opponent", "has", "drawn", "this", "turn"],
            &["cards", "an", "opponent", "has", "drawn", "this", "turn"],
        ],
    ) {
        return Some(Value::MaxCardsDrawnThisTurn(PlayerFilter::Opponent));
    }
    // "each card your opponents have drawn this turn" counts every
    // opponent's draws together (Heliod, the Warped Eclipse).
    if exact_one_of(
        count_words,
        &[
            &["card", "opponents", "have", "drawn", "this", "turn"],
            &["cards", "opponents", "have", "drawn", "this", "turn"],
            &["card", "your", "opponents", "have", "drawn", "this", "turn"],
            &["cards", "your", "opponents", "have", "drawn", "this", "turn"],
        ],
    ) {
        return Some(Value::TurnHistoryCount(
            ironsmith_core::TurnHistoryCount::CardsDrawn(PlayerFilter::Opponent),
        ));
    }
    None
}

#[cfg(test)]
mod current_blocked_attacker_count_tests {
    use super::*;

    #[test]
    fn count_keeps_the_blocker_antecedent_and_current_attacking_role() {
        let words = ["for", "each", "creature", "it's", "blocking"];
        let (Value::Count(filter), consumed) = parse_for_each_count_value_words(&words).unwrap() else {
            panic!("expected a typed current-object count");
        };
        assert_eq!(consumed, words.len());
        assert!(filter.attacking);
        assert!(!filter.blocking);
        assert!(matches!(filter.in_combat_with.clone(), Some(crate::filter::ObjectRef::Tagged(tag)) if tag == crate::tag::CompilerReferenceTag::It.bind().into()));
        assert!(!filter.blocked_by_source, "do not substitute an implicit source for the antecedent");
    }
}

/// The length of a complete "for each player being attacked" count phrase.
fn players_being_attacked_len(words: &[&str]) -> Option<usize> {
    const PHRASES: &[&[&str]] = &[
        &["for", "each", "player", "being", "attacked"],
        &["for", "each", "opponent", "being", "attacked"],
        &["for", "each", "player", "youre", "attacking"],
        &["for", "each", "player", "you're", "attacking"],
        &["for", "each", "opponent", "youre", "attacking"],
        &["for", "each", "opponent", "you're", "attacking"],
    ];
    PHRASES
        .iter()
        .copied()
        .find(|phrase| *phrase == words)
        .map(|phrase| phrase.len())
}

#[cfg(test)]
mod players_being_attacked_tests {
    use super::*;

    #[test]
    fn players_being_attacked_counts_the_defending_players() {
        for words in [
            &["for", "each", "player", "being", "attacked"][..],
            &["for", "each", "opponent", "youre", "attacking"],
        ] {
            let (value, used) = parse_for_each_count_value_words(words).unwrap();
            assert_eq!(used, words.len());
            assert_eq!(value.unhinted(), &Value::PlayersBeingAttacked);
        }
        assert!(
            players_being_attacked_len(&["for", "each", "player", "being", "attacked", "by", "it"])
                .is_none()
        );
    }
}

#[cfg(test)]
mod surviving_count_tests {
    use super::*;
    #[test]
    fn surviving_exile_count_requires_current_exact_objects() {
        for words in [
            vec!["for", "each", "of", "those", "cards", "that", "are", "still", "exiled"],
            vec!["for", "each", "of", "that", "card", "that", "is", "still", "exiled"],
        ] {
            let (Value::Count(filter), used) = parse_for_each_count_value_words(&words).unwrap() else { panic!("missing count"); };
            assert_eq!(used, words.len());
            assert_eq!(filter.zone, Some(crate::zone::Zone::Exile));
            assert!(filter.match_current_state);
            assert!(filter.tagged_constraints.iter().any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject));
        }
        let (Value::Count(filter), _) = parse_for_each_count_value_words(&["for", "each", "of", "those", "cards"]).unwrap() else { panic!("historical count"); };
        assert!(!filter.match_current_state, "unqualified historical result counts retain their existing meaning");
    }
}
