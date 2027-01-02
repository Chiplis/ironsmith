use crate::word_primitives::WordWindows as _;
use crate::cards::builders::DamagePreventionActionAst;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::PlayerPredicateAst;
use crate::cards::builders::{
    CardTextError, ConditionalEffectAst, EffectAst, GrantedAbilityAst, IfResultPredicate, LibraryActionAst,
    OwnedLexToken, PermissionEffectAst, PlayerAst, PreventNextTimeDamageSourceAst,
    PreventNextTimeDamageTargetAst, RedirectNextTimeDamageDestinationAst, StackActionAst,
    SubjectAst, SubjectVerbActionAst, SubjectVerbEffectAst, SubjectVerbRoleAst, TagKey, TargetAst, TextSpan, Verb,
};
use crate::effect::{EventValueSpec, Until, Value};
use crate::target::{ObjectFilter, PlayerFilter};
use crate::types::CardType;
use crate::zone::Zone;
use crate::{ChoiceCount, Supertype};
use winnow::Parser as _;

use super::super::activation_and_restrictions::activation_restriction_clauses::starts_with_target_indicator;
use super::super::activation_and_restrictions::trigger_subject_filters::title_case_token_word;
use super::super::grammar::effects::clause_pattern_shapes as clause_shapes;
use super::super::grammar::structure::split_trailing_if_clause_lexed;
use super::super::keyword_static::parse_value_binding_clause;
use super::super::lexer::{
    LexedClause, token_slice_first_is, token_slice_last_is, trim_lexed_commas,
};
use super::super::object_filters::parse_object_filter;
use super::super::util::{
    parse_subject, parse_target_phrase, parse_value, span_from_tokens, trim_commas,
    wrap_target_count,
};
use super::chain_carry::find_verb;
use super::subject_verb_primitives::{
    SubjectVerbPrimitiveClause, parse_distribute_counters_sentence,
};
use super::verb_dispatch::parse_effect_with_verb;

const ODD_RESULT_VALUES_D6: &[i32] = &[1, 3, 5];
const EVEN_RESULT_VALUES_D6: &[i32] = &[2, 4, 6];

pub fn extract_subject_player(subject: Option<SubjectAst>) -> Option<PlayerAst> {
    match subject {
        Some(SubjectAst::Player(player)) => Some(player),
        Some(SubjectAst::TriggeringSourceController) => Some(PlayerAst::TriggeringSourceController),
        _ => None,
    }
}

pub fn parse_prevent_next_damage_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    if let Some(effect) = parse_finite_prevention_from_source(tokens)? {
        return Ok(Some(effect));
    }
    let Some(shape) = clause_shapes::parse_prevent_next_damage_tokens(tokens) else {
        // "prevent the next 2 damage [instead]": the recipient is the
        // preceding shield's; the self-replacement rebinds this `it` to the
        // default action's target (CR 614.1c restatement of the amount).
        if let Some((amount_tokens, combat_only)) =
            clause_shapes::parse_prevent_next_damage_elided_recipient_tokens(tokens)
            && let Some((amount, used)) = parse_value(amount_tokens)
            && used == amount_tokens.len()
        {
            let mut effect = EffectAst::subject_verb_prevent_damage_with_options(
                amount,
                TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    span_from_tokens(tokens),
                ),
                Until::EndOfTurn,
                false,
                false,
                Vec::new(),
            );
            if let EffectAst::SubjectVerb(subject) = &mut effect
                && let SubjectVerbActionAst::DamagePrevention(
                    DamagePreventionActionAst::PreventDamage {
                        combat_only: shield_combat_only,
                        ..
                    },
                ) = &mut subject.action
            {
                *shield_combat_only = combat_only;
            }
            return Ok(Some(effect));
        }
        return Ok(None);
    };
    if let Some(binding) = crate::grammar::effects::sentence_predicate_shapes::parse_where_x_sentence_tokens(tokens) {
        // Preserve the divided target list while binding the amount. General
        // sentence composition would split its comma into a separate clause.
        let value = super::dispatch_entry::parse_exact_where_x_value_expression(binding.where_tokens)
            .or_else(|| crate::keyword_static::parse_where_x_is_number_of_filter_value(binding.where_tokens))
            .or_else(|| crate::keyword_static::parse_value_binding_clause_lexed(binding.where_tokens));
        if let Some(value) = value {
            if let Some(mut effect) = parse_prevent_next_damage_clause(binding.stripped_tokens)? {
                let value = super::dispatch_entry::with_where_x_surface_hints(value, binding.where_tokens);
                super::dispatch_entry::replace_unbound_x_in_effect_anywhere(
                    &mut effect, &value, &LexedClause::new(tokens).text(),
                )?;
                return Ok(Some(effect));
            }
        }
    }
    let clause_text = LexedClause::new(tokens).text();
    let Some((amount, amount_used)) = parse_value(shape.amount_tokens) else {
        return Err(CardTextError::ParseError(format!(
            "missing prevent damage amount (clause: '{}')",
            clause_text
        )));
    };
    if amount_used != shape.amount_tokens.len() {
        return Err(CardTextError::ParseError(format!(
            "unsupported prevent damage amount (clause: '{}')",
            clause_text
        )));
    }
    // "... to any number of targets, divided as you choose" (Embolden): the
    // amount is divided among the announced targets (CR 601.2d).
    let divided_targets = crate::grammar::primitives::parse_all(
        trim_lexed_commas(shape.target_tokens),
        (
            crate::grammar::primitives::phrase(&["any", "number", "of", "targets"]),
            winnow::combinator::opt(crate::grammar::primitives::comma()),
            crate::grammar::primitives::phrase(&["divided", "as", "you", "choose"]),
        ),
        "divided prevention targets",
    )
    .is_ok();
    if !divided_targets
        && !shape.protects_you_and_permanents_you_control
        && !shape.source_of_your_choice
        && let Some(effect) =
            parse_prevent_next_damage_each_union(&amount, shape.target_tokens, shape.combat_only)?
    {
        return Ok(Some(effect));
    }
    // "... dealt to this creature by Torrent of Lava this turn": a named
    // existing object (here the spell granting this ability) is the only
    // source whose damage the shield prevents.
    let mut damage_source = None;
    let mut recipient_tokens = shape.target_tokens;
    if !divided_targets
        && !shape.protects_you_and_permanents_you_control
        && !shape.source_of_your_choice
        && let Some(by) = shape.target_tokens.iter().rposition(|token| token.matches_word("by"))
        && by > 0
        && by + 1 < shape.target_tokens.len()
        && let Ok(source @ TargetAst::Tagged(..)) =
            parse_target_phrase(&shape.target_tokens[by + 1..])
    {
        // The "by" before the named source, found by the scan above.
        crate::word_claims::claim_tokens(&shape.target_tokens[by..=by]);
        damage_source = Some(source);
        recipient_tokens = &shape.target_tokens[..by];
    }
    let target = if divided_targets {
        TargetAst::WithCount(
            Box::new(TargetAst::AnyTarget(span_from_tokens(shape.target_tokens))),
            ChoiceCount::any_number(),
        )
    } else if shape.protects_you_and_permanents_you_control {
        TargetAst::Player(PlayerFilter::You, span_from_tokens(shape.target_tokens))
    } else {
        parse_target_phrase(recipient_tokens)?
    };

    let mut effect = EffectAst::subject_verb_prevent_damage_with_options(
        amount,
        target,
        Until::EndOfTurn,
        shape.source_of_your_choice,
        shape.protects_you_and_permanents_you_control,
        Vec::new(),
    );
    if let EffectAst::SubjectVerb(subject) = &mut effect
        && let SubjectVerbActionAst::DamagePrevention(DamagePreventionActionAst::PreventDamage {
            combat_only,
            divided,
            source,
            ..
        }) = &mut subject.action
    {
        *combat_only = shape.combat_only;
        *divided = divided_targets;
        *source = damage_source;
    }
    Ok(Some(effect))
}

/// A finite shield restricted by damage source, with no recipient restriction.
fn parse_finite_prevention_from_source(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation(tokens);
    let words = crate::lexer::token_word_refs(&tokens);
    if !words.starts_with(&["prevent", "the", "next"])
        || !words.ends_with(&["this", "turn"])
    {
        return Ok(None);
    }
    let Some(damage) = words.word_windows(6)
        .position(|part| part == ["damage", "that", "would", "be", "dealt", "by"])
    else { return Ok(None); };
    let combat_only = damage > 3 && words[damage - 1] == "combat";
    let amount_end = damage - usize::from(combat_only);
    if amount_end <= 3 || damage + 6 >= words.len() - 2 {
        return Ok(None);
    }
    let view = crate::lexer::TokenWordView::new(&tokens);
    let starts = view.token_start_indices();
    let amount_tokens = &tokens[starts[3]..starts[amount_end]];
    let Some((amount, used)) = parse_value(amount_tokens) else { return Ok(None); };
    if used != amount_tokens.len() { return Ok(None); }
    let source = parse_target_phrase(&tokens[starts[damage + 6]..starts[words.len() - 2]])?;
    // "prevent the next ... [combat] damage that would be dealt by ... this
    // turn": the shield frame around the amount and source read above.
    crate::word_claims::claim_tokens(&tokens[..starts[3]]);
    crate::word_claims::claim_tokens(&tokens[starts[amount_end]..starts[damage + 6]]);
    crate::word_claims::claim_tokens(&tokens[starts[words.len() - 2]..]);
    let mut effect = EffectAst::subject_verb_prevent_damage(
        amount, TargetAst::Source(None), Until::EndOfTurn,
    );
    if let EffectAst::SubjectVerb(subject) = &mut effect
        && let SubjectVerbActionAst::DamagePrevention(DamagePreventionActionAst::PreventDamage {
            protect_all, source: shield_source, combat_only: shield_combat_only, ..
        }) = &mut subject.action
    {
        *protect_all = true;
        *shield_source = Some(source);
        *shield_combat_only = combat_only;
    }
    Ok(Some(effect))
}

/// "Prevent the next N damage that would be dealt to each creature and each
/// player this turn" (Kitsune Palliator): every member of every quantified
/// set gets its own shield of N (CR 615.7). Object arms become a
/// non-targeted per-object shield; player arms ("each player", "each
/// opponent") iterate the players.
fn parse_prevent_next_damage_each_union(
    amount: &Value,
    target_tokens: &[OwnedLexToken],
    combat_only: bool,
) -> Result<Option<EffectAst>, CardTextError> {
    let target_tokens = trim_lexed_commas(target_tokens);
    let Some(after_each) = crate::grammar::primitives::parse_prefix(
        target_tokens,
        crate::grammar::primitives::kw("each"),
    )
    .map(|(_, rest)| rest) else {
        return Ok(None);
    };
    let Some((and_idx, (), right)) = crate::grammar::primitives::find_prefix(after_each, || {
        crate::grammar::primitives::phrase(&["and", "each"])
    }) else {
        return Ok(None);
    };
    let left = &after_each[..and_idx];
    if left.is_empty()
        || right.is_empty()
        || crate::grammar::primitives::find_prefix(right, || {
            crate::grammar::primitives::phrase(&["and", "each"])
        })
        .is_some()
    {
        return Ok(None);
    }
    let mut effects = Vec::new();
    for arm in [left, right] {
        let Some(effect) = prevent_next_damage_each_arm(amount, arm, combat_only) else {
            return Ok(None);
        };
        effects.push(effect);
    }
    Ok(Some(EffectAst::Sequence { effects }))
}

fn prevent_next_damage_each_arm(
    amount: &Value,
    arm: &[OwnedLexToken],
    combat_only: bool,
) -> Option<EffectAst> {
    let span = span_from_tokens(arm);
    let prevent = |target: TargetAst| {
        let mut effect = EffectAst::subject_verb_prevent_damage_with_options(
            amount.clone(),
            target,
            Until::EndOfTurn,
            false,
            false,
            Vec::new(),
        );
        if let EffectAst::SubjectVerb(subject) = &mut effect
            && let SubjectVerbActionAst::DamagePrevention(
                DamagePreventionActionAst::PreventDamage { combat_only: slot, .. },
            ) = &mut subject.action
        {
            *slot = combat_only;
        }
        effect
    };
    let player_arm = crate::grammar::primitives::parse_all(
        arm,
        winnow::combinator::alt((
            crate::grammar::primitives::kw("player").value(false),
            crate::grammar::primitives::kw("opponent").value(true),
        )),
        "prevention player arm",
    );
    if let Ok(opponents_only) = player_arm {
        let effects = vec![prevent(TargetAst::Player(PlayerFilter::IteratedPlayer, span))];
        return Some(EffectAst::ForEach(if opponents_only {
            ForEachEffectAst::ForEachOpponent { effects }
        } else {
            ForEachEffectAst::ForEachPlayer { effects }
        }));
    }
    let mut filter = parse_object_filter(arm, false).ok()?;
    if filter.zone.is_none() {
        filter.zone = Some(Zone::Battlefield);
    }
    Some(prevent(TargetAst::Object(filter, None, None)))
}

pub fn parse_double_counters_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_shapes::parse_double_counters_tokens(tokens) else {
        return Ok(None);
    };
    let effect = match shape.holder {
        clause_shapes::DoubleCounterHolderShape::You => {
            EffectAst::subject_verb_double_counters_on_target(
                shape.counter_type,
                TargetAst::Player(PlayerFilter::You, span_from_tokens(tokens)),
            )
        }
        clause_shapes::DoubleCounterHolderShape::Source {
            tokens: holder_tokens,
            surface,
        } => {
            let span = span_from_tokens(holder_tokens);
            // The bare pronoun ("double the number of +1/+1 counters on it")
            // names the latest object antecedent; reference resolution falls
            // back to the source only when the ability has none.
            let target = if matches!(
                &surface,
                crate::target::SourceReferenceSurface::ThisPermanentType(text) if text == "it"
            ) {
                TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span)
            } else {
                TargetAst::Object(ObjectFilter::source_with_surface(surface), None, span)
            };
            EffectAst::subject_verb_double_counters_on_target(shape.counter_type, target)
        }
        clause_shapes::DoubleCounterHolderShape::Target(holder_tokens) => {
            EffectAst::subject_verb_double_counters_on_target(
                shape.counter_type,
                parse_target_phrase(holder_tokens)?,
            )
        }
        clause_shapes::DoubleCounterHolderShape::Filter(holder_tokens) => {
            EffectAst::subject_verb_double_counters_on_each(
                shape.counter_type,
                parse_object_filter(holder_tokens, false)?,
            )
        }
    };
    Ok(Some(effect))
}

pub fn parse_distribute_counters_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    parse_distribute_counters_sentence(SubjectVerbPrimitiveClause::new(tokens))
}

pub fn parse_verb_first_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(word) = tokens.first().and_then(OwnedLexToken::as_word) else {
        return Ok(None);
    };

    let verb = match word {
        "add" => Verb::Add,
        "move" => Verb::Move,
        "counter" => Verb::Counter,
        "destroy" => Verb::Destroy,
        "exile" => Verb::Exile,
        "draw" => Verb::Draw,
        "deal" => Verb::Deal,
        "sacrifice" => Verb::Sacrifice,
        "create" => Verb::Create,
        "investigate" => Verb::Investigate,
        "assimilate" => Verb::Assimilate,
        "proliferate" => Verb::Proliferate,
        "tap" => Verb::Tap,
        "attach" => Verb::Attach,
        "untap" => Verb::Untap,
        "scry" => Verb::Scry,
        "discard" => Verb::Discard,
        "transform" => Verb::Transform,
        "convert" => Verb::Convert,
        "regenerate" => Verb::Regenerate,
        "heal" | "heals" | "healed" => Verb::Heal,
        "mill" => Verb::Mill,
        "get" => Verb::Get,
        "remove" => Verb::Remove,
        "return" => Verb::Return,
        "exchange" => Verb::Exchange,
        "become" => Verb::Become,
        "skip" => Verb::Skip,
        "surveil" => Verb::Surveil,
        "incubate" => Verb::Incubate,
        "shuffle" => Verb::Shuffle,
        "pay" => Verb::Pay,
        "detain" => Verb::Detain,
        "goad" => Verb::Goad,
        "suspect" => Verb::Suspect,
        "note" => Verb::Note,
        "look" => Verb::Look,
        "end" => Verb::End,
        _ => return Ok(None),
    };

    // A comma-separated list of sibling actions ("draw two cards, lose 2
    // life, then mill two cards") is a chain of effects, not one verb clause.
    // Declining lets the effect-chain splitter own the sentence instead of
    // handing the later actions to this verb's trailing-clause grammar.
    if crate::grammar::effects::chain_splitting::split_segments_on_comma_effect_head_tokens(vec![
        tokens,
    ])
    .len()
        > 1
    {
        return Ok(None);
    }
    let mut effect = parse_effect_with_verb(verb, None, &tokens[1..])?;
    crate::word_claims::claim_tokens(&tokens[..1]);
    // An imperative "discard ..." (base form, no subject) is an instruction
    // to the ability's controller (CR 109.5). Bind it now so lowering never
    // carries a trigger's "that player" onto it (Mask of Memory: "you may
    // draw two cards. If you do, discard a card.").
    if verb == Verb::Discard {
        super::chain_carry::bind_implicit_player_context(&mut effect, PlayerAst::You);
    }
    Ok(Some(effect))
}

