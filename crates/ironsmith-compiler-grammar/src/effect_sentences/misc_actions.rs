use super::*;
use crate::cards::builders::DelayedEffectAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use crate::cards::builders::{
    ChooseOneModeAst, KeywordActionAst, LibraryActionAst, SubjectVerbActionAst, TurnStructureActionAst,
    SubjectVerbEffectAst, SubjectVerbRoleAst, SubjectVerbSubjectAst,
};
use crate::grammar::effects::for_each_shapes::parse_fixed_pt_alternative_shape;
use crate::grammar::effects::misc_action_shapes::{
    self, BecomePlayerSurface, EndActionShape, FlipTargetSurface, SkipActionKind,
    SwitchTargetSurface, UntapActionShape, parse_conjoined_untap_all_tokens,
};
use crate::grammar::effects::parse_inline_creature_type_choice_tokens;
use crate::grammar::leaf::parse_leaf_mana_cost_prefix_tokens;
use crate::grammar::shared_util::value_semantics::parse_equal_to_aggregate_filter_value;
use crate::lexer::token_slice_at_is;

const ENERGY_WORD: &str = "e";
const TICKET_WORD: &str = "tk";
const ALL_OR_EACH_WORDS: &[&str] = &["all", "each"];
const ENERGY_COUNTER_PAY_IGNORED_WORDS: &[&str] = &["and", "or", "energy", "counter", "counters"];
const ENERGY_TEXT_WORD: &str = "energy";

fn misc_word_is_any(word: &str, choices: &[&str]) -> bool {
    misc_action_shapes::parse_misc_word_choice(word, choices)
}

fn mana_group_token_matches_symbol(token: &OwnedLexToken, expected: &str) -> bool {
    if token.kind != TokenKind::ManaGroup {
        return false;
    }
    let Some(symbol) = token.mana_group_inner() else {
        return false;
    };
    symbol.eq_ignore_ascii_case(expected)
}

fn token_is_word(token: &OwnedLexToken, expected: &str) -> bool {
    token.as_word().is_some_and(|word| word == expected)
}

fn energy_symbol_token(token: &OwnedLexToken) -> bool {
    token_is_word(token, ENERGY_WORD) || mana_group_token_matches_symbol(token, ENERGY_WORD)
}

fn exact_pay_component(tokens: &[OwnedLexToken], player: PlayerAst) -> Option<EffectAst> {
    let tokens = trim_commas(tokens);
    if tokens.is_empty() {
        return None;
    }

    if let Some((amount, used)) = parse_value(&tokens)
        && token_slice_at_is(&tokens, used, "life")
        && trim_commas(&tokens[used + 1..]).is_empty()
    {
        return Some(EffectAst::subject_verb_pay_life(player, amount));
    }

    if let Some((amount, used)) = parse_value(&tokens)
        && tokens
            .get(used)
            .is_some_and(|token| token.as_word().is_some_and(|word| word == ENERGY_TEXT_WORD))
        && trim_commas(&tokens[used + 1..]).is_empty()
    {
        return Some(EffectAst::subject_verb_pay_energy(player, amount));
    }

    let parsed = parse_leaf_mana_cost_prefix_tokens(&tokens)?;
    (parsed.consumed == tokens.len()).then(|| EffectAst::subject_verb_pay_mana(player, parsed.cost))
}

fn parse_compound_pay(tokens: &[OwnedLexToken], player: PlayerAst) -> Option<EffectAst> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    for (idx, token) in tokens.iter().enumerate() {
        if token.as_word().is_some_and(|word| word == "and") {
            parts.push(trim_commas(&tokens[start..idx]));
            start = idx + 1;
        }
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(trim_commas(&tokens[start..]));
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }

    let mut effects = Vec::new();
    for part in parts {
        effects.push(exact_pay_component(&part, player)?);
    }
    (effects.len() > 1).then_some(EffectAst::Sequence { effects })
}

fn ticket_symbol_token(token: &OwnedLexToken) -> bool {
    token_is_word(token, TICKET_WORD) || mana_group_token_matches_symbol(token, TICKET_WORD)
}

fn subject_verb_player_effect(
    role: SubjectVerbRoleAst,
    player: PlayerAst,
    action: SubjectVerbActionAst,
) -> EffectAst {
    EffectAst::SubjectVerb(SubjectVerbEffectAst {
        subject: SubjectVerbSubjectAst { role, player },
        action,
    })
}

pub fn parse_become(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let Some(SubjectAst::Player(player)) = subject else {
        return Err(CardTextError::ParseError(format!(
            "unsupported become clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    };

    if misc_action_shapes::parse_become_player_surface(tokens) == BecomePlayerSurface::Monarch {
        return Ok(EffectAst::subject_verb_become_monarch(player));
    }

    let amount = parse_value(tokens)
        .map(|(value, _)| value)
        .or_else(|| parse_starting_life_total_value(tokens, player))
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing life total amount (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            ))
        })?;
    Ok(EffectAst::subject_verb_set_life_total(player, amount))
}

pub fn parse_switch(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    use crate::effect::Until;

    // Split off trailing duration, if present.
    let (duration, remainder) =
        if let Some((duration, remainder)) = parse_restriction_duration(tokens)? {
            (duration, remainder)
        } else {
            (Until::EndOfTurn, trim_commas(tokens).to_vec())
        };

    let Some(shape) = misc_action_shapes::parse_switch_power_toughness_tokens(&remainder) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported switch clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    };
    let target = match shape.target {
        SwitchTargetSurface::Source(tokens) => TargetAst::Source(span_from_tokens(tokens)),
        SwitchTargetSurface::Tagged(tokens) => TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            span_from_tokens(tokens),
        ),
        SwitchTargetSurface::Explicit(tokens) => parse_target_phrase(tokens)?,
    };

    Ok(EffectAst::subject_verb_switch_power_toughness(
        target, duration,
    ))
}

