use super::*;
use crate::cards::builders::PredicateAst;
use crate::cards::builders::SourcePredicateAst;
use crate::grammar::activation_restrictions as restriction_grammar;
fn player_negated_restriction_subject(words: &[&str]) -> Option<PlayerFilter> {
    restriction_grammar::parse_player_negated_subject_words(words)
}

fn simple_negated_object_restriction(
    words: &[&str],
    filter: &ObjectFilter,
) -> Option<crate::effect::Restriction> {
    use crate::effect::Restriction;

    if matches!(words, ["have", "counters", "put", "on", "them" | "it"]) {
        crate::word_claims::claim_words(words);
        return Some(Restriction::have_counters_placed(filter.clone()));
    }

    // "[objects] can't have [kind] counters put on them/it" (Melira).
    if let [
        "have",
        counter_words @ ..,
        "counters",
        "put",
        "on",
        "them" | "it",
    ] = words
        && !counter_words.is_empty()
        && let Some(counter_type) =
            crate::grammar::filters::parse_counter_type_words(&words[1..=counter_words.len() + 1])
    {
        crate::word_claims::claim_words(words);
        return Some(Restriction::have_counter_type_placed(
            filter.clone(),
            counter_type,
        ));
    }

    // "[objects] can't become untapped" (Blossombind): every untap is
    // prohibited, not only the untap step's.
    if words == ["become", "untapped"] {
        return Some(Restriction::become_untapped(filter.clone()));
    }
    // "can't be equipped" (Goblin Brawler) / "can't be enchanted [by other
    // Auras]" (Anti-Magic Aura, Guardian Beast).
    let attachment_subtype = match words {
        ["be", "equipped"] => Some((crate::types::Subtype::Equipment, false)),
        ["be", "enchanted"] => Some((crate::types::Subtype::Aura, false)),
        ["be", "enchanted", "by", "other", "auras"] => Some((crate::types::Subtype::Aura, true)),
        _ => None,
    };
    if let Some((subtype, other)) = attachment_subtype {
        let mut attachments = ObjectFilter::default().with_subtype(subtype);
        attachments.other = other;
        return Some(Restriction::be_attached_by(filter.clone(), attachments));
    }
    // "[objects] can't attack, block, or crew Vehicles" (Revoke Privileges).
    if words
        .iter()
        .copied()
        .filter(|word| *word != ",")
        .eq(["attack", "block", "or", "crew", "vehicles"])
    {
        return Some(Restriction::attack_block_or_crew(filter.clone()));
    }

    let kind = restriction_grammar::parse_simple_object_restriction_words(words)?;
    use restriction_grammar::SimpleObjectRestrictionKind;
    Some(match kind {
        SimpleObjectRestrictionKind::Attack => Restriction::attack(filter.clone()),
        SimpleObjectRestrictionKind::AttackAlone => Restriction::attack_alone(filter.clone()),
        SimpleObjectRestrictionKind::AttackOrBlock => Restriction::attack_or_block(filter.clone()),
        SimpleObjectRestrictionKind::AttackOrBlockAlone => {
            Restriction::attack_or_block_alone(filter.clone())
        }
        SimpleObjectRestrictionKind::Block => Restriction::block(filter.clone()),
        SimpleObjectRestrictionKind::BlockAlone => Restriction::block_alone(filter.clone()),
        SimpleObjectRestrictionKind::BeBlocked => Restriction::be_blocked(filter.clone()),
        SimpleObjectRestrictionKind::BeDestroyed => Restriction::be_destroyed(filter.clone()),
        SimpleObjectRestrictionKind::BeRegenerated => Restriction::be_regenerated(filter.clone()),
        SimpleObjectRestrictionKind::BeSacrificed => Restriction::be_sacrificed(filter.clone()),
        SimpleObjectRestrictionKind::BeCountered => Restriction::be_countered(filter.clone()),
        SimpleObjectRestrictionKind::Transform => Restriction::transform(filter.clone()),
        SimpleObjectRestrictionKind::PhaseOut => Restriction::phase_out(filter.clone()),
        SimpleObjectRestrictionKind::PhaseIn => Restriction::phase_in(filter.clone()),
        SimpleObjectRestrictionKind::BeTargeted => Restriction::be_targeted(filter.clone()),
        SimpleObjectRestrictionKind::EnterBattlefield => {
            Restriction::enter_battlefield(filter.clone())
        }
    })
}

/// "be the target of spells or abilities that can target only Walls" /
/// "be the target of spells that can target only Walls or of abilities that
/// can target only Walls" (Wall of Shadows): the restriction reads each
/// target requirement's own filter, whatever spell or ability holds it.
fn limited_requirement_target_restriction(
    tokens: &[OwnedLexToken],
    target_filter: &ObjectFilter,
) -> Result<Option<crate::effect::Restriction>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation(tokens);
    let words = crate::lexer::token_word_refs(&tokens);
    if words.len() != tokens.len() {
        return Ok(None);
    }
    let limit: &[&str] = &["that", "can", "target", "only"];
    let Some(rest) = words
        .strip_prefix(&["be", "the", "target", "of"][..])
        .or_else(|| words.strip_prefix(&["be", "the", "targets", "of"][..]))
    else {
        return Ok(None);
    };
    let offset = words.len() - rest.len();
    let scope_range = if let Some(after) = rest.strip_prefix(&["spells", "or", "abilities"][..])
        && after.starts_with(limit)
        && after.len() > limit.len()
    {
        let start = offset + 3 + limit.len();
        start..words.len()
    } else if let Some(after) = rest.strip_prefix(&["spells"][..])
        && after.starts_with(limit)
    {
        let scope_start = offset + 1 + limit.len();
        let tail = ["or", "of", "abilities", "that", "can", "target", "only"];
        let Some(split) = (scope_start + 1..words.len())
            .find(|index| words[*index..].starts_with(&tail[..]))
        else {
            return Ok(None);
        };
        let first = &words[scope_start..split];
        let second = &words[split + tail.len()..];
        if first.is_empty() || first != second {
            return Ok(None);
        }
        scope_start..split
    } else {
        return Ok(None);
    };
    let scope_start = scope_range.start;
    let scope_end = scope_range.end;
    let scope = parse_object_filter(&tokens[scope_range], false)?;
    if scope.subtypes.is_empty() && scope.card_types.is_empty() {
        return Ok(None);
    }
    // The frame before the scope and, for "spells that can target only X or
    // of abilities that can target only X", the second arm restating it.
    crate::word_claims::claim_words(&words[..scope_start]);
    crate::word_claims::claim_words(&words[scope_end..]);
    Ok(Some(crate::effect::Restriction::be_targeted_by_requirements_limited_to(
        target_filter.clone(),
        scope,
    )))
}