pub fn parse_choose_target_and_verb_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_shapes::parse_choose_target_verb_shape_tokens(tokens) else {
        return Ok(None);
    };
    let Some((verb, verb_idx)) = find_verb(shape.action_tokens) else {
        return Ok(None);
    };
    if verb_idx != 0 {
        return Ok(None);
    }
    let target = parse_target_phrase(shape.target_tokens)?;
    let choice = EffectAst::TagAffected {
        effect: Box::new(EffectAst::subject_verb_explicit_target_only(target)),
        tag: crate::tag::CompilerReferenceTag::ChosenObjects.bind(),
    };
    let effect = parse_effect_with_verb(verb, None, &shape.action_tokens[1..])?;
    Ok(Some(EffectAst::Coordinated {
        effects: vec![choice, effect],
        leading_duration: false,
        result_conjunction: false,
    }))
}

pub fn parse_copy_spell_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    fn parse_copy_for_each_count(tokens: &[OwnedLexToken]) -> Result<Value, CardTextError> {
        if matches!(crate::lexer::parser_token_word_refs(tokens).as_slice(),
            ["time", "this", "spell's" | "spells", "additional", "cost", "was", "paid"]) {
            crate::word_claims::claim_tokens(tokens);
            return Ok(Value::TimesPaidLabel(ironsmith_core::OptionalCostRef::from("Additional")));
        }
        let words = crate::lexer::token_word_refs(tokens);
        let among = crate::slice_primitives::select_position(&words, |word| *word == "among");
        if let Some(among) = among
            && crate::word_primitives::parse_any_sequence_complete(
                &words[..among],
                &[&["kind", "of", "counter"], &["kinds", "of", "counters"]],
            )
        {
            let filter_tokens = LexedClause::new(tokens)
                .after_words(among + 1)
                .unwrap_or_else(|| LexedClause::new(tokens).from(tokens.len()))
                .trimmed();
            if filter_tokens.is_empty() {
                return Err(CardTextError::ParseError(
                    "missing object filter after 'counter among' in copy clause".to_string(),
                ));
            }
            crate::word_claims::claim_word(words[among]);
            return Ok(Value::DistinctCounterTypesAmong(parse_object_filter(
                filter_tokens.tokens(),
                false,
            )?));
        }
        if let Some(history_count) =
            crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(tokens)
        {
            Ok(history_count)
        } else if let words = crate::lexer::token_word_refs(tokens)
            && let Some(value) =
                crate::grammar::shared_util::value_helper_shapes::parse_commander_cast_count_value(
                    &words,
                )
        {
            // "each time you've cast your commander from the command zone
            // this game": the whole count clause is this history value.
            if matches!(
                words.as_slice(),
                ["time", "youve" | "you've", "cast", "your" | "a", "commander" | "commanders",
                 "from", "the", "command", "zone", "this", "game"]
            ) {
                crate::word_claims::claim_tokens(tokens);
            }
            Ok(value)
        } else {
            Ok(Value::Count(parse_object_filter(tokens, false)?))
        }
    }

    // A token-copy creation has an inner copular `copies` phrase, but its
    // executable verb is the leading `create`.  This tolerant recognizer may
    // scan past surrounding words to find a copy action, so explicitly leave
    // create-led clauses to the token-creation parser rather than turning the
    // copied permanent into a spell on the stack.
    if matches!(find_verb(tokens), Some((Verb::Create, _))) {
        return Ok(None);
    }
    // "reselect the targets at random for the spell and the copy": "copy" is
    // the noun naming a retargeted object, not a copy action.
    if tokens.first().is_some_and(|token| token.is_word("reselect")) {
        return Ok(None);
    }
    // Preserve the optionality and actor of clauses such as "that permanent's
    // controller may copy this spell". This helper is reached before the
    // generic leading-may dispatcher on the subject/verb route, so parse the
    // action after `may`, bind its implicit actor, and retain the wrapper here.
    if let Some(player) = super::chain_carry::parse_leading_player_may_lexed(tokens) {
        let stripped = super::chain_carry::remove_through_first_word(tokens);
        let Some(mut effect) = parse_copy_spell_clause(&stripped)? else {
            return Ok(None);
        };
        // The leading "<player> may" this wrapper keeps.
        crate::word_claims::claim_tokens(&tokens[..tokens.len().saturating_sub(stripped.len())]);
        super::chain_carry::bind_implicit_player_context(&mut effect, player);
        return Ok(Some(EffectAst::Permissions(
            PermissionEffectAst::MayByPlayer {
                player,
                effects: vec![effect],
            },
        )));
    }
    if super::super::grammar::effects::clause_dispatch_shapes::parse_leading_may_shape(tokens)
        .is_some()
    {
        return Ok(None);
    }
    // Duration-scoped trigger grants such as "Until end of turn, whenever a
    // player casts an instant or sorcery spell, that player copies it ..."
    // register a temporary delayed trigger. They are not resolution-time copy
    // effects, so leave them for `parse_until_duration_triggered_clause`.
    if super::super::grammar::effects::clause_primitive_shapes::parse_duration_trigger_prefix_shape(
        tokens,
    )
    .is_some()
        && LexedClause::new(tokens)
            .word_refs()
            .iter()
            .any(|word| matches!(*word, "when" | "whenever"))
    {
        return Ok(None);
    }

    // Conditional self-replacement bodies retain their authored terminal
    // `instead` while the ordinary conditional parser dispatches the action.
    // Strip only that terminal marker here so copy cardinality remains the
    // true action suffix (`twice`, `X times`, and so on).
    let authored_tokens = tokens;
    let tokens = super::super::grammar::primitives::strip_lexed_suffix_phrase(tokens, &["instead"])
        .unwrap_or(tokens);

    fn target_from_shape(shape: clause_shapes::CopyTargetShape<'_>) -> Option<TargetAst> {
        match shape {
            clause_shapes::CopyTargetShape::Source => Some(TargetAst::Source(None)),
            clause_shapes::CopyTargetShape::Triggering => Some(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::Triggering.bind(),
                None,
            )),
            clause_shapes::CopyTargetShape::TriggeringSource => Some(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::TriggeringSource.bind(),
                None,
            )),
            clause_shapes::CopyTargetShape::TaggedIt => Some(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                None,
            )),
            clause_shapes::CopyTargetShape::PriorExiledCard => Some(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::PriorExiledCard.bind(),
                None,
            )),
            clause_shapes::CopyTargetShape::Explicit(_) => None,
        }
    }

    fn validated_copy_target(tokens: &[OwnedLexToken]) -> Result<(TargetAst, bool), CardTextError> {
        if clause_shapes::copy_target_reference_has_unread_suffix(tokens) {
            return Err(CardTextError::ParseError("unread symbol in copy identity reference".into()));
        }
        let shape = clause_shapes::parse_copy_target_shape_tokens(tokens);
        let pronoun = matches!(shape, clause_shapes::CopyTargetShape::TaggedIt);
        let target = if let Some(target) = target_from_shape(shape) {
            target
        } else if let clause_shapes::CopyTargetShape::Explicit(tokens) = shape {
            if tokens.is_empty() {return Err(CardTextError::ParseError("missing copy operand".into()));}
            parse_counter_target_phrase(tokens)?
        } else {unreachable!("copy reference is direct or explicit")};
        Ok((target, pronoun))
    }

    fn target_reference_kind(tokens: &[OwnedLexToken]) -> Option<crate::filter::StackObjectKind> {
        let words = crate::lexer::token_word_refs(tokens);
        let mentions_spell = words.iter().any(|word| matches!(*word, "spell" | "spells"));
        let mentions_ability = words
            .iter()
            .any(|word| matches!(*word, "ability" | "abilities"));
        match (mentions_spell, mentions_ability) {
            (true, true) => Some(crate::filter::StackObjectKind::SpellOrAbility),
            (true, false) => Some(crate::filter::StackObjectKind::Spell),
            (false, true) => Some(crate::filter::StackObjectKind::Ability),
            (false, false) => None,
        }
    }

    fn removed_supertypes(shape: &clause_shapes::CopyClauseShape) -> Vec<Supertype> {
        if shape.removed_legendary {
            vec![Supertype::Legendary]
        } else {
            Vec::new()
        }
    }

    let clause = LexedClause::new(tokens);
    let clause_text = LexedClause::new(authored_tokens).text();
    let Some(copy_shape) = clause_shapes::parse_copy_clause_shape_tokens(tokens) else {
        return Ok(None);
    };
    if copy_shape.emblem_with {
        return Ok(None);
    }
    let copy_modifiers =
        super::super::grammar::effects::parse_copy_modifier_words(&clause.word_refs())?;
    let set_colors = copy_modifiers.set_colors;
    let added_card_types = copy_modifiers.added_card_types;
    let added_subtypes = copy_modifiers.added_subtypes;
    let set_base_power_toughness = copy_modifiers.set_base_power_toughness;
    let copy_idx = copy_shape.copy_word;
    let tail = &tokens[copy_idx + 1..];
    let split_idx = copy_shape.tail.retarget_split;
    // Validate a closed operand before spell/ability admission too: a
    // leading symbol can hide an otherwise exact card reference from the
    // imperative route. Independent count/exception/retarget riders own
    // their suffixes and are not part of this identity operand.
    let operand_end = [copy_shape.tail.retarget_split, copy_shape.tail.exception_split,
        copy_shape.tail.then_split, copy_shape.tail.for_each_split]
        .into_iter().flatten().min().unwrap_or(tail.len());
    let (operand, _) = strip_copy_count_suffix(&tail[..operand_end]);
    if clause_shapes::copy_target_reference_has_unread_suffix(operand) {
        return Err(CardTextError::ParseError("unread symbol in copy identity reference".into()));
    }
    if let Some(then_idx) = copy_shape.tail.then_split {
        let then_token_idx = copy_idx + 1 + then_idx;
        let first_clause = trim_lexed_commas(&tokens[..then_token_idx]);
        let second_clause = trim_lexed_commas(&tokens[then_token_idx + 1..]);
        let Some(first) = parse_copy_spell_clause(first_clause)? else {
            return Ok(None);
        };
        let Some(second) = parse_copy_spell_clause(second_clause)? else {
            return Ok(None);
        };
        return Ok(Some(EffectAst::Coordinated {
            effects: vec![first, second],
            leading_duration: false,
            result_conjunction: false,
        }));
    }
    if let Some((_, subject_target_tokens)) = crate::grammar::primitives::parse_prefix(
        &tokens[..copy_idx],
        crate::grammar::primitives::phrase(&["the", "controller", "of"]),
    ) {
        let copy_target_tokens = split_idx.map_or(tail, |index| &tail[..index]);
        if matches!(
            clause_shapes::parse_copy_target_shape_tokens(trim_lexed_commas(copy_target_tokens)),
            clause_shapes::CopyTargetShape::TaggedIt
        ) {
            let target = parse_counter_target_phrase(subject_target_tokens)?;
            if !matches!(
                &target,
                TargetAst::Spell(Some(_)) | TargetAst::Object(_, Some(_), _)
            ) {
                return Err(CardTextError::ParseError(
                    "copy controller subject requires an explicit stack target".into(),
                ));
            }
            let retarget = split_idx
                .map(|index| {
                    clause_shapes::parse_copy_retarget_shape_tokens(&tail[index + 1..])
                        .filter(|retarget| retarget.has_new)
                        .ok_or_else(|| {
                            CardTextError::ParseError(
                                "unsupported controller-copy retarget clause".into(),
                            )
                        })
                })
                .transpose()?;
            return Ok(Some(
                EffectAst::subject_verb_copy_spell(
                    target,
                    Value::Fixed(1),
                    PlayerAst::ItsController,
                    retarget
                        .as_ref()
                        .is_some_and(|retarget| retarget.may_choose),
                    retarget
                        .as_ref()
                        .is_some_and(|retarget| retarget.single_target),
                    removed_supertypes(&copy_shape),
                )
                .with_copy_set_colors(set_colors)
                .with_copy_added_card_types(added_card_types)
                .with_copy_added_subtypes(added_subtypes)
                .with_copy_set_base_power_toughness(set_base_power_toughness),
            ));
        }
    }
    if copy_shape.simple_reference {
        // Oracle may place the copy condition before the coordinated retarget
        // permission: "copy that spell if ..., and you may choose new targets
        // for the copy." Parse the typed predicate from the bounded prefix,
        // then retain the retarget instruction on the conditional copy action.
        if let Some(retarget_idx) = split_idx {
            let retarget_token_idx = copy_idx + 1 + retarget_idx;
            if let Some(trailing_if) = split_trailing_if_clause_lexed(&tokens[..retarget_token_idx])
            {
                let Some(mut base) = parse_copy_spell_clause(trailing_if.leading_tokens)? else {
                    return Ok(None);
                };
                let Some(retarget) =
                    clause_shapes::parse_copy_retarget_shape_tokens(&tail[retarget_idx + 1..])
                else {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported trailing copy clause (clause: '{}')",
                        clause_text
                    )));
                };
                if !retarget.has_new {
                    return Err(CardTextError::ParseError(format!(
                        "missing 'new' in copy retarget clause (clause: '{}')",
                        clause_text
                    )));
                }
                let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action:
                        SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                            may_choose_new_targets,
                            choose_new_target_singular,
                            ..
                        }),
                    ..
                }) = &mut base
                else {
                    return Ok(None);
                };
                *may_choose_new_targets = retarget.may_choose;
                *choose_new_target_singular = retarget.single_target;
                return Ok(Some(EffectAst::Conditionals(
                    ConditionalEffectAst::TrailingIf {
                        predicate: trailing_if.predicate,
                        effects: vec![base],
                    },
                )));
            }
        }
        let trailing_if = split_trailing_if_clause_lexed(tokens);
        let copy_clause_tokens = trailing_if
            .as_ref()
            .map_or(tokens, |spec| spec.leading_tokens);
        let Some(copy_clause_shape) =
            clause_shapes::parse_copy_clause_shape_tokens(copy_clause_tokens)
        else {
            return Ok(None);
        };
        let copy_clause_copy_idx = copy_clause_shape.copy_word;
        let copy_clause_tail = &copy_clause_tokens[copy_clause_copy_idx + 1..];
        let copy_clause_tail_shape = copy_clause_shape.tail;
        let copy_clause_split_idx = copy_clause_tail_shape.retarget_split;

        if let Some(then_idx) = copy_clause_tail_shape
            .then_split
            .map(|index| copy_clause_copy_idx + 1 + index)
        {
            let tail_clause = LexedClause::new(&copy_clause_tokens[then_idx + 1..]).trimmed();
            if let Some(spec) =
                super::super::activation_and_restrictions::parse_may_cast_it_sentence(
                    tail_clause.tokens(),
                )
                && spec.as_copy
            {
                return Ok(Some(
                    super::super::activation_and_restrictions::build_may_cast_tagged_effect(&spec),
                ));
            }
        }
        let mut count = Value::Fixed(1);
        let copy_clause_exception_idx = copy_clause_tail_shape.exception_split;
        let copy_target_tail = if let Some(idx) = copy_clause_split_idx {
            &copy_clause_tail[..idx]
        } else if let Some(idx) = copy_clause_exception_idx {
            &copy_clause_tail[..idx]
        } else {
            copy_clause_tail
        };
        let (mut copy_target_tail, explicit_count) = strip_copy_count_suffix(copy_target_tail);
        if let Some(count_value) = explicit_count {
            count = count_value;
        }
        if let Some(for_each_idx) =
            clause_shapes::parse_copy_tail_shape_tokens(copy_target_tail).for_each_split
        {
            let copy_target_clause = LexedClause::new(copy_target_tail);
            let count_filter_clause = copy_target_clause
                .after_words(for_each_idx + 2)
                .unwrap_or_else(|| copy_target_clause.from(copy_target_clause.len()))
                .trimmed();
            if count_filter_clause.is_empty() {
                return Err(CardTextError::ParseError(format!(
                    "missing count filter after 'for each' in copy clause (clause: '{}')",
                    clause_text
                )));
            }
            count = parse_copy_for_each_count(count_filter_clause.tokens())?;
            copy_target_tail = &copy_target_tail[..for_each_idx];
        }
        let (target, target_reference_pronoun) = validated_copy_target(copy_target_tail)?;
        // The retarget permission ("and may choose a new target for the
        // copy") is this copy's may-choose-new-targets flag; its grammar
        // reads the permission's own words.
        if let Some(idx) = copy_clause_split_idx {
            let _ = clause_shapes::parse_copy_retarget_shape_tokens(&copy_clause_tail[idx + 1..]);
        }
        let mut base = EffectAst::subject_verb_copy_spell(
            target,
            count,
            PlayerAst::Implicit,
            copy_clause_split_idx.is_some(),
            copy_clause_tail_shape.retarget_single_target,
            removed_supertypes(&copy_clause_shape),
        )
        .with_copy_set_colors(set_colors)
        .with_copy_added_card_types(added_card_types)
        .with_copy_added_subtypes(added_subtypes)
        .with_copy_set_base_power_toughness(set_base_power_toughness)
        .with_copy_target_reference_pronoun(target_reference_pronoun);
        if let Some(kind) = target_reference_kind(copy_target_tail) {
            base = base.with_copy_target_reference_kind(kind);
        }
        if let Some(trailing_if) = trailing_if {
            return Ok(Some(EffectAst::Conditionals(
                ConditionalEffectAst::TrailingIf {
                    predicate: trailing_if.predicate,
                    effects: vec![base],
                },
            )));
        }
        return Ok(Some(base));
    }
    let subject = parse_subject(&tokens[..copy_idx]);
    let player = match subject {
        SubjectAst::Player(player) => player,
        SubjectAst::This => PlayerAst::Implicit,
        SubjectAst::TriggeringSourceController => return Ok(None),
    };

    if !copy_shape.mentions_spell_or_ability {
        // "that player copies it and may choose new targets for the copy"
        // names the copied spell only through a pronoun. A player subject
        // plus a retarget tail still pins the reference to a stack object.
        let pronoun_stack_reference = matches!(subject, SubjectAst::Player(_))
            && split_idx.is_some_and(|idx| {
                matches!(
                    clause_shapes::parse_copy_target_shape_tokens(trim_lexed_commas(&tail[..idx])),
                    clause_shapes::CopyTargetShape::TaggedIt
                        | clause_shapes::CopyTargetShape::Triggering
                )
            });
        if !pronoun_stack_reference {
            return Ok(None);
        }
    }

    if tail.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing spell target in copy clause (clause: '{}')",
            clause_text
        )));
    }

    let mut count = Value::Fixed(1);
    let exception_split_idx = copy_shape.tail.exception_split;
    let mut copy_target_tail = if let Some(idx) = split_idx {
        &tail[..idx]
    } else if let Some(idx) = exception_split_idx {
        &tail[..idx]
    } else {
        tail
    };
    let (stripped_copy_target_tail, explicit_count) = strip_copy_count_suffix(copy_target_tail);
    copy_target_tail = stripped_copy_target_tail;
    if let Some(count_value) = explicit_count {
        count = count_value;
    }
    if let Some(for_each_idx) =
        clause_shapes::parse_copy_tail_shape_tokens(copy_target_tail).for_each_split
    {
        let copy_target_clause = LexedClause::new(copy_target_tail);
        let count_filter_clause = copy_target_clause
            .after_words(for_each_idx + 2)
            .unwrap_or_else(|| copy_target_clause.from(copy_target_clause.len()))
            .trimmed();
        if count_filter_clause.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing count filter after 'for each' in copy clause (clause: '{}')",
                clause_text
            )));
        }
        count = parse_copy_for_each_count(count_filter_clause.tokens())?;
        copy_target_tail = &copy_target_tail[..for_each_idx];
    }

    let copy_target_clause = LexedClause::new(copy_target_tail).trimmed();
    if copy_target_clause.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing spell target in copy clause (clause: '{}')",
            clause_text
        )));
    }

    let (target, target_reference_pronoun) = validated_copy_target(copy_target_clause.tokens())?;

    let mut may_choose_new_targets = false;
    let mut choose_new_target_singular = false;
    if let Some(idx) = split_idx {
        let Some(retarget) = clause_shapes::parse_copy_retarget_shape_tokens(&tail[idx + 1..])
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported trailing copy clause (clause: '{}')",
                clause_text
            )));
        };
        if !retarget.has_new {
            return Err(CardTextError::ParseError(format!(
                "missing 'new' in copy retarget clause (clause: '{}')",
                clause_text
            )));
        }
        may_choose_new_targets = retarget.may_choose;
        choose_new_target_singular = retarget.single_target;
    }

    let copy_all_matches = token_slice_first_is(copy_target_clause.tokens(), "all");
    let mut effect = EffectAst::subject_verb_copy_spell(
        target,
        count,
        player,
        may_choose_new_targets,
        choose_new_target_singular,
        removed_supertypes(&copy_shape),
    )
    .with_copy_set_colors(set_colors)
    .with_copy_added_card_types(added_card_types)
    .with_copy_added_subtypes(added_subtypes)
    .with_copy_set_base_power_toughness(set_base_power_toughness)
    .with_copy_all_matches(copy_all_matches)
    .with_copy_target_reference_pronoun(target_reference_pronoun);
    if let Some(kind) = target_reference_kind(copy_target_clause.tokens()) {
        effect = effect.with_copy_target_reference_kind(kind);
    }
    Ok(Some(effect))
}