pub fn parse_skip(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let subject_player = match subject {
        Some(SubjectAst::Player(player)) => Some(player),
        _ => None,
    };
    let shape =
        misc_action_shapes::parse_skip_action_tokens(tokens, subject_player).ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported skip clause (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            ))
        })?;
    Ok(match shape.action {
        SkipActionKind::Scheduled { kind, count } => EffectAst::subject_verb(
            SubjectVerbRoleAst::AffectedPlayer, shape.player,
            SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipScheduled { kind, count }),
        ),
        SkipActionKind::NextCombatPhaseThisTurn => {
            EffectAst::subject_verb_skip_next_combat_phase_this_turn(shape.player)
        }
        SkipActionKind::CombatPhases => EffectAst::subject_verb_skip_combat_phases(shape.player),
        SkipActionKind::DrawStep => EffectAst::subject_verb_skip_draw_step(shape.player),
        SkipActionKind::Turn => EffectAst::subject_verb_skip_turn(shape.player),
    })
}

pub fn parse_end(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let player = match subject.unwrap_or(SubjectAst::This) {
        SubjectAst::Player(player) => player,
        SubjectAst::This => PlayerAst::Implicit,
        SubjectAst::TriggeringSourceController => {
            return Err(CardTextError::ParseError(
                "unsupported triggering-source controller subject for end action".to_string(),
            ));
        }
    };

    match misc_action_shapes::parse_end_action_tokens(tokens) {
        Some(EndActionShape::Turn) => Ok(EffectAst::subject_verb_end_turn(player)),
        Some(EndActionShape::CombatPhase) => Ok(EffectAst::subject_verb_end_combat_phase(player)),
        Some(EndActionShape::EndStepLoseGame) => {
            Ok(EffectAst::subject_verb_lose_game(PlayerAst::You))
        }
        None => Err(CardTextError::ParseError(format!(
            "unsupported end clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))),
    }
}

pub fn parse_flip(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let player = match subject.unwrap_or(SubjectAst::This) {
        SubjectAst::Player(player) => player,
        SubjectAst::This => PlayerAst::Implicit,
        SubjectAst::TriggeringSourceController => {
            return Err(CardTextError::ParseError(
                "unsupported triggering-source controller subject for flip action".to_string(),
            ));
        }
    };
    let shape = misc_action_shapes::parse_flip_action_tokens(tokens);
    let effect = match shape.target {
        FlipTargetSurface::Source(None) => EffectAst::subject_verb_flip(TargetAst::Source(None)),
        FlipTargetSurface::Source(Some(tokens)) => {
            EffectAst::subject_verb_flip(TargetAst::Source(span_from_tokens(tokens)))
        }
        FlipTargetSurface::Coin => EffectAst::subject_verb_flip_coin(player),
        FlipTargetSurface::Explicit(tokens) => {
            EffectAst::subject_verb_flip(parse_target_phrase(tokens)?)
        }
    };
    Ok(if shape.delayed_until_next_end_step {
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep {
            player: PlayerFilter::Any,
            effects: vec![effect],
        })
    } else {
        effect
    })
}

pub fn parse_roll(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let player = match subject.unwrap_or(SubjectAst::This) {
        SubjectAst::Player(player) => player,
        SubjectAst::This => PlayerAst::Implicit,
        SubjectAst::TriggeringSourceController => {
            return Err(CardTextError::ParseError(
                "unsupported triggering-source controller subject for roll action".to_string(),
            ));
        }
    };
    // "roll to visit your Attractions" (CR 701.52): a keyword action, not a
    // die named by the clause.
    if matches!(
        crate::lexer::token_word_refs(tokens).as_slice(),
        ["to", "visit", "your" | "their", "attractions"]
    ) {
        // An exact roll object.
        crate::word_claims::claim_tokens(tokens);
        return Ok(EffectAst::subject_verb_roll_to_visit_attractions(player));
    }
    // "Roll the planar die." (CR 901.9): the Planechase die, not a numbered
    // die named by the clause.
    if matches!(
        crate::lexer::token_word_refs(tokens).as_slice(),
        ["the", "planar", "die"]
    ) {
        // An exact roll object.
        crate::word_claims::claim_tokens(tokens);
        return Ok(EffectAst::subject_verb_roll_planar_die(player));
    }
    // "You may roll again." (Delina, Wild Mage): another performance of the
    // roll and its result table, i.e. repeating the process. Normalization
    // binds the marker to the roll that owns the result row.
    if matches!(
        crate::lexer::token_word_refs(tokens).as_slice(),
        ["again"]
    ) && matches!(player, PlayerAst::Implicit | PlayerAst::You)
    {
        // An exact roll object.
        crate::word_claims::claim_tokens(tokens);
        return Ok(EffectAst::ForEach(
            crate::cards::builders::ForEachEffectAst::RepeatThisProcess,
        ));
    }
    // "roll five six-sided dice and store those results on it" (Centaur of
    // Attention): the results are kept on the source for later rerolls and
    // characteristic values.
    if matches!(player, PlayerAst::Implicit | PlayerAst::You)
        && let Some((Value::Fixed(count), used)) = parse_value(tokens)
        && count > 0
        && used < tokens.len()
        && let Some(dice) = misc_action_shapes::parse_roll_die_prefix_tokens(&tokens[used..])
        && matches!(
            crate::lexer::token_word_refs(&tokens[used + dice.consumed..]).as_slice(),
            ["and", "store", "those", "results", "on", "it" | "this"]
                | ["and", "store", "those", "results", "on", "this", "creature" | "permanent"]
        )
    {
        crate::word_claims::claim_tokens(&tokens[used + dice.consumed..]);
        return Ok(EffectAst::RollAndStoreDieResults(
            ironsmith_core::RollAndStoreDieResultsEffect::new(
                PlayerFilter::You,
                count as u32,
                dice.sides,
            ),
        ));
    }
    // "roll X d6" / "roll two six-sided dice": several dice rolled at once,
    // whose results are read back as their total (CR 706.2).
    if let Some((count, used)) = parse_value(tokens)
        && used < tokens.len()
        && !matches!(count, Value::Fixed(1))
        && let Some(dice) = misc_action_shapes::parse_roll_die_prefix_tokens(&tokens[used..])
        && dice.consumed == tokens.len() - used
    {
        return Ok(EffectAst::subject_verb_roll_dice_total_with_surface(
            player,
            count,
            dice.sides,
            dice.surface,
        ));
    }
    let Some(shape) = misc_action_shapes::parse_roll_die_prefix_tokens(tokens) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported roll clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    };
    let tail = &tokens[shape.consumed..];
    // "roll a six-sided die twice" (Vedalken Squirrel-Whacker): two rolls
    // read back as "the first result" and "the second result".
    if crate::lexer::token_word_refs(tail).as_slice() == ["twice"] {
        crate::word_claims::claim_tokens(tail);
        return Ok(EffectAst::subject_verb_roll_die_repeatedly_in_order_with_surface(
            player,
            2,
            shape.sides,
            shape.surface,
        ));
    }
    if let Some(effect) = parse_roll_plus_dice_per_mana_spent(player, &shape, tail)? {
        return Ok(effect);
    }
    // "roll a d20 for each player being attacked and ignore all but the
    // highest roll" (Iron Mastiff): one die per defending player, keeping
    // only the highest result.
    if let [
        "for",
        "each",
        "player" | "opponent",
        "being",
        "attacked",
        "and",
        "ignore",
        "all",
        "but",
        "the",
        "highest",
        "roll",
    ] = crate::lexer::token_word_refs(tail).as_slice()
    {
        // An exact per-defender roll tail.
        crate::word_claims::claim_tokens(tail);
        return Ok(EffectAst::subject_verb_roll_dice_highest_with_surface(
            player,
            Value::PlayersBeingAttacked,
            shape.sides,
            shape.surface,
        ));
    }
    let result_modifier = if tail.is_empty() {
        None
    } else {
        let [and, operation, value_tokens @ ..] = tail else {
            return Err(CardTextError::ParseError("incomplete die-result arithmetic".into()));
        };
        if !and.is_word("and") || !operation.is_any_word(&["add", "subtract"]) {
            return Err(CardTextError::ParseError("unsupported trailing die-roll tokens".into()));
        }
        if value_tokens.iter().any(|token| !matches!(token.kind,
            crate::lexer::TokenKind::Word | crate::lexer::TokenKind::Number))
        {
            return Err(CardTextError::ParseError("unsupported token in die-result arithmetic".into()));
        }
        let Some((value, used)) = parse_value(value_tokens) else {
            return Err(CardTextError::ParseError("unsupported die-result arithmetic value".into()));
        };
        if used != value_tokens.len() {
            return Err(CardTextError::ParseError("unconsumed die-result arithmetic tokens".into()));
        }
        // "and add|subtract": the result arithmetic.
        crate::word_claims::claim_tokens(&tail[..2]);
        Some(if operation.is_word("add") {
            ironsmith_core::effect::DieResultModifier::Add(value)
        } else {
            ironsmith_core::effect::DieResultModifier::Subtract(value)
        })
    };
    let mut effect = EffectAst::subject_verb_roll_die_with_surface(player, shape.sides, shape.surface);
    if let EffectAst::SubjectVerb(subject) = &mut effect
        && let SubjectVerbActionAst::Random(crate::cards::builders::RandomActionAst::RollDie {
            result_modifier: modifier, ..
        }) = &mut subject.action
    {
        *modifier = result_modifier;
    }
    Ok(effect)
}

/// "Roll a six-sided die plus an additional six-sided die for each mana from
/// Treasures spent to activate this ability." (Mr. House): one roll, then one
/// more roll per qualifying mana spent on the activation (CR 706.1).
fn parse_roll_plus_dice_per_mana_spent(
    player: PlayerAst,
    shape: &misc_action_shapes::RollDieShape,
    tail: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(tail);
    let Some(die_idx) = words.iter().position(|word| *word == "die") else {
        return Ok(None);
    };
    if words.get(..3) != Some(&["plus", "an", "additional"][..])
        || words.get(die_idx + 1..die_idx + 5) != Some(&["for", "each", "mana", "from"][..])
    {
        return Ok(None);
    }
    let Some(spent_idx) = words.iter().position(|word| *word == "spent") else {
        return Ok(None);
    };
    if words.get(spent_idx..) != Some(&["spent", "to", "activate", "this", "ability"][..])
        || spent_idx <= die_idx + 5
    {
        return Ok(None);
    }
    let view = crate::lexer::TokenWordView::new(tail);
    let (Some(die_span), Some(filter_span)) = (
        view.token_span_for_words(3, die_idx + 1),
        view.token_span_for_words(die_idx + 5, spent_idx),
    ) else {
        return Ok(None);
    };
    let mut additional = crate::lexer::lex_line("a", 0)?;
    additional.extend_from_slice(&tail[die_span]);
    let Some(additional_shape) = misc_action_shapes::parse_roll_die_prefix_tokens(&additional)
    else {
        return Ok(None);
    };
    if additional_shape.sides != shape.sides {
        return Ok(None);
    }
    let source_filter = parse_object_filter(&tail[filter_span.clone()], false)?;
    // "plus an additional <die> for each mana from" and "spent to activate
    // this ability" around the filter, matched word for word above (the
    // additional die is read through its copy).
    crate::word_claims::claim_tokens(&tail[..filter_span.start]);
    crate::word_claims::claim_tokens(&tail[filter_span.end..]);
    let roll = EffectAst::subject_verb_roll_die_with_surface(player, shape.sides, shape.surface.clone());
    Ok(Some(EffectAst::Sequence {
        effects: vec![
            roll.clone(),
            EffectAst::ForEach(crate::cards::builders::ForEachEffectAst::RepeatEffects {
                count: Value::ManaFromSourceSpentToCastThisSpell {
                    source_filter,
                    include_source_noun: false,
                    reference: ironsmith_core::ManaSpentCastReferenceSurface::ThisAbility,
                },
                effects: vec![roll],
            }),
        ],
    }))
}

pub fn parse_regenerate(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if words
        .first()
        .copied()
        .is_some_and(|word| misc_word_is_any(word, ALL_OR_EACH_WORDS))
    {
        if tokens.len() < 2 {
            return Err(CardTextError::ParseError(
                "regenerate clause missing filter after each/all".to_string(),
            ));
        }
        let filter = parse_object_filter(&tokens[1..], false)?;
        return Ok(EffectAst::subject_verb_regenerate_all(filter));
    }
    let target = parse_target_phrase(tokens)?;
    Ok(EffectAst::subject_verb_regenerate(target))
}

pub fn parse_mill(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let subject_player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
    let shape =
        misc_action_shapes::parse_mill_action_tokens(tokens, subject_player)?.ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing or unsupported mill count (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            ))
        })?;

    Ok(subject_verb_player_effect(
        SubjectVerbRoleAst::AffectedPlayer,
        subject_player,
        SubjectVerbActionAst::Library(LibraryActionAst::Mill { count: shape.count }),
    ))
}