fn source_filtered_target_restriction(
    tokens: &[OwnedLexToken],
    target_filter: &ObjectFilter,
) -> Result<Option<crate::effect::Restriction>, CardTextError> {
    use restriction_grammar::TargetRestrictionEnvelope;

    let Some(envelope) = restriction_grammar::parse_target_restriction_envelope_tokens(tokens)
    else {
        return Ok(None);
    };
    let error = || {
        CardTextError::ParseError(format!(
            "unsupported source-filtered target restriction tail (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    };

    let source_filter = match envelope {
        TargetRestrictionEnvelope::SpellsOrAbilities => {
            return Ok(Some(crate::effect::Restriction::be_targeted(
                target_filter.clone(),
            )));
        }
        TargetRestrictionEnvelope::SourceAbility { full_source_tokens } => {
            let mut filter = parse_object_filter(&tokens[full_source_tokens], false)?;
            filter.zone = Some(crate::zone::Zone::Stack);
            filter.stack_kind = Some(crate::filter::StackObjectKind::Ability);
            filter
        }
        TargetRestrictionEnvelope::AbilitiesFrom { source_descriptor_tokens, source_controller } => {
            let mut filter = parse_object_filter(&tokens[source_descriptor_tokens], false)?;
            if let Some(opponents) = source_controller {
                filter.controller =
                    Some(if opponents { PlayerFilter::Opponent } else { PlayerFilter::You });
                let words = crate::lexer::parser_token_word_refs(tokens);
                let controller_words = if opponents { 3 } else { 2 };
                if let Some(start) = words.len().checked_sub(controller_words) {
                    crate::word_claims::claim_words(&words[start..]);
                }
            }
            // The targeting matcher separates the kind of the targeting
            // object from the current characteristics (or exact LKI) of its source.
            filter.zone = Some(crate::zone::Zone::Stack);
            filter.stack_kind = Some(crate::filter::StackObjectKind::Ability);
            filter
        }
        TargetRestrictionEnvelope::PairedControlledSources {
            spell_tokens,
            spell_noun,
            source_tokens,
            source_noun,
        } => {
            let without_noun = |range: std::ops::Range<usize>, noun| {
                range
                    .filter(|index| *index != noun)
                    .map(|index| tokens[index].clone())
                    .collect::<Vec<_>>()
            };
            let spell_filter = parse_object_filter(&without_noun(spell_tokens, spell_noun), false)?;
            let source_filter =
                parse_object_filter(&without_noun(source_tokens, source_noun), false)?;
            if spell_filter != source_filter {
                return Err(error());
            }
            // No stack-kind constraint: the authored ability qualifier refers
            // to its source, not to the controller of the ability on the stack.
            source_filter
        }
        TargetRestrictionEnvelope::ControlledSpellsOrAbilities { opponents, descriptors } => {
            let mut filter = if let Some(range) = descriptors {
                parse_object_filter(&tokens[range], false)?
            } else { ObjectFilter::default() };
            filter.zone = Some(crate::zone::Zone::Stack);
            filter.stack_kind = Some(crate::filter::StackObjectKind::SpellOrAbility);
            filter.controller = Some(if opponents { PlayerFilter::Opponent } else { PlayerFilter::You });
            // The trailing "your opponents control" / "you control" is the
            // controller read here.
            let words = crate::lexer::parser_token_word_refs(tokens);
            let controller_words = if opponents { 3 } else { 2 };
            if let Some(start) = words.len().checked_sub(controller_words) {
                crate::word_claims::claim_words(&words[start..]);
            }
            filter
        }
        TargetRestrictionEnvelope::FilteredSources {
            spell_descriptor_tokens,
            source_descriptor_tokens,
        } => {
            let spell_filter = if let Some(range) = spell_descriptor_tokens {
                let spell_tokens = trim_commas(&tokens[range]);
                Some(
                    match crate::grammar::primitives::probe_shape(parse_object_filter(
                        &spell_tokens,
                        false,
                    )) {
                        Some(filter) => Some(filter),
                        None => parse_subject_object_filter(&spell_tokens)?,
                    }
                    .ok_or_else(&error)?,
                )
            } else {
                None
            };
            let source_tokens = trim_commas(&tokens[source_descriptor_tokens]);
            let source_filter = match crate::grammar::primitives::probe_shape(parse_object_filter(
                &source_tokens,
                false,
            )) {
                Some(filter) => Some(filter),
                None => parse_subject_object_filter(&source_tokens)?,
            }
            .ok_or_else(&error)?;
            if spell_filter
                .as_ref()
                .is_some_and(|filter| filter != &source_filter)
            {
                return Err(error());
            }
            source_filter
        }
        TargetRestrictionEnvelope::SourceSpell {
            full_source_tokens,
            descriptor_tokens,
        } => {
            let source_tokens = trim_commas(&tokens[full_source_tokens]);
            let descriptor_tokens = trim_commas(&tokens[descriptor_tokens]);
            let mut source_filter = match crate::grammar::primitives::probe_shape(
                parse_object_filter(&source_tokens, false),
            ) {
                Some(filter) => Some(filter),
                None => parse_subject_object_filter(&source_tokens)?,
            }
            .or_else(|| {
                match crate::grammar::primitives::probe_shape(parse_object_filter(
                    &descriptor_tokens,
                    false,
                )) {
                    Some(filter) => Some(filter),
                    None => parse_subject_object_filter(&descriptor_tokens)
                        .ok()
                        .flatten(),
                }
            })
            .ok_or_else(error)?;
            source_filter.zone = Some(crate::zone::Zone::Stack);
            source_filter.stack_kind = Some(crate::filter::StackObjectKind::Spell);
            source_filter
        }
    };

    Ok(Some(crate::effect::Restriction::be_targeted_from(
        target_filter.clone(),
        source_filter,
    )))
}

fn player_negated_restriction_from_tail(
    words: &[&str],
    player: PlayerFilter,
) -> Option<crate::effect::Restriction> {
    use crate::effect::Restriction;

    // "You can't attack that player this turn" (Call for Aid): creatures
    // the restricted player controls can't attack the discourse player
    // (lowering binds IteratedPlayer to it); planeswalkers stay attackable.
    if matches!(words, ["attack", "that", "player" | "opponent"]) {
        crate::word_claims::claim_words(words);
        return Some(Restriction::attack_player(
            ObjectFilter::creature().controlled_by(player),
            PlayerFilter::IteratedPlayer,
        ));
    }
    // "You can't sacrifice those creatures this turn" (Call for Aid): the
    // referenced objects can't be sacrificed (only their controller could).
    if matches!(
        words,
        ["sacrifice", "those", "creatures" | "permanents"]
            | ["sacrifice", "them"]
            | ["sacrifice", "it"]
            | ["sacrifice", "that", "creature" | "permanent"]
    ) {
        // Each arm matches the whole tail.
        crate::word_claims::claim_words(words);
        let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
        // Keep the printed noun so the restriction reads back as "those
        // creatures" (the referenced objects are creatures either way).
        if matches!(words.last(), Some(&"creatures")) {
            filter = filter.with_type(CardType::Creature);
        }
        return Some(Restriction::be_sacrificed(filter));
    }

    // "Players can't pay life to cast spells or to activate abilities that
    // aren't mana abilities." (Karn's Sylex): a life-payment prohibition on
    // casting and non-mana activation (CR 119.4, 605).
    if let ["pay", "life", "to", "cast", "spells", "or", rest @ ..] = words
        && let Some(exempt_mana_abilities) =
            match rest.strip_prefix(&["to"][..]).unwrap_or(rest) {
                ["activate", "abilities"] => Some(false),
                ["activate", "abilities", "that", "aren't" | "arent", "mana", "abilities"] => {
                    Some(true)
                }
                _ => None,
            }
    {
        // Each arm matches the whole tail.
        crate::word_claims::claim_words(words);
        return Some(Restriction::CastOrActivatePayments {
            player,
            pay_life: true,
            sacrifice: None,
            exempt_mana_abilities,
        });
    }

    if let Some(spell_filter) = parse_cast_restriction_tail_filter(words) {
        Some(Restriction::cast_spells_matching(player, spell_filter))
    } else {
        use restriction_grammar::PlayerRestrictionTailKind;
        let kind = restriction_grammar::parse_player_restriction_tail_words(words)?;
        // "lose the game" / "win the game" take no object; any further words
        // ("... and your opponents can't win the game") are another clause,
        // which this single restriction must not swallow.
        if matches!(kind, PlayerRestrictionTailKind::LoseGame | PlayerRestrictionTailKind::WinGame)
            && words.get(3) == Some(&"and")
        {
            return None;
        }
        // A tail that is exactly its restriction's phrase ("gain life",
        // "search libraries", "draw cards", ...) is read word for word.
        let exact_phrase: Option<&[&str]> = match kind {
            PlayerRestrictionTailKind::GainLife => Some(&["gain", "life"]),
            PlayerRestrictionTailKind::SearchLibraries => Some(&["search", "libraries"]),
            PlayerRestrictionTailKind::LoseLife => Some(&["lose", "life"]),
            PlayerRestrictionTailKind::WinGame => Some(&["win", "the", "game"]),
            PlayerRestrictionTailKind::DrawCards => Some(&["draw", "cards"]),
            PlayerRestrictionTailKind::DrawExtraCards => {
                Some(&["draw", "more", "than", "one", "card"])
            }
            _ => None,
        };
        // The draw restriction is per turn (the engine counts this turn's
        // draws), so "each turn" restates it.
        if exact_phrase.is_some_and(|phrase| words == phrase)
            || (kind == PlayerRestrictionTailKind::DrawExtraCards
                && words == ["draw", "more", "than", "one", "card", "each", "turn"])
        {
            crate::word_claims::claim_words(words);
        }
        Some(
            match kind {
                PlayerRestrictionTailKind::GainLife => Restriction::gain_life(player),
                PlayerRestrictionTailKind::SearchLibraries => Restriction::search_libraries(player),
                PlayerRestrictionTailKind::LoseGame => {
                    if words.ends_with(&["for", "having", "0", "or", "less", "life"]) {
                        // The state-based reason the restriction names.
                        crate::word_claims::claim_words(&words[words.len() - 6..]);
                        Restriction::LoseGameForZeroLife(player)
                    } else {
                        Restriction::lose_game(player)
                    }
                }
                PlayerRestrictionTailKind::LoseLife => Restriction::lose_life(player),
                PlayerRestrictionTailKind::WinGame => Restriction::win_game(player),
                PlayerRestrictionTailKind::DrawCards => Restriction::draw_cards(player),
                PlayerRestrictionTailKind::DrawExtraCards => Restriction::draw_extra_cards(player),
                PlayerRestrictionTailKind::PoisonCounters => Restriction::poison_counters(player),
                PlayerRestrictionTailKind::GetCounters => Restriction::get_counters(player),
                PlayerRestrictionTailKind::CastMoreThanOneSpellEachTurn => {
                    Restriction::cast_more_than_one_spell_each_turn(player)
                }
                PlayerRestrictionTailKind::CastSpells => {
                    Restriction::cast_spells_matching(player, ObjectFilter::spell())
                }
            },
        )
    }
}

/// "<player> can't be attacked except by creatures with flying and/or
/// islandwalk" (Island Sanctuary): creatures lacking every listed keyword
/// can't attack that player (CR 508.1b); planeswalkers stay attackable.
fn player_be_attacked_except_by_restriction(
    words: &[&str],
    player: PlayerFilter,
) -> Option<crate::effect::Restriction> {
    use crate::grammar::filters::FilterTailDecoration as Decoration;
    let rest = words.strip_prefix(&["be", "attacked", "except", "by"][..])?;
    // "with A and/or B" admits a creature with either keyword.
    let mut normalized: Vec<&str> = Vec::with_capacity(rest.len());
    let mut idx = 0usize;
    while idx < rest.len() {
        if rest[idx] == "and/or" {
            normalized.push("or");
            idx += 1;
        } else if rest[idx] == "and" && rest.get(idx + 1) == Some(&"or") {
            normalized.push("or");
            idx += 2;
        } else {
            normalized.push(rest[idx]);
            idx += 1;
        }
    }
    let split = crate::grammar::filters::parse_filter_tail_decoration_split_words(&normalized)?;
    if !matches!(split.base_words, ["creatures"] | ["creature"]) {
        return None;
    }
    let disallowed = match split.decoration {
        Decoration::WithKeyword(keyword) => Decoration::WithoutKeyword(keyword),
        Decoration::WithEitherKeyword(first, second) => {
            Decoration::WithoutEitherKeyword(first, second)
        }
        Decoration::WithAnyKeyword(keywords) => Decoration::WithoutAnyKeyword(keywords),
        _ => return None,
    };
    let mut attackers = ObjectFilter::creature();
    crate::grammar::filters::apply_filter_tail_decoration(&mut attackers, disallowed);
    // The exception head and the attacker noun; the keyword decoration was
    // read from a normalized copy ("and/or" as "or"), so claim the authored
    // words here.
    crate::word_claims::claim_words(&words[..words.len() - rest.len()]);
    crate::word_claims::claim_words(rest);
    Some(crate::effect::Restriction::attack_player(attackers, player))
}

fn damage_cause_life_loss_restriction_from_tail(
    words: &[&str],
) -> Option<crate::effect::Restriction> {
    use crate::effect::Restriction;

    let player = match restriction_grammar::parse_damage_life_loss_tail_words(words)? {
        restriction_grammar::DamageLifeLossSubject::You => PlayerFilter::You,
        restriction_grammar::DamageLifeLossSubject::AnyPlayer => PlayerFilter::Any,
        restriction_grammar::DamageLifeLossSubject::IteratedPlayer => PlayerFilter::IteratedPlayer,
    };
    Some(Restriction::damage_cause_life_loss(player))
}

pub fn format_negated_restriction_display(tokens: &[OwnedLexToken]) -> String {
    let authored_self_surface = crate::slice_primitives::select_position(tokens, |token| {
        token.is_word("can't")
            || token.is_word("cant")
            || token.is_word("cannot")
            || token.is_word("can")
    })
    .and_then(|negation| {
        let subject_words = words(&tokens[..negation]);
        source_reference_surface_for_words(&subject_words)
    });
    // Word-only projection discards mana groups such as {X} and {T}.
    // Keep them in the display stream while retaining the word normalization.
    let display_tokens = tokens
        .iter()
        .flat_map(|token| {
            if token.mana_group_inner().is_some() {
                vec![token.slice.to_ascii_uppercase()]
            } else {
                crate::lexer::token_word_refs(std::slice::from_ref(token))
                    .into_iter()
                    .map(str::to_string)
                    .collect()
            }
        })
        .collect::<Vec<_>>();
    let words = display_tokens
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut out = Vec::with_capacity(words.len());
    let mut idx = 0usize;
    while idx < words.len() {
        match (words[idx], words.get(idx + 1).copied()) {
            ("cant", _) => {
                out.push("can't".to_string());
                idx += 1;
            }
            ("can", Some("not")) => {
                out.push("can't".to_string());
                idx += 2;
            }
            ("does", Some("not")) => {
                out.push("doesn't".to_string());
                idx += 2;
            }
            ("do", Some("not")) => {
                out.push("don't".to_string());
                idx += 2;
            }
            ("non", Some("phyrexian")) => {
                out.push("non-phyrexian".to_string());
                idx += 2;
            }
            ("aura", _) => {
                out.push("Aura".to_string());
                idx += 1;
            }
            _ => {
                out.push(words[idx].to_string());
                idx += 1;
            }
        }
    }
    let rendered = out.join(" ");
    if let Some(surface) = authored_self_surface
        && let Some((_, tail)) = crate::string_primitives::split_once(&rendered, " can't ")
    {
        return format!("{} can't {tail}", surface.display_text());
    }
    rendered
}

/// "draw cards or gain life": two simple player-action prohibitions joined
/// by "or", each exactly one restriction phrase. Returns the "or" position.
pub fn simple_or_player_restriction_tail(tail: &[&str]) -> Option<usize> {
    const SIMPLE_TAILS: [&[&str]; 5] = [
        &["draw", "cards"],
        &["gain", "life"],
        &["lose", "life"],
        &["search", "libraries"],
        &["win", "the", "game"],
    ];
    let or_at = tail.iter().position(|word| *word == "or")?;
    (SIMPLE_TAILS.contains(&&tail[..or_at]) && SIMPLE_TAILS.contains(&&tail[or_at + 1..]))
        .then_some(or_at)
}

pub fn parse_cant_restrictions(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<ParsedCantRestriction>>, CardTextError> {
    let normalized = normalize_cant_word_refs(tokens);
    if matches!(
        restriction_grammar::parse_global_cant_restriction_words(&normalized),
        Some(restriction_grammar::GlobalCantRestrictionFact::PlayersLoseOrWin)
    ) {
        return Ok(Some(vec![
            ParsedCantRestriction {
                restriction: crate::effect::Restriction::lose_game(PlayerFilter::Any),
                target: None,
            },
            ParsedCantRestriction {
                restriction: crate::effect::Restriction::win_game(PlayerFilter::Any),
                target: None,
            },
        ]));
    }

    let words = crate::lexer::token_word_refs(tokens);
    if is_mana_retention_negated_clause(&words) {
        return Ok(None);
    }

    if find_negation_span(tokens).is_none() {
        return Ok(None);
    }

    if let Some((neg_start, neg_end)) = find_negation_span(tokens)
        && let Some((player, target)) =
            parse_player_restriction_subject(&trim_commas(&tokens[..neg_start]))?
    {
        let tail_storage = trim_commas(&tokens[neg_end..]);
        let tail = normalize_cant_word_refs(&tail_storage);
        if let Some(facts) =
            restriction_grammar::parse_compound_player_action_restriction_words(&tail)
        {
            return Ok(Some(
                facts
                    .into_iter()
                    .map(|fact| ParsedCantRestriction {
                        restriction: restriction_from_player_action_fact(player.clone(), fact),
                        target: target.clone(),
                    })
                    .collect(),
            ));
        }
        // "Players can't draw cards or gain life" (Mornsong Aria): two
        // complete player-action prohibitions sharing one subject. Each half
        // must be exactly one simple restriction phrase.
        if let Some(or_at) = simple_or_player_restriction_tail(&tail)
            && let Some(left) = player_negated_restriction_from_tail(&tail[..or_at], player.clone())
            && let Some(right) =
                player_negated_restriction_from_tail(&tail[or_at + 1..], player.clone())
        {
            crate::word_claims::claim_tokens(&tokens[neg_start..]);
            return Ok(Some(vec![
                ParsedCantRestriction {
                    restriction: left,
                    target: target.clone(),
                },
                ParsedCantRestriction {
                    restriction: right,
                    target,
                },
            ]));
        }
    }

    let and_segments = grammar::split_lexed_slices_on_and(tokens);
    // "you can't lose life this turn, you can't lose the game this turn, and
    // your opponents can't win the game this turn" (Courageous Resolve): an
    // Oxford list of complete restrictions. Split a comma-joined segment only
    // when every piece is itself a negated clause.
    let mut segments = Vec::with_capacity(and_segments.len());
    for segment in and_segments {
        let pieces = segment
            .split(|token| token.is_comma())
            .filter(|piece| !piece.is_empty())
            .collect::<Vec<_>>();
        if pieces.len() > 1 && pieces.iter().all(|piece| find_negation_span(piece).is_some()) {
            segments.extend(pieces);
        } else {
            segments.push(segment);
        }
    }
    if segments.len() > 1 {
        // A conjunction before the clause's only negation belongs to the
        // subject ("each attacking creature and each blocking creature
        // doesn't ..."), rather than separating multiple restrictions.
        if segments
            .first()
            .is_some_and(|segment| find_negation_span(segment).is_none())
        {
            return parse_cant_restriction_clause(tokens)
                .map(|restriction| restriction.map(|parsed| vec![parsed]));
        }

        let shared_subject = find_negation_span(segments[0])
            .map(|(neg_start, _)| trim_commas(&segments[0][..neg_start]))
            .unwrap_or_default();

        let mut restrictions = Vec::new();
        for (idx, segment) in segments.iter().enumerate() {
            if find_negation_span(segment).is_none() {
                continue;
            }
            let mut expanded = segment.to_vec();
            if idx > 0
                && !shared_subject.is_empty()
                && matches!(find_negation_span(segment), Some((0, _)))
            {
                let mut with_subject = shared_subject.clone();
                with_subject.extend(segment.iter().cloned());
                expanded = with_subject;
            } else if idx > 0
                && !shared_subject.is_empty()
                && let Some((neg_start, _)) = find_negation_span(segment)
                && matches!(
                    trim_commas(&segment[..neg_start]).as_slice(),
                    [token] if token.is_word("it") || token.is_word("they")
                )
            {
                let mut with_subject = shared_subject.clone();
                with_subject.extend(segment[neg_start..].iter().cloned());
                expanded = with_subject;
            } else if idx > 0
                && !shared_subject.is_empty()
                && starts_with_possessive_activated_ability_subject(segment)
            {
                let mut with_subject = shared_subject.clone();
                with_subject.extend(segment.iter().skip(1).cloned());
                expanded = with_subject;
            }
            let Some(restriction) = parse_cant_restriction_clause(&expanded)? else {
                return Err(CardTextError::ParseError(format!(
                    "unsupported cant restriction segment (clause: '{}')",
                    crate::lexer::token_word_refs(segment).join(" ")
                )));
            };
            let segment_word_refs = normalize_cant_word_refs(segment);
            let has_or_win_tail =
                restriction_grammar::parse_or_win_game_tail_words(&segment_word_refs).is_some();
            if has_or_win_tail
                && let crate::effect::Restriction::LoseGame(player_filter) =
                    restriction.restriction.clone()
            {
                restrictions.push(ParsedCantRestriction {
                    restriction: crate::effect::Restriction::win_game(player_filter),
                    target: None,
                });
            }
            restrictions.push(restriction);
        }

        if restrictions.is_empty() {
            return Ok(None);
        }
        return Ok(Some(restrictions));
    }

    parse_cant_restriction_clause(tokens).map(|restriction| restriction.map(|r| vec![r]))
}

pub fn parse_cant_restriction_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedCantRestriction>, CardTextError> {
    let parsed = parse_cant_restriction_clause_unclaimed(tokens)?;
    // Every restriction this clause returns is the negation it found
    // ("can't", "don't", "doesn't"): the negation words are read with it.
    if parsed.is_some()
        && let Some((neg_start, neg_end)) = find_negation_span(tokens)
    {
        crate::word_claims::claim_tokens(&tokens[neg_start..neg_end]);
    }
    Ok(parsed)
}

fn parse_cant_restriction_clause_unclaimed(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedCantRestriction>, CardTextError> {
    use crate::effect::Restriction;

    let words = crate::lexer::token_word_refs(tokens);
    if is_mana_retention_negated_clause(&words) {
        return Ok(None);
    }

    // A per-turn action limit owns its trailing "each turn". Recognize the
    // complete player restriction before stripping a generic duration.
    if let Some(parsed) = parse_player_negated_restriction_clause(tokens)? {
        return Ok(Some(parsed));
    }

    if let Some((_, remainder)) = parse_restriction_duration(tokens)?
        && !remainder.is_empty()
        && remainder.len() < tokens.len()
    {
        return parse_cant_restriction_clause(&remainder);
    }

    if let Some(parsed) = parse_player_negated_restriction_clause(tokens)? {
        return Ok(Some(parsed));
    }

    let normalized = normalize_cant_word_refs(tokens);

    let restriction = if let Some(parsed) = parse_cant_cast_restriction_words(&normalized) {
        parsed
    } else if let Some(lands) =
        restriction_grammar::parse_land_subject_cant_be_played_filter_words(&normalized)
    {
        Restriction::PlayLandsMatching(PlayerFilter::Any, lands)
    } else if let Some(fact) = restriction_grammar::parse_global_cant_restriction_words(&normalized)
    {
        use restriction_grammar::GlobalCantRestrictionFact;
        // Every fact but the lose-or-win prefix is an exact whole-clause
        // match over the normalized words.
        if !matches!(fact, GlobalCantRestrictionFact::PlayersLoseOrWin) {
            crate::word_claims::claim_tokens(tokens);
        }
        match fact {
            GlobalCantRestrictionFact::OpponentsBlockManaValueParity(parity) => Restriction::block(
                ObjectFilter::creature()
                    .opponent_controls()
                    .with_mana_value_parity(parity),
            ),
            GlobalCantRestrictionFact::GainLife(player) => Restriction::gain_life(player),
            GlobalCantRestrictionFact::SearchLibraries(player) => {
                Restriction::search_libraries(player)
            }
            GlobalCantRestrictionFact::DrawCards(player) => Restriction::draw_cards(player),
            GlobalCantRestrictionFact::DrawExtraCards(player) => {
                Restriction::draw_extra_cards(player)
            }
            GlobalCantRestrictionFact::PreventDamage => Restriction::prevent_damage(),
            GlobalCantRestrictionFact::SetSchemesInMotion => Restriction::SetSchemesInMotion,
            GlobalCantRestrictionFact::LoseGame(player) => Restriction::lose_game(player),
            GlobalCantRestrictionFact::WinGame(player) => Restriction::win_game(player),
            GlobalCantRestrictionFact::ChangeLifeTotal(player) => {
                Restriction::change_life_total(player)
            }
            GlobalCantRestrictionFact::BecomeMonarch(player) => Restriction::become_monarch(player),
            GlobalCantRestrictionFact::PlayersLoseOrWin => {
                return parse_negated_object_restriction_clause(tokens);
            }
        }
    } else {
        return parse_negated_object_restriction_clause(tokens);
    };

    Ok(Some(ParsedCantRestriction {
        restriction,
        target: None,
    }))
}

fn is_mana_retention_negated_clause(words: &[&str]) -> bool {
    restriction_grammar::parse_mana_retention_negated_clause_words(words).is_some()
}

fn is_mana_retention_tail(words: &[&str]) -> bool {
    restriction_grammar::parse_mana_retention_tail_words(words).is_some()
}

/// Parse "lose unspent [color] mana as steps [and phases end]" tails.
/// Returns `Some(color)` on a match; the inner option is the retained color
/// scope (`None` retains the whole pool).
pub fn parse_unspent_mana_retention_tail(words: &[&str]) -> Option<Option<crate::color::Color>> {
    crate::grammar::activation_restrictions::parse_unspent_mana_retention_tail_words(words)
        .map(|parsed| parsed.color)
}

pub fn parse_cant_cast_restriction_words(words: &[&str]) -> Option<crate::effect::Restriction> {
    use crate::effect::Restriction;
    use restriction_grammar::CantCastRestrictionFact;

    Some(
        match restriction_grammar::parse_cant_cast_restriction_fact_words(words)? {
            CantCastRestrictionFact::CastSpells(player) => Restriction::cast_spells(player),
            CantCastRestrictionFact::CastCreatureSpells(player) => {
                Restriction::cast_creature_spells(player)
            }
            CantCastRestrictionFact::CastSpellsMatching { player, filter } => {
                Restriction::cast_spells_matching(player, filter)
            }
            CantCastRestrictionFact::CastMoreThanOneMatching { player, filter } => {
                restriction_from_cast_limit_filter(player, filter)
            }
        },
    )
}

pub fn strip_static_restriction_condition(
    tokens: &[OwnedLexToken],
) -> Result<Option<(PredicateAst, Vec<OwnedLexToken>)>, CardTextError> {
    use crate::grammar::activation_restrictions::{
        StaticRestrictionConditionKind, StaticRestrictionConditionShape,
        parse_source_attached_to_creature_condition_tokens,
        parse_static_restriction_condition_shape_tokens,
    };

    let Some(shape) = parse_static_restriction_condition_shape_tokens(tokens) else {
        return Ok(None);
    };
    match shape {
        StaticRestrictionConditionShape::Timing {
            timing,
            remainder_first,
            remainder_end,
        } => Ok(Some((
            PredicateAst::ActivationTiming(timing),
            trim_commas(&tokens[remainder_first..remainder_end]).to_vec(),
        ))),
        StaticRestrictionConditionShape::Condition {
            kind,
            condition,
            remainder_first,
        } => {
            let condition_tokens = trim_commas(&tokens[condition.first..condition.end]);
            let condition = match parse_static_condition_clause(&condition_tokens) {
                Ok(condition) => condition,
                Err(_) if kind == StaticRestrictionConditionKind::If => return Ok(None),
                Err(_) if parse_source_attached_to_creature_condition_tokens(&condition_tokens) => {
                    PredicateAst::Source(SourcePredicateAst::SourceIsEquipped)
                }
                Err(_) => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported static condition clause (clause: '{}')",
                        crate::lexer::token_word_refs(tokens).join(" ")
                    )));
                }
            };
            let condition = match condition {
                PredicateAst::TaggedMatches(tag, filter)
                    if matches!(tag.as_str(), "enchanted" | "equipped") =>
                {
                    PredicateAst::AttachedToSourceMatches(filter)
                }
                other => other,
            };
            let mut remainder = trim_commas(&tokens[remainder_first..]).to_vec();
            // A dependent subject refers to the attachment named by the
            // condition, not to an unbound event-object tag.
            if remainder
                .first()
                .is_some_and(|token| token.is_word("it") || token.is_word("they"))
                && let Some((subject, _)) =
                    crate::grammar::attached_object_static_lines::split_attached_subject_tokens(
                        &condition_tokens,
                    )
            {
                let mut bound = subject.to_vec();
                bound.extend_from_slice(&remainder[1..]);
                remainder = bound;
            }
            Ok(Some((condition, remainder)))
        }
        StaticRestrictionConditionShape::ExtraTurn {
            remainder_first,
            remainder_end,
        } => Ok(Some((
            PredicateAst::CurrentTurnIsExtra,
            trim_commas(&tokens[remainder_first..remainder_end]).to_vec(),
        ))),
    }
}

pub fn parse_player_negated_restriction_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedCantRestriction>, CardTextError> {
    let Some((neg_start, neg_end)) = find_negation_span(tokens) else {
        return Ok(None);
    };
    let subject_tokens = trim_commas(&tokens[..neg_start]);
    let Some((player, target)) = parse_player_restriction_subject(&subject_tokens)? else {
        return Ok(None);
    };
    let remainder_tokens = trim_commas(&tokens[neg_end..]);
    if remainder_tokens.is_empty() {
        return Ok(None);
    }
    let remainder_words = normalize_cant_word_refs(&remainder_tokens);

    let Some(fact) =
        restriction_grammar::parse_player_activation_restriction_tail_words(&remainder_words)
    else {
        return Ok(None);
    };
    let restriction = restriction_from_player_action_fact(player, fact);
    Ok(Some(ParsedCantRestriction {
        restriction,
        target,
    }))
}

fn restriction_from_player_action_fact(
    player: PlayerFilter,
    fact: restriction_grammar::PlayerActivationRestrictionTailFact,
) -> crate::effect::Restriction {
    use crate::effect::Restriction;
    use restriction_grammar::PlayerActivationRestrictionTailFact;
    match fact {
        PlayerActivationRestrictionTailFact::PlayLandsMatching(filter) => {
            Restriction::PlayLandsMatching(player, filter)
        }
        PlayerActivationRestrictionTailFact::ActivateLoyaltyAbilitiesOf(mut filter) => {
            filter.controller = Some(player);
            Restriction::ActivateLoyaltyAbilitiesOf(filter)
        }
        PlayerActivationRestrictionTailFact::CastSpellsMatching(filter) => {
            Restriction::cast_spells_matching(player, filter)
        }
        PlayerActivationRestrictionTailFact::CastSpells => Restriction::cast_spells(player),
        PlayerActivationRestrictionTailFact::ActivateNonManaAbilities => {
            Restriction::activate_non_mana_abilities(player)
        }
        PlayerActivationRestrictionTailFact::ActivateNonManaNonLoyaltyAbilities => {
            Restriction::activate_non_mana_non_loyalty_abilities(player)
        }
        PlayerActivationRestrictionTailFact::ActivateAbilitiesOf {
            mut filter,
            non_mana_only,
        } => {
            filter.controller = Some(player);
            if non_mana_only {
                Restriction::activate_non_mana_abilities_of(filter)
            } else {
                Restriction::activate_abilities_of(filter)
            }
        }
        PlayerActivationRestrictionTailFact::BlockWithMoreThan(maximum) => {
            Restriction::block_with_more_than(player, maximum)
        }
        PlayerActivationRestrictionTailFact::VentureMoreThanOnceEachTurn => {
            Restriction::venture_more_than_once_each_turn(player)
        }
        PlayerActivationRestrictionTailFact::GetCounters => Restriction::get_counters(player),
        PlayerActivationRestrictionTailFact::ActivateAbilities => {
            Restriction::activate_abilities(player)
        }
    }
}

pub fn parse_player_restriction_subject(
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<(PlayerFilter, Option<TargetAst>)>, CardTextError> {
    if subject_tokens.is_empty() {
        return Ok(None);
    }
    // "that player's life total can't change": the subject is a life total,
    // which the global life-total restriction owns, not a restricted player.
    if crate::lexer::parser_token_word_refs(subject_tokens)
        .ends_with(&["life", "total"])
    {
        return Ok(None);
    }

    if starts_with_target_indicator(subject_tokens) {
        let target = parse_target_phrase(subject_tokens)?;
        if let TargetAst::Player(player, span) = &target {
            return Ok(Some((
                target_ast_player_filter(player.clone(), *span),
                Some(target),
            )));
        }
        return Ok(None);
    }

    let normalized = normalize_cant_word_refs(subject_tokens);
    if let Some(player) = restriction_grammar::parse_player_restriction_subject_words(&normalized) {
        return Ok(Some((player, None)));
    }

    // "A player who controls more permanents than each other player can't
    // ..." (Damping Engine): the unique player with strictly the most
    // matching permanents; nobody while the lead is tied.
    {
        let positions = crate::lexer::parser_token_word_positions(subject_tokens);
        let words = positions.iter().map(|(_, word)| *word).collect::<Vec<_>>();
        const HEAD: &[&str] = &["a", "player", "who", "controls", "more"];
        const TAIL: &[&str] = &["than", "each", "other", "player"];
        if words.len() > HEAD.len() + TAIL.len()
            && words.starts_with(HEAD)
            && words.ends_with(TAIL)
        {
            let start = positions[HEAD.len()].0;
            let end = positions[words.len() - TAIL.len()].0;
            if start < end {
                let mut filter = parse_object_filter(&subject_tokens[start..end], false)?;
                filter.zone.get_or_insert(crate::zone::Zone::Battlefield);
                crate::word_claims::claim_words(&words[..HEAD.len()]);
                crate::word_claims::claim_words(&words[words.len() - TAIL.len()..]);
                return Ok(Some((
                    PlayerFilter::ControlsMost {
                        filter: Box::new(filter),
                    },
                    None,
                )));
            }
        }
    }

    // "Enchanted creature's controller can't cast creature spells." (Brand of
    // Ill Omen): the controller of the object this attachment is attached
    // to, not an unbound "it".
    if let [attached @ ("enchanted" | "equipped"), noun, "controller"] =
        crate::lexer::parser_token_word_refs(subject_tokens).as_slice()
        && [
            "creature",
            "permanent",
            "land",
            "artifact",
            "enchantment",
            "planeswalker",
        ]
        .iter()
        .any(|kind| noun.starts_with(kind))
    {
        return Ok(Some((
            PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(*attached)),
            None,
        )));
    }

    let player = match parse_subject(subject_tokens) {
        crate::cards::builders::SubjectAst::Player(PlayerAst::You | PlayerAst::Implicit) => {
            PlayerFilter::You
        }
        crate::cards::builders::SubjectAst::Player(PlayerAst::Opponent) => PlayerFilter::Opponent,
        crate::cards::builders::SubjectAst::Player(PlayerAst::That) => PlayerFilter::IteratedPlayer,
        crate::cards::builders::SubjectAst::Player(PlayerAst::Defending) => PlayerFilter::Defending,
        crate::cards::builders::SubjectAst::Player(PlayerAst::ItsController) => {
            PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
            ))
        }
        crate::cards::builders::SubjectAst::Player(PlayerAst::ItsOwner) => PlayerFilter::OwnerOf(
            crate::filter::ObjectRef::tagged(crate::tag::CompilerReferenceTag::It.bind()),
        ),
        crate::cards::builders::SubjectAst::Player(PlayerAst::Chosen) => PlayerFilter::ChosenPlayer,
        crate::cards::builders::SubjectAst::Player(PlayerAst::Attacking) => PlayerFilter::Attacking,
        crate::cards::builders::SubjectAst::Player(PlayerAst::MostLifeTied) => {
            PlayerFilter::MostLifeTied
        }
        crate::cards::builders::SubjectAst::Player(PlayerAst::LowestLifeTied) => {
            PlayerFilter::LowestLifeTied
        }
        _ => return Ok(None),
    };
    Ok(Some((player, None)))
}