fn strip_copy_count_suffix(tokens: &[OwnedLexToken]) -> (&[OwnedLexToken], Option<Value>) {
    // A terminal sentence delimiter is outside both the count and operand.
    // Keep every other original token for the operand's completeness check.
    let tokens = if tokens.last().is_some_and(|token| token.kind == crate::lexer::TokenKind::Period) {
        &tokens[..tokens.len() - 1]
    } else { tokens };
    if token_slice_last_is(tokens, "twice") {
        return (
            &tokens[..tokens.len().saturating_sub(1)],
            Some(Value::Fixed(2)),
        );
    }
    // "copy that spell an additional time" (Howl of the Horde): one copy
    // beyond whatever else copies it.
    if let [.., an, additional, time] = tokens
        && an.as_word() == Some("an")
        && additional.as_word() == Some("additional")
        && time.as_word() == Some("time")
    {
        let count_start = tokens.len() - 3;
        crate::word_claims::claim_tokens(&tokens[count_start..]);
        return (&tokens[..count_start], Some(Value::Fixed(1)));
    }
    if tokens.len() >= 2
        && (token_slice_last_is(tokens, "time") || token_slice_last_is(tokens, "times"))
    {
        let amount_idx = tokens.len() - 2;
        if let Some((count, used)) = parse_value(&tokens[amount_idx..amount_idx + 1])
            && used == 1
        {
            return (&tokens[..amount_idx], Some(count));
        }
    }
    (tokens, None)
}

#[cfg(test)]
mod copy_all_tests {
    use super::*;
    use crate::cards::builders::TokenActionAst;
    use crate::model::ast::{PlayerPredicateAst, PredicateAst, SubjectVerbEffectAst};

    #[test]
    fn copy_for_each_kind_of_counter_uses_a_distinct_counter_type_value() {
        let tokens = crate::lexer::lex_line(
            "Copy it for each kind of counter among permanents you control.",
            0,
        )
        .expect("distinct-counter copy clause should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("distinct-counter copy clause should parse")
            .expect("distinct-counter copy clause should match");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    target,
                    count,
                    target_reference_pronoun,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected one typed copy action: {parsed:#?}");
        };
        assert!(
            matches!(target, TargetAst::Tagged(tag, _) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
        );
        assert!(target_reference_pronoun);
        let Value::DistinctCounterTypesAmong(filter) = count else {
            panic!("expected a distinct counter-type count: {count:#?}");
        };
        // CR 110.4c: the battlefield noun "permanent" is zone-only.
        assert_eq!(filter, ObjectFilter::permanent().you_control());

        let ordinary = crate::lexer::lex_line("Copy it for each permanent you control.", 0)
            .expect("ordinary per-permanent copy should lex");
        assert!(
            format!(
                "{:#?}",
                parse_copy_spell_clause(&ordinary)
                    .expect("ordinary copy should parse")
                    .expect("ordinary copy should match")
            )
            .contains("Count("),
            "an ordinary object count must remain a reusable Count value"
        );
    }

    #[test]
    fn create_token_copies_are_not_claimed_as_spell_copy_actions() {
        let tokens = crate::lexer::lex_line(
            "Create X tokens that are copies of another target creature you control, where X is one plus the number of instant and sorcery spells you've cast this turn.",
            0,
        )
        .expect("token-copy sentence should lex");

        assert!(
            parse_copy_spell_clause(&tokens)
                .expect("copy-spell recognizer should inspect the clause")
                .is_none(),
            "a create-led token-copy clause is not a spell-copy action"
        );

        let parsed = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("token-copy sentence should reach creation dispatch");
        assert!(matches!(
            parsed.as_slice(),
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                    source: crate::model::ast::TokenCopySourceAst::Target(TargetAst::Object(filter, ..)),
                    count,
                    ..
                }),
                ..
            })]
                if filter.card_types == [CardType::Creature]
                    && filter.controller == Some(PlayerFilter::You)
                    && filter.other
                    && matches!(count.unhinted(), Value::Add(_, _))
        ));
    }

    #[test]
    fn parses_coordinated_copy_all_stack_sets_without_collapsing_them() {
        let tokens = crate::lexer::lex_line(
            "Copy all spells you control, then copy all other activated and triggered abilities you control.",
            0,
        )
        .expect("copy-all sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("copy-all sentence should parse")
            .expect("copy-all parser should match");
        let EffectAst::Coordinated { effects, .. } = parsed else {
            panic!("expected a coordinated copy pair, got {parsed:#?}");
        };
        assert_eq!(effects.len(), 2, "{effects:#?}");
        for (effect, expected_kind) in effects.into_iter().zip([
            crate::filter::StackObjectKind::Spell,
            crate::filter::StackObjectKind::Ability,
        ]) {
            let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                        all_matches,
                        target: TargetAst::Object(filter, ..),
                        ..
                    }),
                ..
            }) = effect
            else {
                panic!("expected a typed copy-all action, got {effect:#?}");
            };
            assert!(all_matches, "set quantifier must survive parsing");
            assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
            assert_eq!(filter.controller, Some(PlayerFilter::You), "{filter:#?}");
            assert_eq!(filter.stack_kind, Some(expected_kind), "{filter:#?}");
        }
    }

    #[test]
    fn preserves_variable_copy_count_before_retarget_clause() {
        let tokens = crate::lexer::lex_line(
            "Copy that spell X times. You may choose new targets for the copies.",
            0,
        )
        .expect("variable-count copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("variable-count copy sentence should parse")
            .expect("copy parser should match");
        let parsed =
            match parsed {
                EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    mut effects, ..
                }) if effects.len() == 1 => effects.remove(0),
                effect => effect,
            };
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    count,
                    may_choose_new_targets,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected a typed copy-spell action, got {parsed:#?}");
        };
        assert_eq!(count, Value::X);
        assert!(may_choose_new_targets);
    }

    #[test]
    fn condition_before_retarget_keeps_triggering_spell_and_both_target_domains() {
        let tokens = crate::lexer::lex_line(
            "Copy that spell if it targets a permanent or player, and you may choose new targets for the copy.",
            0,
        )
        .expect("conditional copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("conditional copy sentence should parse")
            .expect("copy parser should match");
        let EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
            predicate: PredicateAst::ItMatches(filter),
            effects,
        }) = parsed
        else {
            panic!("expected a typed trailing-if copy, got {parsed:#?}");
        };
        assert!(filter.targets_any_of, "{filter:#?}");
        assert_eq!(filter.targets_player, Some(PlayerFilter::Any));
        assert!(filter.targets_object.is_some(), "{filter:#?}");
        assert!(matches!(
            effects.as_slice(),
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    target: TargetAst::Tagged(tag, _),
                    target_reference_kind: Some(crate::filter::StackObjectKind::Spell),
                    may_choose_new_targets: true,
                    ..
                }),
                ..
            })] if tag.as_str() == "triggering"
        ));
    }

    #[test]
    fn terminal_instead_does_not_hide_copy_count() {
        let tokens = crate::lexer::lex_line("Copy that spell twice instead.", 0)
            .expect("replacement copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("replacement copy sentence should parse")
            .expect("copy parser should match");
        assert!(matches!(
            parsed,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    count: Value::Fixed(2),
                    ..
                }),
                ..
            })
        ));
    }

    #[test]
    fn conditional_copy_replacement_keeps_twice_cardinality() {
        let tokens = crate::lexer::lex_line(
            "If this spell was kicked, copy that spell twice instead.",
            0,
        )
        .expect("conditional replacement should lex");
        let parsed = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("conditional replacement should parse");
        assert!(matches!(
            parsed.as_slice(),
            [EffectAst::Conditionals(ConditionalEffectAst::Conditional { if_true, .. })]
                if matches!(
                    if_true.as_slice(),
                    [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                        action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                            count: Value::Fixed(2),
                            ..
                        }),
                        ..
                    })]
                )
        ));
    }

    #[test]
    fn copy_back_references_preserve_stack_object_kind() {
        for (text, expected) in [
            ("Copy that spell.", crate::filter::StackObjectKind::Spell),
            (
                "Copy that ability.",
                crate::filter::StackObjectKind::Ability,
            ),
            (
                "Copy that spell or ability.",
                crate::filter::StackObjectKind::SpellOrAbility,
            ),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).expect("copy reference should lex");
            let parsed = parse_copy_spell_clause(&tokens)
                .expect("copy reference should parse")
                .expect("copy parser should match");
            let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                        target_reference_kind,
                        ..
                    }),
                ..
            }) = parsed
            else {
                panic!("expected a typed copy action for {text:?}, got {parsed:#?}");
            };
            assert_eq!(target_reference_kind, Some(expected), "{text}");
        }
    }

    #[test]
    fn copy_pronoun_surface_survives_independently_of_stack_kind() {
        let tokens = crate::lexer::lex_line("Copy it.", 0).expect("copy pronoun should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("copy pronoun should parse")
            .expect("copy parser should match");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    target_reference_pronoun,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected a typed copy action, got {parsed:#?}");
        };
        assert!(target_reference_pronoun);
    }

    #[test]
    fn copy_target_keeps_shared_spell_domain_controller_and_mana_value() {
        let tokens = crate::lexer::lex_line(
            "Copy target instant or sorcery spell you control with mana value X. You may choose new targets for the copy.",
            0,
        )
        .expect("qualified copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("qualified copy sentence should parse")
            .expect("copy parser should match");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    target: TargetAst::Object(filter, ..),
                    count,
                    may_choose_new_targets,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected a typed copy-spell action, got {parsed:#?}");
        };

        assert_eq!(count, Value::Fixed(1));
        assert!(may_choose_new_targets);
        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            [
                crate::types::CardType::Instant,
                crate::types::CardType::Sorcery
            ],
            "{filter:#?}"
        );
        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(filter.controller, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert!(matches!(
            filter.mana_value.as_ref(),
            Some(crate::filter::Comparison::EqualExpr(value))
                if value.unhinted() == &Value::X
        ));
    }

    #[test]
    fn explicit_spell_copy_keeps_color_exception_on_the_copy_action() {
        let tokens = crate::lexer::lex_line(
            "Copy target instant or sorcery spell, except that the copy is red.",
            0,
        )
        .expect("colored spell-copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("colored spell-copy sentence should parse")
            .expect("copy parser should own the complete sentence");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    target: TargetAst::Object(filter, ..),
                    set_colors,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected a typed copy-spell action, got {parsed:#?}");
        };

        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            [
                crate::types::CardType::Instant,
                crate::types::CardType::Sorcery,
            ],
            "{filter:#?}"
        );
        assert_eq!(set_colors, Some(crate::color::ColorSet::RED));
    }

    #[test]
    fn spell_copy_keeps_fixed_pt_and_added_subtype_exception() {
        let tokens = crate::lexer::lex_line(
            "You may copy it, except the copy is a 1/1 Spirit in addition to its other types.",
            0,
        )
        .expect("fixed P/T spell-copy sentence should lex");
        let parsed = parse_copy_spell_clause(&tokens)
            .expect("fixed P/T spell-copy sentence should parse")
            .expect("copy parser should own the complete sentence");
        let parsed =
            match parsed {
                EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    mut effects, ..
                }) if effects.len() == 1 => effects.remove(0),
                effect => effect,
            };
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    added_subtypes,
                    set_base_power_toughness,
                    ..
                }),
            ..
        }) = parsed
        else {
            panic!("expected a typed copy-spell action, got {parsed:#?}");
        };

        assert_eq!(added_subtypes, [crate::types::Subtype::Spirit]);
        assert_eq!(set_base_power_toughness, Some((1, 1)));
    }

    #[test]
    fn whole_sentence_dispatch_keeps_color_exception_on_the_copy_action() {
        let tokens = crate::lexer::lex_line(
            "Copy target instant or sorcery spell, except that the copy is red.",
            0,
        )
        .expect("colored spell-copy sentence should lex");
        let parsed = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("whole colored spell-copy sentence should parse");

        assert!(matches!(
            parsed.as_slice(),
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {
                    set_colors: Some(colors),
                    ..
                }),
                ..
            })] if *colors == crate::color::ColorSet::RED
        ));
    }
}