fn parse_named_player_counter_count(
    tokens: &[OwnedLexToken],
    clause_words: &[&str],
) -> Result<Value, CardTextError> {
    if let Some((for_each_idx, _, _)) =
        grammar::find_prefix(tokens, || grammar::phrase(&["for", "each"]))
        && let Some(count) = parse_get_for_each_count_value(&tokens[for_each_idx..])?
    {
        // "an <kind> counter for each ...": one counter per counted object.
        if let [article, _, counter] = crate::lexer::parser_token_word_refs(&tokens[..for_each_idx]).as_slice()
            && matches!(*article, "a" | "an" | "one")
            && *counter == "counter"
        {
            crate::word_claims::claim_tokens(&tokens[..1]);
        }
        return Ok(count);
    }
    if matches!(
        clause_words.first().copied(),
        Some("a" | "an" | "another" | "one")
    ) {
        // The singular article is the count.
        crate::word_claims::claim_words(&clause_words[..1]);
        return Ok(Value::Fixed(1));
    }
    Ok(parse_value(tokens)
        .map(|(value, _)| value)
        .unwrap_or(Value::Fixed(1)))
}

pub fn parse_get(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let tokens = if tokens
        .first()
        .and_then(OwnedLexToken::as_word)
        .is_some_and(|word| matches!(word, "get" | "gets"))
    {
        &tokens[1..]
    } else {
        tokens
    };

    fn parse_pump_for_each_tail(
        tail_tokens: &[OwnedLexToken],
        subject: Option<SubjectAst>,
        power_per: i32,
        toughness_per: i32,
        clause_words: &[&str],
    ) -> Result<Option<EffectAst>, CardTextError> {
        if grammar::match_word_prefix(tail_tokens, &["until", "end", "of", "turn", "for", "each"])
            .is_none()
        {
            return Ok(None);
        }

        let count = parse_get_for_each_count_value(&tail_tokens[4..])?.ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported get-for-each filter (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
        let target = match subject {
            Some(SubjectAst::This) => TargetAst::Source(None),
            _ => {
                return Err(CardTextError::ParseError(
                    "unsupported get clause (missing subject)".to_string(),
                ));
            }
        };
        Ok(Some(EffectAst::subject_verb_pump_for_each(
            power_per,
            toughness_per,
            target,
            count,
            Until::EndOfTurn,
        )))
    }

    let clause_words = crate::lexer::token_word_refs(tokens);
    if let Some(effect) = parse_get_additional_steps(tokens, subject) {
        return Ok(effect);
    }
    if let Some(alternative) = parse_fixed_pt_alternative_shape(tokens) {
        let branch_tokens = |modifier: &OwnedLexToken| {
            let mut tokens = Vec::with_capacity(1 + alternative.trailing_tokens.len());
            tokens.push(modifier.clone());
            tokens.extend_from_slice(alternative.trailing_tokens);
            tokens
        };
        let first = parse_get(&branch_tokens(&alternative.first_modifier), subject)?;
        let second = parse_get(&branch_tokens(&alternative.second_modifier), subject)?;
        return Ok(EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseOneOf {
                chooser: crate::target::PlayerFilter::You,
                modes: vec![
                    ChooseOneModeAst {
                        description: String::new(),
                        effects: vec![first],
                    },
                    ChooseOneModeAst {
                        description: String::new(),
                        effects: vec![second],
                    },
                ],
            },
        ));
    }

    if grammar::contains_word(tokens, "poison")
        && (grammar::contains_word(tokens, "counter") || grammar::contains_word(tokens, "counters"))
    {
        let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
        let count = parse_named_player_counter_count(tokens, &clause_words)?;
        return Ok(EffectAst::subject_verb_poison_counters(player, count));
    }

    if let Some(rad_idx) = tokens.iter().position(|token| token.matches_word("rad"))
        && tokens
            .get(rad_idx + 1)
            .is_some_and(|token| token.is_word("counter") || token.is_word("counters"))
    {
        // "gets N rad counters [for each ...]" (CR 122.1i). Any other tail
        // ("... if they don't have any rad counters") is a condition this
        // shape does not model, so reject it instead of dropping it.
        // "rad" names the counter kind every reading below gives the player.
        crate::word_claims::claim_tokens(&tokens[rad_idx..=rad_idx]);
        let count_tokens = &tokens[..rad_idx];
        let tail = &tokens[rad_idx + 2..];
        let tail = if tail.last().is_some_and(|token| token.kind == TokenKind::Period) {
            &tail[..tail.len() - 1]
        } else {
            tail
        };
        let count_is_complete = count_tokens.is_empty()
            || matches!(
                crate::lexer::token_word_refs(count_tokens).as_slice(),
                ["a" | "an" | "another" | "one"]
            )
            || parse_value(count_tokens).is_some_and(|(_, used)| used == count_tokens.len());
        let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
        // "a number of rad counters equal to its power" (Feral Ghoul).
        if matches!(
            crate::lexer::token_word_refs(count_tokens).as_slice(),
            ["a", "number", "of"]
        ) && grammar::match_word_prefix(tail, &["equal", "to"]).is_some()
        {
            let mut amount_tokens = Vec::with_capacity(tail.len() + 1);
            amount_tokens.push(OwnedLexToken::word("life", tokens[rad_idx + 1].span));
            amount_tokens.extend_from_slice(tail);
            if let Some(count) =
                crate::effect_sentences::verb_handlers::parse_life_equal_to_value(&amount_tokens)?
            {
                crate::word_claims::claim_tokens(count_tokens);
                return Ok(EffectAst::subject_verb_rad_counters(player, count));
            }
        }
        // "you get half X rad counters, rounded up" (Contaminated Drink).
        if let Some((half, rest)) = count_tokens.split_first()
            && half.is_word("half")
            && let Some((base, used)) = parse_value(rest)
            && used == rest.len()
        {
            let rounding_words = tail
                .iter()
                .filter(|token| !token.is_comma())
                .map(OwnedLexToken::parser_text)
                .collect::<Vec<_>>();
            let rounded = match rounding_words.as_slice() {
                ["rounded", "down"] => Some(Value::HalfRoundedDown(Box::new(base))),
                ["rounded", "up"] => Some(Value::HalfRoundedDown(Box::new(Value::Add(
                    Box::new(base),
                    Box::new(Value::Fixed(1)),
                )))),
                _ => None,
            };
            if let Some(count) = rounded {
                return Ok(EffectAst::subject_verb_rad_counters(player, count));
            }
        }
        // "that player gets two rad counters if they don't have any rad
        // counters. Otherwise, proliferate." (Vexing Radgull): the trailing
        // condition tests the recipient's own rad counters; a following
        // "Otherwise" sentence fills the false branch.
        let tail_words = crate::lexer::parser_token_word_refs(tail);
        let no_rad_counters_holder = match tail_words.as_slice() {
            ["if", "they", "dont" | "don't", "have", "any", "rad", "counters"]
            | ["if", "that", "player", "doesnt" | "doesn't", "have", "any", "rad", "counters"] => {
                Some(player)
            }
            ["if", "you", "dont" | "don't", "have", "any", "rad", "counters"] => Some(PlayerAst::You),
            _ => None,
        };
        if count_is_complete && let Some(holder) = no_rad_counters_holder {
            let count = parse_named_player_counter_count(&tokens[..rad_idx + 2], &clause_words)?;
            // The trailing condition, read word for word above.
            crate::word_claims::claim_tokens(tail);
            return Ok(EffectAst::Conditionals(
                crate::cards::builders::ConditionalEffectAst::Conditional {
                    predicate: crate::cards::builders::PredicateAst::Not(Box::new(crate::cards::builders::PredicateAst::Player(
                        crate::cards::builders::PlayerPredicateAst::PlayerHasCountersOrMore {
                            player: holder,
                            counter_type: crate::object::CounterType::Rad,
                            count: 1,
                        },
                    ))),
                    if_true: vec![EffectAst::subject_verb_rad_counters(player, count)],
                    if_false: Vec::new(),
                },
            ));
        }
        let tail_is_for_each =
            tail.is_empty() || grammar::match_word_prefix(tail, &["for", "each"]).is_some();
        if !count_is_complete || !tail_is_for_each {
            return Err(CardTextError::ParseError(format!(
                "unsupported rad counter clause (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        let count = parse_named_player_counter_count(tokens, &clause_words)?;
        return Ok(EffectAst::subject_verb_rad_counters(player, count));
    }

    if grammar::contains_word(tokens, "experience")
        && (grammar::contains_word(tokens, "counter") || grammar::contains_word(tokens, "counters"))
    {
        let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
        let count = parse_named_player_counter_count(tokens, &clause_words)?;
        return Ok(EffectAst::subject_verb_experience_counters(player, count));
    }

    let energy_count = tokens
        .iter()
        .filter(|token| energy_symbol_token(token))
        .count();
    if energy_count > 0 {
        let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
        let count = parse_add_mana_equal_amount_value(tokens)
            .or_else(|| parse_equal_to_aggregate_filter_value(tokens))
            .or(parse_dynamic_cost_modifier_value(tokens)?)
            .or(parse_equal_to_number_of_filter_value(tokens))
            .or_else(|| {
                let (equal_idx, _, _) =
                    grammar::find_prefix(tokens, || grammar::phrase(&["equal", "to"]))?;
                let tail = &tokens[equal_idx + 2..];
                let (value, used) = parse_value(tail)?;
                (used == tail.len()).then_some(value)
            })
            .or_else(|| parse_value(tokens).map(|(value, _)| value))
            .unwrap_or(Value::Fixed(energy_count as i32));
        // "you get {E} for each creature you control" (Aetherwind Basker):
        // the count keeps its authored "for each" frame.
        let count = if matches!(count, Value::Count(_))
            && grammar::find_prefix(tokens, || grammar::phrase(&["for", "each"])).is_some()
        {
            count.with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach)
        } else {
            count
        };
        // "an amount of {E} equal to ...": the counted quantity's frame.
        if let [an, amount, of, symbol, ..] = tokens
            && an.is_word("an")
            && amount.is_word("amount")
            && of.is_word("of")
            && energy_symbol_token(symbol)
            && grammar::find_prefix(tokens, || grammar::phrase(&["equal", "to"])).is_some()
        {
            crate::word_claims::claim_tokens(&tokens[..3]);
        }
        return Ok(EffectAst::subject_verb_energy_counters(player, count));
    }

    let ticket_count = tokens
        .iter()
        .filter(|token| ticket_symbol_token(token))
        .count();
    if ticket_count > 0 {
        let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
        // A numeric amount before a single ticket symbol ("you get seven
        // {TK}") counts that many tickets; repeated symbols count themselves.
        let count = match crate::util::parse_number(tokens) {
            Some((amount, used))
                if ticket_count == 1
                    && tokens.get(used).is_some_and(ticket_symbol_token) =>
            {
                amount as i32
            }
            _ => ticket_count as i32,
        };
        return Ok(EffectAst::subject_verb_ticket_counters(
            player,
            Value::Fixed(count),
        ));
    }

    // A player can receive any typed counter kind. Consume the complete
    // quantity and counter noun, leaving qualified/conditional tails to their
    // enclosing readers rather than silently dropping them.
    if let Some(player) = extract_subject_player(subject)
        && let Some(filter) = crate::grammar::effects::zone_counter_shapes::player_filter_for_half_reference(player)
        && let Some((count, used)) = parse_value(tokens)
        && used < tokens.len()
        && tokens.last().is_some_and(|token| token.is_any_word(&["counter", "counters"]))
        && let Some(kind) = crate::grammar::filters::parse_counter_type_from_tokens(&tokens[used..])
    {
        return Ok(EffectAst::subject_verb_put_counters(
            kind, count, TargetAst::Player(filter, span_from_tokens(tokens)), None, false,
        ));
    }

    if let Some(effect) = parse_emblem_action(tokens, subject) {
        return Ok(effect);
    }
    if let Some(effect) = parse_unquoted_emblem_action(tokens, subject) {
        return Ok(effect);
    }

    let modifier_start =
        if let Some((prefix, _)) = grammar::match_any_word_prefix(tokens, ADDITIONAL_PREFIXES) {
            prefix.len()
        } else {
            0usize
        };
    if modifier_start > 0
        && let Some(mod_token) = tokens.get(modifier_start).map(OwnedLexToken::parser_text)
        && let Ok((power_per, toughness_per)) = parse_pt_modifier(mod_token)
    {
        let tail_tokens = tokens.get(modifier_start + 1..).unwrap_or_default();
        if let Some(effect) = parse_pump_for_each_tail(
            tail_tokens,
            subject,
            power_per,
            toughness_per,
            &clause_words,
        )? {
            return Ok(effect);
        }
    }

    if let Some(mod_token) = tokens.first().map(OwnedLexToken::parser_text)
        && let Ok((power, toughness)) = parse_pt_modifier_values(mod_token)
    {
        if let (Value::Fixed(power_per), Value::Fixed(toughness_per)) = (&power, &toughness)
            && let Some(effect) = parse_pump_for_each_tail(
                tokens.get(1..).unwrap_or_default(),
                subject,
                *power_per,
                *toughness_per,
                &clause_words,
            )?
        {
            return Ok(effect);
        }
        let (power, toughness, duration, condition) =
            parse_get_modifier_values_with_tail(tokens, power, toughness)?;
        let target = match subject {
            Some(SubjectAst::This) => TargetAst::Source(None),
            _ => {
                return Err(CardTextError::ParseError(
                    "unsupported get clause (missing subject)".to_string(),
                ));
            }
        };
        return Ok(EffectAst::subject_verb_pump(
            power, toughness, target, duration, condition,
        ));
    }

    if let Some(collapsed_tokens) = collapse_leading_signed_pt_modifier_tokens(tokens)
        && let Some(mod_token) = collapsed_tokens.first().map(OwnedLexToken::parser_text)
        && let Ok((power, toughness)) = parse_pt_modifier_values(mod_token)
    {
        if let (Value::Fixed(power_per), Value::Fixed(toughness_per)) = (&power, &toughness)
            && let Some(effect) = parse_pump_for_each_tail(
                collapsed_tokens.get(1..).unwrap_or_default(),
                subject,
                *power_per,
                *toughness_per,
                &clause_words,
            )?
        {
            return Ok(effect);
        }
        let (power, toughness, duration, condition) =
            parse_get_modifier_values_with_tail(&collapsed_tokens, power, toughness)?;
        let target = match subject {
            Some(SubjectAst::This) => TargetAst::Source(None),
            _ => {
                return Err(CardTextError::ParseError(
                    "unsupported get clause (missing subject)".to_string(),
                ));
            }
        };
        return Ok(EffectAst::subject_verb_pump(
            power, toughness, target, duration, condition,
        ));
    }

    Err(CardTextError::ParseError(format!(
        "unsupported get clause (clause: '{}')",
        clause_words.join(" ")
    )))
}

/// "<player> get(s) an additional upkeep step after this step" / "you get
/// that many additional upkeep steps after this phase" (CR 500.10a).
pub(crate) fn parse_additional_step_tail(
    tokens: &[OwnedLexToken],
) -> Option<(
    Value,
    crate::effects::AdditionalStepKind,
    crate::effects::AdditionalStepAnchor,
)> {
    use crate::effects::{AdditionalStepAnchor, AdditionalStepKind};
    let tokens = match tokens.last() {
        Some(last) if last.kind == TokenKind::Period => &tokens[..tokens.len() - 1],
        _ => tokens,
    };
    let additional = tokens.iter().position(|token| token.matches_word("additional"))?;
    if additional == 0 || tokens.iter().any(|token| token.as_word().is_none()) {
        return None;
    }
    let tail = crate::lexer::token_word_refs(&tokens[additional + 1..]);
    let (step, anchor) = match tail.as_slice() {
        [step, "step" | "steps", "after", "this", anchor] => (*step, *anchor),
        _ => return None,
    };
    let step = match step {
        "untap" => AdditionalStepKind::Untap,
        "upkeep" => AdditionalStepKind::Upkeep,
        "draw" => AdditionalStepKind::Draw,
        "end" => AdditionalStepKind::End,
        _ => return None,
    };
    let anchor = match anchor {
        "step" => AdditionalStepAnchor::AfterThisStep,
        "phase" => AdditionalStepAnchor::AfterThisPhase,
        _ => return None,
    };
    let count_tokens = &tokens[..additional];
    let count = if count_tokens.len() == 1
        && count_tokens[0].as_word().is_some_and(|word| matches!(word, "a" | "an"))
    {
        crate::word_claims::claim_tokens(count_tokens);
        Value::Fixed(1)
    } else {
        let (value, used) = parse_value(count_tokens)?;
        if used != count_tokens.len() {
            return None;
        }
        value
    };
    // "additional <step> step(s) after this <step|phase>", matched above.
    crate::word_claims::claim_tokens(&tokens[additional..]);
    Some((count, step, anchor))
}

/// "There is an additional end step after this step" (Y'shtola Rhul) and
/// "there is an additional beginning phase after this phase" (Sphinx of the
/// Second Sun): impersonal CR 500.10 additions.
pub(crate) fn parse_there_is_additional_step_sentence(
    tokens: &[OwnedLexToken],
) -> Option<EffectAst> {
    let rest = match tokens {
        [there, is, rest @ ..] if there.is_word("there") && is.is_any_word(&["is", "are"]) => rest,
        [theres, rest @ ..] if theres.is_any_word(&["there's", "theres"]) => rest,
        _ => return None,
    };
    let words = crate::lexer::token_word_refs(rest);
    if matches!(
        words.as_slice(),
        ["an", "additional", "beginning", "phase", "after", "this", "phase"]
    ) {
        crate::word_claims::claim_tokens(tokens);
        return Some(EffectAst::subject_verb_additional_phases(vec![
            crate::effects::AdditionalPhase::Beginning,
        ]));
    }
    let (count, step, anchor) = parse_additional_step_tail(rest)?;
    Some(EffectAst::subject_verb(
        SubjectVerbRoleAst::AffectedPlayer,
        PlayerAst::Implicit,
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::AdditionalSteps {
            step,
            count,
            anchor,
            player_gets: false,
        }),
    ))
}

fn parse_get_additional_steps(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Option<EffectAst> {
    let Some(SubjectAst::Player(player)) = subject else {
        return None;
    };
    let (count, step, anchor) = parse_additional_step_tail(tokens)?;
    Some(EffectAst::subject_verb(
        SubjectVerbRoleAst::AffectedPlayer,
        player,
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::AdditionalSteps {
            step,
            count,
            anchor,
            player_gets: true,
        }),
    ))
}

fn constrain_untap_filter_to_battlefield(filter: &mut ObjectFilter) {
    filter.zone.get_or_insert(Zone::Battlefield);
    for branch in &mut filter.any_of {
        constrain_untap_filter_to_battlefield(branch);
    }
}

fn constrain_untap_target_to_battlefield(target: &mut TargetAst) {
    match target {
        TargetAst::Object(filter, _, _) | TargetAst::ObjectOrPlayer(filter, _, _) => {
            constrain_untap_filter_to_battlefield(filter);
        }
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            constrain_untap_target_to_battlefield(inner);
        }
        _ => {}
    }
}

pub fn parse_untap(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    if tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "untap clause missing target".to_string(),
        ));
    }
    // "untap up to one target creature and up to two target lands" names
    // independently counted target slots, which the leading target-slot
    // fanout owns (`parse_leading_optional_companion_shape`). One target
    // phrase would fold them into a single "creature or land" choice.
    let mut untap_clause = Vec::with_capacity(tokens.len() + 1);
    untap_clause.push(OwnedLexToken::word("untap", crate::cards::builders::TextSpan::synthetic()));
    untap_clause.extend_from_slice(tokens);
    if crate::grammar::effects::optional_companion_shapes::parse_leading_optional_companion_shape(
        &untap_clause,
    )
    .is_some()
    {
        return Err(CardTextError::ParseError(
            "untap of independently counted target slots is the target-slot fanout's".to_string(),
        ));
    }
    if let Some(choice) = parse_inline_creature_type_choice_tokens(tokens) {
        let mut cleaned = Vec::with_capacity(
            choice
                .before_tokens
                .len()
                .saturating_add(choice.after_tokens.len()),
        );
        cleaned.extend_from_slice(&trim_commas(choice.before_tokens));
        cleaned.extend_from_slice(&trim_commas(choice.after_tokens));
        let UntapActionShape::All { filter_tokens } =
            misc_action_shapes::parse_untap_action_tokens(&cleaned)
        else {
            return Err(CardTextError::ParseError(
                "creature-type choice untap requires an all/each object set".to_string(),
            ));
        };
        let mut filter = parse_object_filter(filter_tokens, false)?;
        constrain_untap_filter_to_battlefield(&mut filter);
        filter.chosen_creature_type = true;
        return Ok(EffectAst::Sequence {
            effects: vec![
                EffectAst::subject_verb_choose_creature_type(PlayerAst::You, vec![]),
                EffectAst::subject_verb_untap_all(filter),
            ],
        });
    }
    if let Some(filter_tokens) = misc_action_shapes::parse_chosen_object_set_filter_tokens(tokens) {
        let mut filter = parse_object_filter(filter_tokens, false)?;
        constrain_untap_filter_to_battlefield(&mut filter);
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: (crate::tag::CompilerReferenceTag::ChosenObjects.bind()).into(),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
        return Ok(EffectAst::subject_verb_untap_all(filter));
    }
    if let Some(shape) = parse_conjoined_untap_all_tokens(tokens) {
        let mut left = parse_object_filter(shape.left_filter_tokens, false)?;
        let mut right = parse_object_filter(shape.right_filter_tokens, false)?;
        constrain_untap_filter_to_battlefield(&mut left);
        constrain_untap_filter_to_battlefield(&mut right);
        return Ok(EffectAst::Coordinated {
            effects: vec![
                EffectAst::subject_verb_untap_all(left),
                EffectAst::subject_verb_untap_all(right),
            ],
            leading_duration: false,
            result_conjunction: false,
        });
    }
    // "untap it and all Samurai you control" (Godo): the named object plus
    // a separate set — a union of two untaps, not one conjunctive filter.
    if let UntapActionShape::Explicit { target_tokens } =
        misc_action_shapes::parse_untap_action_tokens(tokens)
        && let Some(and_idx) = target_tokens.windows(2).position(|pair| {
            pair[0].matches_word("and") && (pair[1].matches_word("all") || pair[1].matches_word("each"))
        })
        && and_idx > 0
        && and_idx + 2 < target_tokens.len()
        && let Ok(mut left) = parse_target_phrase(&target_tokens[..and_idx])
        && let Ok(mut right) = parse_object_filter(&target_tokens[and_idx + 2..], false)
    {
        constrain_untap_target_to_battlefield(&mut left);
        constrain_untap_filter_to_battlefield(&mut right);
        return Ok(EffectAst::Coordinated {
            effects: vec![
                EffectAst::subject_verb_untap(left),
                EffectAst::subject_verb_untap_all(right),
            ],
            leading_duration: false,
            result_conjunction: false,
        });
    }
    match misc_action_shapes::parse_untap_action_tokens(tokens) {
        UntapActionShape::All { filter_tokens } => {
            let mut filter = parse_object_filter(filter_tokens, false)?;
            constrain_untap_filter_to_battlefield(&mut filter);
            Ok(EffectAst::subject_verb_untap_all(filter))
        }
        UntapActionShape::Tagged { filter_tokens } => {
            let mut filter = filter_tokens
                .map(|tokens| parse_object_filter(tokens, false))
                .transpose()?
                .unwrap_or_default();
            constrain_untap_filter_to_battlefield(&mut filter);
            filter.set_plural_pronoun_reference_surface(filter_tokens.is_none());
            filter.tagged_constraints.push(TaggedObjectConstraint {
                tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            });
            Ok(EffectAst::subject_verb_untap_all(filter))
        }
        UntapActionShape::Explicit { target_tokens } => {
            let mut target = parse_target_phrase(target_tokens)?;
            constrain_untap_target_to_battlefield(&mut target);
            Ok(EffectAst::subject_verb_untap(target))
        }
    }
}