pub fn target_ast_player_filter(player: PlayerFilter, span: Option<TextSpan>) -> PlayerFilter {
    if span.is_some() {
        match player {
            PlayerFilter::Any => PlayerFilter::target_player(),
            PlayerFilter::Opponent => PlayerFilter::target_opponent(),
            // A qualified player target ("target player who was dealt combat
            // damage by ... this turn") is still the one chosen player.
            target @ (PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)) => target,
            qualified => PlayerFilter::Target(Box::new(qualified)),
        }
    } else {
        player
    }
}

pub fn parse_cast_restriction_tail_filter(words: &[&str]) -> Option<ObjectFilter> {
    restriction_grammar::parse_cast_restriction_tail_filter_words(words)
}

fn parse_and_or_disjunction_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some(separator_facts) = restriction_grammar::parse_and_or_separator_facts_tokens(tokens)
    else {
        return Ok(None);
    };

    let mut segments: Vec<Vec<OwnedLexToken>> = Vec::new();
    let mut start = 0usize;
    for separator in separator_facts.separators {
        let segment = trim_commas(&tokens[start..separator.start]);
        if !segment.is_empty() {
            segments.push(segment.to_vec());
        }
        start = separator.end;
    }
    let tail = trim_commas(&tokens[start..]);
    if !tail.is_empty() {
        segments.push(tail.to_vec());
    }

    if segments.len() < 2 {
        return Ok(None);
    }

    let mut filters = Vec::with_capacity(segments.len());
    for segment in segments {
        let Some(filter) = parse_subject_object_filter(&segment)?.or_else(|| {
            crate::grammar::primitives::probe_shape(parse_object_filter(&segment, false))
        }) else {
            return Ok(None);
        };
        filters.push(filter);
    }

    let mut disjunction = ObjectFilter::default();
    disjunction.any_of = filters;
    disjunction.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
    Ok(Some(disjunction))
}