pub fn parse_counter_target_phrase(tokens: &[OwnedLexToken]) -> Result<TargetAst, CardTextError> {
    if let Some(target) = parse_counter_ability_target_phrase(tokens)? {
        return Ok(target);
    }

    if clause_shapes::has_counter_ability_markers_tokens(tokens) {
        return Err(CardTextError::ParseError(format!(
            "unsupported counter-ability target clause (clause: '{}')",
            LexedClause::new(tokens).text()
        )));
    }

    // "counter the spell" (Ice Cave, Split Decision) never announces a new
    // target: the definite article names the spell already in view (the
    // triggering spell, or the spell targeted earlier), exactly like "that
    // spell".
    // The clause may still carry its sentence-final period ("counter the
    // spell."), so compare the punctuation-trimmed words.
    let anaphoric_tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let words = crate::lexer::token_word_refs(anaphoric_tokens);
    if matches!(words.as_slice(), ["the", "spell"]) && anaphoric_tokens.len() == 2 {
        let mut anaphoric = anaphoric_tokens.to_vec();
        anaphoric[0] = OwnedLexToken::word("that".to_string(), tokens[0].span());
        let mut target = parse_target_phrase(&anaphoric)?;
        preserve_stack_kind_on_copy_target(&mut target);
        return Ok(target);
    }
    let mut target = parse_target_phrase(tokens)?;
    preserve_stack_kind_on_copy_target(&mut target);
    Ok(target)
}

fn preserve_stack_kind_on_copy_target(target: &mut TargetAst) {
    fn broad_stack_kind(filter: &ObjectFilter) -> Option<crate::filter::StackObjectKind> {
        use crate::filter::StackObjectKind;

        let mut has_spell = false;
        let mut has_ability = false;
        let mut record = |kind| match kind {
            StackObjectKind::Spell => has_spell = true,
            StackObjectKind::Ability
            | StackObjectKind::ActivatedAbility
            | StackObjectKind::TriggeredAbility => has_ability = true,
            StackObjectKind::SpellOrAbility => {
                has_spell = true;
                has_ability = true;
            }
        };
        if let Some(kind) = filter.stack_kind {
            record(kind);
        }
        for branch in &filter.any_of {
            if let Some(kind) = broad_stack_kind(branch) {
                record(kind);
            }
        }
        match (has_spell, has_ability) {
            (true, true) => Some(StackObjectKind::SpellOrAbility),
            (true, false) => Some(StackObjectKind::Spell),
            (false, true) => Some(StackObjectKind::Ability),
            (false, false) => None,
        }
    }

    match target {
        TargetAst::Object(filter, ..) => {
            // Coordinated activated/triggered ability domains are represented
            // as typed union branches by the general object-filter grammar.
            // Preserve that broad ability kind on the parent copy target;
            // only an otherwise untyped object defaults to a spell.
            let stack_kind =
                broad_stack_kind(filter).unwrap_or(crate::filter::StackObjectKind::Spell);
            filter.zone = Some(Zone::Stack);
            filter.stack_kind = Some(stack_kind);
        }
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            preserve_stack_kind_on_copy_target(inner);
        }
        _ => {}
    }
}

fn parse_counter_ability_target_phrase(
    tokens: &[OwnedLexToken],
) -> Result<Option<TargetAst>, CardTextError> {
    let shape_result = clause_shapes::parse_counter_ability_target_tokens(tokens);
    if std::env::var("IRONSMITH_CHOICE_TRACE").is_ok() {
        eprintln!(
            "counter-ability shape: tokens={:?} shape={:?}",
            crate::lexer::token_word_refs(tokens),
            shape_result.is_some()
        );
    }
    let Some(shape) = shape_result else {
        return Ok(None);
    };
    let target = TargetAst::Object(
        shape.target_filter,
        if shape.explicit_target {
            span_from_tokens(tokens)
        } else {
            None
        },
        None,
    );
    Ok(Some(wrap_target_count(target, shape.target_count)))
}

pub(crate) fn parse_prevention_target_phrase(
    tokens: &[OwnedLexToken],
) -> Result<TargetAst, CardTextError> {
    if tokens.len() == 1 && tokens[0].is_word("players") {
        return Ok(TargetAst::Player(PlayerFilter::Any, None));
    }
    if let Some(filter) = clause_shapes::parse_you_and_permanents_filter_tokens(tokens) {
        return Ok(TargetAst::ObjectOrPlayer(filter, PlayerFilter::You, None));
    }
    parse_target_phrase(tokens)
}

fn filtered_prevention(
    target: TargetAst,
    source_filter: ObjectFilter,
    of_chosen_color: bool,
) -> EffectAst {
    let mut effect = EffectAst::subject_verb_prevent_all_damage_to_target_from_source_filter(
        target, source_filter, Until::EndOfTurn,
    );
    if let EffectAst::SubjectVerb(subject) = &mut effect
        && let SubjectVerbActionAst::DamagePrevention(
            DamagePreventionActionAst::PreventAllDamageToTargetFromSourceFilter {
                of_chosen_color: chosen, ..
            },
        ) = &mut subject.action
    {
        *chosen = of_chosen_color;
    }
    effect
}

/// "a source of your choice" / "a red source of your choice": the filter
/// that limits the single source chosen on resolution. `None` when the phrase
/// is not a source choice.
fn parse_source_of_your_choice_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some((base, ())) =
        crate::grammar::primitives::split_lexed_once_before_suffix(tokens, 0, || {
            crate::grammar::primitives::phrase(&["of", "your", "choice"])
        })
    else {
        return Ok(None);
    };
    let base = match base.split_first() {
        Some((article, rest)) if article.is_any_word(&["a", "an"]) => rest,
        _ => return Ok(None),
    };
    if !base.last().is_some_and(|token| token.is_word("source"))
        || base.iter().any(|token| {
            token.matches_any_word(&["target", "and", "or", "color", "that", "other"])
        })
    {
        return Ok(None);
    }
    let (filter, of_chosen_color) = parse_damage_sources_filter(base)?;
    if of_chosen_color {
        return Ok(None);
    }
    Ok(Some(filter))
}

/// "sources", "red sources", "black sources and red sources", "sources of
/// the color of your choice": returns the source filter and whether the color
/// is chosen on resolution.
fn parse_damage_sources_filter(
    tokens: &[OwnedLexToken],
) -> Result<(ObjectFilter, bool), CardTextError> {
    let (tokens, of_chosen_color) =
        match crate::grammar::primitives::split_lexed_once_before_suffix(tokens, 0, || {
            crate::grammar::primitives::phrase(&["of", "the", "color", "of", "your", "choice"])
        }) {
            Some((base, ())) => (base, true),
            None => (tokens, false),
        };
    let is_source_noun =
        |token: &OwnedLexToken| token.is_word("sources") || token.is_word("source");
    let parts: Vec<&[OwnedLexToken]> = tokens.split(|token| token.is_word("and")).collect();
    let parse_part = |part: &[OwnedLexToken]| -> Result<ObjectFilter, CardTextError> {
        // "sources you don't control", "sources your opponents control": a
        // controller clause after the source noun scopes the source set.
        if let Some(noun_idx) = part.iter().position(is_source_noun)
            && noun_idx + 1 < part.len()
            && let Some(controller) = damage_source_controller_clause(&part[noun_idx + 1..])
        {
            let mut filter = if noun_idx == 0 {
                ObjectFilter::default()
            } else {
                let mut filter = parse_object_filter(&part[..noun_idx], false)?;
                filter.zone = None;
                filter
            };
            filter.controller = Some(controller);
            return Ok(filter);
        }
        let Some((last, descriptor)) = part.split_last() else {
            return Err(CardTextError::ParseError(
                "missing damage source".to_string(),
            ));
        };
        if !is_source_noun(last) {
            return parse_object_filter(part, false);
        }
        if descriptor.is_empty() {
            return Ok(ObjectFilter::default());
        }
        let mut filter = parse_object_filter(descriptor, false)?;
        // An explicit source noun ranges over any zone, not only permanents.
        filter.zone = None;
        Ok(filter)
    };
    // "black sources and red sources": two independently described sets.
    if parts.len() > 1
        && parts
            .iter()
            .all(|part| part.last().is_some_and(is_source_noun))
    {
        let mut filter = ObjectFilter::default();
        filter.any_of = parts
            .into_iter()
            .map(parse_part)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok((filter, of_chosen_color));
    }
    Ok((parse_part(tokens)?, of_chosen_color))
}

/// The controller clause after a damage-source noun.
fn damage_source_controller_clause(tokens: &[OwnedLexToken]) -> Option<PlayerFilter> {
    use crate::grammar::primitives;
    use winnow::Parser;
    use winnow::combinator::alt;
    primitives::parse_all(
        tokens,
        alt((
            primitives::phrase(&["you", "control"]).value(PlayerFilter::You),
            alt((
                primitives::phrase(&["you", "don't", "control"]),
                primitives::phrase(&["you", "dont", "control"]),
                primitives::phrase(&["you", "do", "not", "control"]),
            ))
            .value(PlayerFilter::NotYou),
            alt((
                primitives::phrase(&["your", "opponents", "control"]),
                primitives::phrase(&["an", "opponent", "controls"]),
                primitives::phrase(&["opponents", "control"]),
            ))
            .value(PlayerFilter::Opponent),
        )),
        "damage source controller",
    )
    .ok()
}

pub fn parse_prevent_all_damage_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    if let Some(effect) = super::duration_source_prevention::parse(tokens)? {
        return Ok(Some(effect));
    }
    let Some(shape) = clause_shapes::parse_prevent_all_damage_shape_tokens(tokens) else {
        return Ok(None);
    };
    let clause_text = LexedClause::new(tokens).text();
    match shape {
        clause_shapes::PreventAllDamageShape::FromSource { source_tokens } => {
            // "Prevent all damage that would be dealt this turn by target
            // creature you control" (Kry Shield): the source is a declared
            // target, so it must stay a target choice (and the antecedent of a
            // following "that creature"), protecting every recipient.
            if source_tokens
                .windows(2)
                .any(|pair| pair[0].matches_word("other") && pair[1].matches_word("than"))
            {
                return Err(CardTextError::ParseError(
                    "all-damage source exclusion needs its own complete target binding".into(),
                ));
            }
            if source_tokens.iter().any(|token| token.matches_word("target")) {
                let source_target = parse_target_phrase(source_tokens)?;
                return Ok(Some(
                    EffectAst::subject_verb_prevent_all_damage_to_target_from_target_source(
                        TargetAst::ObjectOrPlayer(ObjectFilter::default(), PlayerFilter::Any, None),
                        source_target,
                        Until::EndOfTurn,
                    ),
                ));
            }
            // "by a source of your choice that shares a color with the
            // exiled card" (Mourner's Shield): one qualifying source is
            // chosen on resolution (CR 609.7a); the relative clause only
            // limits that choice.
            if let Some(choice_idx) = source_tokens.windows(3).position(|window| {
                window[0].matches_word("of") && window[1].matches_word("your") && window[2].matches_word("choice")
            }) && choice_idx + 3 < source_tokens.len()
                && let base = &source_tokens[..choice_idx]
                && base.last().is_some_and(|token| token.is_word("source"))
                && base
                    .first()
                    .is_some_and(|token| token.is_any_word(&["a", "an"]))
            {
                let choice_len = 3;
                let mut described = base.to_vec();
                described.extend_from_slice(&source_tokens[base.len() + choice_len..]);
                let (choice_filter, of_chosen_color) = parse_damage_sources_filter(&described)?;
                if of_chosen_color {
                    return Err(CardTextError::ParseError(
                        "chosen-color source must retain its explicit decision".into(),
                    ));
                }
                // "of your choice", found by the scan above: the source is
                // chosen on resolution.
                crate::word_claims::claim_tokens(&source_tokens[choice_idx..choice_idx + choice_len]);
                let mut effect = filtered_prevention(
                    TargetAst::ObjectOrPlayer(ObjectFilter::default(), PlayerFilter::Any, None),
                    choice_filter,
                    false,
                );
                if let EffectAst::SubjectVerb(subject) = &mut effect
                    && let SubjectVerbActionAst::DamagePrevention(
                        DamagePreventionActionAst::PreventAllDamageToTargetFromSourceFilter {
                            source_of_your_choice,
                            ..
                        },
                    ) = &mut subject.action
                {
                    *source_of_your_choice = true;
                }
                return Ok(Some(effect));
            }
            let (source_filter, of_chosen_color) = parse_damage_sources_filter(source_tokens)?;
            if of_chosen_color {
                return Err(CardTextError::ParseError(
                    "chosen-color source must retain its explicit decision".into(),
                ));
            }
            Ok(Some(
                EffectAst::subject_verb_prevent_all_damage_from_source_filter(
                    source_filter,
                    Until::EndOfTurn,
                ),
            ))
        }
        clause_shapes::PreventAllDamageShape::SourceWouldDeal {
            source_tokens,
            target_tokens,
        } => {
            // A relative "that" before an ordinary plural source set is
            // distinct from the referent in "that creature would deal".
            let source_tokens = if source_tokens
                .first()
                .is_some_and(|token| token.is_word("that"))
                && (source_tokens
                    .iter()
                    .any(|token| token.matches_word("sources"))
                    || source_tokens.get(1).is_some_and(|token| {
                        token.is_any_word(&[
                            "sources",
                            "creatures",
                            "permanents",
                            "spells",
                            "artifacts",
                            "enchantments",
                            "planeswalkers",
                        ])
                    })) {
                &source_tokens[1..]
            } else {
                source_tokens
            };
            // "Prevent all damage a source of your choice would deal [to you]
            // this turn." (Pay No Heed, Auriok Replica): the source is chosen
            // on resolution (CR 609.7a); without a recipient every recipient
            // is protected.
            if clause_shapes::is_exact_source_of_your_choice_tokens(source_tokens) {
                let target = match target_tokens {
                    Some(tokens) => parse_prevention_target_phrase(tokens)?,
                    None => {
                        TargetAst::ObjectOrPlayer(ObjectFilter::default(), PlayerFilter::Any, None)
                    }
                };
                return Ok(Some(
                    EffectAst::subject_verb_prevent_all_damage_to_target_with_source_choice(
                        target,
                        Until::EndOfTurn,
                        true,
                    )
                    .with_prevention_source_would_deal_surface(),
                ));
            }
            if source_tokens
                .windows(2)
                .any(|pair| pair[0].matches_word("other") && pair[1].matches_word("than"))
            {
                return Err(CardTextError::ParseError(
                    "all-damage source exclusion needs its own complete target binding".into(),
                ));
            }
            // "Prevent all damage a [red] source of your choice would deal
            // [to you] this turn" (Burrenton Forge-Tender, Auriok Replica,
            // Prahv): one source is chosen on resolution (CR 609.7a).
            if let Some(choice_filter) = parse_source_of_your_choice_filter(source_tokens)? {
                let target = match target_tokens {
                    Some(tokens) => parse_prevention_target_phrase(tokens)?,
                    None => {
                        TargetAst::ObjectOrPlayer(ObjectFilter::default(), PlayerFilter::Any, None)
                    }
                };
                let mut effect = filtered_prevention(target, choice_filter, false);
                if let EffectAst::SubjectVerb(subject) = &mut effect
                    && let SubjectVerbActionAst::DamagePrevention(
                        DamagePreventionActionAst::PreventAllDamageToTargetFromSourceFilter {
                            source_of_your_choice,
                            ..
                        },
                    ) = &mut subject.action
                {
                    *source_of_your_choice = true;
                }
                return Ok(Some(effect.with_prevention_source_would_deal_surface()));
            }
            if source_tokens.iter().any(|token| token.matches_word("target"))
                || source_tokens.first().is_some_and(|token| {
                    token.is_any_word(&["this", "that", "those", "it", "them"])
                })
            {
                let source_target = parse_target_phrase(source_tokens)?;
                let target = match target_tokens {
                    Some(tokens) => parse_prevention_target_phrase(tokens)?,
                    None => {
                        TargetAst::ObjectOrPlayer(ObjectFilter::default(), PlayerFilter::Any, None)
                    }
                };
                return Ok(Some(
                    EffectAst::subject_verb_prevent_all_damage_to_target_from_target_source(
                        target,
                        source_target,
                        Until::EndOfTurn,
                    )
                    .with_prevention_source_would_deal_surface(),
                ));
            }
            let (source_filter, of_chosen_color) = parse_damage_sources_filter(source_tokens)?;
            match target_tokens {
                None if of_chosen_color => Ok(Some(
                    EffectAst::subject_verb_prevent_all_damage_from_source_filter_of_chosen_color(
                        source_filter,
                        Until::EndOfTurn,
                    )
                    .with_prevention_source_would_deal_surface(),
                )),
                None => Ok(Some(
                    EffectAst::subject_verb_prevent_all_damage_from_source_filter(
                        source_filter,
                        Until::EndOfTurn,
                    )
                    .with_prevention_source_would_deal_surface(),
                )),
                Some(target_tokens) => {
                    let target = parse_prevention_target_phrase(target_tokens)?;
                    Ok(Some(filtered_prevention(target, source_filter, of_chosen_color).with_prevention_source_would_deal_surface()))
                }
            }
        }
        clause_shapes::PreventAllDamageShape::ToTarget { target_tokens } => {
            let target = parse_prevention_target_phrase(target_tokens)?;
            Ok(Some(EffectAst::subject_verb_prevent_all_damage_to_target(
                target,
                Until::EndOfTurn,
            )))
        }
        clause_shapes::PreventAllDamageShape::ToTargetFromSource {
            target_tokens,
            source,
        } => {
            let target = parse_prevention_target_phrase(target_tokens)?;
            match source {
                clause_shapes::PreventAllDamageSourceShape::Choice => {
                    Ok(Some(
                        EffectAst::subject_verb_prevent_all_damage_to_target_with_source_choice(
                            target,
                            Until::EndOfTurn,
                            true,
                        ),
                    ))
                }
                clause_shapes::PreventAllDamageSourceShape::ChoiceSharingActivationManaColor => {
                    if !matches!(target, TargetAst::Player(PlayerFilter::You, _)) {
                        return Err(CardTextError::ParseError(format!(
                            "unsupported prevent-all damage source choice target (clause: '{}')",
                            clause_text
                        )));
                    }
                    Ok(Some(
                        EffectAst::subject_verb_prevent_all_damage_to_target_with_mana_color_source_choice(
                            target,
                            Until::EndOfTurn,
                        ),
                    ))
                }
                clause_shapes::PreventAllDamageSourceShape::Filter(source_tokens) => {
                    if source_tokens
                        .windows(2)
                        .any(|pair| pair[0].matches_word("other") && pair[1].matches_word("than"))
                    {
                        return Err(CardTextError::ParseError(
                            "all-damage source exclusion needs its own complete target binding"
                                .into(),
                        ));
                    }
                    if source_tokens.iter().any(|token| token.matches_word("target")) {
                        let source_target = parse_target_phrase(source_tokens)?;
                        return Ok(Some(
                            EffectAst::subject_verb_prevent_all_damage_to_target_from_target_source(
                                target,
                                source_target,
                                Until::EndOfTurn,
                            ),
                        ));
                    }
                    let (source_filter, of_chosen_color) =
                        parse_damage_sources_filter(source_tokens)?;
                    Ok(Some(filtered_prevention(target, source_filter, of_chosen_color)))
                }
            }
        }
    }
}