pub fn parse_scry(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let (count, used) = parse_counted_library_action_amount(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "missing scry count (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    let (count, trailing) = scale_counted_library_action_for_each(count, &tokens[used..])?;

    let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);

    let effect = subject_verb_player_effect(
        SubjectVerbRoleAst::Chooser,
        player.clone(),
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Scry { count }),
    );
    finish_counted_library_action(effect, trailing, player)
}

pub fn parse_surveil(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let (count, used) = parse_counted_library_action_amount(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "missing surveil count (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    let (count, trailing) = scale_counted_library_action_for_each(count, &tokens[used..])?;

    let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);

    let effect = subject_verb_player_effect(
        SubjectVerbRoleAst::Chooser,
        player.clone(),
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Surveil { count }),
    );
    finish_counted_library_action(effect, trailing, player)
}

/// "scry a number of cards equal to the result" (Boing!): the amount follows
/// "a number of cards equal to"; a bare `parse_value` would read the article
/// as one and silently drop the rest.
fn parse_counted_library_action_amount(tokens: &[OwnedLexToken]) -> Option<(Value, usize)> {
    const PREFIX: [&str; 6] = ["a", "number", "of", "cards", "equal", "to"];
    if tokens.len() > PREFIX.len()
        && PREFIX
            .iter()
            .zip(tokens.iter())
            .all(|(word, token)| token.is_word(word))
    {
        let (value, used) = parse_value(&tokens[PREFIX.len()..])?;
        return Some((
            value.with_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo),
            PREFIX.len() + used,
        ));
    }
    parse_value(tokens)
}