fn parse_distributive_compound_subject_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let separators = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            let separator = token.is_word("and") || token.is_word("or");
            let starts_distributive_arm = tokens
                .get(index + 1)
                .is_some_and(|token| token.is_word("each") || token.is_word("every"));
            (separator && starts_distributive_arm).then_some(index)
        })
        .collect::<Vec<_>>();
    if separators.is_empty() {
        return Ok(None);
    }

    let mut filters = Vec::with_capacity(separators.len() + 1);
    let mut start = 0usize;
    for end in separators.into_iter().chain(std::iter::once(tokens.len())) {
        let segment = trim_commas(&tokens[start..end]);
        let filter_tokens = segment
            .first()
            .filter(|token| token.matches_word("each") || token.matches_word("every"))
            .map(|_| &segment[1..])
            .unwrap_or(segment.as_slice());
        let Some(filter) = parse_subject_object_filter(filter_tokens)? else {
            return Ok(None);
        };
        filters.push(filter);
        start = end.saturating_add(1);
    }

    let mut compound = ObjectFilter::default();
    compound.any_of = filters;
    Ok(Some(compound))
}

fn token_is_type_adjective(token: &OwnedLexToken) -> bool {
    token.as_word().is_some_and(|word| {
        let singular = crate::word_primitives::strip_word_suffix(word, "s").unwrap_or(word);
        crate::util::parse_card_type(word).is_some()
            || crate::util::parse_card_type(singular).is_some()
    })
}

fn token_is_type_or_subtype_noun(token: &OwnedLexToken) -> bool {
    token_is_type_adjective(token)
        || token
            .as_word()
            .is_some_and(|word| crate::util::parse_subtype_flexible(word).is_some())
}

fn token_is_comma(token: &OwnedLexToken) -> bool {
    token.kind == crate::lexer::TokenKind::Comma
}

/// Split a pre-conjunction segment into its comma-separated noun runs; each
/// run must consist entirely of type or subtype words.
fn type_noun_runs(segment: &[OwnedLexToken]) -> Option<Vec<Vec<OwnedLexToken>>> {
    let trimmed = trim_commas(segment);
    if trimmed.is_empty() {
        return None;
    }
    let mut runs = Vec::new();
    let mut run: Vec<OwnedLexToken> = Vec::new();
    for token in &trimmed {
        if token_is_comma(token) {
            if run.is_empty() {
                return None;
            }
            runs.push(std::mem::take(&mut run));
        } else if token_is_type_or_subtype_noun(token) {
            run.push(token.clone());
        } else {
            return None;
        }
    }
    if run.is_empty() {
        return None;
    }
    runs.push(run);
    Some(runs)
}

/// "Creature and enchantment spells you control" conjoins type adjectives
/// before a shared head noun and tail; parse it as one union filter with the
/// tail distributed over each adjective ("creature spells you control" or
/// "enchantment spells you control"). "Krakens, Leviathans, Octopuses, and
/// Serpents you control" distributes a bare qualifier tail over subtype
/// nouns the same way, and a bare list ("Goblins and Elves") unions with no
/// tail at all.
pub fn parse_type_adjective_conjunction_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    // "instant and/or sorcery cards" is an inclusive type list, not a
    // distributive conjunction; the and-splitter would orphan the or-half.
    let words = crate::lexer::token_word_refs(tokens);
    if crate::slice_primitives::contains(&words, &"and/or")
        || crate::word_primitives::sequence_occurs(&words, &["and", "or"])
    {
        return Ok(None);
    }
    let segments = grammar::split_lexed_slices_on_and(tokens);
    if segments.len() < 2 {
        return Ok(None);
    }
    let (last, noun_segments) = segments.split_last().expect("checked len >= 2");
    let mut branch_heads: Vec<Vec<OwnedLexToken>> = Vec::new();
    for segment in noun_segments {
        let Some(mut runs) = type_noun_runs(segment) else {
            return Ok(None);
        };
        branch_heads.append(&mut runs);
    }

    let last = trim_commas(last);
    let mut head_types = 0usize;
    while head_types < last.len() && token_is_type_or_subtype_noun(&last[head_types]) {
        head_types += 1;
    }
    if head_types == 0 {
        return Ok(None);
    }
    let tail = &last[head_types..];
    // A card-type adjective before a shared head noun needs the tail to
    // carry that noun ("creature and enchantment SPELLS ..."); a bare
    // subtype union ("Goblins and Elves") stands alone.
    if tail.is_empty()
        && branch_heads
            .iter()
            .any(|head| head.iter().any(token_is_type_adjective))
    {
        return Ok(None);
    }

    let mut branches = Vec::with_capacity(branch_heads.len() + 1);
    for head in &branch_heads {
        let mut branch_tokens = head.clone();
        branch_tokens.extend_from_slice(tail);
        branches.push(parse_object_filter_lexed(&branch_tokens, false)?);
    }
    branches.push(parse_object_filter_lexed(&last, false)?);

    let mut filter = ObjectFilter::default();
    filter.any_of = branches;
    Ok(Some(filter))
}