pub fn parse_can_attack_as_though_no_defender_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    if crate::keyword_static::parse_attacked_player_can_attack_as_though_no_defender_line(tokens)?
        .is_some()
    {
        return Ok(None);
    }
    let Some(subject_tokens) = clause_shapes::parse_can_attack_no_defender_subject_tokens(tokens)
    else {
        return Ok(None);
    };
    // The shape parser deliberately finds the final `can attack ... as though`
    // clause, so a coordinated sentence such as `this creature gets +3/+0 ...
    // and can attack ...` leaves the earlier action in `subject_tokens`.  That
    // text is not an object subject: claiming it here silently drops the pump
    // (and any preceding granted abilities).  Let the ordinary effect-chain
    // parser own those compound sentences and reserve this helper for a real
    // standalone subject.
    let subject_words = crate::lexer::parser_token_word_refs(subject_tokens);
    if crate::slice_primitives::contains_any(&subject_words, &["get", "gets", "gain", "gains"]) {
        return Ok(None);
    }
    let target = if subject_tokens.is_empty()
        || crate::word_primitives::parse_sequence_complete(&subject_words, &["it"])
    {
        TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            Some(TextSpan::synthetic()),
        )
    } else if let Ok(target) = parse_target_phrase(subject_tokens) {
        target
    } else if let Ok(filter) = parse_object_filter(subject_tokens, false) {
        return Ok(Some(EffectAst::subject_verb_grant_abilities_all(
            filter,
            vec![GrantedAbilityAst::CanAttackAsThoughNoDefender],
            Until::EndOfTurn,
        )));
    } else {
        return Ok(None);
    };

    Ok(Some(EffectAst::subject_verb_grant_abilities_to_target(
        target,
        vec![GrantedAbilityAst::CanAttackAsThoughNoDefender],
        Until::EndOfTurn,
    )))
}

pub fn parse_prevent_next_time_damage_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if let Some(shape) = clause_shapes::parse_replace_next_damage_with_destroy_tokens(tokens) {
        let target = parse_target_phrase(shape.target_tokens)?;
        let target_filter = match &target {
            TargetAst::Object(filter, _, _) => filter,
            _ => return Ok(None),
        };
        let compatible_reference = match shape.destroyed_reference {
            clause_shapes::DestroyDamageTargetReference::It => true,
            clause_shapes::DestroyDamageTargetReference::Creature => {
                target_filter.card_types.len() == 1
                    && target_filter.card_types.first() == Some(&CardType::Creature)
            }
            clause_shapes::DestroyDamageTargetReference::Permanent => {
                !target_filter.card_types.is_empty() || !target_filter.subtypes.is_empty()
            }
        };
        if !compatible_reference {
            return Ok(None);
        }
        let damage_target_tag =
            crate::util::helper_tag_for_tokens(tokens, "replaced_damage_target");
        let replacement = EffectAst::subject_verb_destroy(TargetAst::Tagged(
            crate::tag::TagRef::of(damage_target_tag.clone()),
            None,
        ));
        return Ok(Some(vec![
            EffectAst::subject_verb_replace_next_damage_to_target(
                target,
                crate::tag::TagRef::of(damage_target_tag),
                vec![replacement],
            ),
        ]));
    }

    let Some(shape) = clause_shapes::parse_prevent_next_time_damage_tokens(tokens) else {
        return Ok(None);
    };
    let source = match shape.source {
        clause_shapes::DamageSourceShape::Choice => PreventNextTimeDamageSourceAst::Choice,
        clause_shapes::DamageSourceShape::ChoiceMatching(filter) => {
            // A non-targeted object AST with no reference span is reserved here
            // for a filtered source choice made as this effect resolves.
            PreventNextTimeDamageSourceAst::Target(TargetAst::Object(filter, None, None))
        }
        clause_shapes::DamageSourceShape::Target(source_tokens) => {
            PreventNextTimeDamageSourceAst::Target(parse_target_phrase(source_tokens)?)
        }
        clause_shapes::DamageSourceShape::Tagged {
            card_type,
            source_tokens,
        } => {
            let mut filter = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
            if let Some(card_type) = card_type {
                filter.card_types.push(card_type);
            }
            PreventNextTimeDamageSourceAst::Target(TargetAst::Object(
                filter,
                None,
                span_from_tokens(source_tokens),
            ))
        }
        clause_shapes::DamageSourceShape::Filter(filter) => {
            PreventNextTimeDamageSourceAst::Filter(filter)
        }
    };
    let target = match shape.target {
        clause_shapes::DamageTargetShape::AnyTarget => PreventNextTimeDamageTargetAst::AnyTarget,
        clause_shapes::DamageTargetShape::You => PreventNextTimeDamageTargetAst::You,
        clause_shapes::DamageTargetShape::YouAndPermanents(filter) => {
            PreventNextTimeDamageTargetAst::YouAndPermanents(filter)
        }
        clause_shapes::DamageTargetShape::AnyPlayer => PreventNextTimeDamageTargetAst::AnyPlayer,
        clause_shapes::DamageTargetShape::Target(target_tokens) => {
            PreventNextTimeDamageTargetAst::Target(parse_target_phrase(target_tokens)?)
        }
    };

    let effect = if shape.portion == ironsmith_core::NextTimeDamagePreventionPortion::ReflectOnly
        && shape.reflect_damage_to_source_controller
        && !shape.combat_only
    {
        // Eye for an Eye: the reflection rider without prevention.
        let mut effect =
            EffectAst::subject_verb_prevent_next_time_damage_with_reflection(source, target, true);
        if let EffectAst::SubjectVerb(subject_verb) = &mut effect
            && let SubjectVerbActionAst::DamagePrevention(
                DamagePreventionActionAst::PreventNextTimeDamage { portion, .. },
            ) = &mut subject_verb.action
        {
            *portion = ironsmith_core::NextTimeDamagePreventionPortion::ReflectOnly;
        }
        effect
    } else if shape.portion != ironsmith_core::NextTimeDamagePreventionPortion::All
        || shape.combat_only
    {
        if shape.reflect_damage_to_source_controller {
            return Ok(None);
        }
        EffectAst::subject_verb_prevent_next_time_damage_portion(
            source,
            target,
            shape.portion,
            shape.combat_only,
            shape.this_combat,
        )
    } else if shape.reflect_damage_to_source_controller {
        EffectAst::subject_verb_prevent_next_time_damage_with_reflection(source, target, true)
    } else {
        EffectAst::subject_verb_prevent_next_time_damage(source, target)
    };
    Ok(Some(vec![effect]))
}