/// "scry 1 for each creature you control": a trailing "for each" scales
/// the fixed amount by the counted occurrences. Returns the scaled amount
/// and whatever follows the per-count phrase (", then ...").
fn scale_counted_library_action_for_each(
    count: Value,
    trailing: &[OwnedLexToken],
) -> Result<(Value, &[OwnedLexToken]), CardTextError> {
    let body = crate::lexer::trim_lexed_commas(trailing);
    if !(body.first().is_some_and(|token| token.is_word("for"))
        && body
            .get(1)
            .is_some_and(|token| token.is_any_word(&["each", "every"])))
    {
        return Ok((count, trailing));
    }
    let end = body
        .iter()
        .position(OwnedLexToken::is_comma)
        .unwrap_or(body.len());
    let (per_count, rest) = body.split_at(end);
    let Some(per) = misc_action_shapes::parse_trailing_for_each_count(per_count) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported per-count library action amount (clause: '{}')",
            crate::lexer::token_word_refs(per_count).join(" ")
        )));
    };
    let scaled = match count.unhinted() {
        Value::Fixed(1) => per,
        Value::Fixed(multiplier) if *multiplier > 1 => Value::Scaled(Box::new(per), *multiplier),
        _ => {
            return Err(CardTextError::ParseError(format!(
                "unsupported per-count scaling of a non-fixed library action amount (clause: '{}')",
                crate::lexer::token_word_refs(per_count).join(" ")
            )));
        }
    };
    Ok((scaled, rest))
}