fn invert_except_by_blocker_filter(allowed: &ObjectFilter) -> Option<ObjectFilter> {
    let clauses: Vec<&ObjectFilter> = if allowed.any_of.is_empty() {
        vec![allowed]
    } else {
        allowed.any_of.iter().collect()
    };
    if clauses.is_empty() {
        return None;
    }

    let mut disallowed = ObjectFilter::creature();
    disallowed.set_union_connective(allowed.union_connective());
    for clause in clauses {
        if !clause.any_of.is_empty() {
            return None;
        }

        // `artifact creatures` carries both the shared blocker domain
        // (`Creature`) and the actual allowed qualifier (`Artifact`). Invert
        // every non-Creature type qualifier while leaving the implicit
        // blocker domain intact.
        for card_type in clause
            .card_types
            .iter()
            .chain(clause.all_card_types.iter())
            .copied()
            .filter(|card_type| *card_type != CardType::Creature)
        {
            disallowed = disallowed.without_type(card_type);
        }

        // Only type, subtype, supertype, keyword and color qualifiers can be
        // inverted here. Any other constraint (power, controller, token...)
        // would be silently dropped, making every creature a disallowed
        // blocker, so refuse the reading instead.
        if clause.power.is_some()
            || clause.toughness.is_some()
            || clause.mana_value.is_some()
            || clause.controller.is_some()
            || clause.owner.is_some()
            || clause.token
            || clause.nontoken
            || clause.tapped
            || clause.untapped
            || clause.other
            || clause.name.is_some()
            || clause.multicolored
            || clause.colorless
            || clause.monocolored
            || clause.with_counter.is_some()
            || clause.without_counter.is_some()
            || !clause.excluded_card_types.is_empty()
            || !clause.excluded_subtypes.is_empty()
            || !clause.excluded_supertypes.is_empty()
            || !clause.excluded_colors.is_empty()
            || !clause.excluded_static_abilities.is_empty()
            || !clause.ability_markers.is_empty()
            || !clause.excluded_ability_markers.is_empty()
        {
            return None;
        }

        // A single allowed clause is a conjunction ("black Walls"); its
        // inversion would be a disjunction of the negated qualifiers, which
        // this flat filter can't express (CR 509.1b).
        let qualifier_count = clause
            .card_types
            .iter()
            .chain(clause.all_card_types.iter())
            .filter(|card_type| **card_type != CardType::Creature)
            .count()
            + clause.subtypes.len()
            + clause.supertypes.len()
            + clause.static_abilities.len()
            + usize::from(clause.colors.is_some());
        if qualifier_count > 1 {
            return None;
        }

        for subtype in &clause.subtypes {
            disallowed = disallowed.without_subtype(*subtype);
        }
        for supertype in &clause.supertypes {
            disallowed = disallowed.without_supertype(*supertype);
        }
        for ability in &clause.static_abilities {
            disallowed = disallowed.without_static_ability(*ability);
        }
        if let Some(colors) = clause.colors {
            disallowed = disallowed.without_colors(colors);
        }
    }

    Some(disallowed)
}

pub fn restriction_from_cast_limit_filter(
    player: PlayerFilter,
    spell_filter: ObjectFilter,
) -> crate::effect::Restriction {
    crate::effect::Restriction::cast_more_than_one_spell_each_turn_matching(player, spell_filter)
}