pub fn parse_redirect_next_damage_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(shape) = clause_shapes::parse_redirect_next_damage_tokens(tokens) else {
        return Ok(None);
    };
    let clause_text = LexedClause::new(tokens).text();
    let effect = match shape {
        clause_shapes::RedirectNextDamageShape::ScopedAll(shape) => {
            let recipient_words = crate::lexer::TokenWordView::new(&shape.recipient).word_refs();
            let destination_words =
                crate::lexer::TokenWordView::new(&shape.destination).word_refs();
            let (destination, target) =
                if crate::util::is_source_reference_words(&destination_words) {
                    (
                        ironsmith_core::TimedDamageRedirectDestination::Source,
                        TargetAst::Source(None),
                    )
                } else if destination_words == ["you"] {
                    crate::word_claims::claim_tokens(&shape.destination);
                    (
                        ironsmith_core::TimedDamageRedirectDestination::Controller,
                        TargetAst::Source(None),
                    )
                } else if destination_words == ["its", "controller"] {
                    crate::word_claims::claim_tokens(&shape.destination);
                    (
                        ironsmith_core::TimedDamageRedirectDestination::DamageSourceController,
                        TargetAst::Source(None),
                    )
                } else {
                    (
                        ironsmith_core::TimedDamageRedirectDestination::Target,
                        parse_target_phrase(&shape.destination)?,
                    )
                };
            let dynamic_set = !shape.recipient.iter().any(|token| token.matches_word("target"))
                && (recipient_words == ["you"]
                    || recipient_words.first() == Some(&"any")
                    || recipient_words
                        .iter()
                        .any(|word| matches!(*word, "creatures" | "permanents")));
            let (player_filter, object_filter, protected_target) = if dynamic_set {
                let (players, objects) =
                    crate::keyword_static::redirection_recipient_filters(&shape.recipient)?;
                (players, objects, None)
            } else {
                (None, None, Some(parse_target_phrase(&shape.recipient)?))
            };
            let (source_filter, source_target) = match &shape.source {
                Some(source) if source.iter().any(|token| token.matches_word("target")) => {
                    (ObjectFilter::default(), Some(parse_target_phrase(source)?))
                }
                Some(source) => (
                    crate::object_filters::parse_object_filter_lexed(source, false)?,
                    None,
                ),
                None => (ObjectFilter::default(), None),
            };
            EffectAst::subject_verb_scoped_damage_redirection(
                target,
                crate::model::ast::TimedDamageRedirectionAst {
                    source_filter,
                    source_target,
                    protected_target,
                    player_filter,
                    object_filter,
                    combat_only: shape.combat_only,
                    destination,
                    mode: shape.mode,
                    optional_by_controller: shape.optional_by_controller,
                    display: clause_text.to_string(),
                },
            )
        }
        clause_shapes::RedirectNextDamageShape::AllToYouAndPermanents {
            other,
            destination_tokens,
        } => {
            let object_filter = if other {
                ObjectFilter::permanent().you_control().other()
            } else {
                ObjectFilter::permanent().you_control()
            };
            let target = parse_target_phrase(destination_tokens)?;
            EffectAst::subject_verb_redirect_all_damage_this_turn_to_target(
                PlayerFilter::You,
                object_filter,
                target,
            )
        }
        clause_shapes::RedirectNextDamageShape::AllBySourceToSourceController { source_tokens } => {
            let source = parse_target_phrase(source_tokens)?;
            EffectAst::subject_verb_redirect_all_damage_this_turn_by_source_to_source_controller(
                source,
            )
        }
        clause_shapes::RedirectNextDamageShape::AllToTargetByChosenSource {
            target_tokens,
            destination,
        } => {
            let target = parse_target_phrase(target_tokens)?;
            let destination = match destination {
                clause_shapes::RedirectDamageDestinationShape::SourceObject => {
                    RedirectNextTimeDamageDestinationAst::SourceObject
                }
                clause_shapes::RedirectDamageDestinationShape::Controller => {
                    RedirectNextTimeDamageDestinationAst::Controller
                }
                clause_shapes::RedirectDamageDestinationShape::Target(destination_tokens) => {
                    // "... is dealt to another target creature instead" (Kor
                    // Chant): a second announced target receives it all turn.
                    let destination_target = parse_target_phrase(destination_tokens)?;
                    let mut effect = EffectAst::subject_verb_redirect_next_time_damage_to_target(
                        PreventNextTimeDamageSourceAst::Choice,
                        target,
                        destination_target,
                    );
                    if let EffectAst::SubjectVerb(subject) = &mut effect
                        && let SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::RedirectNextTimeDamageToSource {
                                all_this_turn,
                                ..
                            },
                        ) = &mut subject.action
                    {
                        *all_this_turn = true;
                    }
                    return Ok(Some(vec![effect]));
                }
                clause_shapes::RedirectDamageDestinationShape::SourceController
                | clause_shapes::RedirectDamageDestinationShape::DamageSource
                | clause_shapes::RedirectDamageDestinationShape::TargetOfChoice(_) => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported redirected-all-damage destination (clause: '{}')",
                        clause_text
                    )));
                }
            };
            EffectAst::subject_verb_redirect_all_damage_this_turn_to_source(
                PreventNextTimeDamageSourceAst::Choice,
                target,
                destination,
            )
        }
        clause_shapes::RedirectNextDamageShape::NextTime {
            source, combat_only, target_tokens, destination,
        } => {
            let source = match source {
                clause_shapes::DamageSourceShape::Choice => PreventNextTimeDamageSourceAst::Choice,
                clause_shapes::DamageSourceShape::ChoiceMatching(_) => {
                    return Err(CardTextError::ParseError("filtered source-choice redirection requires its own chooser domain".into()));
                }
                clause_shapes::DamageSourceShape::Target(tokens)
                | clause_shapes::DamageSourceShape::Tagged { source_tokens: tokens, .. } => {
                    // Exact references remain identities; an attacking target must
                    // not become a live filter matching all attacking creatures.
                    PreventNextTimeDamageSourceAst::Target(parse_target_phrase(tokens)?)
                }
                clause_shapes::DamageSourceShape::Filter(filter) => PreventNextTimeDamageSourceAst::Filter(filter),
            };
            let target = if target_tokens.is_empty() {
                None
            } else if let Some(index) = target_tokens.iter().position(|token| token.matches_word("and/or") || token.matches_word("or") || token.matches_word("and")) {
                let left = &target_tokens[..index];
                let right = &target_tokens[index + 1..];
                let left_words = crate::lexer::TokenWordView::new(left).word_refs();
                let right_words = crate::lexer::TokenWordView::new(right).word_refs();
                if crate::util::is_source_reference_words(&left_words) && right_words == ["you"]
                    || left_words == ["you"] && crate::util::is_source_reference_words(&right_words)
                {
                    // Both arms and their connective matched exactly.
                    crate::word_claims::claim_tokens(target_tokens);
                    Some(TargetAst::ObjectOrPlayer(ObjectFilter::source(), PlayerFilter::You, None))
                } else {
                    Some(parse_target_phrase(target_tokens)?)
                }
            } else {
                Some(parse_target_phrase(target_tokens)?)
            };
            // "that damage is dealt to target creature of an opponent's
            // choice instead" (Nova Pentacle): an opponent announces that
            // target (CR 115.4, 601.2c); the redirect reads the announced
            // object through its tag.
            let mut chosen_destination_prelude = None;
            let (destination, destination_target) = match destination {
                clause_shapes::RedirectDamageDestinationShape::SourceObject => (RedirectNextTimeDamageDestinationAst::SourceObject, None),
                clause_shapes::RedirectDamageDestinationShape::Controller => (RedirectNextTimeDamageDestinationAst::Controller, None),
                clause_shapes::RedirectDamageDestinationShape::SourceController => (RedirectNextTimeDamageDestinationAst::SourceController, None),
                clause_shapes::RedirectDamageDestinationShape::DamageSource => (RedirectNextTimeDamageDestinationAst::DamageSource, None),
                clause_shapes::RedirectDamageDestinationShape::Target(tokens) => (RedirectNextTimeDamageDestinationAst::TargetObject, Some(parse_target_phrase(tokens)?)),
                clause_shapes::RedirectDamageDestinationShape::TargetOfChoice(tokens) => {
                    let Some(choice) = crate::grammar::choices::parse_possessive_object_choice_tokens(tokens)
                        .filter(|choice| choice.actor == crate::grammar::choices::PossessiveObjectChoiceActor::Opponent)
                    else {
                        return Err(CardTextError::ParseError(format!("unsupported redirected-next-time damage destination (clause: '{}')", clause_text)));
                    };
                    let chosen = parse_target_phrase(&choice.object_tokens)?;
                    let tag = crate::util::helper_tag_for_tokens(tokens, "opponent_chosen_target");
                    chosen_destination_prelude = Some(EffectAst::TagAffected {
                        effect: Box::new(EffectAst::subject_verb_explicit_target_only_for_chooser(
                            chosen,
                            PlayerAst::Opponent,
                        )),
                        tag: crate::tag::TagRef::of(tag.clone()),
                    });
                    (
                        RedirectNextTimeDamageDestinationAst::TargetObject,
                        Some(TargetAst::Tagged(crate::tag::TagRef::of(tag), None)),
                    )
                }
            };
            let redirect = EffectAst::subject_verb(SubjectVerbRoleAst::Actor, PlayerAst::Implicit,
                SubjectVerbActionAst::DamagePrevention(DamagePreventionActionAst::RedirectNextTimeDamageToSource {
                    source, target, combat_only, destination, destination_target, all_this_turn: false,
                }));
            match chosen_destination_prelude {
                Some(prelude) => EffectAst::Sequence { effects: vec![prelude, redirect] },
                None => redirect,
            }
        }
        clause_shapes::RedirectNextDamageShape::NextAmount {
            amount_tokens,
            protected_tokens,
            destination,
            source_of_your_choice,
        } => {
            let Some((amount, amount_used)) = parse_value(amount_tokens) else {
                return Err(CardTextError::ParseError(format!(
                    "unsupported redirected-next-damage amount (clause: '{}')",
                    clause_text
                )));
            };
            if amount_used != amount_tokens.len() {
                return Err(CardTextError::ParseError(format!(
                    "unsupported redirected-next-damage amount (clause: '{}')",
                    clause_text
                )));
            }
            // "you and/or permanents you control" names the controller plus
            // every matching permanent; it declares no target.
            let protected_target = match protected_tokens {
                Some(tokens) if source_of_your_choice => {
                    match clause_shapes::parse_you_and_permanents_filter_tokens(tokens) {
                        Some(filter) => {
                            Some(TargetAst::ObjectOrPlayer(filter, PlayerFilter::You, None))
                        }
                        None => Some(parse_target_phrase(tokens)?),
                    }
                }
                Some(tokens) => Some(parse_target_phrase(tokens)?),
                None => None,
            };
            if source_of_your_choice
                && !matches!(destination, clause_shapes::RedirectDamageDestinationShape::Target(_))
            {
                return Err(CardTextError::ParseError(format!(
                    "chosen-source redirection supports only a target destination (clause: '{}')",
                    clause_text
                )));
            }
            match destination {
                clause_shapes::RedirectDamageDestinationShape::Controller => {
                    let protected_target = protected_target.ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "missing redirected-next-damage protected target (clause: '{}')",
                            clause_text
                        ))
                    })?;
                    EffectAst::subject_verb_redirect_next_damage_to_controller(
                        amount,
                        protected_target,
                    )
                }
                clause_shapes::RedirectDamageDestinationShape::Target(destination_tokens) => {
                    let target = parse_target_phrase(destination_tokens)?;
                    let mut effect =
                        EffectAst::subject_verb_redirect_next_damage_from_source_to_target(
                            amount, target,
                        );
                    if let EffectAst::SubjectVerb(subject_verb) = &mut effect
                        && let SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::RedirectNextDamageFromSourceToTarget {
                                protected_target: effect_protected_target,
                                source_of_your_choice: effect_source_choice,
                                ..
                            },
                        ) = &mut subject_verb.action
                    {
                        *effect_protected_target = protected_target;
                        *effect_source_choice = source_of_your_choice;
                    }
                    effect
                }
                clause_shapes::RedirectDamageDestinationShape::SourceObject => {
                    EffectAst::subject_verb(SubjectVerbRoleAst::Actor, PlayerAst::Implicit,
                        SubjectVerbActionAst::DamagePrevention(DamagePreventionActionAst::RedirectNextDamageFromSourceToTarget {
                            amount, protected_target,
                            destination: RedirectNextTimeDamageDestinationAst::SourceObject,
                            destination_target: None,
                            source_of_your_choice: false,
                        }))
                }
                clause_shapes::RedirectDamageDestinationShape::SourceController
                | clause_shapes::RedirectDamageDestinationShape::DamageSource
                | clause_shapes::RedirectDamageDestinationShape::TargetOfChoice(_) => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported redirected-next-damage destination (clause: '{}')",
                        clause_text
                    )));
                }
            }
        }
    };
    Ok(Some(vec![effect]))
}
pub fn parse_blocking_capacity_this_turn_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = crate::grammar::blocking_permissions::parse_blocking_capacity(tokens) else {
        return Ok(None);
    };
    if !shape.this_turn || shape.for_each_tokens.is_some() {
        return Ok(None);
    }
    let target = if shape.subject_tokens.is_empty() {
        TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            Some(TextSpan::synthetic()),
        )
    } else {
        parse_target_phrase(shape.subject_tokens)?
    };
    Ok(Some(EffectAst::subject_verb_grant_abilities_to_target(
        target,
        vec![GrantedAbilityAst::StaticAbility(Box::new(
            crate::cards::builders::StaticAbilityAst::Static(match shape.capacity {
                crate::grammar::blocking_permissions::BlockingCapacity::AnyNumber => crate::model::CompilerStaticAbilityCore::can_block_any_number(),
                crate::grammar::blocking_permissions::BlockingCapacity::Additional(count) => crate::model::CompilerStaticAbilityCore::can_block_additional_creature_each_combat(count as usize),
            }),
        ))],
        Until::EndOfTurn,
    )))
}

pub fn parse_can_block_additional_creature_this_turn_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_shapes::parse_can_block_additional_tokens(tokens) else {
        return Ok(None);
    };
    let target = if shape.subject_tokens.is_empty() {
        TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            Some(TextSpan::synthetic()),
        )
    } else {
        parse_target_phrase(shape.subject_tokens)?
    };

    Ok(Some(EffectAst::subject_verb_grant_abilities_to_target(
        target,
        vec![GrantedAbilityAst::CanBlockAdditionalCreatureEachCombat {
            additional: shape.additional as usize,
        }],
        Until::EndOfTurn,
    )))
}

pub fn parse_win_the_game_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_shapes::parse_win_game_shape_tokens(tokens) else {
        return Ok(None);
    };
    match shape {
        clause_shapes::WinGameShape::Simple => {
            Ok(Some(EffectAst::subject_verb_win_game(PlayerAst::You)))
        }
        clause_shapes::WinGameShape::ConditionalTail => {
            if let Some(trailing_if) = split_trailing_if_clause_lexed(tokens) {
                return Ok(Some(EffectAst::Conditionals(
                    ConditionalEffectAst::TrailingIf {
                        predicate: trailing_if.predicate,
                        effects: vec![EffectAst::subject_verb_win_game(PlayerAst::You)],
                    },
                )));
            }
            Ok(None)
        }
        clause_shapes::WinGameShape::NamedZones { name_tokens } => {
            let name = crate::lexer::token_word_refs(name_tokens)
                .iter()
                .map(|word| title_case_token_word(word))
                .collect::<Vec<_>>()
                .join(" ");
            if name.is_empty() {
                return Ok(None);
            }
            Ok(Some(EffectAst::Conditionals(
                ConditionalEffectAst::Conditional {
                    predicate: crate::cards::builders::PredicateAst::Player(
                        PlayerPredicateAst::PlayerOwnsCardNamedInZones {
                            player: PlayerAst::You,
                            name,
                            zones: vec![
                                Zone::Exile,
                                Zone::Hand,
                                Zone::Graveyard,
                                Zone::Battlefield,
                            ],
                        },
                    ),
                    if_true: vec![EffectAst::subject_verb_win_game(PlayerAst::You)],
                    if_false: Vec::new(),
                },
            )))
        }
    }
}

fn parse_choose_target_prelude_targets(
    target_tokens: &[OwnedLexToken],
) -> Result<Option<Vec<TargetAst>>, CardTextError> {
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < target_tokens.len() {
        let mut next = if target_tokens[index].is_comma()
            || target_tokens[index].is_word("and")
            || target_tokens[index].is_word("and/or")
        {
            index + 1
        } else {
            index += 1;
            continue;
        };
        if target_tokens[index].is_comma()
            && target_tokens
                .get(next)
                .is_some_and(|token| token.is_word("and") || token.is_word("and/or"))
        {
            next += 1;
        }
        if next < target_tokens.len()
            && starts_with_target_indicator(&target_tokens[next..])
            && !trim_commas(&target_tokens[start..index]).is_empty()
        {
            ranges.push(start..index);
            start = next;
            index = next;
            continue;
        }
        index += 1;
    }
    if ranges.is_empty() {
        return Ok(None);
    }
    ranges.push(start..target_tokens.len());

    let mut targets = Vec::with_capacity(ranges.len());
    for range in ranges {
        let part = trim_commas(&target_tokens[range]);
        if part.is_empty() || !starts_with_target_indicator(&part) {
            return Ok(None);
        }
        targets.push(parse_target_phrase(&part)?);
    }
    if targets.len() < 2 {
        return Ok(None);
    }
    bind_prelude_player_pronouns(&mut targets);
    Ok(Some(targets))
}

/// "choose target player and any number of target attacking creatures their
/// opponents control": each target phrase is read on its own, so its
/// "their"/"they" defaults to an iterated player. In one declaration the
/// pronoun names the earlier target player instead, a relation checked as
/// the targets are chosen (CR 115.1, 601.2c).
fn bind_prelude_player_pronouns(targets: &mut [TargetAst]) {
    fn player_target(target: &TargetAst) -> Option<&PlayerFilter> {
        match target {
            TargetAst::Player(filter, _) => Some(filter),
            TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
                player_target(inner)
            }
            _ => None,
        }
    }
    fn object_filter(target: &mut TargetAst) -> Option<&mut ObjectFilter> {
        match target {
            TargetAst::Object(filter, _, _) => Some(filter),
            TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
                object_filter(inner)
            }
            _ => None,
        }
    }
    fn rebind(relation: &mut Option<PlayerFilter>, player: &PlayerFilter) {
        match relation {
            Some(PlayerFilter::IteratedPlayer) => *relation = Some(player.clone()),
            Some(PlayerFilter::OpponentOf(inner))
                if matches!(inner.as_ref(), PlayerFilter::IteratedPlayer) =>
            {
                *relation = Some(PlayerFilter::OpponentOf(Box::new(player.clone())));
            }
            _ => {}
        }
    }
    let mut prior_player: Option<PlayerFilter> = None;
    for target in targets.iter_mut() {
        if let Some(filter) = player_target(target) {
            prior_player = Some(match filter {
                PlayerFilter::Target(_) => filter.clone(),
                other => PlayerFilter::Target(Box::new(other.clone())),
            });
            continue;
        }
        if let (Some(player), Some(filter)) = (prior_player.as_ref(), object_filter(target)) {
            rebind(&mut filter.controller, player);
            rebind(&mut filter.owner, player);
        }
    }
}

fn parse_kicked_additional_targets_prelude(
    target_tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(shape) = clause_shapes::parse_kicked_additional_targets_tokens(target_tokens) else {
        return Ok(None);
    };
    let first_target_tokens = trim_commas(shape.first_target_tokens);
    let first_target = parse_target_phrase(&first_target_tokens)?;
    let count = Value::Add(Box::new(Value::Fixed(1)), Box::new(Value::KickCount));
    Ok(Some(vec![EffectAst::subject_verb_explicit_target_only(
        TargetAst::WithCountValue(Box::new(first_target), ChoiceCount::dynamic_x(), count),
    )]))
}

pub fn parse_choose_target_prelude_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if crate::lexer::split_lexed_sentences(tokens).len() != 1 {
        return Ok(None);
    }
    let Some(shape) = clause_shapes::parse_choose_target_prelude_shape_tokens(tokens) else {
        return Ok(None);
    };
    let target_tokens = shape.target_tokens;

    if let Some(effects) = parse_kicked_additional_targets_prelude(target_tokens)? {
        return Ok(Some(effects));
    }

    // A comma-then continuation belongs to the sequence parser, not the
    // target declaration. Preserve its subsequent executable instruction.
    if crate::grammar::effects::chain_splitting::has_authored_comma_then_surface_tokens(tokens) {
        return Ok(None);
    }

    if let Some(targets) = parse_choose_target_prelude_targets(target_tokens)? {
        return Ok(Some(
            targets
                .into_iter()
                .map(|target| EffectAst::TagAffected {
                    effect: Box::new(EffectAst::subject_verb_explicit_target_only(target)),
                    tag: crate::tag::CompilerReferenceTag::ChosenObjects.bind(),
                })
                .collect(),
        ));
    }

    let mut target = parse_target_phrase(target_tokens)?;
    // "Choose two target blocking creatures controlled by the same opponent."
    // (Sorrow's Path): a relation over the whole target set (CR 115.3), not
    // a per-candidate controller; the generic target reader keeps only the
    // opponent controller.
    if matches!(
        crate::lexer::token_word_refs(target_tokens).as_slice(),
        [.., "controlled", "by", "the" | "a", "same", "opponent"]
    ) {
        fn mark(target: &mut TargetAst) -> bool {
            match target {
                TargetAst::Object(filter, _, _)
                    if filter.controller == Some(crate::target::PlayerFilter::Opponent) =>
                {
                    filter.target_set_same_controller = true;
                    true
                }
                TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
                    mark(inner)
                }
                _ => false,
            }
        }
        mark(&mut target);
    }
    Ok(Some(vec![EffectAst::subject_verb_explicit_target_only(
        target,
    )]))
}

#[cfg(test)]
mod choose_target_prelude_tests {
    use super::*;

    #[test]
    fn target_declaration_does_not_consume_comma_then_roll() {
        let standalone = crate::lexer::lex_line(
            "Choose target instant or sorcery card in your graveyard.",
            0,
        )
        .unwrap();
        assert!(
            parse_choose_target_prelude_sentence(&standalone)
                .unwrap()
                .is_some()
        );
        for continuation in ["roll a d20", "draw a card", "unrecognized instruction"] {
            let tokens = crate::lexer::lex_line(
                &format!(
                    "Choose target instant or sorcery card in your graveyard, then {continuation}."
                ),
                0,
            )
            .unwrap();
            assert!(
                parse_choose_target_prelude_sentence(&tokens)
                    .unwrap()
                    .is_none(),
                "a target-only reading cannot swallow continuation: {continuation}"
            );
            assert!(
                crate::grammar::effects::clause_dispatch_shapes::parse_choose_target_shape(&tokens)
                    .is_none(),
                "the direct target shape cannot consume continuation: {continuation}"
            );
        }
    }