fn finish_counted_library_action(
    effect: EffectAst,
    trailing: &[OwnedLexToken],
    player: PlayerAst,
) -> Result<EffectAst, CardTextError> {
    let trailing = trim_commas(trailing);
    let Some((head, tail)) = trailing.split_first() else {
        return Ok(effect);
    };
    if !head.is_word("then") {
        return Ok(effect);
    }
    let mut followup = crate::effect_sentences::chain_carry::parse_effect_chain(tail)?;
    for effect in &mut followup {
        crate::effect_sentences::chain_carry::bind_implicit_player_context(effect, player.clone());
    }
    let mut effects = vec![effect];
    effects.extend(followup);
    Ok(EffectAst::Sequence { effects })
}

#[cfg(test)]
#[path = "misc_actions_inline_tests.rs"]
mod tests;

#[path = "misc_actions/resource.rs"]
mod resource_programs;
pub use resource_programs::parse_pay;

#[cfg(test)]
mod generic_player_counter_get_regressions {
    use super::*;
    #[test]
    fn named_player_counters_reuse_typed_put_counter_operation() {
        for counter in ["corruption", "restlessness"] {
            let tokens = crate::lexer::lex_line(&format!("three {counter} counters"), 0).unwrap();
            let effect = parse_get(&tokens, Some(SubjectAst::Player(PlayerAst::Target))).unwrap();
            let text = format!("{effect:?}");
            assert!(text.contains("PutCounters"), "{text}");
            assert!(text.contains("Fixed(3)"), "{text}");
        }
    }
    #[test]
    fn named_counter_reader_does_not_discard_qualified_tail() {
        let tokens = crate::lexer::lex_line("three corruption counters if you control a creature", 0).unwrap();
        assert!(parse_get(&tokens, Some(SubjectAst::Player(PlayerAst::Target))).is_err());
    }
}