pub fn parse_negated_object_restriction_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedCantRestriction>, CardTextError> {
    use crate::effect::Restriction;

    if let Some(shape) = restriction_grammar::parse_filtered_unpreventability(tokens) {
        let sources = parse_object_filter_lexed(shape.sources, false)?;
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::PreventDamageFrom {
                sources,
                combat_only: shape.combat_only,
            },
            target: None,
        }));
    }
    if let Some(shape) = restriction_grammar::parse_recipient_unpreventability(tokens) {
        let recipient_words = crate::lexer::token_word_refs(shape.recipients);
        // "that creature" back-references the object a prior clause named
        // (Whippoorwill's target), never a filter over every creature.
        let recipients = if crate::word_primitives::parse_any_sequence_complete(
            &recipient_words,
            &[
                &["it"],
                &["that", "creature"],
                &["that", "permanent"],
                &["them"],
                &["those", "creatures"],
            ],
        ) {
            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind())
        } else {
            parse_object_filter_lexed(shape.recipients, false)?
        };
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::PreventDamageTo {
                recipients,
                or_redirected: shape.or_redirected,
            },
            target: None,
        }));
    }

    let words = crate::lexer::token_word_refs(tokens);
    if restriction_grammar::parse_mana_retention_negated_clause_words(&words).is_some() {
        return Ok(None);
    }

    let Some((neg_start, neg_end)) = find_negation_span(tokens) else {
        return Ok(None);
    };
    let subject_tokens = trim_commas(&tokens[..neg_start]);
    let subject_words = normalize_cant_word_refs(&subject_tokens);
    let bare_other_choice = crate::grammar::primitives::probe_shape(
        crate::grammar::choices::parse_chosen_cant_block_shape(tokens),
    )
    .flatten()
    .is_some_and(|shape| shape.bare_other_reference);
    if restriction_grammar::parse_leading_if_restriction_subject_words(&subject_words).is_some() {
        return Ok(None);
    }

    // "Power-up abilities can't be activated" (Kang the Conqueror): every
    // permanent's activated abilities with that keyword (CR 602.5).
    if crate::lexer::token_word_refs(&trim_commas(&tokens[neg_end..])) == ["be", "activated"] {
        let keyword = match crate::lexer::token_word_refs(&subject_tokens).as_slice() {
            ["power-up", "abilities"] | ["power", "up", "abilities"] => {
                Some(ironsmith_core::ActivatedAbilityKeyword::PowerUp)
            }
            ["boast", "abilities"] => Some(ironsmith_core::ActivatedAbilityKeyword::Boast),
            ["equip", "abilities"] => Some(ironsmith_core::ActivatedAbilityKeyword::Equip),
            ["exhaust", "abilities"] => Some(ironsmith_core::ActivatedAbilityKeyword::Exhaust),
            _ => None,
        };
        if let Some(keyword) = keyword {
            // "<keyword> abilities can't be activated", word for word.
            crate::word_claims::claim_tokens(&subject_tokens);
            crate::word_claims::claim_tokens(&tokens[neg_end..]);
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::activate_keyword_abilities_of(
                    ObjectFilter::default(),
                    keyword,
                ),
                target: None,
            }));
        }
    }
    // "Counters can't be put on artifacts, creatures, enchantments, or lands."
    // (Solemnity): the counters are the grammatical subject; the permanents
    // after "put on" are what the restriction protects.
    if subject_words.as_slice() == ["counters"] {
        let tail_tokens = trim_commas(&tokens[neg_end..]);
        let tail_words = crate::lexer::token_word_refs(&tail_tokens);
        if tail_words.len() > 3
            && matches!(tail_words.as_slice(), ["be", "put" | "placed", "on", ..])
            && !matches!(tail_words.as_slice(), ["be", _, "on", "this", ..])
        {
            let protected = parse_object_filter(&tail_tokens[3..], false)?;
            // "counters" and "be put on": the protected action.
            crate::word_claims::claim_tokens(&subject_tokens);
            crate::word_claims::claim_tokens(&tail_tokens[..3]);
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::have_counters_placed(protected),
                target: None,
            }));
        }
    }
    // "Stun counters can't be removed from permanents your opponents
    // control." (Fear of Sleep Paralysis): the counters of one kind are the
    // subject; the permanents after "removed from" keep them (CR 122.1).
    if subject_words.len() >= 2
        && subject_words.last() == Some(&"counters")
        && let Some(counter_type) = crate::grammar::filters::parse_counter_type_words(&subject_words)
    {
        let tail_tokens = trim_commas(&tokens[neg_end..]);
        let tail_words = crate::lexer::token_word_refs(&tail_tokens);
        if tail_words.len() > 3 && matches!(tail_words.as_slice(), ["be", "removed", "from", ..]) {
            let mut protected = parse_object_filter(&tail_tokens[3..], false)?;
            if protected.zone.is_none() {
                protected.zone = Some(crate::zone::Zone::Battlefield);
            }
            // "be removed from": the protected action.
            crate::word_claims::claim_tokens(&tail_tokens[..3]);
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::have_counter_type_removed(protected, counter_type),
                target: None,
            }));
        }
    }

    let (mut filter, mut target, ability_scope) =
        if let Some(parsed) = parse_activated_ability_subject(&subject_tokens)? {
            (parsed.filter, parsed.target, Some(parsed.scope))
        } else if starts_with_target_indicator(&subject_tokens) {
            let target = parse_target_phrase(&subject_tokens)?;
            let mut filter = target_ast_to_object_filter(target.clone()).ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported target restriction subject (clause: '{}')",
                    crate::lexer::token_word_refs(tokens).join(" ")
                ))
            })?;
            ensure_it_tagged_constraint(&mut filter);
            (filter, Some(target), None)
        } else if subject_tokens.is_empty() {
            // Supports carried clauses like "... and can't be blocked this turn."
            let target = TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                span_from_tokens(tokens),
            );
            (
                ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()),
                Some(target),
                None,
            )
        } else if crate::word_primitives::parse_any_sequence_complete(
            &subject_words,
            &[
                &["it"],
                &["that", "creature"],
                &["that", "permanent"],
                &["them"],
                &["those", "creatures"],
                &["each", "of", "them"],
            ],
        ) || (crate::word_primitives::parse_any_sequence_complete(
            &subject_words,
            &[
                &["each", "of", "them"],
                &["each", "of", "those", "creatures"],
            ],
        ) && tokens[neg_end..].iter().any(|token| token.matches_word("untap")))
        {
            // "Tap up to one target creature ... Each of those creatures
            // doesn't untap": the distributive demonstrative names the same
            // tapped set as a plain "those creatures" subject.
            // A pronoun/demonstrative subject back-references the object the
            // trigger introduced (e.g. "Whenever this blocks or becomes
            // blocked, it can't be regenerated this turn"), not a filter over
            // every creature. target=None keeps it on the plain
            // cant-restriction path (no spurious "choose it").
            let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
            // "Each of those creatures doesn't untap ..." (Dread Wight): the
            // authored creature noun names the subject surface only; the
            // tagged identity stays the executable reference.
            if tokens[neg_end..].iter().any(|token| token.matches_word("untap"))
                && crate::word_primitives::parse_any_sequence_complete(
                    &subject_words,
                    &[
                        &["that", "creature"],
                        &["those", "creatures"],
                        &["each", "of", "those", "creatures"],
                    ],
                )
            {
                filter.set_explicit_card_type_noun(Some(CardType::Creature));
            }
            (filter, None, None)
        } else if crate::word_primitives::parse_sequence_complete(
            &subject_words,
            &["each", "of", "those", "creatures"],
        ) {
            // "Each of those creatures can't attack you ..." (Promise of
            // Loyalty): the referenced creatures that are still on the
            // battlefield, never objects a prior clause already sacrificed.
            (
                ObjectFilter::creature().match_tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    TaggedOpbjectRelation::IsTaggedObject,
                ),
                None,
                None,
            )
        } else if bare_other_choice {
            (
                ObjectFilter::creature().not_tagged(crate::tag::CompilerReferenceTag::It.bind()),
                None,
                None,
            )
        } else if matches!(
            restriction_grammar::parse_restriction_subject_surface_words(&subject_words),
            Some(restriction_grammar::RestrictionSubjectSurface::Player)
        ) {
            (ObjectFilter::default(), None, None)
        } else {
            let Some(filter) = parse_subject_object_filter(&subject_tokens)? else {
                return Err(CardTextError::ParseError(format!(
                    "unsupported subject in negated restriction clause (clause: '{}')",
                    crate::lexer::token_word_refs(tokens).join(" ")
                )));
            };
            (filter, None, None)
        };
    // Several restriction-subject paths recognize controller-relative
    // phrases before the ordinary object-filter parser runs. Preserve the
    // authored head noun's number after those paths converge so
    // "creatures that player controls" cannot render as "a creature".
    if crate::grammar::filters::reference_tag_stage::has_plural_object_head_surface(&subject_tokens)
    {
        filter.set_plural_object_noun_surface(true);
    }
    if restriction_grammar::parse_dealt_damage_this_way_words(&words).is_some()
        && !filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::DamagedThisWay.as_str()
        })
    {
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: (crate::tag::CompilerReferenceTag::DamagedThisWay.bind()).into(),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
    }

    let remainder_tokens = trim_commas(&tokens[neg_end..]);
    if remainder_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing restriction tail in negated restriction clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    }
    let remainder_words = normalize_cant_word_refs(&remainder_tokens);

    let player_subject = player_negated_restriction_subject(&subject_words);
    if let Some(player) = player_subject {
        // Losing control is another player's acquisition of the same
        // permanent, including a reversion when a control effect expires.
        if remainder_words.starts_with(&["lose", "control", "of"]) {
            let mut objects = parse_object_filter(&remainder_tokens[3..], false)?;
            if objects.controller.is_some() && objects.controller != Some(player.clone()) {
                return Ok(None);
            }
            objects.controller = Some(player.clone());
            crate::word_claims::claim_tokens(&tokens[neg_start..]);
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::gain_control(objects,PlayerFilter::Excluding {
                    base:Box::new(PlayerFilter::Any),excluded:Box::new(player),
                }),target:None,
            }));
        }
        // A player can sacrifice only permanents they control. Preserve both
        // that player scope and the printed object filter (including token).
        if remainder_tokens.first().is_some_and(|token| token.is_word("sacrifice"))
            && !matches!(remainder_words.get(1), Some(&"it" | &"them" | &"that" | &"those"))
        {
            let mut objects = parse_object_filter(&remainder_tokens[1..], false)?;
            if objects.controller.is_none() {
                objects.controller = Some(player.clone());
            } else if objects.controller != Some(player.clone()) {
                return Ok(None);
            }
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::be_sacrificed(objects),
                target: None,
            }));
        }
        if let Some(color) = parse_unspent_mana_retention_tail(&remainder_words) {
            // The negation and the normalized tail the complete parse read.
            crate::word_claims::claim_tokens(&tokens[neg_start..]);
            return Ok(Some(ParsedCantRestriction {
                restriction: Restriction::lose_unspent_mana(player, color),
                target: None,
            }));
        }
        if is_mana_retention_tail(&remainder_words) {
            return Ok(None);
        }
        // "can't untap more than N <permanents> during their untap steps" is
        // an untap-step limit, owned by the static untap-limit rule.
        if remainder_words.starts_with(&["untap", "more", "than"]) {
            return Ok(None);
        }
        if let Some(restriction) =
            player_be_attacked_except_by_restriction(&remainder_words, player.clone())
        {
            return Ok(Some(ParsedCantRestriction {
                restriction,
                target: None,
            }));
        }
        // "Enchanted player can't activate abilities that aren't mana
        // abilities or loyalty abilities." (Overwhelming Splendor): the
        // activation-ban tails are the same facts the player activation
        // clause reads; that clause's subject grammar has no attached-player
        // subject, so read the two whole-player activation bans here too.
        let activation_ban = || {
            use restriction_grammar::PlayerActivationRestrictionTailFact as Fact;
            match restriction_grammar::parse_player_activation_restriction_tail_words(
                &remainder_words,
            )? {
                fact @ (Fact::ActivateNonManaAbilities
                | Fact::ActivateNonManaNonLoyaltyAbilities) => {
                    Some(restriction_from_player_action_fact(player.clone(), fact))
                }
                _ => None,
            }
        };
        let Some(restriction) =
            player_negated_restriction_from_tail(&remainder_words, player.clone())
                .or_else(activation_ban)
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported player negated restriction tail (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            )));
        };
        return Ok(Some(ParsedCantRestriction {
            restriction,
            target: None,
        }));
    }

    if subject_tokens.is_empty() && is_supported_untap_restriction_tail(&remainder_words) {
        filter = ObjectFilter::source();
        target = None;
    }

    if remainder_words.starts_with(&["attack","players","with"])
        && remainder_words.last()==Some(&"life") {
        // Use the ordinary bounded quantity grammar, then require the whole
        // operand. The player-only target class is independent of the bound.
        let view=crate::lexer::TokenWordView::new(&remainder_tokens);
        let Some(range)=view.token_span_for_words(3,remainder_words.len()-1) else {return Ok(None);};
        let quantity=&remainder_tokens[range];
        if let Ok((comparison,consumed))=crate::util::parse_quantity_comparison_prefix(quantity,false,false,"attacked player life")
            && consumed==quantity.len()
            && let Some((comparison,threshold))=crate::util::comparison_to_value_comparison_operator(comparison) {
            crate::word_claims::claim_tokens(&remainder_tokens);
            return Ok(Some(ParsedCantRestriction {
                restriction:Restriction::object_rule(filter,ironsmith_core::ObjectRule::CantAttackPlayersWithLife {comparison,threshold}),
                target,
            }));
        }
        return Ok(None);
    }

    let damage_subject = matches!(
        restriction_grammar::parse_restriction_subject_surface_words(&subject_words),
        Some(restriction_grammar::RestrictionSubjectSurface::Damage)
    );
    if damage_subject
        && restriction_grammar::parse_be_prevented_tail_words(&remainder_words).is_some()
    {
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::prevent_damage(),
            target: None,
        }));
    }
    if damage_subject
        && let Some(restriction) = damage_cause_life_loss_restriction_from_tail(&remainder_words)
    {
        return Ok(Some(ParsedCantRestriction {
            restriction,
            target: None,
        }));
    }
    if let Some(restriction) = simple_negated_object_restriction(&remainder_words, &filter) {
        // `remainder_words` are normalized copies: claim the tail by span.
        crate::word_claims::claim_tokens(&remainder_tokens);
        return Ok(Some(ParsedCantRestriction {
            restriction,
            target,
        }));
    }
    if let ["be", "countered", "by", source_words @ ..] = remainder_words.as_slice()
        && !source_words.is_empty()
    {
        let sources = parse_object_filter(&remainder_tokens[3..], false)?;
        // "be countered by", read before the source filter.
        crate::word_claims::claim_tokens(&remainder_tokens[..3]);
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::be_countered_from(filter, sources), target,
        }));
    }
    if let Some(restriction) = limited_requirement_target_restriction(&remainder_tokens, &filter)? {
        return Ok(Some(ParsedCantRestriction {
            restriction,
            target,
        }));
    }
    if let Some(restriction) = source_filtered_target_restriction(&remainder_tokens, &filter)? {
        return Ok(Some(ParsedCantRestriction {
            restriction,
            target,
        }));
    }

    // "can't attack Jaces you control" (Jace, Multiverse Architect): a ban
    // on choosing particular planeswalkers or battles as attack targets.
    if remainder_words.first() == Some(&"attack")
        // "can't attack unless defending player controls an Island" (Veiled
        // Serpent's granted rule) is a condition, not attacked permanents.
        && !matches!(
            remainder_words.get(1),
            Some(&"you") | Some(&"alone") | Some(&"unless") | Some(&"if") | None
        )
        // "its owner or planeswalkers its owner controls" names a player as
        // well; the typed tail below owns it.
        && restriction_grammar::parse_negated_object_tail_words(&remainder_words)
            != Some(NegatedObjectTailShape::AttackOwnerOrPlaneswalkers)
        && let Some(permanents) = crate::grammar::primitives::probe_shape(parse_object_filter(
            &remainder_tokens[1..],
            false,
        ))
        && (!permanents.subtypes.is_empty()
            || permanents.card_types.contains(&crate::types::CardType::Planeswalker)
            || permanents.card_types.contains(&crate::types::CardType::Battle))
    {
        // The verb before the attacked permanents' filter.
        crate::word_claims::claim_tokens(&remainder_tokens[..1]);
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::attack_permanents(filter, permanents),
            target,
        }));
    }

    // "Creatures you control can't be cast using \"relocate\"": no player may
    // cast a matching object by that named price. The price name is the
    // explicit custom identity the spell's cast receipt would record.
    if let ["be", "cast", "using", name @ ..] = remainder_words.as_slice()
        && !name.is_empty()
        && name.iter().all(|word| word.chars().all(|ch| ch.is_ascii_alphabetic() || ch == '-'))
    {
        crate::word_claims::claim_tokens(&tokens[neg_start..]);
        let spells = filter;
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::cast_spells_matching(
                PlayerFilter::Any,
                spells.with_ability_marker(format!("using {}", name.join(" ").to_ascii_lowercase())),
            ),
            target,
        }));
    }
    // "The Aetherspark can't be attacked": no creature may choose the
    // restricted permanent as the object it attacks (CR 508.1b).
    if remainder_words.as_slice() == ["be", "attacked"] {
        crate::word_claims::claim_tokens(&remainder_tokens);
        return Ok(Some(ParsedCantRestriction {
            restriction: Restriction::attack_permanents(ObjectFilter::creature(), filter),
            target,
        }));
    }
    use restriction_grammar::NegatedObjectTailShape;
    let tail_shape = restriction_grammar::parse_negated_object_tail_words(&remainder_words);
    // "they can't attack you ..." after a player-actor trigger (Sandswirl
    // Wanderglyph): the pronoun names the triggering player, so the
    // restricted attackers are the creatures that player controls.
    let player_pronoun_attackers = || {
        let mut attackers = ObjectFilter::creature();
        attackers.controller = Some(PlayerFilter::ControllerOf(
            crate::filter::ObjectRef::Tagged(
                crate::tag::CompilerReferenceTag::Triggering.bind().into(),
            ),
        ));
        attackers
    };
    // Only a bare object back-reference ("they" bound to the triggering
    // spell) is reinterpreted; a subject already resolved to a player's
    // creatures ("creatures that player controls") keeps its filter.
    let player_pronoun_subject = subject_words.as_slice() == ["they"]
        && !filter.tagged_constraints.is_empty()
        && filter.controller.is_none()
        && filter.card_types.is_empty();
    let restriction = match tail_shape {
        Some(NegatedObjectTailShape::BecomeSuspected) => Restriction::BecomeSuspected(filter),
        Some(NegatedObjectTailShape::AttackYouOrPlaneswalkers) if player_pronoun_subject => {
            Restriction::attack_player_or_planeswalkers_controlled_by(
                player_pronoun_attackers(),
                PlayerFilter::You,
            )
        }
        Some(NegatedObjectTailShape::AttackYou) => {
            Restriction::attack_player(filter, PlayerFilter::You)
        }
        Some(NegatedObjectTailShape::AttackYouOrPlaneswalkers) => {
            Restriction::attack_player_or_planeswalkers_controlled_by(filter, PlayerFilter::You)
        }
        Some(NegatedObjectTailShape::AttackOwnerOrPlaneswalkers) if filter.source => {
            Restriction::attack_player_or_planeswalkers_controlled_by(
                filter,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::tagged(
                    ironsmith_core::SOURCE_OBJECT_TAG,
                )),
            )
        }
        Some(NegatedObjectTailShape::BeBlockedExceptBy { payload_words })
            if remainder_words.len() > payload_words =>
        {
            let blocker_tokens = trim_commas(&remainder_tokens[payload_words..]);
            // Reuse the typed keyword restriction reader before the general
            // object-filter path, whose conjunction cannot invert an OR list.
            let mut blocking_clause = crate::lexer::synthetic_word_tokens(&[
                "can't", "be", "blocked", "except", "by",
            ]);
            blocking_clause.extend_from_slice(&blocker_tokens);
            if let Some(crate::grammar::activation_costs::cant_shapes::BlockingCantFact::DisallowedBlockers {
                filter: blockers, ..
            }) = crate::grammar::activation_costs::cant_shapes::parse_blocking_cant_fact_tokens(&blocking_clause)
            {
                return Ok(Some(ParsedCantRestriction {
                    restriction: Restriction::block_specific_attacker(blockers, filter),
                    target,
                }));
            }
            let allowed_blocker_filter = parse_and_or_disjunction_filter(&blocker_tokens)?
                .or(parse_subject_object_filter(&blocker_tokens)?)
                .or_else(|| {
                    crate::grammar::primitives::probe_shape(parse_object_filter(
                        &blocker_tokens,
                        false,
                    ))
                })
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported negated restriction tail (clause: '{}')",
                        crate::lexer::token_word_refs(tokens).join(" ")
                    ))
                })?;
            let blocker_filter = invert_except_by_blocker_filter(&allowed_blocker_filter)
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported except-by blocker filter (clause: '{}')",
                        crate::lexer::token_word_refs(tokens).join(" ")
                    ))
                })?;
            Restriction::block_specific_attacker(blocker_filter, filter)
        }
        Some(NegatedObjectTailShape::BeBlockedBy { payload_words })
            if remainder_words.len() > payload_words =>
        {
            let mut blocking_clause = crate::lexer::synthetic_word_tokens(&["can't"]);
            blocking_clause.extend_from_slice(&remainder_tokens);
            if let Some(crate::grammar::activation_costs::cant_shapes::BlockingCantFact::MaximumBlockers {
                maximum_blockers, ..
            }) = crate::grammar::activation_costs::cant_shapes::parse_blocking_cant_fact_tokens(&blocking_clause) {
                Restriction::MaximumBlockers { filter, maximum: maximum_blockers }
            } else {
            let mut blocker_tokens = trim_commas(&remainder_tokens[payload_words..]);
            // "can't be blocked by creatures with greater power" compares each
            // blocker with the restricted attacker, not a fixed number.
            let mut greater_power_than_attacker = None;
            {
                let blocker_words = crate::lexer::token_word_refs(&blocker_tokens);
                if blocker_words.len() > 3
                    && blocker_words[blocker_words.len() - 3..] == ["with", "greater", "power"]
                {
                    let attacker_power = if filter.source {
                        Some(crate::effect::Value::SourcePower)
                    } else {
                        filter
                            .tagged_constraints
                            .iter()
                            .find(|constraint| {
                                constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                            })
                            .map(|constraint| {
                                crate::effect::Value::PowerOf(Box::new(
                                    crate::target::ChooseSpec::Tagged(constraint.tag.clone()),
                                ))
                            })
                    };
                    if let Some(attacker_power) = attacker_power {
                        let keep = blocker_tokens
                            .iter()
                            .enumerate()
                            .filter(|(_, token)| token.matches_word("with"))
                            .map(|(idx, _)| idx)
                            .last()
                            .unwrap_or(blocker_tokens.len());
                        // "with greater power": the blocker-versus-attacker
                        // power comparison this restriction builds.
                        crate::word_claims::claim_tokens(&blocker_tokens[keep..]);
                        blocker_tokens = blocker_tokens[..keep].to_vec();
                        greater_power_than_attacker = Some(attacker_power);
                    }
                }
            }
            // "black and/or red creatures" (Sacred Knight): color adjectives
            // over one shared creature noun are one color-set filter. Splitting
            // on "and/or" would leave the first arm without its noun ("black
            // permanents and/or red creatures").
            let shared_noun_color_union = restriction_grammar::parse_and_or_separator_facts_tokens(
                &blocker_tokens,
            )
            .and_then(|_| {
                crate::grammar::primitives::probe_shape(parse_object_filter(&blocker_tokens, false))
            })
            .filter(|filter| {
                filter.any_of.is_empty()
                    && filter.colors.is_some()
                    && filter.card_types.as_slice() == [crate::types::CardType::Creature]
            });
            let mut blocker_filter = shared_noun_color_union
                .or(parse_and_or_disjunction_filter(&blocker_tokens)?)
                .or(parse_subject_object_filter(&blocker_tokens)?)
                .or_else(|| {
                    crate::grammar::primitives::probe_shape(parse_object_filter(
                        &blocker_tokens,
                        false,
                    ))
                })
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported negated restriction tail (clause: '{}')",
                        crate::lexer::token_word_refs(tokens).join(" ")
                    ))
                })?;
            if let Some(attacker_power) = greater_power_than_attacker {
                blocker_filter.power = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(
                    attacker_power,
                )));
            }
            Restriction::block_specific_attacker(blocker_filter, filter)
            }
        }
        Some(NegatedObjectTailShape::BeActivated) => match ability_scope {
            Some(ActivatedAbilityScope::All) => Restriction::activate_abilities_of(filter),
            Some(ActivatedAbilityScope::TapCostOnly) => {
                Restriction::activate_tap_abilities_of(filter)
            }
            None => {
                return Err(CardTextError::ParseError(format!(
                    "unsupported negated restriction tail (clause: '{}')",
                    crate::lexer::token_word_refs(tokens).join(" ")
                )));
            }
        },
        Some(NegatedObjectTailShape::BeActivatedUnlessManaAbilities) => match ability_scope {
            Some(ActivatedAbilityScope::All) => Restriction::activate_non_mana_abilities_of(filter),
            Some(ActivatedAbilityScope::TapCostOnly) | None => {
                return Err(CardTextError::ParseError(format!(
                    "unsupported negated restriction tail (clause: '{}')",
                    crate::lexer::token_word_refs(tokens).join(" ")
                )));
            }
        },
        Some(NegatedObjectTailShape::Block { payload_words })
            if remainder_words.len() > payload_words =>
        {
            let attacker_tokens = trim_commas(&remainder_tokens[payload_words..]);
            // "can't block as long as <condition>" is a conditional plain
            // block restriction, not a restriction naming an attacker.
            if crate::word_primitives::parse_sequence_complete(
                crate::lexer::token_word_refs(&attacker_tokens)
                    .get(..3)
                    .unwrap_or_default(),
                &["as", "long", "as"],
            ) {
                return Ok(None);
            }
            let attacker_filter = parse_and_or_disjunction_filter(&attacker_tokens)?
                .or(parse_subject_object_filter(&attacker_tokens)?)
                .or_else(|| {
                    crate::grammar::primitives::probe_shape(parse_object_filter(
                        &attacker_tokens,
                        false,
                    ))
                })
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported negated restriction tail (clause: '{}')",
                        crate::lexer::token_word_refs(tokens).join(" ")
                    ))
                })?;
            Restriction::block_specific_attacker(filter, attacker_filter)
        }
        None if is_supported_untap_restriction_tail(&remainder_words) => {
            // The negation and the complete untap tail.
            crate::word_claims::claim_tokens(&tokens[neg_start..]);
            Restriction::untap(filter)
        }
        None if restriction_grammar::parse_effect_action_restriction_tail_words(
            &remainder_words,
        )
        .is_some() =>
        {
            return Ok(None);
        }
        _ => {
            return Err(CardTextError::ParseError(format!(
                "unsupported negated restriction tail (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            )));
        }
    };

    Ok(Some(ParsedCantRestriction {
        restriction,
        target,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivatedAbilityScope {
    All,
    TapCostOnly,
}

#[derive(Debug, Clone)]
pub struct ParsedActivatedAbilitySubject {
    filter: ObjectFilter,
    target: Option<TargetAst>,
    scope: ActivatedAbilityScope,
}

pub fn strip_trailing_possessive_token(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    crate::grammar::activation_restrictions::parse_activation_possessive_owner_tokens(tokens)
}

pub fn parse_activated_ability_subject(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedActivatedAbilitySubject>, CardTextError> {
    if tokens.is_empty() {
        return Ok(None);
    }

    let words = crate::lexer::token_word_refs(tokens);
    if matches!(
        words.as_slice(),
        ["its", "activated", "abilities"] | ["their", "activated", "abilities"]
            | ["its", "abilities"] | ["their", "abilities"]
    ) {
        // The referenced object's activated abilities, read whole.
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(ParsedActivatedAbilitySubject {
            filter: ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()),
            target: None,
            scope: ActivatedAbilityScope::All,
        }));
    }

    let Some(owner_shape) = restriction_grammar::parse_activated_ability_owner_shape_tokens(tokens)
    else {
        return Ok(None);
    };
    let owner_tokens = trim_commas(&tokens[owner_shape.owner_tokens]);
    let scope = match owner_shape.scope {
        restriction_grammar::ActivatedAbilityOwnerScope::All => ActivatedAbilityScope::All,
        restriction_grammar::ActivatedAbilityOwnerScope::TapCostOnly => {
            ActivatedAbilityScope::TapCostOnly
        }
    };

    if owner_tokens.is_empty() {
        return Ok(None);
    }
    let normalized_owner_tokens = strip_trailing_possessive_token(&owner_tokens);

    let owner_words = crate::lexer::token_word_refs(&normalized_owner_tokens);
    if restriction_grammar::parse_it_owner_reference_words(&owner_words).is_some() {
        return Ok(Some(ParsedActivatedAbilitySubject {
            filter: ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()),
            target: Some(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                span_from_tokens(tokens),
            )),
            scope,
        }));
    }

    if starts_with_target_indicator(&normalized_owner_tokens) {
        let target = parse_target_phrase(&normalized_owner_tokens)?;
        let mut filter = target_ast_to_object_filter(target.clone()).ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported target restriction subject (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            ))
        })?;
        ensure_it_tagged_constraint(&mut filter);
        return Ok(Some(ParsedActivatedAbilitySubject {
            filter,
            target: Some(target),
            scope,
        }));
    }

    let Some(filter) = parse_subject_object_filter(&normalized_owner_tokens)?.or_else(|| {
        crate::grammar::primitives::probe_shape(parse_object_filter(
            &normalized_owner_tokens,
            false,
        ))
    }) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported subject in negated restriction clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    };

    Ok(Some(ParsedActivatedAbilitySubject {
        filter,
        target: None,
        scope,
    }))
}