    #[test]
    fn preserves_three_repeated_optional_target_slots_under_one_chosen_tag() {
        let tokens = crate::lexer::lex_line(
            "Choose up to one target artifact, up to one target creature, and up to one target land.",
            0,
        )
        .expect("repeated target prelude should lex");
        let effects = parse_choose_target_prelude_sentence(&tokens)
            .expect("repeated target prelude should parse")
            .expect("choose-target prelude parser should match");
        assert_eq!(effects.len(), 3, "{effects:#?}");

        for (effect, expected_type) in effects.iter().zip([
            crate::CardType::Artifact,
            crate::CardType::Creature,
            crate::CardType::Land,
        ]) {
            let EffectAst::TagAffected { effect, tag } = effect else {
                panic!("expected a shared chosen-set wrapper, got {effect:#?}");
            };
            assert_eq!(
                tag.as_str(),
                crate::tag::CompilerReferenceTag::ChosenObjects.as_str()
            );
            let EffectAst::SubjectVerb(subject_verb) = effect.as_ref() else {
                panic!("expected an explicit target-only action, got {effect:#?}");
            };
            let SubjectVerbActionAst::TargetOnly {
                target,
                explicit_declaration: true,
            } = &subject_verb.action
            else {
                panic!("expected an explicit target-only action, got {subject_verb:#?}");
            };
            let TargetAst::WithCount(target, count) = target else {
                panic!("expected an up-to-one target, got {target:#?}");
            };
            assert_eq!((count.min, count.max), (0, Some(1)), "{target:#?}");
            let TargetAst::Object(filter, ..) = target.as_ref() else {
                panic!("expected an object target, got {target:#?}");
            };
            assert_eq!(filter.card_types.as_slice(), [expected_type], "{filter:#?}");
        }
    }

    #[test]
    fn multi_sentence_target_program_is_not_claimed_as_one_prelude() {
        let tokens = crate::lexer::lex_line(
            "Choose two target creatures that share no creature types. Those creatures fight each other.",
            0,
        )
        .expect("multi-sentence target program should lex");

        assert!(
            parse_choose_target_prelude_sentence(&tokens)
                .expect("prelude probe should not error")
                .is_none()
        );
    }

    #[test]
    fn preserves_two_repeated_target_slots_with_controller_qualifiers() {
        let tokens = crate::lexer::lex_line(
            "Choose target creature you control and target creature an opponent controls.",
            0,
        )
        .expect("repeated target prelude should lex");
        let effects = parse_choose_target_prelude_sentence(&tokens)
            .expect("repeated target prelude should parse")
            .expect("choose-target prelude parser should match");
        assert_eq!(effects.len(), 2, "{effects:#?}");
    }
}

fn parse_keyword_value_tokens(
    tokens: &[OwnedLexToken],
    mechanic: &str,
    clause_text: &str,
) -> Result<Value, CardTextError> {
    let Some((mut value, used)) = parse_value(tokens) else {
        return Err(CardTextError::ParseError(format!(
            "missing {mechanic} amount (clause: '{clause_text}')"
        )));
    };
    let trailing = trim_commas(&tokens[used..]);
    if trailing.is_empty() {
        return Ok(value);
    }
    let Some(where_value) = parse_value_binding_clause(&trailing) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported {mechanic} amount tail (clause: '{clause_text}')"
        )));
    };
    value = super::super::util::replace_unbound_x_with_value(value, &where_value, clause_text)?;
    Ok(value)
}

fn keyword_repeat_value(
    repeat: clause_shapes::KeywordRepeatShape<'_>,
    mechanic: &str,
    clause_text: &str,
) -> Result<Value, CardTextError> {
    match repeat {
        clause_shapes::KeywordRepeatShape::Once => Ok(Value::Fixed(1)),
        clause_shapes::KeywordRepeatShape::Twice => Ok(Value::Fixed(2)),
        clause_shapes::KeywordRepeatShape::Count(tokens) => {
            parse_keyword_value_tokens(tokens, mechanic, clause_text)
        }
    }
}

pub fn parse_keyword_mechanic_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    // A keyword action can have a player actor, just as draw or sacrifice can.
    // Keep the creature choice inside that player's scope; it is not a target.
    if let Some(verb) = tokens.iter().position(|token| token.matches_word("blights")) {
        let (player, announced_target) = match parse_target_phrase(&tokens[..verb])? {
            TargetAst::Player(player, span) => (player, span.is_some()),
            _ => return Ok(None),
        };
        let mut action_tokens = tokens[verb..].to_vec();
        action_tokens[0] = OwnedLexToken::word("blight", action_tokens[0].span);
        let Some(mut effect) = parse_keyword_mechanic_clause(&action_tokens)? else {
            return Ok(None);
        };
        // The inflected verb found above, read as "blight" by the clause.
        crate::word_claims::claim_tokens(&tokens[verb..=verb]);
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Counters(crate::cards::builders::CounterActionAst::PutCounters {
                    target: TargetAst::Object(filter, ..),
                    ..
                }),
            ..
        }) = &mut effect
        {
            filter.controller = Some(PlayerFilter::IteratedPlayer);
        }
        // "Each opponent blights 1" (High Perfect Morcant) quantifies over
        // players; only "target opponent blights 2" announces a target. The
        // per-opponent fanout hands this clause the anaphor "that player"
        // (an unannounced target alias), which names the iterated player.
        let player = match player {
            PlayerFilter::Target(_) if !announced_target => PlayerFilter::IteratedPlayer,
            other => other,
        };
        if !announced_target && !matches!(player, PlayerFilter::Target(_)) {
            return Ok(Some(EffectAst::ForEach(
                ForEachEffectAst::ForEachPlayersFiltered {
                    sequential: false,
                    filter: player,
                    effects: vec![effect],
                },
            )));
        }
        return Ok(Some(EffectAst::ForEach(
            ForEachEffectAst::ForEachTargetPlayers {
                count: ChoiceCount::exactly(1),
                filter: player,
                effects: vec![effect],
            },
        )));
    }
    // "Its controller amasses Goblins X, where X is that creature's power."
    // (Azog, Moria's Ruin): the named player amasses (CR 701.47a).
    if let Some(verb) = tokens.iter().position(|token| token.matches_word("amasses"))
        && verb > 0
    {
        let SubjectAst::Player(player) = crate::util::parse_subject(&tokens[..verb]) else {
            return Ok(None);
        };
        let mut action_tokens = tokens[verb..].to_vec();
        action_tokens[0] = OwnedLexToken::word("amass", action_tokens[0].span);
        let Some(mut effect) = parse_keyword_mechanic_clause(&action_tokens)? else {
            return Ok(None);
        };
        // The inflected verb found above, read as "amass" by the clause.
        crate::word_claims::claim_tokens(&tokens[verb..=verb]);
        if let EffectAst::SubjectVerb(subject_verb) = &mut effect {
            subject_verb.subject.player = player;
        }
        return Ok(Some(effect));
    }
    let Some(shape) = clause_shapes::parse_keyword_mechanic_tokens(tokens) else {
        return Ok(None);
    };
    let clause_text = LexedClause::new(tokens).text();
    let effect = match shape {
        clause_shapes::KeywordMechanicShape::CollectEvidence {
            amount_and_binding_tokens,
        } => {
            let Some((mut amount, used)) = parse_value(amount_and_binding_tokens) else {
                return Err(CardTextError::ParseError(format!(
                    "missing numeric amount for collect evidence clause (clause: '{clause_text}')"
                )));
            };
            let trailing_tokens = trim_commas(&amount_and_binding_tokens[used..]);
            if !trailing_tokens.is_empty() {
                let Some(where_value) = parse_value_binding_clause(&trailing_tokens) else {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported trailing collect evidence clause (clause: '{clause_text}')"
                    )));
                };
                amount = super::super::util::replace_unbound_x_with_value(
                    amount,
                    &where_value,
                    &clause_text,
                )?;
            }
            EffectAst::subject_verb_collect_evidence(amount)
        }
        clause_shapes::KeywordMechanicShape::EmpowerJace {
            amount_and_binding_tokens,
        } => {
            let Some((mut amount, used)) = parse_value(amount_and_binding_tokens) else {
                return Err(CardTextError::ParseError(format!(
                    "missing numeric amount for empower Jace clause (clause: '{clause_text}')"
                )));
            };
            let trailing_tokens = trim_commas(&amount_and_binding_tokens[used..]);
            if !trailing_tokens.is_empty() {
                let Some(where_value) = parse_value_binding_clause(&trailing_tokens) else {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported trailing empower Jace clause (clause: '{clause_text}')"
                    )));
                };
                amount = super::super::util::replace_unbound_x_with_value(
                    amount,
                    &where_value,
                    &clause_text,
                )?;
            }
            EffectAst::subject_verb_empower_jace(amount)
        }
        clause_shapes::KeywordMechanicShape::Amass {
            subtype,
            amount_and_binding_tokens,
        } => {
            let Some((mut amount, used)) = parse_value(amount_and_binding_tokens) else {
                return Err(CardTextError::ParseError(format!(
                    "missing numeric amount for amass clause (clause: '{clause_text}')"
                )));
            };
            let trailing_tokens = trim_commas(&amount_and_binding_tokens[used..]);
            if !trailing_tokens.is_empty() {
                let Some(where_value) = parse_value_binding_clause(&trailing_tokens) else {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported trailing amass clause (clause: '{clause_text}')"
                    )));
                };
                amount = super::super::util::replace_unbound_x_with_value(
                    amount,
                    &where_value,
                    &clause_text,
                )?;
            }
            // "amass Zombies X": the Army's subtype, the word after "amass".
            if subtype.is_some()
                && let Some(subtype_token) = tokens
                    .iter()
                    .position(|token| token.matches_word("amass"))
                    .and_then(|index| tokens.get(index + 1..index + 2))
            {
                crate::word_claims::claim_tokens(subtype_token);
            }
            EffectAst::subject_verb_amass(subtype, amount)
        }
        clause_shapes::KeywordMechanicShape::Forage => {
            EffectAst::subject_verb_emit_keyword_action(crate::events::KeywordActionKind::Forage, 1)
        }
        clause_shapes::KeywordMechanicShape::Harness => {
            EffectAst::subject_verb_emit_keyword_action(
                crate::events::KeywordActionKind::Harness,
                1,
            )
        }
        clause_shapes::KeywordMechanicShape::RollD6 { count_tokens } => {
            // Multiple dice form one simultaneous roll (CR 706.2). A repeat
            // wrapper exposes only its last instruction and loses the other
            // results needed by "each different result" and result totals.
            EffectAst::subject_verb_roll_dice_total_with_surface(
                PlayerAst::Implicit,
                parse_keyword_value_tokens(count_tokens, "roll-dice", &clause_text)?,
                6,
                Some(crate::model::ast::DieSurface::Sided(crate::model::ast::DieNoun::Dice)),
            )
        }
        clause_shapes::KeywordMechanicShape::OddEvenResult { odd, action_tokens } => {
            let predicate = if odd {
                crate::effect::Comparison::OneOf(ODD_RESULT_VALUES_D6.into())
            } else {
                crate::effect::Comparison::OneOf(EVEN_RESULT_VALUES_D6.into())
            };
            let Some((verb, verb_idx)) = find_verb(action_tokens) else {
                return Err(CardTextError::ParseError(format!(
                    "missing action after odd/even-result clause (clause: '{clause_text}')"
                )));
            };
            if verb_idx != 0 {
                return Err(CardTextError::ParseError(format!(
                    "unsupported odd/even-result action prefix (clause: '{clause_text}')"
                )));
            }
            let action = parse_effect_with_verb(verb, None, &action_tokens[1..])?;
            EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                predicate: IfResultPredicate::Value(predicate),
                effects: vec![action],
            })
        }
        clause_shapes::KeywordMechanicShape::PhaseExchange {
            phase_in,
            phase_out,
        } => {
            let mut phase_in = parse_object_filter(phase_in, false)?;
            let mut phase_out = parse_object_filter(phase_out, false)?;
            phase_in.zone.get_or_insert(Zone::Battlefield);
            phase_out.zone.get_or_insert(Zone::Battlefield);
            EffectAst::subject_verb_phase_exchange(phase_in, phase_out)
        }
        clause_shapes::KeywordMechanicShape::Phase {
            direction,
            subject,
            until_source_leaves,
            until_visit_roll_at_most,
            until_end_of_turn,
        } => {
          let apply_duration = |mut effect: EffectAst| {
            if let EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                action: crate::cards::builders::SubjectVerbActionAst::PermanentState(
                    crate::cards::builders::PermanentStateActionAst::PhaseOut { duration, .. }
                    | crate::cards::builders::PermanentStateActionAst::PhaseOutAll { duration, .. }), ..
            }) = &mut effect {
                if until_end_of_turn {
                    *duration = crate::effects::PhaseOutDuration::UntilEndOfTurn;
                } else if let Some(maximum) = until_visit_roll_at_most {
                    *duration = crate::effects::PhaseOutDuration::UntilVisitRollAtMost(maximum);
                }
            }
            effect
          };
          match subject {
            clause_shapes::PhaseSubjectShape::All(filter_tokens) => {
                let mut filter = parse_object_filter(filter_tokens, false)?;
                filter.zone.get_or_insert(Zone::Battlefield);
                match direction {
                    clause_shapes::PhaseDirectionShape::In => {
                        EffectAst::subject_verb_phase_in_all(filter)
                    }
                    clause_shapes::PhaseDirectionShape::Out => match until_source_leaves {
                        Some(source) => EffectAst::subject_verb_phase_out_all_until_source_leaves(
                            filter,
                            phase_source_surface(source),
                        ),
                        None => apply_duration(EffectAst::subject_verb_phase_out_all(filter)),
                    },
                }
            }
            clause_shapes::PhaseSubjectShape::Target(target_tokens) => {
                let phase = |target: TargetAst| match direction {
                    clause_shapes::PhaseDirectionShape::In => {
                        EffectAst::subject_verb_phase_in(target)
                    }
                    clause_shapes::PhaseDirectionShape::Out => match until_source_leaves {
                        Some(source) => EffectAst::subject_verb_phase_out_until_source_leaves(
                            target,
                            phase_source_surface(source),
                        ),
                        None => {
                            let mut phase_out = EffectAst::subject_verb_phase_out(target);
                            // "until you roll a 3 or less while rolling to
                            // visit your Attractions" (Ferris Wheel).
                            if let Some(max_result) = until_visit_roll_at_most
                                && let EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                                    action:
                                        crate::cards::builders::SubjectVerbActionAst::PermanentState(
                                            crate::cards::builders::PermanentStateActionAst::PhaseOut {
                                                duration,
                                                ..
                                            },
                                        ),
                                    ..
                                }) = &mut phase_out
                            {
                                *duration =
                                    crate::effects::PhaseOutDuration::UntilVisitRollAtMost(max_result);
                            }
                            apply_duration(phase_out)
                        }
                    },
                };
                // "this creature and that creature phase out" (Dream
                // Fighter): two conjoined object subjects each phase.
                let and_positions = target_tokens
                    .iter()
                    .enumerate()
                    .filter(|(_, token)| token.matches_word("and"))
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                let conjoined = match and_positions.as_slice() {
                    [split] if *split > 0 && *split + 1 < target_tokens.len() => {
                        let left_tokens = &target_tokens[..*split];
                        let right_tokens = &target_tokens[*split + 1..];
                        let quantified = |tokens: &[OwnedLexToken]| {
                            tokens
                                .first()
                                .is_some_and(|token| token.is_any_word(&["each", "all", "other"]))
                        };
                        if quantified(left_tokens) || quantified(right_tokens) {
                            None
                        } else {
                            match (
                                parse_target_phrase(left_tokens),
                                parse_target_phrase(right_tokens),
                            ) {
                                (Ok(left), Ok(right))
                                    if !matches!(
                                        left,
                                        TargetAst::Player(..) | TargetAst::PlayerOrPlaneswalker(..)
                                    ) && !matches!(
                                        right,
                                        TargetAst::Player(..) | TargetAst::PlayerOrPlaneswalker(..)
                                    ) =>
                                {
                                    Some((left, right))
                                }
                                _ => None,
                            }
                        }
                    }
                    _ => None,
                };
                if let Some((left, right)) = conjoined {
                    EffectAst::Sequence {
                        effects: vec![phase(left), phase(right)],
                    }
                } else {
                    phase(parse_target_phrase(target_tokens)?)
                }
            }
        }
        },
        clause_shapes::KeywordMechanicShape::OpenAttraction { reminder } => {
            EffectAst::subject_verb_open_attraction(PlayerAst::Implicit, reminder)
        }
        clause_shapes::KeywordMechanicShape::Behold { subtype, count } => {
            EffectAst::subject_verb_behold(subtype, count)
        }
        clause_shapes::KeywordMechanicShape::Blight { amount } => {
            EffectAst::subject_verb_put_counters(
                crate::object::CounterType::MinusOneMinusOne,
                amount
                    .map_or(Value::X, |amount| Value::Fixed(amount as i32))
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::BlightKeywordAction),
                TargetAst::Object(ObjectFilter::creature().you_control(), None, None),
                None,
                false,
            )
        }
        clause_shapes::KeywordMechanicShape::ManifestDread {
            repeat,
            source_exiled_owner,
            its_controller,
        } => {
            let manifest = if source_exiled_owner {
                EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                    filter: ObjectFilter::tagged(
                        crate::tag::CompilerReferenceTag::SourceExiled.bind(),
                    )
                    .in_zone(Zone::Exile),
                    effects: vec![EffectAst::subject_verb_manifest_dread(PlayerAst::ItsOwner)],
                })
            } else if its_controller {
                EffectAst::subject_verb_manifest_dread(PlayerAst::ItsController)
            } else {
                EffectAst::subject_verb_manifest_dread(PlayerAst::Implicit)
            };
            match repeat {
                clause_shapes::KeywordRepeatShape::Once => manifest,
                _ => EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                    count: keyword_repeat_value(repeat, "manifest dread", &clause_text)?,
                    effects: vec![manifest],
                }),
            }
        }
        clause_shapes::KeywordMechanicShape::ManifestTop { player, count } => {
            let manifest = match player {
                clause_shapes::ManifestPlayerShape::You => EffectAst::subject_verb_manifest_top_card(PlayerAst::You),
                clause_shapes::ManifestPlayerShape::ThatPlayerOrTargetController => {
                    EffectAst::subject_verb_manifest_top_card(PlayerAst::ThatPlayerOrTargetController)
                }
                clause_shapes::ManifestPlayerShape::ThatPlayerActs => EffectAst::subject_verb(
                    SubjectVerbRoleAst::Actor,
                    PlayerAst::ThatPlayerOrTargetController,
                    SubjectVerbActionAst::Library(LibraryActionAst::ManifestTopCardOfLibrary),
                ),
            };
            // CR 701.40c: manifesting several cards manifests them one at a time.
            if count > 1 {
                EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                    count: Value::Fixed(count as i32),
                    effects: vec![manifest],
                })
            } else {
                manifest
            }
        }
        clause_shapes::KeywordMechanicShape::OpenAttractions { count } => {
            EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                count: Value::Fixed(count as i32),
                effects: vec![EffectAst::subject_verb_open_attraction(PlayerAst::Implicit, false)],
            })
        }
        clause_shapes::KeywordMechanicShape::ManifestTopCount {
            count_tokens,
            equal_to,
        } => {
            // CR 701.40c: multiple cards from a library are manifested one
            // at a time, so the instruction repeats the single-card manifest.
            let count = if equal_to {
                crate::grammar::shared_util::value_semantics::parse_equal_to_number_of_counters_on_reference_value(count_tokens)
                    .or_else(|| {
                        crate::grammar::shared_util::value_semantics::parse_equal_to_number_of_filter_value(count_tokens)
                    })
                    .ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported manifest amount (clause: '{clause_text}')"
                        ))
                    })?
            } else {
                parse_keyword_value_tokens(count_tokens, "manifest", &clause_text)?
            };
            EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                count,
                effects: vec![EffectAst::subject_verb_manifest_top_card(PlayerAst::You)],
            })
        }
        clause_shapes::KeywordMechanicShape::CloakTop { player } => {
            match player {
                clause_shapes::ManifestPlayerShape::You => EffectAst::subject_verb_cloak_top_card(PlayerAst::You),
                clause_shapes::ManifestPlayerShape::ThatPlayerOrTargetController => {
                    EffectAst::subject_verb_cloak_top_card(PlayerAst::ThatPlayerOrTargetController)
                }
                clause_shapes::ManifestPlayerShape::ThatPlayerActs => EffectAst::subject_verb(
                    SubjectVerbRoleAst::Actor,
                    PlayerAst::ThatPlayerOrTargetController,
                    SubjectVerbActionAst::Library(LibraryActionAst::CloakTopCardOfLibrary),
                ),
            }
        }
        clause_shapes::KeywordMechanicShape::ManifestFromHand => {
            EffectAst::subject_verb_manifest_from_hand(PlayerAst::You)
        }
        clause_shapes::KeywordMechanicShape::ManifestCardsFromHand {
            that_player,
            count_tokens,
        } => {
            // CR 701.40a: the actor chooses that many cards in their own hand
            // and puts them onto the battlefield face down under their control.
            let Value::Fixed(count) =
                parse_keyword_value_tokens(count_tokens, "manifest", &clause_text)?
            else {
                return Err(CardTextError::ParseError(format!(
                    "unsupported manifest-from-hand amount (clause: '{clause_text}')"
                )));
            };
            let (player, owner) = if that_player {
                (PlayerAst::That, crate::target::PlayerFilter::IteratedPlayer)
            } else {
                (PlayerAst::You, crate::target::PlayerFilter::You)
            };
            let chosen = crate::util::helper_tag_for_tokens(tokens, "manifest_from_hand");
            let mut filter = ObjectFilter::default();
            filter.zone = Some(crate::zone::Zone::Hand);
            filter.owner = Some(owner);
            EffectAst::Sequence {
                effects: vec![
                    EffectAst::ObjectChoices(
                        crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                            filter,
                            count: crate::effect::ChoiceCount::exactly(count.max(0) as usize),
                            count_value: None,
                            player,
                            tag: crate::tag::TagRef::of(chosen.clone()),
                        },
                    ),
                    EffectAst::subject_verb_manifest_onto_battlefield(
                        player,
                        TargetAst::Tagged(crate::tag::TagRef::of(chosen), None),
                        false,
                        crate::cards::builders::ReturnControllerAst::Preserve,
                        false,
                    ),
                ],
            }
        }
        clause_shapes::KeywordMechanicShape::CloakFromHand => {
            // CR 701.58a: choose a card in your hand and put it onto the
            // battlefield face down as a 2/2 creature with ward {2}.
            let chosen = crate::util::helper_tag_for_tokens(tokens, "cloak_from_hand");
            let mut filter = ObjectFilter::default();
            filter.zone = Some(crate::zone::Zone::Hand);
            filter.owner = Some(crate::target::PlayerFilter::You);
            EffectAst::Sequence {
                effects: vec![
                    EffectAst::ObjectChoices(
                        crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                            filter,
                            count: crate::effect::ChoiceCount::exactly(1),
                            count_value: None,
                            player: PlayerAst::You,
                            tag: crate::tag::TagRef::of(chosen.clone()),
                        },
                    ),
                    EffectAst::subject_verb_cloak_onto_battlefield(
                        PlayerAst::You,
                        TargetAst::Tagged(crate::tag::TagRef::of(chosen), None),
                        false,
                        crate::cards::builders::ReturnControllerAst::Preserve,
                        false,
                    ),
                ],
            }
        }
        clause_shapes::KeywordMechanicShape::Populate { repeat } => {
            EffectAst::subject_verb_populate(keyword_repeat_value(
                repeat,
                "populate",
                &clause_text,
            )?)
        }
        clause_shapes::KeywordMechanicShape::Meld { result_name_tokens } => {
            // The melded card's name is the result's identity.
            crate::word_claims::claim_tokens(result_name_tokens);
            let result_name = crate::lexer::token_word_refs(result_name_tokens).join(" ");
            EffectAst::subject_verb_meld(result_name, false, false)
        }
        clause_shapes::KeywordMechanicShape::SupportX => EffectAst::subject_verb_support(Value::X),
        clause_shapes::KeywordMechanicShape::Numeric { keyword, amount } => match keyword {
            clause_shapes::NumericKeywordShape::Bolster => EffectAst::subject_verb_bolster(amount),
            clause_shapes::NumericKeywordShape::Support => EffectAst::subject_verb_support(amount),
            clause_shapes::NumericKeywordShape::Adapt => EffectAst::subject_verb_adapt(amount),
        },
        clause_shapes::KeywordMechanicShape::Fateseal { count_tokens } => {
            EffectAst::subject_verb_fateseal(
                PlayerAst::You,
                parse_keyword_value_tokens(count_tokens, "fateseal", &clause_text)?,
            )
        }
        clause_shapes::KeywordMechanicShape::DiscoverSameValue => EffectAst::subject_verb_discover(
            PlayerAst::You,
            Value::EventValue(EventValueSpec::Amount),
        ),
        clause_shapes::KeywordMechanicShape::DiscoverByThatPlayer { count_tokens } => {
            EffectAst::subject_verb_discover(
                PlayerAst::That,
                parse_keyword_value_tokens(count_tokens, "discover", &clause_text)?,
            )
        }
        clause_shapes::KeywordMechanicShape::Discover { count_tokens } => {
            EffectAst::subject_verb_discover(
                PlayerAst::You,
                parse_keyword_value_tokens(count_tokens, "discover", &clause_text)?,
            )
        }
        clause_shapes::KeywordMechanicShape::Explore { subject, repeat } => {
            let target = match subject {
                clause_shapes::KeywordSubjectShape::Source(subject_tokens)
                    if subject_tokens.len() == 1 && token_slice_first_is(subject_tokens, "it") =>
                {
                    // "It" is contextual even when the keyword-shape grammar
                    // classifies it with source-like subjects. Let ordinary
                    // reference resolution bind it to a preceding returned or
                    // otherwise produced object; with no antecedent it still
                    // resolves to the source (the common ETB explore case).
                    parse_target_phrase(subject_tokens)?
                }
                clause_shapes::KeywordSubjectShape::Source(subject_tokens) => {
                    let span = span_from_tokens(subject_tokens);
                    let subject_words = crate::lexer::token_word_refs(subject_tokens);
                    if let Some(surface) =
                        crate::util::source_reference_surface_for_words(&subject_words)
                    {
                        TargetAst::Object(ObjectFilter::source_with_surface(surface), None, span)
                    } else {
                        TargetAst::Source(span)
                    }
                }
                clause_shapes::KeywordSubjectShape::Target(subject_tokens) => {
                    parse_target_phrase(subject_tokens)?
                }
            };
            let explore = EffectAst::subject_verb_explore(target);
            match repeat {
                clause_shapes::KeywordRepeatShape::Once => explore,
                _ => EffectAst::ForEach(ForEachEffectAst::RepeatEffects {
                    count: keyword_repeat_value(repeat, "explore", &clause_text)?,
                    effects: vec![explore],
                }),
            }
        }
        clause_shapes::KeywordMechanicShape::Endure {
            subject,
            amount_tokens,
        } => {
            let target = match subject {
                // A triggered "it" can be another entering permanent.
                // Resolve its antecedent just as for explore above.
                clause_shapes::KeywordSubjectShape::Source(subject_tokens)
                    if subject_tokens.len() == 1 && token_slice_first_is(subject_tokens, "it") =>
                {
                    parse_target_phrase(subject_tokens)?
                }
                clause_shapes::KeywordSubjectShape::Source(subject_tokens) => {
                    TargetAst::Source(span_from_tokens(subject_tokens))
                }
                clause_shapes::KeywordSubjectShape::Target(subject_tokens) => {
                    parse_target_phrase(subject_tokens)?
                }
            };
            EffectAst::subject_verb_endure(
                target,
                parse_keyword_value_tokens(amount_tokens, "endure", &clause_text)?,
            )
        }
    };
    Ok(Some(effect))
}
pub fn parse_airbend_clause(tokens: &[OwnedLexToken]) -> Result<Option<EffectAst>, CardTextError> {
    if !token_slice_first_is(tokens, "airbend") {
        return Ok(None);
    }
    let target_tokens = &tokens[1..];
    if target_tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "airbend requires an object".into(),
        ));
    }
    let target = parse_target_phrase(target_tokens)?;
    Ok(Some(EffectAst::subject_verb_airbend(target)))
}

