use crate::word_primitives::WordWindows as _;
use super::*;
use winnow::Parser;

pub fn parse_target_phrase_inner(tokens: &[OwnedLexToken]) -> Result<TargetAst, CardTextError> {
    let mut tokens = tokens;
    while tokens.first().is_some_and(|token| token.is_word("then")) {
        tokens = &tokens[1..];
    }
    if tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "missing target phrase".to_string(),
        ));
    }

    if let Some(role) = reference_shapes::named_action_role(&crate::lexer::parser_token_word_refs(tokens)) {
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Tagged(ironsmith_compiler_ast::TagRef::of(role),token_slice_span(tokens)));
    }

    // `each of` distributes the action over an explicitly counted target
    // declaration; it does not introduce a separate object-filter domain.
    if let Some(((), rest)) = primitives::parse_prefix(
        tokens, primitives::phrase(&["each", "of"]).void(),
    ) && rest.iter().any(|token| token.matches_any_word(&["target", "targets"]))
    {
        let target = parse_target_phrase_inner(rest)?;
        if matches!(&target, TargetAst::WithCount(..) | TargetAst::WithCountValue(..)) {
            return Ok(target);
        }
    }

    // "If you do, the first creature assigns no combat damage this turn"
    // (Laccolith Rig), "return the first card to the battlefield" (Lifeline):
    // "the first <noun>" names the object mentioned first, the trigger's
    // subject, as opposed to a later-mentioned target.
    if matches!(
        crate::lexer::parser_token_word_refs(tokens).as_slice(),
        ["the", "first", "creature" | "card" | "permanent"]
    ) {
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::Triggering.bind(),
            token_slice_span(tokens),
        ));
    }
    // "return that card and the sacrificed card to the battlefield" (Rescue
    // from the Underworld): the card sacrificed to pay this spell's
    // additional cost, which that cost tags `sacrificed_0`. "the sacrificed
    // creature" keeps its existing readers, which bind an activated
    // ability's own cost tag (Cleaver Skaab).
    if matches!(
        crate::lexer::parser_token_word_refs(tokens).as_slice(),
        ["the", "sacrificed", "card"] | ["sacrificed", "card"]
    ) {
        crate::word_claims::claim_tokens(tokens);
        // The reference keeps its wording ("the sacrificed card"), as a
        // demonstrative return target does, rather than rendering as "it".
        let mut filter =
            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::Sacrificed0.bind());
        filter.source_surface = Some(SourceReferenceSurface::ThisPermanentType(
            "the sacrificed card".to_string(),
        ));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }
    // "the discarded creature", "the sacrificed land": the object paid for
    // this spell's or ability's additional cost, which lowering binds
    // through the additional-cost alias to that cost's own tag. "the
    // sacrificed card" (above) and "the sacrificed creature" keep their
    // established readers.
    if let ["the", participle @ ("discarded" | "sacrificed"), noun] =
        crate::lexer::parser_token_word_refs(tokens).as_slice()
        && !(*participle == "sacrificed" && matches!(*noun, "card" | "creature"))
        && matches!(
            *noun,
            "card"
                | "creature"
                | "artifact"
                | "enchantment"
                | "land"
                | "planeswalker"
                | "permanent"
                | "battle"
        )
    {
        crate::word_claims::claim_tokens(tokens);
        let mut filter =
            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::AdditionalCostObject.bind());
        filter.source_surface = Some(SourceReferenceSurface::ThisPermanentType(format!(
            "the {participle} {noun}"
        )));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }
    if matches!(
        crate::lexer::parser_token_word_refs(tokens).as_slice(),
        ["defending", "player"] | ["the", "defending", "player"]
    ) {
        // "defending player" names the combat's defender; it is never a
        // target declaration.
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Player(PlayerFilter::Defending, None));
    }
    // "remove a rad counter from yourself": the reflexive pronoun names the
    // controller of the ability, exactly like "you" in a player slot.
    if crate::lexer::parser_token_word_refs(tokens).as_slice() == ["yourself"] {
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Player(PlayerFilter::You, token_slice_span(tokens)));
    }

    // `each` is a set quantifier rather than part of the object filter. Let
    // the ordinary target-head parser see a following `other` so it can retain
    // the source-exclusion bit (for example, "each other creature").
    if tokens.first().and_then(OwnedLexToken::as_word) == Some("each")
        && tokens.get(1).and_then(OwnedLexToken::as_word) == Some("other")
    {
        let target = parse_target_phrase_inner(&tokens[1..])?;
        // The quantifier is read here, as the set the filter names.
        crate::word_claims::claim_tokens(&tokens[..1]);
        return Ok(target);
    }

    // A plain "[up to] X target <filter>" (no multiplier) is the ordinary
    // dynamic-X target count that the general target-head parser below has
    // always read as `WithCount(_, dynamic_x)`; consumers such as restriction
    // subjects ("X target creatures can't block this turn") only understand
    // that shape. Only scaled X counts, bare "X targets" and "that many"
    // need the explicit count value.
    let plain_x_target_count = |dynamic: &crate::grammar::targets::DynamicTargetCountPrefix<'_>| {
        dynamic.value == crate::effect::Value::XTimes(1)
            && crate::lexer::parser_token_word_refs(dynamic.target_tokens) != ["targets"]
    };
    if let Some(dynamic) = parse_dynamic_target_count_prefix(tokens)
        && !plain_x_target_count(&dynamic)
    {
        let target = if crate::lexer::parser_token_word_refs(dynamic.target_tokens) == ["targets"] {
            TargetAst::AnyTarget(token_slice_span(dynamic.target_tokens))
        } else {
            parse_target_phrase_inner(dynamic.target_tokens)?
        };
        return Ok(TargetAst::WithCountValue(
            Box::new(target),
            dynamic.count,
            dynamic.value,
        ));
    }

    // This qualification constrains the announced targets. Keep the choice
    // in the target predicate, rather than appending a resolution-time choice.
    let choice_phrase = ["of", "the", "creature", "type", "of", "your", "choice"];
    if tokens.iter().any(|token| token.matches_word("target"))
        && let Some(choice_start) = tokens.windows(choice_phrase.len()).position(|window| {
            window
                .iter()
                .zip(choice_phrase)
                .all(|(token, word)| token.is_word(word))
        })
        && choice_start > 0
    {
        // Keep following qualifications (such as the source graveyard) in the
        // ordinary target parser, alongside the count and ownership rules.
        let mut qualified_tokens = tokens[..choice_start].to_vec();
        qualified_tokens.extend_from_slice(&tokens[choice_start + choice_phrase.len()..]);
        let mut target = parse_target_phrase_inner(&qualified_tokens)?;
        let filter =
            crate::effect_sentences::target_object_filter_mut(&mut target).ok_or_else(|| {
                CardTextError::ParseError("creature-type choice requires object targets".into())
            })?;
        filter.chosen_creature_type = true;
        return Ok(target);
    }

    let token_word_view = TokenWordView::new(tokens);
    let token_words = token_word_view.to_word_refs();
    // "the controller of the last red instant or sorcery spell that dealt
    // damage to you this turn" names a player through damage history; it is
    // not an object target, and dropping its head silently retargets the
    // action. Its statement reading owns it.
    if token_words.starts_with(&["the", "controller", "of", "the", "last"]) {
        return Err(CardTextError::ParseError(
            "unsupported controller-of-last-object reference".to_string(),
        ));
    }
    // A definite singular counterpart is an antecedent, rather than every
    // object other than this ability's source ("the other creature"). Damage
    // triggers bind this antecedent to their recipient.
    if token_words.starts_with(&["the", "other"])
        && token_words.get(2).is_some_and(|word| {
            matches!(
                *word,
                "creature" | "permanent" | "artifact" | "enchantment" | "land" | "card" | "token"
            )
        })
    {
        let mut filter = parse_object_filter(&tokens[2..], false)?;
        // "the other": the antecedent reference read here.
        crate::word_claims::claim_tokens(&tokens[..2]);
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            TaggedOpbjectRelation::IsTaggedObject,
        );
        filter.source_surface = Some(SourceReferenceSurface::ThisPermanentType(
            token_words.join(" "),
        ));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }
    // Definite player references retain the prior player binding before
    // article stripping would turn them into an unrestricted player set.
    if token_words == ["the", "player"] {
        crate::word_claims::claim_words(&token_words);
        return Ok(TargetAst::Player(PlayerFilter::IteratedPlayer, None));
    }
    // The card's own name inside an ability its Equipment or Aura grants:
    // the object that granted the ability, not the ability's source.
    if token_words.as_slice() == crate::preprocess::GRANTING_SOURCE_SURFACE_WORDS {
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::GrantingSource.bind(),
            token_slice_span(tokens),
        ));
    }
    if crate::word_primitives::parse_any_sequence_complete(
        &token_words,
        &[&["the", "token"], &["the", "tokens"]],
    ) {
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.key());
        filter.source_surface = Some(SourceReferenceSurface::ThisPermanentType(
            token_words.join(" "),
        ));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }

    if let Some(kind) = sacrificed_object_kind(&token_words) {
        // Retain the sacrificed-object reference through normalization. Its
        // last-known snapshot, rather than the card in its new zone, is used
        // by copy and characteristic effects.
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.key());
        filter.set_additional_cost_object_surface(Some(
            ironsmith_core::AdditionalCostObjectSurface::new(
                ironsmith_core::AdditionalCostObjectAction::Sacrificed,
                kind,
            ),
        ));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }
    // "a copy of the blighted creature" (Grub, Notorious Auntie): the
    // creature that received the preceding blight's counters.
    if crate::word_primitives::parse_any_sequence_complete(
        &token_words,
        &[&["the", "blighted", "creature"], &["blighted", "creature"]],
    ) {
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.key());
        filter.source_surface = Some(SourceReferenceSurface::ThisPermanentType(
            "the blighted creature".to_string(),
        ));
        return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
    }
    if matches_surface(token_words.as_slice(), YOUR_OPPONENTS_TARGET_PATTERN) {
        return Ok(TargetAst::Player(
            PlayerFilter::Opponent,
            token_slice_span(tokens),
        ));
    }
    if crate::word_primitives::parse_sequence_complete(
        &token_words,
        &["any", "target", "other", "than", "that", "permanent"],
    ) {
        let filter =
            ObjectFilter::permanent().not_tagged(crate::tag::CompilerReferenceTag::Damaged.bind());
        return Ok(TargetAst::ObjectOrPlayer(
            filter,
            PlayerFilter::Any,
            token_slice_span(tokens),
        ));
    }
    // "any target that was dealt damage this turn" (Needle Drop): both the
    // object and player domains carry this turn's damage history.
    if crate::word_primitives::parse_sequence_complete(
        &token_words,
        &["any", "target", "that", "was", "dealt", "damage", "this", "turn"],
    ) {
        let mut filter = ObjectFilter::permanent();
        filter.card_types = vec![CardType::Creature, CardType::Planeswalker, CardType::Battle];
        filter.was_dealt_damage_this_turn = true;
        return Ok(TargetAst::ObjectOrPlayer(
            filter,
            PlayerFilter::TurnHistory(ironsmith_core::PlayerTurnHistoryFilter::WasDealtDamage),
            token_slice_span(tokens),
        ));
    }
    if matches_surface(
        token_words.as_slice(),
        DEFENDING_PLAYER_CHOICE_TARGET_PATTERN,
    ) {
        return Err(CardTextError::ParseError(format!(
            "unsupported defending player's choice target phrase '{}'",
            token_words.join(" ")
        )));
    }

    // Some non-targeting references use the same union grammar as target
    // phrases. Recognize them before the target-head parser, which correctly
    // rejects them as non-targets but would otherwise hide the typed union.
    let non_target_words = crate::lexer::parser_token_word_refs(tokens);
    if crate::word_primitives::parse_any_sequence_complete(
        &non_target_words,
        &[
            &["a", "permanent", "or", "player"],
            &["permanent", "or", "player"],
        ],
    ) {
        return Ok(TargetAst::ObjectOrPlayer(
            ObjectFilter::permanent(),
            PlayerFilter::Any,
            None,
        ));
    }
    if crate::word_primitives::parse_any_sequence_complete(
        &non_target_words,
        &[
            &["the", "player", "or", "planeswalker", "its", "attacking"],
            &["the", "player", "or", "planeswalker", "that", "creature", "is", "attacking"],
            &[
                "the",
                "player",
                "or",
                "planeswalker",
                "it",
                "s",
                "attacking",
            ],
        ],
    ) {
        return Ok(TargetAst::AttackedPlayerOrPlaneswalker(None));
    }

    // "Return each of them to the battlefield" (The War in Heaven): the
    // distributive pronoun names every referenced object, exactly as "them".
    if crate::word_primitives::parse_any_sequence_complete(
        &token_words,
        &[&["each", "of", "them"], &["each", "of", "those", "cards"]],
    ) {
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            token_slice_span(tokens),
        ));
    }
    // "put any of those cards you didn't play into your graveyard" (Three
    // Wishes): a played card left exile and is a new object the delayed
    // instruction cannot find (CR 400.7, 603.7c), so the referenced set is
    // exactly the cards that remain.
    if crate::word_primitives::parse_any_sequence_complete(
        &token_words,
        &[
            &["any", "of", "those", "cards", "you", "didnt", "play"],
            &["any", "of", "those", "cards", "you", "didn't", "play"],
            &["any", "of", "those", "cards", "you", "did", "not", "play"],
            &["any", "of", "those", "cards", "you", "didnt", "cast"],
            &["any", "of", "those", "cards", "you", "didn't", "cast"],
        ],
    ) {
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            token_slice_span(tokens),
        ));
    }
    // "Put a stun counter on either of them" (Wicked Slumber): one pick from
    // the referenced pair, exactly like "one of them".
    if crate::word_primitives::parse_sequence_complete(&token_words, &["either", "of", "them"]) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                token_slice_span(tokens),
            ),
            Some(ChoiceCount::exactly(1)),
        ));
    }
    // A demonstrative union refers to the earlier selected recipient. It is
    // not a new selection from all permanents and players. Keeping the tag
    // lets self-replacement lowering reuse the original declared target.
    if crate::word_primitives::parse_any_sequence_complete(
        &token_words,
        &[
            &["that", "permanent", "or", "player"],
            &["that", "creature", "or", "player"],
        ],
    ) {
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            token_slice_span(tokens),
        ));
    }

    // Recognize an exact `this <permanent type>` source surface before the
    // generic target head consumes `this` as a demonstrative prefix.  Once
    // consumed, only the object noun remains and the phrase would otherwise
    // widen from the source permanent to every matching permanent.
    if let Some(surface) = this_source_surface_for_words(&token_words) {
        // The whole phrase names the source.
        crate::word_claims::claim_tokens(tokens);
        let span = token_slice_span(tokens);
        if token_words == ["this", "card"] {
            return Ok(TargetAst::Object(
                ObjectFilter::source().with_source_surface(surface),
                None,
                span,
            ));
        }
        let _ = surface;
        return Ok(TargetAst::Source(span));
    }
    let authored_words = crate::lexer::token_word_refs(tokens);
    if matches_surface(&authored_words, REST_TARGET_PATTERN) {
        return Ok(TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::Rest.bind(),
            token_slice_span(tokens),
        ));
    }
    if let Some(surface) = source_reference_surface_for_possessive_words(&authored_words) {
        let span = token_slice_span(tokens);
        let _ = surface;
        return Ok(TargetAst::Source(span));
    }
    // A bare authored proper name in a target slot denotes the source card.
    // Ordinary object phrases are intentionally excluded: even when sentence
    // capitalization uppercases their first word, their lowercase rules
    // qualifiers prevent this surface predicate from claiming them.
    // The filter parse only decides whether the name reads as an object
    // phrase; nothing it read counts, since the reading that wins reads
    // the words itself.
    if let Some(surface) = crate::grammar::source_surface_shapes::parse_named_surface(tokens)
        && crate::word_claims::speculative(|| parse_object_filter(tokens, false))
            .0
            .is_err()
    {
        // The complete proper name is the retained source operand.
        crate::word_claims::claim_tokens(tokens);
        return Ok(TargetAst::Object(
            ObjectFilter::source().with_source_surface(surface),
            None,
            token_slice_span(tokens),
        ));
    }

    let target_head_outcome = leaf::recognize_target_head(tokens);
    if matches!(
        target_head_outcome,
        crate::recognition::ParseOutcome::NoMatch
    ) {
        // A probe: callers hand whole clauses here ("if it was a creature
        // card put a +1/+1 counter on this creature and you", Scavenging
        // Ooze), so its unread words count only for the bare set it returns.
        let (filter, probe) =
            crate::word_claims::speculative(|| parse_object_filter(tokens, false));
        if let Ok(filter) = filter
            && (filter.has_plural_object_noun_surface()
                || tokens.first().is_some_and(|token| {
                    let word = token.parser_text();
                    crate::word_primitives::strip_word_suffix(word, "s").is_some()
                        && parse_subtype_flexible(word).is_some()
                }))
        {
            probe.keep();
            // A plural subtype can be the complete subject of an effect
            // without an article or `target` marker (`Vehicles you control
            // become ...`). The leaf target-head recognizer deliberately owns
            // only structural selector heads, so retain this grammar-proven
            // bare object set here.
            return Ok(TargetAst::Object(filter, None, token_slice_span(tokens)));
        }
    }
    // "put two +1/+1 counters on a different creature you control" (the
    // caller consumed the article): exactly "a creature you control other
    // than that creature", excluding the previously referenced object.
    if matches!(target_head_outcome, crate::recognition::ParseOutcome::NoMatch)
        && tokens.len() > 1
        && tokens[0].is_word("different")
        && bare_singular_object_noun_head(&tokens[1..])
        && let Some(noun) = tokens[1].as_word()
    {
        let span = tokens[tokens.len() - 1].span;
        let mut rewritten = tokens[1..].to_vec();
        for word in ["other", "than", "that", noun] {
            rewritten.push(OwnedLexToken::word(word, span));
        }
        if let Ok(target) = parse_target_phrase_inner(&rewritten) {
            crate::word_claims::claim_tokens(&tokens[..1]);
            return Ok(target);
        }
    }
    let target_head = match target_head_outcome {
        crate::recognition::ParseOutcome::Match(matched) => matched.value,
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
        // A caller that already consumed the article/count ("put two loyalty
        // counters on a planeswalker you control" hands over only
        // "planeswalker you control") leaves a bare singular object noun.
        // `creature`/`permanent`/`card` already commit the head; every other
        // card-type, supertype, or subtype noun heads the same non-targeted
        // object selection, so parse it through the same prefix grammar.
        crate::recognition::ParseOutcome::NoMatch
            if bare_singular_object_noun_head(tokens)
                // A yes/no probe: the leaf head below reads the words.
                && crate::word_claims::speculative(|| parse_object_filter(tokens, false))
                    .0
                    .is_ok() =>
        {
            leaf::parse_leaf_target_head_tokens(tokens)?
        }
        crate::recognition::ParseOutcome::NoMatch => {
            return Err(CardTextError::ParseError(format!(
                "unrecognized target or selection phrase '{}'",
                TokenWordView::new(tokens).join(" ")
            )));
        }
    };
    tokens = target_head.tokens();
    let random_choice = target_head.prefix.random.is_some();
    let span = target_head.prefix.phrase_span;
    let target_count: Option<ChoiceCount> = None;

    let all_words = crate::lexer::token_word_refs(tokens);
    if matches_surface(&all_words, ANY_TARGET_PATTERN) {
        return Ok(TargetAst::AnyTarget(span));
    }
    if matches_surface(&all_words, ANY_OTHER_TARGET_PATTERN) {
        return Ok(TargetAst::AnyOtherTarget(span));
    }
    // "puts one of them back on top", "exile two of them": a counted pick
    // from the referenced collection, exactly like "one of those cards".
    if let [count_word, "of", "them"] = all_words.as_slice()
        && let Some((count, 1)) = ironsmith_core::parse_cardinal_words(&[*count_word])
        && count >= 1
    {
        let mut count = ChoiceCount::exactly(count as usize);
        if random_choice {
            count = count.at_random();
        }
        // "<count> of them": the count and the back-reference.
        crate::word_claims::claim_words(&all_words);
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span),
            Some(count),
        ));
    }
    if let Some(reference) = parse_referenced_target_prefix(tokens) {
        let mut filter = parse_object_filter(reference.object_tokens, reference.other)?;
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            TaggedOpbjectRelation::IsTaggedObject,
        );
        let mut count = ChoiceCount::exactly(reference.count as usize);
        if random_choice {
            count = count.at_random();
        }
        return Ok(wrap_target_count(
            TargetAst::Object(filter, None, span),
            Some(count),
        ));
    }
    if matches_surface(&all_words, IT_OR_THEM_WITH_PREFIX_PATTERN)
        && let Some((counter_constraint, consumed)) =
            parse_filter_counter_constraint_words(&all_words[2..])
        && consumed == all_words.len().saturating_sub(2)
    {
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
        filter.with_counter = Some(counter_constraint);
        return Ok(wrap_target_count(
            TargetAst::Object(filter, None, span),
            target_count,
        ));
    }
    if matches_surface(&all_words, ALL_REFERENCED_WITH_THAT_NAME_PATTERN) {
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::ChosenName.bind(),
            TaggedOpbjectRelation::SameNameAsTagged,
        );
        return Ok(wrap_target_count(
            TargetAst::Object(filter, None, span),
            target_count,
        ));
    }
    if matches_surface(&all_words, TAGGED_OBJECT_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span),
            target_count,
        ));
    }
    if matches_surface(&all_words, REST_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::Rest.bind(), span),
            target_count,
        ));
    }

    let remaining_words: Vec<&str> = all_words
        .iter()
        .copied()
        .filter(|word| !is_article(word))
        .collect();
    if let Some(chosen) = parse_chosen_object_target(tokens) {
        let filter_tokens = chosen.filter_tokens;
        let filter_words = crate::lexer::token_word_refs(filter_tokens);
        let mut filter = if matches_surface(&filter_words, CARDS_TARGET_SHORTHAND_PATTERN) {
            ObjectFilter::default()
        } else {
            parse_object_filter(filter_tokens, false)?
        };
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::ChosenObjects.bind(),
            TaggedOpbjectRelation::IsTaggedObject,
        );
        crate::object_filters::preserve_chosen_object_reference_noun(&mut filter, tokens);
        // "the chosen creatures" names the whole accumulated chosen set; keep
        // the authored plural so the reference is not read as one object.
        if filter_words.first().is_some_and(|word| {
            matches!(
                *word,
                "creatures"
                    | "permanents"
                    | "cards"
                    | "artifacts"
                    | "enchantments"
                    | "lands"
                    | "planeswalkers"
                    | "tokens"
                    | "objects"
                    | "spells"
            )
        }) {
            filter.set_plural_object_noun_surface(true);
        }
        return Ok(wrap_target_count(
            TargetAst::Object(filter, None, None),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, EQUIPPED_OBJECT_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::Equipped.bind(), span),
            target_count,
        ));
    }
    if let Some(enchanted) = parse_enchanted_object_target_kind(&remaining_words) {
        if matches!(
            enchanted,
            EnchantedObjectTargetKind::Creature | EnchantedObjectTargetKind::CreatureCard
        ) {
            let mut filter =
                ObjectFilter::tagged(crate::tag::CompilerReferenceTag::Enchanted.bind());
            filter.card_types.push(CardType::Creature);
            if enchanted == EnchantedObjectTargetKind::CreatureCard {
                filter.set_explicit_card_noun(true);
                filter.set_explicit_card_type_noun(Some(CardType::Creature));
            }
            return Ok(wrap_target_count(
                TargetAst::Object(filter, None, span),
                target_count,
            ));
        }
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::Enchanted.bind(), span),
            target_count,
        ));
    }
    if matches_surface(
        &remaining_words,
        CREATURE_TAPPED_FOR_THIS_SPELL_COST_PATTERN,
    ) {
        // Cost payment identifies this permanent, not later incarnations of its card.
        let mut filter =
            ObjectFilter::exact_tagged(crate::tag::CompilerReferenceTag::TapCost0.bind());
        filter.set_additional_cost_object_surface(Some(
            ironsmith_core::AdditionalCostObjectSurface::new(
                ironsmith_core::AdditionalCostObjectAction::TappedForSpellCost,
                ironsmith_core::SacrificedObjectKind::Creature,
            ),
        ));
        return Ok(wrap_target_count(
            TargetAst::Object(filter, None, span),
            target_count,
        ));
    }

    let target_count = target_head.prefix.count;
    let idx = target_head.prefix.consumed;
    let other = target_head.prefix.other;
    let explicit_target = target_head.prefix.explicit_target_span.is_some();
    let saw_top_prefix = target_head.prefix.top.is_some();

    let words_all = crate::lexer::token_word_refs(&tokens[idx..]);
    if matches_surface(&words_all, ANY_TARGET_PATTERN) {
        return Ok(wrap_target_count(TargetAst::AnyTarget(span), target_count));
    }
    if matches_surface(&words_all, ANY_OTHER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::AnyOtherTarget(span),
            target_count,
        ));
    }

    let remaining = &tokens[idx..];
    let remaining_words: Vec<&str> = crate::lexer::token_word_refs(remaining)
        .into_iter()
        .filter(|word| !is_article(word))
        .collect();
    let target_span = if explicit_target { span } else { None };

    if remaining_words.is_empty() && explicit_target {
        return Ok(wrap_target_count(
            if other {
                TargetAst::AnyOtherTarget(span)
            } else {
                TargetAst::AnyTarget(span)
            },
            target_count,
        ));
    }
    if other && matches_surface(&remaining_words, TARGET_OR_TARGETS_WORD_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::AnyOtherTarget(span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, TARGET_OR_TARGETS_WORD_PATTERN) {
        return Ok(wrap_target_count(TargetAst::AnyTarget(span), target_count));
    }
    // "up to one nonplayer target": any target except a player — a
    // creature, planeswalker, or battle (CR 115.4).
    if matches!(remaining_words.as_slice(), ["nonplayer", "target" | "targets"]) {
        let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        filter.card_types = vec![CardType::Creature, CardType::Planeswalker, CardType::Battle];
        crate::word_claims::claim_tokens(remaining);
        return Ok(wrap_target_count(
            TargetAst::Object(filter, span, None),
            target_count,
        ));
    }

    let bare_top_library_shorthand = saw_top_prefix
        && !remaining_words
            .iter()
            .any(|word| matches_surface_word(word, LIBRARY_WORD_PATTERN))
        && (matches_surface(&remaining_words, TOP_CARD_TARGET_SHORTHAND_PATTERN)
            || (target_count.is_some()
                && matches_surface(&remaining_words, CARDS_TARGET_SHORTHAND_PATTERN)));
    if bare_top_library_shorthand {
        let mut filter = ObjectFilter::default().in_zone(Zone::Library);
        filter.owner = Some(PlayerFilter::You);
        return Ok(wrap_target_count(
            TargetAst::Object(filter, target_span, None),
            target_count,
        ));
    }

    if crate::word_primitives::parse_sequence_complete(
        &remaining_words,
        &["player", "who", "lost", "life", "this", "turn"],
    ) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::lost_life_this_turn(PlayerFilter::Any),
                target_span,
            ),
            target_count,
        ));
    }

    // "target player who attacked this turn" (Fire and Brimstone): only
    // creatures attack (CR 508.1a), so this is the attacked-with-a-creature
    // turn history; the qualifier is a target-legality fact (CR 115.1).
    if crate::word_primitives::parse_any_sequence_complete(
        &remaining_words,
        &[
            &["player", "who", "attacked", "this", "turn"],
            &["player", "who", "attacked", "with", "a", "creature", "this", "turn"],
        ],
    ) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::TurnHistory(
                    ironsmith_core::PlayerTurnHistoryFilter::AttackedWithCreature,
                ),
                target_span,
            ),
            target_count,
        ));
    }

    // "target player dealt damage by this creature this turn" (Wicked Akuba):
    // this exact source dealt that player positive damage this turn.
    if let Some(source_words) = remaining_words
        .strip_prefix(&["player", "dealt", "damage", "by"][..])
        .or_else(|| {
            remaining_words.strip_prefix(&["player", "who", "was", "dealt", "damage", "by"][..])
        })
        .and_then(|rest| rest.strip_suffix(&["this", "turn"][..]))
        && crate::util::is_source_reference_words(source_words)
    {
        // The whole damage-history player phrase matched above.
        crate::word_claims::claim_words(&remaining_words);
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::was_dealt_damage_by_source_this_turn(PlayerFilter::Any),
                target_span,
            ),
            target_count,
        ));
    }

    // "target opponent previously dealt damage by it" (Diseased Vermin): a
    // player this object has dealt damage to earlier this game, object-
    // instance relative (CR 400.7).
    if let [noun @ ("opponent" | "player"), "previously", "dealt", "damage", "by", source_words @ ..] =
        remaining_words.as_slice()
        && (source_words == ["it"] || crate::util::is_source_reference_words(source_words))
    {
        let base = if *noun == "opponent" {
            PlayerFilter::Opponent
        } else {
            PlayerFilter::Any
        };
        crate::word_claims::claim_words(&remaining_words);
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::WasDealtDamageBySourceThisGame {
                    base: Box::new(base),
                    this_turn: false,
                },
                target_span,
            ),
            target_count,
        ));
    }

    // "target player who was dealt combat damage by this creature this turn".
    // A restriction sentence ("... this turn can't cast ...") has already
    // consumed the trailing turn window before the subject reaches here.
    if let Some(source_words) = remaining_words
        .strip_prefix(&["player", "who", "was", "dealt", "combat", "damage", "by"][..])
        .map(|rest| rest.strip_suffix(&["this", "turn"][..]).unwrap_or(rest))
        && crate::util::is_source_reference_words(source_words)
    {
        let sources = crate::util::source_reference_surface_for_words(source_words)
            .map(ObjectFilter::source_with_surface)
            .unwrap_or_else(ObjectFilter::source);
        // The whole relative clause read into the combat-damage player filter.
        crate::word_claims::claim_words(&remaining_words);
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
                    base: Box::new(PlayerFilter::Any),
                    sources: Box::new(sources),
                    minimum: 1,
                },
                target_span,
            ),
            target_count,
        ));
    }

    if let Some(filter) = reference_shapes::parse_hand_advantage_player(&remaining_words) {
        return Ok(wrap_target_count(
            TargetAst::Player(filter, target_span),
            target_count,
        ));
    }

    if let Some(filter) = reference_shapes::parse_life_advantage_player(&remaining_words) {
        return Ok(wrap_target_count(
            TargetAst::Player(filter, target_span),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, PLAYER_ON_YOUR_TEAM_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::You, target_span),
            target_count,
        ));
    }
    if let Some(filter) = explicit_player_exclusion(&remaining_words) {
        return Ok(wrap_target_count(
            TargetAst::Player(filter, target_span),
            target_count,
        ));
    }
    if other && matches_surface(&remaining_words, ANY_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                contextual_other_player_filter(PlayerFilter::Any),
                target_span,
            ),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, ANY_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::Any, target_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, ENCHANTED_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::TaggedPlayer(
                    (crate::tag::CompilerReferenceTag::Enchanted.bind()).into(),
                ),
                target_span,
            ),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, THAT_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::target_player(), target_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, CHOSEN_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::ChosenPlayer, target_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, THAT_OPPONENT_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::target_opponent(), target_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, DEFENDING_PLAYER_EDGE_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::Defending, target_span),
            target_count,
        ));
    }
    let second_word_is_object_head = remaining_words.get(1).is_some_and(|word| {
        let normalized = strip_possessive_suffix(word);
        leaf::parse_leaf_object_reference_head_complete(normalized).is_ok()
    });
    // "that spell or ability's controller" (Retromancer): the controller of
    // the triggering spell or ability, the same player the subject form
    // binds (`SubjectAst::TriggeringSourceController`). In a becomes-target
    // trigger the triggering object is the targeted permanent, not the
    // targeting stack object.
    if crate::word_primitives::parse_any_sequence_complete(
        &remaining_words,
        &[
            &["that", "spell", "or", "ability's", "controller"],
            &["that", "spell", "or", "ability", "s", "controller"],
            &["that", "spell", "or", "abilitys", "controller"],
        ],
    ) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::TriggeringSource.bind(),
                )),
                None,
            ),
            target_count,
        ));
    }
    if remaining_words.len() >= 3
        && matches_surface_word(remaining_words[0], THAT_OR_THE_WORD_PATTERN)
        && second_word_is_object_head
        && matches_surface_word(remaining_words[2], CONTROLLER_OR_OWNER_PLURAL_WORD_PATTERN)
    {
        // "that land's controller": the referenced object's noun.
        crate::word_claims::claim_word(remaining_words[1]);
        let player = tagged_it_owner_or_controller_player_filter(remaining_words[2]);
        return Ok(wrap_target_count(
            // The referenced object may have been targeted earlier, but its
            // controller/owner is an ordinary resolution-time reference. The
            // possessive phrase does not create another target requirement.
            TargetAst::Player(player, None),
            target_count,
        ));
    }
    if remaining_words.len() >= 5
        && matches_surface_word(remaining_words[0], THAT_WORD_PATTERN)
        && second_word_is_object_head
        && matches_surface_word(remaining_words[2], OR_WORD_PATTERN)
        && is_demonstrative_object_head(remaining_words[3])
        && matches_surface_word(remaining_words[4], CONTROLLER_OR_OWNER_PLURAL_WORD_PATTERN)
    {
        crate::word_claims::claim_words(&[remaining_words[1], remaining_words[3]]);
        let player = tagged_it_owner_or_controller_player_filter(remaining_words[4]);
        return Ok(wrap_target_count(
            TargetAst::Player(player, None),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, ITS_OR_THEIR_CONTROLLER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                )),
                None,
            ),
            target_count,
        ));
    }
    if remaining_words.len() >= 2 {
        let object_head = strip_possessive_suffix(remaining_words[0]);
        if matches!(
            remaining_words[1],
            "controller" | "controllers" | "owner" | "owners"
        ) && leaf::parse_leaf_object_reference_head_complete(object_head).is_ok()
        {
            crate::word_claims::claim_words(&remaining_words[..2]);
            let player = tagged_it_owner_or_controller_player_filter(remaining_words[1]);
            return Ok(wrap_target_count(
                TargetAst::Player(player, None),
                target_count,
            ));
        }
    }
    // "enchanted artifact's controller" — the attachment host's controller,
    // resolved through the source's attachment at runtime.
    if remaining_words.len() == 3
        && matches!(remaining_words[0], "enchanted" | "equipped")
        && matches!(remaining_words[2], "controller" | "owner")
        && leaf::parse_leaf_object_reference_head_complete(strip_possessive_suffix(
            remaining_words[1],
        ))
        .is_ok()
    {
        crate::word_claims::claim_words(&remaining_words[..3]);
        let object_ref = crate::filter::ObjectRef::tagged(remaining_words[0]);
        let player = if remaining_words[2] == "controller" {
            PlayerFilter::ControllerOf(object_ref)
        } else {
            PlayerFilter::OwnerOf(object_ref)
        };
        return Ok(wrap_target_count(
            TargetAst::Player(player, None),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, ITS_OR_THEIR_OWNER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                )),
                None,
            ),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, YOU_OR_YOUR_PREFIX_PATTERN) && remaining_words.len() == 1 {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::You, target_span),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, ONE_OF_YOUR_OPPONENTS_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                if other {
                    contextual_other_player_filter(PlayerFilter::Opponent)
                } else {
                    PlayerFilter::Opponent
                },
                target_span,
            ),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, OPPONENT_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(
                if other {
                    contextual_other_player_filter(PlayerFilter::Opponent)
                } else {
                    PlayerFilter::Opponent
                },
                target_span,
            ),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, SPELL_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Spell(target_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, TRIGGERING_SPELL_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::Triggering.bind(), span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, TRIGGERING_SPELL_OR_ABILITY_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::TriggeringSource.bind(),
                span,
            ),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, IT_OR_THEM_WITH_PREFIX_PATTERN)
        && let Some((counter_constraint, consumed)) =
            parse_filter_counter_constraint_words(&remaining_words[2..])
        && consumed == remaining_words.len().saturating_sub(2)
    {
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
        filter.with_counter = Some(counter_constraint);
        return Ok(wrap_target_count(
            TargetAst::Object(filter, target_span, span),
            target_count,
        ));
    }

    if matches!(remaining_words.as_slice(),
        ["this", "card" | "creature" | "permanent", "from",
            "its" | "his" | "her" | "their", "owner" | "owners" | "owner's", "graveyard"]
    ) {
        // The source's graveyard owner is independent of the player who will
        // receive it. Retain the exact source-zone restriction through delayed
        // registration and never let the actor supply a replacement owner.
        if crate::util::trim_edge_punctuation_tokens(remaining).iter()
            .any(|token| token.as_word().is_none())
        {
            return Err(CardTextError::ParseError("unsupported token in source-owned graveyard reference".into()));
        }
        // A card in a graveyard is always in its owner's graveyard (CR 400.3),
        // so the zone alone retains the owner restriction.
        let mut source_filter = ObjectFilter::source().in_zone(Zone::Graveyard);
        if let Some(surface) = source_reference_surface_for_words(&remaining_words[..2])
            .or_else(|| this_source_surface_for_words(&remaining_words[..2]))
        {
            source_filter = source_filter.with_source_surface(surface);
        }
        return Ok(wrap_target_count(
            TargetAst::Object(source_filter, target_span, None), target_count,
        ));
    }
    if reference_shapes::is_source_from_your_graveyard(&remaining_words) {
        let mut source_filter = ObjectFilter::source().in_zone(Zone::Graveyard);
        source_filter.owner = Some(PlayerFilter::You);
        // The exact "this <noun> from your graveyard": the origin and its
        // owner are the zone and owner set here.
        if let [this @ ("this" | "thiss"), noun @ ("card" | "creature" | "permanent"), origin @ ..] =
            remaining_words.as_slice()
            && origin == ["from", "your", "graveyard"]
        {
            crate::word_claims::claim_words(&[*this, *noun]);
            crate::word_claims::claim_words(origin);
        }
        if let Some(surface) = source_reference_surface_for_words(&remaining_words)
            .or_else(|| this_source_surface_for_words(&remaining_words))
        {
            source_filter = source_filter.with_source_surface(surface);
        }
        return Ok(wrap_target_count(
            TargetAst::Object(source_filter, target_span, None),
            target_count,
        ));
    }
    if reference_shapes::is_source_from_exile(&remaining_words) {
        let mut source_filter = ObjectFilter::source().in_zone(Zone::Exile);
        // The exact "this <noun> from exile": the origin is the zone set here.
        if let [this @ ("this" | "thiss"), noun @ ("card" | "creature" | "permanent" | "source"), origin @ ..] =
            remaining_words.as_slice()
            && origin == ["from", "exile"]
        {
            crate::word_claims::claim_words(&[*this, *noun]);
            crate::word_claims::claim_words(origin);
        }
        if let Some(surface) = source_reference_surface_for_words(&remaining_words)
            .or_else(|| this_source_surface_for_words(&remaining_words))
        {
            source_filter = source_filter.with_source_surface(surface);
        }
        return Ok(wrap_target_count(
            TargetAst::Object(source_filter, target_span, None),
            target_count,
        ));
    }
    if let Some(surface) = source_reference_surface_for_words(&remaining_words)
        .or_else(|| this_source_surface_for_words(&remaining_words))
    {
        let source_span = target_span.or(span);
        let _ = surface;
        return Ok(wrap_target_count(
            TargetAst::Source(source_span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, SOURCE_PT_REFERENCE_PREFIX_PATTERN)
        || matches_surface(&remaining_words, SOURCE_PT_REFERENCE_TARGET_PATTERN)
    {
        let source_span = target_span.or(span);
        return Ok(wrap_target_count(
            TargetAst::Source(source_span),
            target_count,
        ));
    }

    if matches_surface(&remaining_words, IT_INSTEAD_THIS_WAY_PREFIX_PATTERN)
        && remaining_words
            .iter()
            .skip(1)
            .all(|word| matches_surface_word(word, INSTEAD_THIS_WAY_WORD_PATTERN))
    {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, TOKEN_CREATED_THIS_WAY_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, ITSELF_TARGET_PATTERN) {
        return Ok(wrap_target_count(TargetAst::Source(span), target_count));
    }
    if matches_surface(&remaining_words, HIM_OR_HER_TARGET_PATTERN) {
        return Ok(wrap_target_count(TargetAst::Source(span), target_count));
    }
    if matches_surface(&remaining_words, THEM_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span),
            target_count,
        ));
    }
    if matches_surface(&remaining_words, THAT_PLAYER_TARGET_PATTERN) {
        return Ok(wrap_target_count(
            TargetAst::Player(PlayerFilter::target_player(), target_span),
            target_count,
        ));
    }

    let attacking_you_or_your_planeswalker = [
        &[
            "creature",
            "thats",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "control",
        ][..],
        &[
            "creature",
            "thats",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "controls",
        ][..],
        &[
            "creature",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "control",
        ][..],
        &[
            "creature",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "controls",
        ][..],
        &[
            "creature",
            "that",
            "is",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "control",
        ][..],
        &[
            "creature",
            "that",
            "is",
            "attacking",
            "you",
            "or",
            "planeswalker",
            "you",
            "controls",
        ][..],
    ]
    .iter()
    .any(|expected| primitives::parse_word_sequence_complete(&remaining_words, expected).is_some());
    if attacking_you_or_your_planeswalker {
        let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        filter.card_types.push(CardType::Creature);
        filter.attacking = true;
        filter.controller = Some(PlayerFilter::Opponent);
        return Ok(wrap_target_count(
            TargetAst::Object(filter, target_span, None),
            target_count,
        ));
    }

    if matches!(remaining_words.as_slice(),
        ["that", "player", "or", "a", "planeswalker", "that", "player", "controls"]
        | ["that", "player", "or", "planeswalker", "that", "player", "controls"]
        | ["that", "player", "or", "a", "planeswalker", "they", "control"]
        | ["that", "player", "or", "planeswalker", "they", "control"])
    {
        // The whole phrase (articles aside) matched word for word.
        crate::word_claims::claim_tokens(remaining);
        let filter = ObjectFilter::default().in_zone(Zone::Battlefield)
            .with_type(CardType::Planeswalker).controlled_by(PlayerFilter::IteratedPlayer);
        return Ok(wrap_target_count(TargetAst::ObjectOrPlayer(
            filter, PlayerFilter::IteratedPlayer, target_span,
        ), target_count));
    }

    let opponent_or_planeswalker = [
        &["opponent", "or", "planeswalker"][..],
        &["opponents", "or", "planeswalkers"][..],
        &["planeswalker", "or", "opponent"][..],
        &["planeswalkers", "or", "opponents"][..],
    ]
    .iter()
    .any(|expected| primitives::parse_word_sequence_complete(&remaining_words, expected).is_some());
    if opponent_or_planeswalker {
        // Matched completely above (articles aside).
        crate::word_claims::claim_tokens(remaining);
        return Ok(wrap_target_count(
            TargetAst::PlayerOrPlaneswalker(PlayerFilter::Opponent, target_span),
            target_count,
        ));
    }

    let prior_player_or_planeswalker = matches!(
        parse_target_union_shape(&remaining_words),
        Some(TargetUnionShape::PriorPlayerOrPlaneswalker)
    );
    if prior_player_or_planeswalker {
        return Ok(wrap_target_count(
            TargetAst::PlayerOrPlaneswalker(
                PlayerFilter::TargetPlayerOrControllerOfTarget,
                target_span,
            ),
            target_count,
        ));
    }

    let player_or_planeswalker_its_attacking = matches!(
        parse_target_union_shape(&remaining_words),
        Some(TargetUnionShape::AttackedPlayerOrPlaneswalker)
    );
    if player_or_planeswalker_its_attacking {
        return Ok(wrap_target_count(
            TargetAst::AttackedPlayerOrPlaneswalker(target_span),
            target_count,
        ));
    }

    let player_or_planeswalker = [
        &["player", "or", "planeswalker"][..],
        &["players", "or", "planeswalkers"][..],
        &["planeswalker", "or", "player"][..],
        &["planeswalkers", "or", "players"][..],
    ]
    .iter()
    .any(|expected| primitives::parse_word_sequence_complete(&remaining_words, expected).is_some());
    if player_or_planeswalker {
        return Ok(wrap_target_count(
            TargetAst::PlayerOrPlaneswalker(PlayerFilter::Any, target_span),
            target_count,
        ));
    }

    if let Some(union) = parse_object_or_player_union_target(remaining) {
        // Once the mixed domain is recognized, every object-arm token must
        // validate. Falling through on a malformed qualifier can otherwise
        // reinterpret only a shorter player/object prefix.
        let mut filter = if remaining.first().is_some_and(|token| {
            token.is_any_word(&["player", "players", "opponent", "opponents"])
        }) {
            crate::grammar::filters::parse_complete_mixed_target_object_filter(
                union.object_tokens, other,
            )?
        } else {
            parse_object_filter(union.object_tokens, other)?
        };
        filter.other = other;
        let player_filter = match union.player_kind {
            TrailingPlayerTargetKind::Any => PlayerFilter::Any,
            TrailingPlayerTargetKind::Opponent => PlayerFilter::Opponent,
        };
        // The player arm and its connective; the object arm read itself.
        crate::object_filters::claim_outside(remaining, union.object_tokens);
        // "spell or ability that targets only a single permanent or player"
        // (Radiant Performer): the trailing player arm belongs to the
        // targets-only clause of a stack-object selector, not to the target.
        if filter.targets_only_object.is_some() && filter.targets_only_player.is_none() {
            filter.targets_only_player = Some(player_filter);
            filter.targets_only_any_of = true;
            let object_words = crate::lexer::token_word_refs(union.object_tokens);
            if object_words
                .word_windows(3)
                .any(|window| window == ["spell", "or", "ability"])
            {
                filter.zone = Some(Zone::Stack);
                filter.stack_kind = Some(crate::filter::StackObjectKind::SpellOrAbility);
                filter.has_mana_cost = false;
            }
            return Ok(wrap_target_count(
                TargetAst::Object(filter, target_span, None),
                target_count,
            ));
        }
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, player_filter, target_span),
            target_count,
        ));
    }

    if matches!(
        parse_target_union_shape(&remaining_words),
        Some(TargetUnionShape::BattleOrOpponent)
    ) {
        let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        filter.card_types.push(CardType::Battle);
        filter.other = other;
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, PlayerFilter::Opponent, target_span),
            target_count,
        ));
    }

    let creature_or_player = matches!(
        parse_target_union_shape(&remaining_words),
        Some(TargetUnionShape::CreatureOrPlayer)
    );
    if creature_or_player {
        let mut filter = ObjectFilter::creature();
        filter.other = other;
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, PlayerFilter::Any, target_span),
            target_count,
        ));
    }

    if matches!(
        parse_target_union_shape(&remaining_words),
        Some(TargetUnionShape::PermanentOrPlayer)
    ) {
        let mut filter = ObjectFilter::permanent();
        filter.other = other;
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, PlayerFilter::Any, target_span),
            target_count,
        ));
    }

    let mixed_object_player_target =
        matches_surface(&remaining_words, MIXED_PLAYER_PLANESWALKER_TOKEN_PATTERN);
    // "target creature token, player, or planeswalker" (Coalborn Entity): one
    // target drawn from three domains. The object arm is the union of
    // creature tokens and planeswalkers on the battlefield.
    if mixed_object_player_target
        && primitives::parse_word_sequence_complete(
            &remaining_words,
            &["creature", "token", "player", "or", "planeswalker"],
        )
        .is_some()
    {
        let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        filter.any_of = vec![
            ObjectFilter::creature().token(),
            ObjectFilter::default().with_type(CardType::Planeswalker),
        ];
        filter.other = other;
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, PlayerFilter::Any, target_span),
            target_count,
        ));
    }
    if mixed_object_player_target {
        return Err(CardTextError::ParseError(format!(
            "unsupported creature-token/player/planeswalker target phrase (clause: '{}')",
            remaining_words.join(" ")
        )));
    }

    // "two target creatures you control that share a creature type" (Secret
    // Tunnel) constrains the chosen set, not each candidate.
    let shared_creature_type_words = ["that", "share", "a", "creature", "type"];
    let remaining_word_count = TokenWordView::new(remaining).len();
    let shared_type_storage: Vec<OwnedLexToken>;
    let (remaining, target_set_shared_creature_type) = if remaining_word_count
        > shared_creature_type_words.len()
        && crate::word_primitives::parse_sequence_suffix(
            &TokenWordView::new(remaining).to_word_refs(),
            &shared_creature_type_words,
        ) {
        let view = TokenWordView::new(remaining);
        let cut = view
            .token_start_indices()
            .get(remaining_word_count - shared_creature_type_words.len())
            .copied()
            .unwrap_or(remaining.len());
        (&remaining[..cut], true)
    } else if let Some(phrase_start) = TokenWordView::new(remaining)
        .to_word_refs()
        .windows(shared_creature_type_words.len() + 1)
        .position(|window| {
            window[..shared_creature_type_words.len()] == shared_creature_type_words
                && window[shared_creature_type_words.len()] == "from"
        })
        .filter(|start| *start > 0)
    {
        // "two target creature cards that share a creature type from your
        // graveyard" (Unbury, Raise the Draugr): the set constraint sits
        // before the zone phrase, which stays with the candidate filter.
        let view = TokenWordView::new(remaining);
        let starts = view.token_start_indices();
        let cut_start = starts[phrase_start];
        let cut_end = starts
            .get(phrase_start + shared_creature_type_words.len())
            .copied()
            .unwrap_or(remaining.len());
        crate::word_claims::claim_tokens(&remaining[cut_start..cut_end]);
        shared_type_storage = remaining[..cut_start]
            .iter()
            .chain(&remaining[cut_end..])
            .cloned()
            .collect();
        (shared_type_storage.as_slice(), true)
    } else {
        (remaining, false)
    };
    // "any number of target creatures with equal toughness" (V.A.T.S.):
    // the chosen set shares one value of the characteristic.
    let (remaining, target_set_equal_metric) = {
        let view = TokenWordView::new(remaining);
        let words = view.to_word_refs();
        let suffix = match words.as_slice() {
            [.., "with", "equal", "toughness"] => {
                Some((3, ironsmith_core::ChoiceAggregateMetric::Toughness))
            }
            [.., "with", "equal", "power"] => Some((3, ironsmith_core::ChoiceAggregateMetric::Power)),
            [.., "with", "equal", "mana", "value"] => {
                Some((4, ironsmith_core::ChoiceAggregateMetric::ManaValue))
            }
            _ => None,
        };
        match suffix {
            Some((len, metric)) if words.len() > len => {
                let cut = view
                    .token_start_indices()
                    .get(words.len() - len)
                    .copied()
                    .unwrap_or(remaining.len());
                // "with equal toughness": the target set's shared metric.
                crate::word_claims::claim_tokens(&remaining[cut..]);
                (&remaining[..cut], Some(metric))
            }
            _ => (remaining, None),
        }
    };
    let controller_set = parse_target_controller_set_suffix(remaining);
    let target_set_same_controller = matches!(
        controller_set.constraint,
        TargetControllerSetConstraint::SameController
    );
    let target_set_different_controllers = matches!(
        controller_set.constraint,
        TargetControllerSetConstraint::DifferentControllers
    );
    let remaining = controller_set.core_tokens.as_slice();
    if target_count.is_none_or(|count| count.is_single())
        && let Some(for_each) = parse_target_for_each_suffix(remaining)
        && let Some((count_value, used_words)) =
            parse_for_each_count_value_words(&for_each.count_words)
        && used_words == for_each.count_words.len()
    {
        let object_tokens = for_each.object_tokens;
        if !object_tokens.is_empty() {
            let mut filter = parse_object_filter(object_tokens, other)?;
            filter.target_set_same_controller = target_set_same_controller;
            filter.target_set_different_controllers = target_set_different_controllers;
            return Ok(TargetAst::WithCountValue(
                Box::new(TargetAst::Object(filter, target_span, None)),
                ChoiceCount::dynamic_x(),
                count_value,
            ));
        }
    }

    // "up to two target Swamps each become ...", "creature cards each with
    // mana value 3 or less": a non-leading `each` that ends the phrase or
    // precedes its `with` qualifier distributes the instruction over every
    // selected object, which is how each target is acted on anyway. It is
    // read here, not by the object filter.
    let distributive_each = |index: usize| {
        index > 0
            && remaining[index].as_word() == Some("each")
            && remaining
                .get(index + 1)
                .is_none_or(|next| next.as_word() == Some("with"))
    };
    // The distributed qualifier keeps its authored "each" as filter surface
    // ("artifact and/or non-Aura enchantment cards each with mana value X or
    // less", Dance of the Manse).
    let distributes_mana_value = (0..remaining.len()).any(|index| {
        distributive_each(index)
            && TokenWordView::new(&remaining[index + 1..])
                .to_word_refs()
                .starts_with(&["with", "mana", "value"])
    });
    let without_distributive_each: Vec<OwnedLexToken>;
    let remaining = if (0..remaining.len()).any(distributive_each) {
        let mut kept = Vec::with_capacity(remaining.len());
        for (index, token) in remaining.iter().enumerate() {
            if distributive_each(index) {
                crate::word_claims::claim_tokens(std::slice::from_ref(token));
            } else {
                kept.push(token.clone());
            }
        }
        without_distributive_each = kept;
        without_distributive_each.as_slice()
    } else {
        remaining
    };

    // "counter each spell you don't control" (Counterflux), "blocks each
    // attacking creature" (Blaze of Glory): a leading `each` is the set
    // quantifier of this untargeted selection, read here, not by the filter.
    let mut selection_owned: Vec<&OwnedLexToken> = Vec::new();
    if !explicit_target {
        selection_owned.extend(remaining.first().filter(|token| token.matches_word("each")));
        // "attach this Aura to a land of their choice" (Kudzu, Steam Vines):
        // an untargeted selection is already made by the acting player, whom
        // the caller binds as chooser, so "of their choice" restates it. A
        // target's chooser is the ability's controller instead (Death Match),
        // which this does not cover.
        if let Some(choice) =
            crate::grammar::choices::parse_possessive_object_choice_tokens(remaining)
            && choice.actor
                == crate::grammar::choices::PossessiveObjectChoiceActor::SubjectPlayer
        {
            selection_owned.extend(remaining.iter().filter(|token| {
                !choice.object_tokens.iter().any(|kept| kept.span == token.span)
            }));
        }
        // "each player gains control of each permanent for which they were
        // chosen" (Scrambleverse): the per-player pairing with the preceding
        // per-object random choice. Normalization folds that pair into one
        // loop (`fold_per_object_random_player_control_changes`), which needs
        // this selection to stay the bare domain filter.
        let pairing = ["for", "which", "they", "were", "chosen"];
        let view = TokenWordView::new(remaining);
        let words = view.to_word_refs();
        if words.len() > pairing.len() && words.ends_with(&pairing) {
            if let Some(start) = view.token_start_indices().get(words.len() - pairing.len()) {
                selection_owned.extend(&remaining[*start..]);
            }
        }
    }
    let mut filter = crate::word_claims::with_caller_owned(selection_owned, || {
        parse_object_filter(remaining, other)
    })?;
    if distributes_mana_value && filter.mana_value.is_some() {
        filter.set_distributive_each_qualifier_surface(true);
    }
    // "target enchanted permanent" (Venomous Vines, Cut the Earthly Bond):
    // a targeted object described as enchanted is any permanent with an Aura
    // attached, not the object this source enchants.
    if explicit_target {
        attachment_state_as_attached_object(&mut filter);
    }
    // Definite combat-role noun phrases identify the concrete participant in
    // the triggering block relationship, not an independently chosen live
    // combat participant.
    if crate::word_primitives::parse_sequence_prefix(&token_words, &["the", "blocking"])
        && filter.blocking
    {
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::Blocking.bind(),
            TaggedOpbjectRelation::IsTaggedObject,
        );
        // The definite noun identifies the recorded participant even after
        // that same incarnation leaves combat. Bare "blocking creatures"
        // retain the current-role restriction.
        filter.blocking = false;
        if !explicit_target && token_words == ["the", "blocking", "creature"] {
            // CR608.2k: this complete definite phrase denotes the exact
            // event participant, with no fresh live type qualification.
            // The pure tagged filter resolves to the plain blocker tag (the
            // runtime reference is unchanged); its source surface carries the
            // definite combat-role wording to the renderer as the existing
            // SourceReference hint, as "that creature" does.
            let mut participant = ObjectFilter::default().match_tagged(
                crate::tag::CompilerReferenceTag::Blocking.bind(),
                TaggedOpbjectRelation::IsTaggedObject,
            );
            participant.source_surface = Some(SourceReferenceSurface::ThisPermanentType(
                "the blocking creature".to_string(),
            ));
            return Ok(wrap_target_count(
                TargetAst::Object(participant, None, None),
                target_count,
            ));
        }
    } else if crate::word_primitives::parse_sequence_prefix(&token_words, &["the", "attacking"])
        && filter.attacking
    {
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::Blocked.bind(),
            TaggedOpbjectRelation::IsTaggedObject,
        );
    }
    apply_target_preparation_facts(
        &mut filter,
        parse_target_preparation_facts(remaining, explicit_target),
    );
    filter.target_set_same_controller = target_set_same_controller;
    filter.target_set_different_controllers = target_set_different_controllers;
    filter.target_set_shared_creature_type = target_set_shared_creature_type;
    filter.target_set_equal_metric = target_set_equal_metric;
    if let Some(constraint) = lift_total_mana_value_choice_constraint(remaining, &mut filter) {
        filter.target_set_aggregate_constraint = Some(Box::new(constraint));
    }
    if filter.with_counter.is_none()
        && remaining_words
            .first()
            .is_some_and(|word| matches_surface_word(word, IT_OR_THEM_WORD_PATTERN))
        && remaining_words
            .get(1)
            .is_some_and(|word| matches_surface_word(word, WITH_WORD_PATTERN))
        && let Some((counter_constraint, consumed)) =
            parse_filter_counter_constraint_words(&remaining_words[2..])
        && consumed == remaining_words.len().saturating_sub(2)
    {
        filter.with_counter = Some(counter_constraint);
    }
    let reference_span =
        if let Some(surface) = typed_demonstrative_reference_surface(remaining) {
            let words = TokenWordView::new(remaining).to_word_refs();
            // A bare demonstrative identifies the previous object even when
            // its characteristics change before this instruction resolves.
            // Keep qualified descriptions as filters, but do not turn the
            // noun in "that creature" into a fresh type requirement.
            if words.len() == 2 && crate::util::parse_card_type(words[1]).is_some() {
                filter.card_types.clear();
                filter.zone = None;
                // The noun names the antecedent's kind (kept as the surface).
                crate::word_claims::claim_tokens(remaining);
            }
            // A bare reference such as "that creature card" identifies the
            // earlier card in its own zone. The creature noun must not add
            // an implicit battlefield constraint to a hand/graveyard card.
            if filter.zone == Some(Zone::Battlefield)
                && words.len() >= 2
                && matches!(words.last(), Some(&"card" | &"cards"))
                && words[1..words.len() - 1]
                    .iter()
                    .all(|word| crate::util::parse_card_type(word).is_some()
                        || crate::util::parse_subtype_word(word).is_some())
            {
                filter.zone = None;
            }
            filter = filter.match_tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                TaggedOpbjectRelation::IsTaggedObject,
            );
            filter.source_surface = Some(surface);
            let span = token_slice_span(remaining);
            span
        } else if filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        }) {
            let mut idx = tokens.len();
            let mut found_span = None;
            while idx > 0 {
                idx -= 1;
                if token_matches_surface(&tokens[idx], IT_WORD_PATTERN) {
                    found_span = Some(tokens[idx].span());
                    break;
                }
            }
            found_span
        } else if !explicit_target
            && token_words
                .first()
                .is_some_and(|word| word.eq_ignore_ascii_case("the"))
        {
            // A definite description is a typed object reference even when it
            // carries enough qualifiers to identify one of several earlier
            // target declarations. Keep only its span here; reference resolution
            // owns the semantic binding and replaces it with the stable tag.
            token_slice_span(tokens)
        } else {
            None
        };
    let qualified_any_target_exclusion =
        crate::word_primitives::parse_sequence_prefix(&token_words, &["any", "target", "that"])
            && token_words
                .get(3)
                .is_some_and(|word| matches!(*word, "isnt" | "isn't"))
            && (!filter.excluded_subtypes.is_empty() || filter.noncommander);
    if qualified_any_target_exclusion {
        return Ok(wrap_target_count(
            TargetAst::ObjectOrPlayer(filter, PlayerFilter::Any, target_span.or(span)),
            target_count,
        ));
    }

    Ok(wrap_target_count(
        TargetAst::Object(filter, target_span, reference_span),
        target_count,
    ))
}