pub fn ensure_it_tagged_constraint(filter: &mut ObjectFilter) {
    if !filter
        .tagged_constraints
        .iter()
        .any(|constraint| constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
    {
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
    }
}

pub fn starts_with_possessive_activated_ability_subject(tokens: &[OwnedLexToken]) -> bool {
    restriction_grammar::parse_possessive_activated_ability_subject_tokens(tokens).is_some()
}

#[derive(Debug, Clone)]
pub struct ParsedCantRestriction {
    pub restriction: crate::effect::Restriction,
    pub target: Option<TargetAst>,
}

pub fn starts_with_target_indicator(tokens: &[OwnedLexToken]) -> bool {
    restriction_grammar::parse_target_indicator_tokens(tokens).is_some()
}

pub fn find_negation_span(tokens: &[OwnedLexToken]) -> Option<(usize, usize)> {
    crate::grammar::activation_restrictions::parse_activation_negation_span_tokens(tokens)
        .map(|span| (span.first, span.end))
}

use crate::recognition::ParseOutcome;
#[path = "activation_restriction_clauses/restriction_subject_readings.rs"]
mod restriction_subject_readings;

pub fn parse_subject_object_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    if tokens.is_empty() {
        return Ok(None);
    }

    let normalized_words = normalize_cant_word_refs(tokens);
    match restriction_grammar::parse_restriction_subject_surface_words(&normalized_words) {
        Some(restriction_grammar::RestrictionSubjectSurface::StackAbility(kind)) => {
            return Ok(Some(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: Some(crate::zone::Zone::Stack),
                stack_kind: Some(kind),
                ..Default::default()
            })));
        }
        Some(restriction_grammar::RestrictionSubjectSurface::Damage) => {
            return Ok(Some(ObjectFilter::default()));
        }
        Some(restriction_grammar::RestrictionSubjectSurface::Source) => {
            return Ok(Some(ObjectFilter::source()));
        }
        Some(restriction_grammar::RestrictionSubjectSurface::TaggedObjectPronoun) => {
            return Ok(Some(ObjectFilter::tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
            )));
        }
        Some(restriction_grammar::RestrictionSubjectSurface::Player) | None => {}
    }

    let words_all = crate::lexer::token_word_refs(tokens);
    if let Some(shape) = restriction_grammar::parse_dealt_damage_by_source_subject_words(&words_all)
    {
        let word_view = crate::grammar::primitives::TokenWordView::new(tokens);
        let Some(base_end) = word_view.map_word_or_end_to_token_boundary(shape.base_word_count)
        else {
            return Ok(None);
        };
        let base_tokens = trim_commas(&tokens[..base_end]);
        let mut filter = parse_object_filter_lexed(&base_tokens, false)?;
        filter.dealt_damage_by_source_this_turn = Some(shape.damager);
        return Ok(Some(filter));
    }
    if restriction_grammar::parse_power_or_toughness_subject_words(&words_all).is_some() {
        return Err(CardTextError::ParseError(format!(
            "unsupported subject object filter (clause: '{}')",
            words_all.join(" ")
        )));
    }
    let input = restriction_subject_readings::RestrictionSubject { tokens };
    match restriction_subject_readings::read(&input) {
        ParseOutcome::Match(matched) => return Ok(Some(matched.value.value)),
        ParseOutcome::NoMatch => {}
        ParseOutcome::Error(diagnostic) => return Err(diagnostic.into_card_text_error()),
    }
    // A plain object filter is the fallback for what no typed subject reads.
    if let Some(filter) = restriction_subject_readings::read_object_filter(&input)? {
        return Ok(Some(filter));
    }
    let target = parse_target_phrase(tokens).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported subject target phrase (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;

    Ok(target_ast_to_object_filter(target))
}