pub fn parse_connive_clause(tokens: &[OwnedLexToken]) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_shapes::parse_connive_clause_shape_tokens(tokens) else {
        return Ok(None);
    };

    let mut count = Value::Fixed(1);
    let mut trailing_tokens = trim_commas(shape.count_tokens);
    if !trailing_tokens.is_empty() {
        let Some((parsed_count, used)) = parse_value(&trailing_tokens) else {
            return Ok(None);
        };
        count = parsed_count;
        trailing_tokens = trim_commas(&trailing_tokens[used..]);
        if !trailing_tokens.is_empty() {
            let Some(where_value) = parse_value_binding_clause(&trailing_tokens) else {
                return Ok(None);
            };
            count = super::super::util::replace_unbound_x_with_value(
                count,
                &where_value,
                &crate::lexer::token_word_refs(&trailing_tokens).join(" "),
            )?;
        }
    }

    if trailing_tokens
        .iter()
        .any(|token| token.as_word().is_some())
    {
        return Ok(None);
    }

    let target_tokens = match shape.subject {
        clause_shapes::ConniveSubjectShape::ConvokedThisSpell => {
            // CR 701.50c: the convoking creatures are instructed to connive at
            // the same time, so their controller chooses which connives next.
            // A per-object loop would fix that order instead.
            return Ok(Some(EffectAst::subject_verb_connive(
                TargetAst::Tagged(crate::tag::CompilerReferenceTag::ConvokedThisSpell.bind(), None),
                count,
            )));
        }
        clause_shapes::ConniveSubjectShape::Target(target_tokens) => target_tokens,
    };
    let target = parse_target_phrase(target_tokens)?;
    Ok(Some(EffectAst::subject_verb_connive(target, count)))
}

/// "until this enchantment leaves the battlefield": the printed source noun
/// phrase. Runtime identity is the effect source.
fn phase_source_surface(source: &[OwnedLexToken]) -> crate::target::SourceReferenceSurface {
    crate::target::SourceReferenceSurface::ThisPermanentType(
        crate::lexer::token_word_refs(source).join(" "),
    )
}

#[cfg(test)]
mod copy_reference_completeness_tests {
    use super::*;
    #[test]
    fn copying_identity_references_rejects_nonword_suffix_at_owning_reader() {
        for source in ["this spell", "that spell", "that ability", "that card", "it", "the exiled card"] {
            let text=format!("Copy {source}.");
            assert!(parse_copy_spell_clause(&crate::lexer::lex_line(&text,0).unwrap()).unwrap().is_some(), "{text}");
            let mut malformed=vec![format!("Copy {source} {{R}}."),format!("Copy {{R}} {source}."),format!("Copy {source} ().")];
            if let Some((first,rest))=source.split_once(' ') {malformed.push(format!("Copy {first} {{R}} {rest}."));}
            for text in malformed {
                assert!(parse_copy_spell_clause(&crate::lexer::lex_line(&text,0).unwrap()).is_err(), "copy owner silently accepted unread symbol: {text}");
            }
        }
    }
    #[test]
    fn imperative_reference_does_not_default_unread_operands_to_source_or_lose_count() {
        let effect = parse_copy_spell_clause(&crate::lexer::lex_line("Copy this spell twice.", 0).unwrap()).unwrap().unwrap();
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {target: TargetAst::Source(_), count, ..}), ..}) = effect else {panic!("source copy with explicit count expected")};
        assert_eq!(count, Value::Fixed(2));
        let effect = parse_copy_spell_clause(&crate::lexer::lex_line("Copy that card.", 0).unwrap()).unwrap().unwrap();
        assert!(matches!(effect, EffectAst::SubjectVerb(SubjectVerbEffectAst {action: SubjectVerbActionAst::Stack(StackActionAst::CopySpell {target: TargetAst::Tagged(_, _), ..}), ..})), "a referenced card is never an omitted source operand");
    }
    #[test]
    fn qualified_operands_and_independent_copy_riders_keep_their_existing_readers() {
        for target in ["that creature", "that spell you control", "target spell with mana cost {U}"] {
            assert!(!clause_shapes::copy_target_reference_has_unread_suffix(&crate::lexer::lex_line(target,0).unwrap()), "qualified operands are not closed-reference suffixes: {target}");
        }
        for text in ["Copy this spell twice.", "Copy target instant or sorcery spell, except that the copy is red.", "Copy target spell with mana value 2."] {
            assert!(parse_copy_spell_clause(&crate::lexer::lex_line(text,0).unwrap()).unwrap().is_some(), "previously supported operand/rider must remain: {text}");
        }
    }
}