/// Rewrite `enchanted` / `equipped` adjectives on a newly selected object
/// ("target enchanted permanent", "all equipped creatures") from the
/// source-attachment reference to the attachment state: the object has an
/// Aura (or Equipment) attached to it.
pub(crate) fn attachment_state_as_attached_object(filter: &mut ObjectFilter) {
    for (tag, subtype) in [
        (
            crate::tag::CompilerReferenceTag::Enchanted,
            crate::types::Subtype::Aura,
        ),
        (
            crate::tag::CompilerReferenceTag::Equipped,
            crate::types::Subtype::Equipment,
        ),
    ] {
        let before = filter.tagged_constraints.len();
        filter.tagged_constraints.retain(|constraint| {
            !(constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == tag.as_str())
        });
        if filter.tagged_constraints.len() != before && filter.with_attached_object.is_none() {
            let mut attached = ObjectFilter::default();
            attached.subtypes.push(subtype);
            filter.with_attached_object = Some(Box::new(attached));
        }
    }
    for branch in &mut filter.any_of {
        attachment_state_as_attached_object(branch);
    }
}

/// A singular object noun with no article, count, or `target` marker, whose
/// head word is a card type, supertype, subtype, or the commander
/// designation ("planeswalker you control", "Snail you control",
/// "commander creature you control"). Plural heads are already admitted by
/// the bare-plural fallback above.
fn bare_singular_object_noun_head(tokens: &[OwnedLexToken]) -> bool {
    let Some(word) = tokens.first().map(OwnedLexToken::parser_text) else {
        return false;
    };
    if crate::word_primitives::strip_word_suffix(word, "s").is_some() {
        return false;
    }
    word == "commander"
        || crate::util::parse_card_type(word).is_some()
        || crate::util::parse_supertype_word(word).is_some()
        || parse_subtype_flexible(word).is_some()
}