#[cfg(test)]
mod blocker_union_tests {
    use super::*;
    use crate::filter::Comparison;
    use crate::lexer::lex_line;

    fn parse_blockers(text: &str) -> ObjectFilter {
        let tokens = lex_line(text, 0).expect("blocking restriction should lex");
        let parsed = parse_negated_object_restriction_clause(&tokens)
            .expect("blocking restriction should route")
            .expect("blocking restriction should parse");
        let crate::effect::Restriction::BlockSpecificAttacker { blockers, .. } = parsed.restriction
        else {
            panic!("expected a blocker restriction");
        };
        blockers
    }

    #[test]
    fn except_by_keyword_disjunction_excludes_neither_allowed_keyword() {
        let tokens = lex_line(
            "Target Frog you control can't be blocked except by creatures with flying or reach.", 0,
        ).unwrap();
        let parsed = parse_negated_object_restriction_clause(&tokens).unwrap().unwrap();
        assert!(parsed.target.is_some(), "the Frog remains a target");
        let crate::effect::Restriction::BlockSpecificAttacker { blockers, .. } = parsed.restriction else {
            panic!("expected a blocker restriction");
        };
        assert!(blockers.excluded_static_abilities.contains(&crate::static_abilities::StaticAbilityId::Flying));
        assert!(blockers.excluded_static_abilities.contains(&crate::static_abilities::StaticAbilityId::Reach));
        assert!(blockers.static_abilities.is_empty());
    }

    #[test]
    fn negated_restriction_display_preserves_mana_symbols() {
        for (text, expected) in [
            (
                "noncreature spells with {X} in their mana costs can't be cast.",
                "noncreature spells with {X} in their mana costs can't be cast",
            ),
            (
                "activated abilities with {T} in their costs can't be activated.",
                "activated abilities with {T} in their costs can't be activated",
            ),
            (
                "spells with {W/U} in their mana costs can't be cast.",
                "spells with {W/U} in their mana costs can't be cast",
            ),
        ] {
            let tokens = lex_line(text, 0).expect("restriction should lex");
            assert_eq!(format_negated_restriction_display(&tokens), expected);
        }
    }

    #[test]
    fn named_self_subject_is_preserved_in_negated_restriction_display() {
        let tokens = lex_line("Locke can't be blocked by creatures with greater power.", 0)
            .expect("named restriction should lex");
        let named = format_negated_restriction_display(&tokens);
        assert_eq!(
            named,
            "Locke can't be blocked by creatures with greater power"
        );

        let ordinary = lex_line(
            "This creature can't be blocked by creatures with greater power.",
            0,
        )
        .expect("ordinary restriction should lex");
        assert_eq!(
            format_negated_restriction_display(&ordinary),
            "this creature can't be blocked by creatures with greater power"
        );
    }

    #[test]
    fn explicit_and_or_blocker_arms_keep_independent_qualifiers() {
        let blockers = parse_blockers(
            "Target creature can't be blocked by creatures with power 2 or less and/or Walls.",
        );

        assert_eq!(blockers.any_of.len(), 2, "{blockers:#?}");
        assert_eq!(
            blockers.union_connective(),
            crate::filter::ObjectFilterUnionConnective::AndOr
        );
        assert!(
            blockers
                .any_of
                .iter()
                .any(|branch| branch.power == Some(Comparison::LessThanOrEqual(2))),
            "{blockers:#?}"
        );
        assert!(
            blockers
                .any_of
                .iter()
                .any(|branch| branch.subtypes.contains(&Subtype::Wall)),
            "{blockers:#?}"
        );
    }

    #[test]
    fn except_by_and_or_union_inverts_every_allowed_arm() {
        let blockers = parse_blockers(
            "Target creature can't be blocked except by artifact creatures and/or red creatures.",
        );

        assert!(
            blockers.excluded_card_types.contains(&CardType::Artifact),
            "{blockers:#?}"
        );
        assert!(
            blockers.excluded_colors.contains(crate::Color::Red),
            "{blockers:#?}"
        );
    }

    #[test]
    fn plural_restriction_subject_preserves_its_head_noun_number() {
        let tokens = lex_line("creatures that player controls can't attack this turn.", 0)
            .expect("plural attack restriction should lex");
        let parsed = parse_negated_object_restriction_clause(&tokens)
            .expect("plural attack restriction should parse")
            .expect("expected a typed restriction");
        let crate::effect::Restriction::Attack(filter) = parsed.restriction else {
            panic!("expected an attack restriction");
        };

        assert!(filter.has_plural_object_noun_surface(), "{filter:#?}");
    }

    #[test]
    fn effect_restrictions_inherit_it_and_they_subjects() {
        for (text, expected_subtype) in [
            (
                "Clerics your opponents control can't block, and they can't attack you.",
                Subtype::Cleric,
            ),
            (
                "Rogues your opponents control can't block, and they can't attack you.",
                Subtype::Rogue,
            ),
        ] {
            let tokens = lex_line(text, 0).expect("restriction should lex");
            let restrictions = parse_cant_restrictions(&tokens)
                .expect("restriction conjunction should parse")
                .expect("expected typed restrictions");
            assert_eq!(restrictions.len(), 2, "{text}: {restrictions:#?}");
            let crate::effect::Restriction::Block(blockers) = &restrictions[0].restriction else {
                panic!("expected block restriction for {text}: {restrictions:#?}");
            };
            // Bare "can't attack you" is the player-only restriction; the
            // planeswalker-covering variant requires the authored
            // "or planeswalkers you control" tail.
            let crate::effect::Restriction::AttackPlayer {
                attackers,
                player: PlayerFilter::You,
            } = &restrictions[1].restriction
            else {
                panic!("expected attack restriction for {text}: {restrictions:#?}");
            };
            assert_eq!(blockers, attackers, "{text}");
            assert!(blockers.subtypes.contains(&expected_subtype), "{text}");
        }
    }

    #[test]
    fn source_relative_damage_subject_keeps_the_affected_creature_set() {
        let tokens = lex_line("Creatures dealt damage by this creature this turn", 0)
            .expect("source-relative restriction subject should lex");
        let filter = parse_subject_object_filter(&tokens)
            .expect("source-relative restriction subject should parse")
            .expect("source-relative restriction subject should produce a filter");

        assert!(!filter.source, "{filter:#?}");
        assert!(
            filter.card_types.contains(&CardType::Creature),
            "{filter:#?}"
        );
        assert_eq!(
            filter.dealt_damage_by_source_this_turn,
            Some(ironsmith_core::DamagedBySource::ThisCreature),
            "{filter:#?}"
        );
    }
}

#[cfg(test)]
mod stack_ability_subject_tests {
    use super::*;

    #[test]
    fn counter_restrictions_accept_stack_ability_subjects() {
        use crate::filter::StackObjectKind;
        for (text, kind) in [
            ("Abilities", StackObjectKind::Ability),
            ("Activated abilities", StackObjectKind::ActivatedAbility),
            ("Triggered abilities", StackObjectKind::TriggeredAbility),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let filter = parse_subject_object_filter(&tokens).unwrap().unwrap();
            assert_eq!(filter.zone, Some(crate::zone::Zone::Stack));
            assert_eq!(filter.stack_kind, Some(kind));
        }
        let tokens = crate::lexer::lex_line("Spells and abilities can't be countered.", 0).unwrap();
        let restrictions = parse_cant_restrictions(&tokens).unwrap().unwrap();
        assert!(!restrictions.is_empty());
        assert!(
            restrictions
                .iter()
                .all(|r| matches!(r.restriction, crate::effect::Restriction::BeCountered(_)))
        );
    }
}

#[cfg(test)]
mod conditional_attachment_subject_tests {
    use super::*;
    #[test]
    fn binds_attachment_pronoun_in_conditional_restriction() {
        let tokens = crate::lexer::lex_line(
            "As long as enchanted creature is face down, it can't be turned face up.",
            0,
        )
        .unwrap();
        let (condition, remainder) = strip_static_restriction_condition(&tokens)
            .unwrap()
            .unwrap();
        assert!(
            matches!(condition, PredicateAst::AttachedToSourceMatches(filter) if filter.face_down == Some(true))
        );
        assert_eq!(
            &crate::lexer::parser_token_word_refs(&remainder)[..2],
            &["enchanted", "creature"]
        );
    }
}

#[cfg(test)]
mod scoped_action_prohibition_tests {
    use super::*;
    #[test]
    fn static_mixed_action_rule_keeps_both_hand_origins() {
        let tokens =
            crate::lexer::lex_line("You can't play lands or cast spells from your hand.", 0)
                .unwrap();
        let abilities = super::super::activation_costs::parse_cant_clauses(&tokens)
            .unwrap()
            .unwrap();
        assert_eq!(abilities.len(), 1);
        let ironsmith_core::StaticAbilityPayload::RuleRestriction {
            restriction,
            additional_restrictions,
            ..
        } = &abilities[0].payload
        else {
            panic!("typed restrictions");
        };
        let crate::effect::Restriction::PlayLandsMatching(PlayerFilter::You, lands) = restriction
        else {
            panic!("land rule");
        };
        let [crate::effect::Restriction::CastSpellsMatching(PlayerFilter::You, spells)] =
            additional_restrictions.as_slice()
        else {
            panic!("cast rule");
        };
        assert_eq!(lands.zone, Some(Zone::Hand));
        assert_eq!(spells.zone, Some(Zone::Hand));
    }
    #[test]
    fn targeted_player_duration_is_an_effect_not_a_static_object_rule() {
        let tokens =
            crate::lexer::lex_line("Target player can't play lands this turn.", 0).unwrap();
        assert!(
            super::super::activation_costs::parse_cant_clauses(&tokens)
                .unwrap()
                .is_none()
        );
        let effects = crate::grammar::effects::parse_cant_effect_sentence(&tokens)
            .unwrap()
            .unwrap();
        let debug = format!("{effects:?}");
        assert!(debug.contains("PlayLandsMatching"), "{debug}");
        assert!(debug.contains("EndOfTurn"), "{debug}");
    }
}

#[cfg(test)]
mod zero_life_loss_tests {
    use super::*;
    #[test]
    fn loss_cause_qualifier_is_preserved() {
        let tokens =
            crate::lexer::lex_line("You don't lose the game for having 0 or less life.", 0)
                .unwrap();
        let parsed = parse_cant_restriction_clause(&tokens).unwrap().unwrap();
        assert_eq!(
            parsed.restriction,
            crate::effect::Restriction::LoseGameForZeroLife(PlayerFilter::You)
        );
        let tokens = crate::lexer::lex_line("You can't lose the game.", 0).unwrap();
        let parsed = parse_cant_restriction_clause(&tokens).unwrap().unwrap();
        assert_eq!(
            parsed.restriction,
            crate::effect::Restriction::LoseGame(PlayerFilter::You)
        );
    }
}

#[cfg(test)]
mod actual_player_life_restriction_tests {
    use super::*;
    #[test]
    fn threshold_is_typed_and_the_attack_target_class_stays_player_only() {
        for (text,threshold) in [
            ("This creature can't attack players with 10 or more life.",10),
            ("This creature can't attack players with 17 or more life.",17),
        ] {
            let tokens=crate::lexer::lex_line(text,0).unwrap();
            let parsed=parse_cant_restriction_clause(&tokens).unwrap().unwrap();
            let crate::effect::Restriction::ObjectRule {rule:ironsmith_core::ObjectRule::CantAttackPlayersWithLife {comparison,threshold:bound},..}=parsed.restriction else {panic!("wrong attack-target scope");};
            assert_eq!(comparison,ironsmith_core::ValueComparisonOperator::GreaterThanOrEqual);
            assert_eq!(bound,threshold);
        }
        for text in [
            "This creature can't attack players with 10 or more life tomorrow.",
            "This creature can't attack players with 10 or more cards.",
            "This creature can't attack players with nonsense life.",
        ] {
            let tokens=crate::lexer::lex_line(text,0).unwrap();
            assert!(!matches!(parse_cant_restriction_clause(&tokens),Ok(Some(_))),"{text}");
        }
    }
}
