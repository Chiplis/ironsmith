use crate::word_primitives::WordWindows as _;
use crate::cards::builders::ForEachEffectAst;
use winnow::Parser as _;
use winnow::combinator::{alt, cut_err, dispatch, fail, opt};
use crate::grammar::primitives::peek;
use winnow::error::{ContextError, ErrMode, StrContext, StrContextValue};
use winnow::token::take_till;

use super::super::grammar::primitives as grammar;
use super::super::lexer::{LexStream, OwnedLexToken};
use super::super::util::{helper_tag_for_tokens, parse_subject, trim_commas};
use super::dispatch_entry::{
    ConsultCastClause, ConsultCastCost, ConsultCastManaValueCondition, ConsultCastTiming,
    ConsultSentenceParts, parse_looked_card_reveal_filter,
};
use super::search_library::normalize_search_library_filter;
use super::{find_verb, parse_effect_chain, parse_effect_sentence_lexed};
use crate::cards::builders::{
    CardTextError, ConditionalEffectAst, EffectAst, LibraryBottomOrderAst, LibraryConsultModeAst,
    ObjectFilter, PermissionEffectAst, PlayerAst, PredicateAst, SubjectAst, TagKey, TargetAst,
};
use crate::effect::Value;
use crate::grammar::effects as effect_grammar;
use crate::target::TaggedOpbjectRelation;
use crate::zone::Zone;

pub fn parse_exile_top_library_prefix(tokens: &[OwnedLexToken]) -> Option<Vec<EffectAst>> {
    let count = super::dispatch_entry::parse_top_of_your_library_count(
        tokens,
        effect_grammar::dispatch_entry_shapes::TopLibraryAction::Exile,
    )?;

    Some(vec![EffectAst::subject_verb_exile_top_of_library(
        PlayerAst::You,
        Value::Fixed(count as i32),
        Vec::new(),
        Vec::new(),
    )])
}

pub fn parse_consult_traversal_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<ConsultSentenceParts>, CardTextError> {
    parse_consult_traversal_sentence_with_player(tokens, None)
}

/// A compositor that owns a quantified subject supplies its iteration player.
pub(crate) fn parse_consult_traversal_sentence_with_player(
    tokens: &[OwnedLexToken],
    scoped_player: Option<PlayerAst>,
) -> Result<Option<ConsultSentenceParts>, CardTextError> {
    let Some(shape) = effect_grammar::parse_consult_traversal_shape(tokens) else {
        return Ok(None);
    };
    let prefix_tokens = shape.prefix.unwrap_or_default();
    let mut prefix_effects = if prefix_tokens.is_empty() {
        Vec::new()
    } else {
        let effects = parse_exile_top_library_prefix(&prefix_tokens)
            .or_else(|| {
                crate::grammar::primitives::probe_shape(parse_effect_sentence_lexed(&prefix_tokens))
            })
            .or_else(|| crate::grammar::primitives::probe_shape(parse_effect_chain(&prefix_tokens)))
            .unwrap_or_default();
        if effects.is_empty() {
            return Ok(None);
        }
        effects
    };
    let inferred_prefix_player = infer_consult_player_from_prefix(&prefix_tokens).or_else(|| {
        // A controller-of-target subject can be resolved by the sacrifice
        // parser even when the generic textual player-subject parser cannot
        // represent it. Sacrifice lowering records that resolved controller;
        // the following traversal must use the same player.
        match prefix_effects.last()? {
            EffectAst::SubjectVerb(subject)
                if matches!(
                    subject.action,
                    crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                        crate::cards::builders::ZoneMoveActionAst::Sacrifice {
                            target: Some(_),
                            ..
                        }
                    )
                ) && subject.subject.player == PlayerAst::ItsController =>
            {
                Some(PlayerAst::That)
            }
            _ => None,
        }
    });
    let player = if let Some(player) = scoped_player { player } else { match shape.player {
        effect_grammar::ConsultTraversalPlayerShape::ImpliedByPrefixOrYou => {
            inferred_prefix_player.unwrap_or(PlayerAst::You)
        }
        effect_grammar::ConsultTraversalPlayerShape::ThatPlayer => PlayerAst::That,
        effect_grammar::ConsultTraversalPlayerShape::Subject(subject) => {
            match parse_subject(&subject) {
                SubjectAst::Player(player) => player,
                _ => return Ok(None),
            }
        }
    } };
    if let Some(prefix_player) = inferred_prefix_player {
        apply_consult_prefix_player_surface(&mut prefix_effects, prefix_player);
    }
    let mode = shape.mode;
    let where_x = shape.where_x;
    let effect_grammar::ConsultTraversalStopShape {
        mut stop_rule,
        max_exposed,
        filter: filter_tokens,
        kind: stop_kind,
    } = shape.stop;
    if matches!(
        stop_rule,
        crate::cards::builders::LibraryConsultStopRuleAst::MatchCount(Value::X)
    ) && let Some(value) = where_x
    {
        stop_rule = crate::cards::builders::LibraryConsultStopRuleAst::MatchCount(
            value.with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs),
        );
    }
    // "until you reveal a creature card with greater mana value" (Lukka,
    // Coppercoat Outcast): the comparison is against the object the prefix
    // instruction acted on (bound below like the shares-a-type relations).
    let mut filter_tokens = filter_tokens;
    let mut greater_mana_value_than_antecedent = false;
    {
        let words = crate::lexer::token_word_refs(&filter_tokens);
        for suffix in [
            &["with", "greater", "mana", "value"][..],
            &["with", "greater", "mana", "value", "than", "it"][..],
            &["with", "greater", "mana", "value", "than", "that", "creature"][..],
        ] {
            if words.len() > suffix.len()
                && words.ends_with(suffix)
                && let Some(with_index) = filter_tokens.iter().rposition(|token| token.matches_word("with"))
            {
                // The comparison suffix is read here as the antecedent relation.
                crate::word_claims::claim_tokens(&filter_tokens[with_index..]);
                filter_tokens.truncate(with_index);
                greater_mana_value_than_antecedent = true;
                break;
            }
        }
    }
    let mut filter = if let Some(filter) = parse_looked_card_reveal_filter(&filter_tokens) {
        filter
    } else if matches!(stop_kind, effect_grammar::ConsultTraversalStopKind::Passive)
        && filter_tokens.is_empty()
    {
        ObjectFilter::default()
    } else {
        match super::super::object_filters::parse_object_filter(&filter_tokens, false) {
            Ok(filter) => filter,
            Err(_) => return Ok(None),
        }
    };
    normalize_search_library_filter(&mut filter);
    filter.zone = None;
    if greater_mana_value_than_antecedent {
        filter.mana_value = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(
            Value::ManaValueOf(Box::new(crate::target::ChooseSpec::Tagged(
                crate::tag::CompilerReferenceTag::It.bind().into(),
            ))),
        )));
    }
    bind_consult_it_relation_to_prefix_affected_object(tokens, &mut prefix_effects, &mut filter);

    let all_tag = helper_tag_for_tokens(
        tokens,
        match mode {
            LibraryConsultModeAst::Reveal => "revealed",
            LibraryConsultModeAst::Exile => "exiled",
            LibraryConsultModeAst::Mill => "milled",
        },
    );
    let match_tag = helper_tag_for_tokens(tokens, "consult_match");
    let mut effects = prefix_effects;
    effects.push(if let Some(max_exposed) = max_exposed {
        EffectAst::subject_verb_consult_top_of_library_with_max_exposed(
            player,
            mode,
            filter,
            stop_rule,
            max_exposed,
            crate::tag::TagRef::of(all_tag.clone()),
            crate::tag::TagRef::of(match_tag.clone()),
        )
    } else {
        EffectAst::subject_verb_consult_top_of_library(
            player,
            mode,
            filter,
            stop_rule,
            crate::tag::TagRef::of(all_tag.clone()),
            crate::tag::TagRef::of(match_tag.clone()),
        )
    });
    Ok(Some(ConsultSentenceParts {
        effects,
        player,
        all_tag: all_tag.key.clone(),
        match_tag: match_tag.key.clone(),
    }))
}

/// Parse a consult traversal whose comma-delimited tail continues with one or
/// more actions in the same sentence.
///
/// The traversal grammar deliberately separates the stop condition from that
/// tail. Keep the narrow `parse_consult_traversal_sentence` API focused on the
/// traversal itself for callers that compose specialized dispositions, while
/// this entry point preserves a generic authored continuation such as damage
/// followed by moving the revealed collection.
pub fn parse_consult_traversal_with_inline_followup(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(shape) = effect_grammar::parse_consult_traversal_shape(tokens) else {
        return Ok(None);
    };
    if shape.trailing_effect.is_empty() {
        return Ok(None);
    }
    let each_opponent = matches!(
        &shape.player,
        effect_grammar::ConsultTraversalPlayerShape::Subject(subject)
            if crate::word_primitives::parse_sequence_complete(
                &crate::lexer::parser_token_word_refs(subject),
                &["each", "opponent"],
            )
    );
    let Some(parts) = parse_consult_traversal_sentence(tokens)? else {
        return Ok(None);
    };
    // An inline "then you may cast that card" has the same optional
    // caster and matched-card binding as a separate consult follow-up.
    // The player traversing their library need not be the caster.
    if let [then, clause @ ..] = shape.trailing_effect.as_slice()
        && then.is_word("then")
        && let Some(EffectAst::SubjectVerb(consult)) = parts.effects.last()
        && let crate::cards::builders::SubjectVerbActionAst::Library(
            crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary {
                mode: LibraryConsultModeAst::Exile, stop_rule, ..
            },
        ) = &consult.action
        && super::dispatch_entry::consult_stop_rule_is_single_match(stop_rule)
        && let Some(cast) = parse_consult_cast_clause(clause)
        && matches!(cast.timing, ConsultCastTiming::Immediate)
        && !cast.allow_land
    {
        crate::word_claims::claim_tokens(&shape.trailing_effect);
        let mut effects = parts.effects;
        effects.extend(consult_cast_effects(&cast, parts.match_tag)?);
        let sequence = vec![EffectAst::CommaThen { effects }];
        return Ok(Some(if each_opponent {
            wrap_each_opponent_consult(sequence)
        } else {
            sequence
        }));
    }
    let mut trailing = if let Some(effects) =
        parse_typed_consult_damage_and_collection_disposition(&shape.trailing_effect, &parts)?
    {
        effects
    } else {
        parse_effect_chain(&shape.trailing_effect)?
    };
    if trailing.is_empty() {
        return Ok(None);
    }
    bind_inline_plural_back_reference_to_consulted_collection(
        &shape.trailing_effect,
        &parts,
        &mut trailing,
    );
    bind_inline_remainder_shuffle_to_consulted_collection(
        &shape.trailing_effect,
        &parts,
        each_opponent,
        &mut trailing,
    );
    let mut effects = parts.effects;
    effects.append(&mut trailing);
    if each_opponent {
        effects = wrap_each_opponent_consult(effects);
    }
    Ok(Some(effects))
}

/// Whether a consult sentence's subject is "each opponent".
pub(crate) fn consult_subject_is_each_opponent(tokens: &[OwnedLexToken]) -> bool {
    consult_subject_is(tokens, &["each", "opponent"])
}

/// Whether a consult sentence's subject is exactly `subject_words`.
pub(crate) fn consult_subject_is(tokens: &[OwnedLexToken], subject_words: &[&str]) -> bool {
    effect_grammar::parse_consult_traversal_shape(tokens).is_some_and(|shape| {
        matches!(
            &shape.player,
            effect_grammar::ConsultTraversalPlayerShape::Subject(subject)
                if crate::word_primitives::parse_sequence_complete(
                    &crate::lexer::parser_token_word_refs(subject),
                    subject_words,
                )
        )
    })
}

/// "Each player exiles cards from the top of their library until ...": as
/// [`wrap_each_opponent_consult`], once per player in APNAP order.
pub(crate) fn wrap_each_player_consult(effects: Vec<EffectAst>) -> Vec<EffectAst> {
    let mut wrapped = wrap_each_opponent_consult(effects);
    if let Some(EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })) = wrapped.pop() {
        return vec![EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects })];
    }
    wrapped
}

/// "Each opponent exiles cards from the top of their library until ...":
/// each opponent consults their own library in turn (CR 101.4 APNAP order),
/// so the program runs once per opponent with "that player" bound to them.
/// The per-player exposed and matched collections aggregate across the loop.
pub(crate) fn wrap_each_opponent_consult(mut effects: Vec<EffectAst>) -> Vec<EffectAst> {
    for effect in &mut effects {
        super::chain_carry::bind_implicit_player_context(effect, PlayerAst::That);
        if let EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
            subject,
            action:
                crate::cards::builders::SubjectVerbActionAst::Library(
                    crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary {
                        player, ..
                    },
                ),
        }) = effect
        {
            // The consult action carries its library owner separately
            // from the subject surface. Both must point at the active
            // loop participant; changing only the subject leaves the
            // executable consult bound to the broad Opponent filter.
            subject.player = PlayerAst::That;
            *player = PlayerAst::That;
        }
    }
    vec![EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })]
}

/// "... reveals cards from the top of their library until they reveal a land
/// card, then puts those cards into their graveyard": within the traversal's
/// own sentence, an unqualified plural "those cards" names every card the
/// traversal exposed (the matching card included), not only the singular
/// match that a later "that card" would name. A tail that also partitions the
/// collection ("the rest", "that card", "it") keeps its ordinary antecedents.
fn bind_inline_plural_back_reference_to_consulted_collection(
    trailing_tokens: &[OwnedLexToken],
    parts: &ConsultSentenceParts,
    trailing: &mut [EffectAst],
) {
    use ironsmith_core::tag::TagKeyWalk;
    let words = crate::lexer::parser_token_word_refs(trailing_tokens);
    let names_plural_collection = words
        .word_windows(2)
        .any(|pair| pair == ["those", "cards"]);
    let partitions_collection = words
        .iter()
        .any(|word| matches!(*word, "rest" | "that" | "it" | "other" | "remaining"));
    if !names_plural_collection || partitions_collection {
        return;
    }
    let it = crate::tag::CompilerReferenceTag::It.as_str();
    for effect in trailing.iter_mut() {
        effect.map_tag_keys(&mut |key| {
            if key.as_str() == it || *key == parts.match_tag {
                *key = parts.all_tag.clone();
            }
        });
    }
}

/// "Each opponent exiles cards from the top of their library until they exile
/// an instant or sorcery card, then shuffles the rest into their library"
/// (Wand of Wonder): within the traversal's own sentence, "the rest" is the
/// exiled exposure minus the matched card, and a subject-less conjugated
/// "shuffles" continues the consult's subject (the exiling player shuffles
/// those cards into their own library), not the ability's controller.
fn bind_inline_remainder_shuffle_to_consulted_collection(
    trailing_tokens: &[OwnedLexToken],
    parts: &ConsultSentenceParts,
    each_opponent: bool,
    trailing: &mut [EffectAst],
) {
    use crate::cards::builders::{LibraryActionAst, SubjectVerbActionAst, SubjectVerbEffectAst};
    let exiled = parts.effects.iter().any(|effect| {
        matches!(
            effect,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Library(LibraryActionAst::ConsultTopOfLibrary {
                    mode: LibraryConsultModeAst::Exile,
                    ..
                }),
                ..
            })
        )
    });
    if !exiled {
        return;
    }
    let words = crate::lexer::parser_token_word_refs(trailing_tokens);
    let head = words
        .iter()
        .find(|word| !matches!(**word, "then" | "and"))
        .copied();
    let continues_consult_subject = head == Some("shuffles");
    let actor = if each_opponent {
        PlayerAst::Implicit
    } else {
        parts.player
    };
    fn rebind(
        effects: &mut [EffectAst],
        parts: &ConsultSentenceParts,
        continues_consult_subject: bool,
        actor: PlayerAst,
    ) {
        for effect in effects.iter_mut() {
            if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                subject,
                action:
                    SubjectVerbActionAst::Library(LibraryActionAst::ShuffleObjectsIntoLibrary {
                        target,
                        ..
                    }),
            }) = effect
                && matches!(
                    target,
                    TargetAst::Tagged(tag, _)
                        if tag.as_str() == crate::tag::CompilerReferenceTag::Rest.as_str()
                )
            {
                *target = TargetAst::Object(
                    ObjectFilter::tagged(parts.all_tag.clone())
                        .not_tagged(parts.match_tag.clone())
                        .in_zone(Zone::Exile),
                    None,
                    None,
                );
                if continues_consult_subject && subject.player == PlayerAst::You {
                    subject.player = actor;
                }
                continue;
            }
            crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
                rebind(nested, parts, continues_consult_subject, actor);
            });
        }
    }
    rebind(trailing, parts, continues_consult_subject, actor);
}

/// Compose a consult's common inline damage/disposition tail from leaf
/// clauses.  The coordination grammar owns the authored boundary; the
/// damage and collection-move leaves own their respective semantic nodes.
/// This avoids recursively sending an already segmented consult tail through
/// the aggregate effect-chain dispatcher.
fn parse_typed_consult_damage_and_collection_disposition(
    tokens: &[OwnedLexToken],
    parts: &ConsultSentenceParts,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let plan = match effect_grammar::coordination::recognize_coordination(tokens) {
        crate::recognition::ParseOutcome::Match(matched) => matched.value,
        crate::recognition::ParseOutcome::NoMatch => return Ok(None),
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    };
    let segments = plan.member_segments();
    let [damage_tokens, disposition_tokens] = segments.as_slice() else {
        return Ok(None);
    };
    let Some(damage_head) =
        crate::slice_primitives::select_position(damage_tokens, |token| token.is_word("damage"))
    else {
        return Ok(None);
    };
    let Some(damage) =
        super::verb_handlers::parse_deal_damage_equal_to_clause(&damage_tokens[damage_head..])?
    else {
        return Ok(None);
    };
    let Some(disposition) =
        effect_grammar::control_copy_attach_shapes::parse_revealed_remainder_shape(
            disposition_tokens,
        )
    else {
        return Ok(None);
    };
    let order = if disposition.random_order {
        LibraryBottomOrderAst::Random
    } else {
        LibraryBottomOrderAst::ChooserChooses
    };
    let player =
        effect_grammar::control_copy_attach_shapes::parse_destination_player(disposition_tokens)
            .unwrap_or(parts.player);
    // "[you] put the revealed cards on the bottom ...": the remainder shape
    // reads the moved collection and destination; the put verb (and its
    // "you" subject) is read here.
    let put_head = crate::word_claims::probe_only(|| {
        let word_at = |idx: usize, word: &str| {
            disposition_tokens.get(idx).is_some_and(|token| token.is_word(word))
        };
        if word_at(0, "put") {
            1
        } else if word_at(0, "you") && word_at(1, "put") {
            2
        } else {
            0
        }
    });
    crate::word_claims::claim_tokens(&disposition_tokens[..put_head]);
    let disposition =
        EffectAst::subject_verb_put_tagged_remainder_on_bottom_of_library_with_surface(
            crate::tag::TagRef::of(parts.all_tag.clone()),
            disposition
                .exclude_current_reference
                .then(|| crate::tag::CompilerReferenceTag::It.bind()),
            order,
            player,
            disposition.surface,
        );
    let Some(coordination) = plan.into_ast(vec![damage, disposition]) else {
        return Ok(None);
    };
    Ok(Some(vec![EffectAst::Coordination(coordination)]))
}

/// In a sentence such as “that player exiles it, then exiles cards … until
/// they exile a card that shares a card type with it,” both occurrences of
/// “it” name the object affected by the prefix. Keep that antecedent stable
/// across the prefix's zone change instead of letting the consult's generic
/// prior-result resolution rebind it to a broader source-exiled collection.
fn bind_consult_it_relation_to_prefix_affected_object(
    tokens: &[OwnedLexToken],
    prefix_effects: &mut [EffectAst],
    filter: &mut ObjectFilter,
) {
    let relation_uses_it = filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            && matches!(
                constraint.relation,
                TaggedOpbjectRelation::SharesCardType
                    | TaggedOpbjectRelation::SharesPermanentType
                    | TaggedOpbjectRelation::SharesSubtypeWithTagged
                    | TaggedOpbjectRelation::SharesColorWithTagged
                    | TaggedOpbjectRelation::SameManaValueAsTagged
                    | TaggedOpbjectRelation::SameNameAsTagged
            )
    }) || consult_mana_value_reads_it(filter);
    if !relation_uses_it {
        return;
    }

    let Some(prefix_effect) = prefix_effects.last_mut() else {
        return;
    };
    if !matches!(
        prefix_effect,
        EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
            action: crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                crate::cards::builders::ZoneMoveActionAst::Exile { .. }
            ) | crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                crate::cards::builders::ZoneMoveActionAst::MoveToZone { .. }
            ),
            ..
        })
    ) {
        return;
    }

    let antecedent_tag = helper_tag_for_tokens(tokens, "consult_antecedent");
    let affected = prefix_effect.clone();
    *prefix_effect = EffectAst::TagAffected {
        effect: Box::new(affected),
        tag: crate::tag::TagRef::of(antecedent_tag.clone()),
    };
    for constraint in &mut filter.tagged_constraints {
        if constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
            constraint.tag = antecedent_tag.clone().into();
        }
    }
    if consult_mana_value_reads_it(filter) {
        filter.mana_value = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(
            Value::ManaValueOf(Box::new(crate::target::ChooseSpec::Tagged(
                antecedent_tag.clone().into(),
            ))),
        )));
    }
}

fn consult_mana_value_reads_it(filter: &ObjectFilter) -> bool {
    matches!(
        &filter.mana_value,
        Some(crate::filter::Comparison::GreaterThanExpr(value))
            if matches!(value.as_ref(), Value::ManaValueOf(spec)
                if matches!(spec.as_ref(), crate::target::ChooseSpec::Tagged(tag)
                    if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()))
    )
}

fn infer_consult_player_from_prefix(tokens: &[OwnedLexToken]) -> Option<PlayerAst> {
    let prefix_tokens = trim_commas(tokens);
    let (_, verb_idx) = find_verb(&prefix_tokens)?;
    match parse_subject(&prefix_tokens[..verb_idx]) {
        SubjectAst::Player(player) => Some(player),
        _ => None,
    }
}

/// Preserve the authored player subject on a zone-change prefix.
///
/// Standalone tagged-object exile can leave its actor implicit because that
/// does not change the zone transition. A consult sentence immediately
/// reuses the same player for its traversal, so retaining the prefix actor is
/// useful provenance and renders the authored “that player exiles it”.
fn apply_consult_prefix_player_surface(effects: &mut [EffectAst], player: PlayerAst) {
    for effect in effects {
        match effect {
            EffectAst::SubjectVerb(subject_verb)
                if subject_verb.subject.player == PlayerAst::Implicit
                    && matches!(
                        &subject_verb.action,
                        crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                            crate::cards::builders::ZoneMoveActionAst::Exile { .. }
                        ) | crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                            crate::cards::builders::ZoneMoveActionAst::MoveToZone { .. }
                        )
                    ) =>
            {
                subject_verb.subject.player = player;
            }
            EffectAst::Sequence { effects } => {
                apply_consult_prefix_player_surface(effects, player);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
pub fn parse_consult_condition_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    effect_grammar::parse_consult_condition_value_shape(tokens)
}

fn take_remaining_clause_tokens<'a>(
    input: &mut LexStream<'a>,
) -> Result<&'a [OwnedLexToken], ErrMode<ContextError>> {
    take_till(0.., |_token: &OwnedLexToken| false).parse_next(input)
}

fn parse_face_down_search_cast_mana_value_gate_inner<'a>(
    input: &mut LexStream<'a>,
) -> Result<(crate::effect::ValueComparisonOperator, Value), ErrMode<ContextError>> {
    dispatch! {peek(grammar::word_parser_text);
        "you" => (
            alt((
                grammar::phrase(&["you", "may", "cast", "the", "exiled", "card"]),
                grammar::phrase(&["you", "may", "cast", "that", "card"]),
                grammar::phrase(&["you", "may", "cast", "it"]),
            )),
            cut_err(grammar::phrase(&["without", "paying", "its", "mana", "cost"])),
            cut_err(|input: &mut LexStream<'a>| {
                let condition_tokens = take_remaining_clause_tokens(input)?;
                let condition = parse_consult_mana_value_condition_tokens(condition_tokens)
                    .ok_or_else(|| {
                        grammar::cut_err_ctx(
                            "mana value condition",
                            "supported mana value condition",
                        )
                    })?;
                Ok((condition.operator, condition.right))
            }),
        )
            .map(|(_, _, parsed)| parsed),
        _ => fail::<_, (crate::effect::ValueComparisonOperator, Value), _>,
    }
    .parse_next(input)
}

fn parse_bargained_face_down_cast_mana_value_gate_inner<'a>(
    input: &mut LexStream<'a>,
) -> Result<(crate::effect::ValueComparisonOperator, Value), ErrMode<ContextError>> {
    dispatch! {peek(grammar::word_parser_text);
        "if" => (
            grammar::phrase(&["if", "this", "spell", "was", crate::keyword_forms::BARGAINED]),
            opt(grammar::comma()),
            cut_err(parse_face_down_search_cast_mana_value_gate_inner),
        )
            .map(|(_, _, parsed)| parsed),
        _ => fail::<_, (crate::effect::ValueComparisonOperator, Value), _>,
    }
    .parse_next(input)
}

pub fn parse_bargained_face_down_cast_mana_value_gate(
    tokens: &[OwnedLexToken],
) -> Result<Option<(crate::effect::ValueComparisonOperator, Value)>, CardTextError> {
    grammar::parse_all_or_none(
        tokens,
        parse_bargained_face_down_cast_mana_value_gate_inner,
        "bargained face-down cast clause",
    )
}

fn parse_if_you_dont_remainder_inner<'a>(
    input: &mut LexStream<'a>,
) -> Result<&'a [OwnedLexToken], ErrMode<ContextError>> {
    dispatch! {peek(grammar::word_parser_text);
        "if" => (
            alt((
                grammar::phrase(&["if", "you", "dont"]),
                grammar::phrase(&["if", "you", "don't"]),
                grammar::phrase(&["if", "you", "do", "not"]),
            ))
            .context(StrContext::Label("if-you-don't prefix"))
            .context(StrContext::Expected(StrContextValue::Description(
                "if you don't",
            ))),
            cut_err(grammar::comma())
                .context(StrContext::Label("if-you-don't separator"))
                .context(StrContext::Expected(StrContextValue::Description(
                    "comma after if-you-don't clause",
                ))),
            cut_err(take_remaining_clause_tokens),
        )
            .map(|(_, _, remainder)| remainder),
        _ => fail::<_, &'a [OwnedLexToken], _>,
    }
    .parse_next(input)
}

fn parse_if_you_cant_remainder_inner<'a>(
    input: &mut LexStream<'a>,
) -> Result<&'a [OwnedLexToken], ErrMode<ContextError>> {
    dispatch! {peek(grammar::word_parser_text);
        "if" => (
            alt((
                grammar::phrase(&["if", "you", "cant"]),
                grammar::phrase(&["if", "you", "can't"]),
                grammar::phrase(&["if", "you", "cannot"]),
            ))
            .context(StrContext::Label("if-you-can't prefix"))
            .context(StrContext::Expected(StrContextValue::Description(
                "if you can't",
            ))),
            cut_err(grammar::comma())
                .context(StrContext::Label("if-you-can't separator"))
                .context(StrContext::Expected(StrContextValue::Description(
                    "comma after if-you-can't clause",
                ))),
            cut_err(take_remaining_clause_tokens),
        )
            .map(|(_, _, remainder)| remainder),
        _ => fail::<_, &'a [OwnedLexToken], _>,
    }
    .parse_next(input)
}

pub fn parse_consult_mana_value_condition_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ConsultCastManaValueCondition> {
    let shape = effect_grammar::parse_consult_mana_value_condition_shape(tokens)?;
    Some(ConsultCastManaValueCondition {
        operator: shape.operator,
        right: shape.right,
    })
}

pub fn parse_consult_cast_clause(tokens: &[OwnedLexToken]) -> Option<ConsultCastClause> {
    let shape = effect_grammar::parse_consult_cast_shape(tokens)?;
    let caster = match parse_subject(&shape.caster) {
        SubjectAst::Player(player) => player,
        _ => return None,
    };
    let timing = match shape.timing {
        effect_grammar::ConsultCastTimingShape::Immediate => ConsultCastTiming::Immediate,
        effect_grammar::ConsultCastTimingShape::UntilEndOfTurn => ConsultCastTiming::UntilEndOfTurn,
        effect_grammar::ConsultCastTimingShape::UntilYourNextTurnEnd => {
            ConsultCastTiming::UntilYourNextTurnEnd
        }
    };
    let cost = match shape.cost {
        effect_grammar::ConsultCastCostShape::Normal => ConsultCastCost::Normal,
        effect_grammar::ConsultCastCostShape::WithoutPayingManaCost => {
            ConsultCastCost::WithoutPayingManaCost
        }
        effect_grammar::ConsultCastCostShape::PayLifeEqualToManaValue => {
            ConsultCastCost::PayLifeEqualToManaValue
        }
        effect_grammar::ConsultCastCostShape::PayEnergyEqualToManaValue => {
            ConsultCastCost::PayEnergyEqualToManaValue
        }
    };
    Some(ConsultCastClause {
        caster,
        allow_land: shape.allow_land,
        timing,
        cost,
        surface: shape.surface,
        mana_value_condition: shape.mana_value_condition.map(|condition| {
            ConsultCastManaValueCondition {
                operator: condition.operator,
                right: condition.right,
            }
        }),
    })
}

pub fn parse_consult_bottom_remainder_clause(
    tokens: &[OwnedLexToken],
    mode: LibraryConsultModeAst,
) -> Option<LibraryBottomOrderAst> {
    effect_grammar::parse_consult_bottom_remainder_shape(tokens, mode)
}

pub fn parse_if_declined_put_match_into_hand(
    tokens: &[OwnedLexToken],
    match_tag: TagKey,
) -> Option<Vec<EffectAst>> {
    if !effect_grammar::is_if_declined_put_match_into_hand_shape(tokens) {
        return None;
    }

    Some(vec![EffectAst::subject_verb_move_to_zone(
        TargetAst::Tagged(crate::tag::TagRef::of(match_tag), None),
        Zone::Hand,
        false,
        crate::cards::builders::ReturnControllerAst::Preserve,
        false,
        None,
    )])
}

pub fn consult_cast_effects(
    clause: &ConsultCastClause,
    match_tag: TagKey,
) -> Result<Vec<EffectAst>, CardTextError> {
    if clause.allow_land && !matches!(clause.cost, ConsultCastCost::Normal) {
        return Err(CardTextError::ParseError(
            "playing a land without paying its mana cost is unsupported".to_string(),
        ));
    }

    let mut cast_effects = match clause.cost {
        ConsultCastCost::Normal | ConsultCastCost::WithoutPayingManaCost => {
            let without_paying_mana_cost =
                matches!(clause.cost, ConsultCastCost::WithoutPayingManaCost);
            if clause.allow_land
                || matches!(
                    clause.timing,
                    ConsultCastTiming::UntilEndOfTurn | ConsultCastTiming::UntilYourNextTurnEnd
                )
            {
                let grant = if matches!(clause.timing, ConsultCastTiming::UntilYourNextTurnEnd) {
                    EffectAst::subject_verb_grant_play_tagged_until_your_next_turn(
                        crate::tag::TagRef::of(match_tag.clone()),
                        clause.caster,
                        clause.allow_land,
                        false,
                    )
                } else {
                    EffectAst::subject_verb_grant_play_tagged_until_end_of_turn_with_optional_surface(
                        crate::tag::TagRef::of(match_tag.clone()),
                        clause.caster,
                        clause.allow_land,
                        without_paying_mana_cost,
                        false,
                        Some(clause.surface.clone()),
                    )
                };
                vec![grant]
            } else {
                vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    player: clause.caster,
                    effects: vec![EffectAst::subject_verb_cast_tagged(
                        crate::tag::TagRef::of(match_tag.clone()),
                        clause.caster,
                        false,
                        false,
                        without_paying_mana_cost,
                        None,
                    )],
                })]
            }
        }
        ConsultCastCost::PayLifeEqualToManaValue => {
            let cost = crate::permission_helpers::effect_cast_prices::mana_value_life_price();
            match clause.timing {
                ConsultCastTiming::Immediate if !clause.allow_land => vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    player: clause.caster,
                    effects: vec![EffectAst::subject_verb_cast_tagged(crate::tag::TagRef::of(match_tag.clone()),
                        clause.caster, false, false, false, None).with_casting_alternative_cost(cost)],
                })],
                ConsultCastTiming::UntilEndOfTurn => vec![
                    EffectAst::subject_verb_grant_play_tagged_until_end_of_turn_with_optional_surface(
                        crate::tag::TagRef::of(match_tag.clone()), clause.caster, clause.allow_land,
                        false, false, Some(clause.surface.clone())).with_casting_alternative_cost(cost)],
                _ => return Err(CardTextError::ParseError("unsupported duration for priced consult permission".into())),
            }
        }
        ConsultCastCost::PayEnergyEqualToManaValue => {
            if clause.allow_land || !matches!(clause.timing, ConsultCastTiming::Immediate) {
                return Err(CardTextError::ParseError(
                    "pay-energy consult cast clauses must be an immediate spell cast".to_string(),
                ));
            }
            vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                player: clause.caster,
                effects: vec![
                    EffectAst::subject_verb_cast_tagged(
                        crate::tag::TagRef::of(match_tag.clone()),
                        clause.caster,
                        false,
                        false,
                        false,
                        None,
                    )
                    .with_cast_tagged_alternative_payment(
                        ironsmith_core::CastTaggedAlternativePayment::EnergyEqualToManaValue,
                    ),
                ],
            })]
        }
    };

    if let Some(condition) = &clause.mana_value_condition {
        cast_effects = vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate: PredicateAst::ValueComparison {
                left: Value::ManaValueOf(Box::new(crate::target::ChooseSpec::Tagged(match_tag))),
                operator: condition.operator,
                right: condition.right.clone(),
            },
            if_true: cast_effects,
            if_false: Vec::new(),
        })]
    }

    Ok(cast_effects)
}

pub fn if_you_dont_result_predicate(
    tokens: &[OwnedLexToken],
) -> crate::cards::builders::IfResultPredicate {
    use crate::cards::builders::IfResultPredicate;
    if let Some(prefix) = if_you_dont_prefix_len(tokens)
        && let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && prefix <= comma
        && let Some(action) = match crate::lexer::token_word_refs(&tokens[prefix..comma]).as_slice() {
            ["draw", "a", "card", "this", "way"] => Some(ironsmith_core::PriorEffectAction::Drawn),
            ["copy", "a", "spell", "this", "way"] => Some(ironsmith_core::PriorEffectAction::Copied),
            _ => None,
        }
    {
        let mut result = ironsmith_core::PriorEffectResultSurface::new(
            action,
            ObjectFilter::default(),
            ironsmith_core::PriorEffectResultActor::You,
            ironsmith_core::PriorEffectResultQuantifier::One,
        );
        result.negated = true;
        return IfResultPredicate::PriorEffectResult(result);
    }
    IfResultPredicate::ExplicitDidNot
}

pub fn parse_if_you_dont_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    // Some card text spells out the action whose failure is being tested:
    // "If you don't put the card into your hand, ...".  The compact form
    // above has a comma immediately after "don't", but both forms are the
    // same result-gated follow-up.  Consume the explicit action only as the
    // predicate surface; the clause after its comma is the effect to run.
    if let Some(after_explicit_action) = explicit_if_you_dont_action_remainder(tokens) {
        let effects = parse_effect_chain(after_explicit_action)?;
        if !effects.is_empty() {
            // "If you don't cast it, ...": the named failed action is the
            // result predicate's surface, read with its comma.
            crate::word_claims::claim_tokens(
                &tokens[..tokens.len() - after_explicit_action.len()],
            );
            return Ok(Some(effects));
        }
    }
    if let Some(prefix_len) = if_you_dont_prefix_len(tokens)
        && tokens
            .get(prefix_len)
            .is_some_and(|token| !token.is_comma())
        && !is_explicit_failed_action_verb(tokens.get(prefix_len))
    {
        // `parse_if_you_dont_remainder_inner` deliberately cuts after its
        // prefix so malformed result-followups report a useful missing-comma
        // error. Do not enter that cut for an ordinary state predicate such
        // as "If you don't control a Faerie, ..."; the general conditional
        // parser owns that sentence.
        return Ok(None);
    }
    let Some(after) = grammar::parse_all_or_none(
        tokens,
        parse_if_you_dont_remainder_inner,
        "if-you-don't clause",
    )?
    else {
        return Ok(None);
    };
    let effects = parse_effect_chain(after)?;
    if effects.is_empty() {
        return Ok(None);
    }
    Ok(Some(effects))
}

pub(super) fn explicit_if_you_dont_action_remainder(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let prefix_len = if_you_dont_prefix_len(tokens)?;

    // The ordinary "If you don't, ..." form is intentionally left to the
    // cut-error parser above, including its missing-comma diagnostic.
    if tokens.get(prefix_len).is_some_and(OwnedLexToken::is_comma) {
        return None;
    }

    // This result-followup form names an action from the preceding sentence
    // ("don't cast/draw/put ... this way").  A state predicate beginning
    // with the same three words is an ordinary condition and must remain in
    // the conditional grammar ("don't control a Human"), not become failure
    // of the preceding effect. Keep this list to executable result-producing
    // verbs rather than accepting every token before the comma.
    if !is_explicit_failed_action_verb(tokens.get(prefix_len)) {
        return None;
    }

    let comma = tokens
        .iter()
        .enumerate()
        .skip(prefix_len)
        .find_map(|(idx, token)| token.is_comma().then_some(idx))?;
    (comma > prefix_len).then(|| &tokens[comma + 1..])
}

fn if_you_dont_prefix_len(tokens: &[OwnedLexToken]) -> Option<usize> {
    if tokens.first().is_some_and(|token| token.is_word("if"))
        && tokens.get(1).is_some_and(|token| token.is_word("you"))
        && tokens
            .get(2)
            .is_some_and(|token| token.is_word("don't") || token.is_word("dont"))
    {
        Some(3)
    } else if tokens.first().is_some_and(|token| token.is_word("if"))
        && tokens.get(1).is_some_and(|token| token.is_word("you"))
        && tokens.get(2).is_some_and(|token| token.is_word("do"))
        && tokens.get(3).is_some_and(|token| token.is_word("not"))
    {
        Some(4)
    } else {
        None
    }
}

fn is_explicit_failed_action_verb(token: Option<&OwnedLexToken>) -> bool {
    token.is_some_and(|token| {
        token.as_word().is_some_and(|word| {
            matches!(
                word,
                "cast" | "copy" | "draw" | "put" | "reveal" | "sacrifice"
            )
        })
    })
}

pub fn parse_if_you_cant_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(after) = grammar::parse_all_or_none(
        tokens,
        parse_if_you_cant_remainder_inner,
        "if-you-can't clause",
    )?
    else {
        return Ok(None);
    };

    let effects = parse_effect_chain(after)?;
    if effects.is_empty() {
        return Ok(None);
    }
    Ok(Some(effects))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Subtype;
    use crate::cards::builders::StackActionAst;
    use crate::lexer::lex_line;

    #[test]
    fn ordinary_negated_control_condition_is_not_a_failed_action_followup() {
        let tokens = lex_line(
            "If you don't control a Human, you lose life equal to that creature's toughness.",
            0,
        )
        .expect("ordinary condition should lex");

        assert_eq!(
            parse_if_you_dont_sentence(&tokens).expect("result-followup probe should not error"),
            None
        );
    }

    #[test]
    fn active_consult_preserves_explicit_repeated_card_union() {
        let tokens = lex_line(
            "Reveal cards from the top of your library until you reveal a Doctor card, a card with doctor's companion, or a Vehicle card",
            0,
        )
        .expect("consult sentence should lex");
        let parsed = parse_consult_traversal_sentence(&tokens)
            .expect("consult sentence should parse")
            .expect("consult traversal shape");
        let EffectAst::SubjectVerb(subject_verb) = &parsed.effects[0] else {
            panic!(
                "expected consult subject-verb effect: {:#?}",
                parsed.effects
            );
        };
        let crate::cards::builders::SubjectVerbActionAst::Library(
            crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary { filter, .. },
        ) = &subject_verb.action
        else {
            panic!("expected consult action: {subject_verb:#?}");
        };

        assert!(filter.has_explicit_union_branch_articles(), "{filter:#?}");
        assert_eq!(filter.any_of.len(), 3, "{filter:#?}");
        assert_eq!(filter.any_of[0].subtypes, [Subtype::Doctor]);
        assert!(filter.any_of[1].subtypes.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.any_of[1].ability_markers,
            ["doctor's companion".to_string()]
        );
        assert_eq!(filter.any_of[2].subtypes, [Subtype::Vehicle]);
        assert_eq!(
            filter.description(),
            "a Doctor card, a card with doctor's companion, or a Vehicle card"
        );
    }

    #[test]
    fn active_consult_matches_sacrificed_card_type_stop() {
        let tokens = lex_line(
            "they reveal cards from the top of their library until they reveal a permanent card that shares a card type with the sacrificed permanent, put that card onto the battlefield, then shuffle",
            0,
        )
        .expect("consult sentence should lex");
        let parsed = parse_consult_traversal_sentence(&tokens)
            .expect("consult sentence should parse")
            .expect("consult traversal shape");
        let EffectAst::SubjectVerb(subject_verb) = &parsed.effects[0] else {
            panic!(
                "expected consult subject-verb effect: {:#?}",
                parsed.effects
            );
        };
        let crate::cards::builders::SubjectVerbActionAst::Library(
            crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary { filter, .. },
        ) = &subject_verb.action
        else {
            panic!("expected consult action: {subject_verb:#?}");
        };
        assert!(filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == "sacrificed_0"
                && constraint.relation == crate::target::TaggedOpbjectRelation::SharesCardType
        }));
    }

    #[test]
    fn prefixed_zone_change_keeps_shared_type_it_bound_to_affected_object() {
        let tokens = lex_line(
            "that player exiles it, then exiles cards from the top of their library until they exile a card that shares a card type with it",
            0,
        )
        .expect("consult sentence should lex");
        let parsed = parse_consult_traversal_sentence(&tokens)
            .expect("consult sentence should parse")
            .expect("consult traversal shape");
        let [
            EffectAst::TagAffected {
                tag: antecedent_tag,
                effect: prefix,
            },
            EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                action:
                    crate::cards::builders::SubjectVerbActionAst::Library(
                        crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary {
                            filter,
                            ..
                        },
                    ),
                ..
            }),
        ] = parsed.effects.as_slice()
        else {
            panic!(
                "expected tagged prefix followed by consult: {:#?}",
                parsed.effects
            );
        };
        assert!(matches!(
            prefix.as_ref(),
            EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                subject: crate::cards::builders::SubjectVerbSubjectAst {
                    player: PlayerAst::That,
                    ..
                },
                ..
            })
        ));

        assert!(
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag == **antecedent_tag
                    && constraint.relation == TaggedOpbjectRelation::SharesCardType
            }),
            "expected consult relation to use the prefix's stable affected-object tag: {filter:#?}"
        );
    }

    #[test]
    fn immediate_consult_cast_keeps_the_authored_player_as_decider() {
        let tokens = lex_line(
            "That player may cast that card without paying its mana cost.",
            0,
        )
        .expect("consult cast clause should lex");
        let clause = parse_consult_cast_clause(&tokens).expect("consult cast clause should parse");
        let effects =
            consult_cast_effects(&clause, crate::tag::declared_key("consult_match").into())
                .expect("consult cast clause should lower");

        assert!(matches!(
            effects.as_slice(),
            [EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                player: PlayerAst::That,
                effects,
            })] if matches!(
                effects.as_slice(),
                [EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                    action: crate::cards::builders::SubjectVerbActionAst::Stack(StackActionAst::CastTagged { .. }),
                    ..
                })]
            )
        ));
    }

    #[test]
    fn each_opponent_inline_consult_binds_the_executable_library_owner() {
        let tokens = lex_line(
            "Each opponent reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard.",
            0,
        )
        .expect("each-opponent consult should lex");
        let effects = parse_consult_traversal_with_inline_followup(&tokens)
            .expect("each-opponent consult should parse")
            .expect("each-opponent consult traversal");

        let [EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })] =
            effects.as_slice()
        else {
            panic!("expected one each-opponent loop: {effects:#?}");
        };
        let Some(EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
            subject,
            action:
                crate::cards::builders::SubjectVerbActionAst::Library(
                    crate::cards::builders::LibraryActionAst::ConsultTopOfLibrary {
                        player, ..
                    },
                ),
        })) = effects.first()
        else {
            panic!("expected consult as the first loop action: {effects:#?}");
        };
        assert_eq!(subject.player, PlayerAst::That);
        assert_eq!(*player, PlayerAst::That);
    }
}

#[cfg(test)]
mod vote_counted_tests {
    use ironsmith_compiler::ParseCardText;
    #[test]
    fn vote_counted_consult_semantic_shape() {
        let tokens = crate::lexer::lex_line("Reveal cards from the top of your library until you reveal a creature card for each wild vote", 0).unwrap();
        let parsed = super::parse_consult_traversal_sentence(&tokens).unwrap();
        assert!(parsed.is_some());
        let builder = ironsmith_compiler_lowering::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Council Probe",
        )
        .card_types(vec![crate::types::CardType::Sorcery]);
        let (definition, trace) = crate::parse_trace::capture(|| {
            builder.parse_text("Starting with you, each player votes for wild or free. Reveal cards from the top of your library until you reveal a creature card for each wild vote. Put those creature cards onto the battlefield, then shuffle the rest into your library. You may put a permanent card from your hand onto the battlefield for each free vote.")
        });
        let definition = definition.unwrap();
        assert!(
            format!("{definition:#?}").contains("ConsultTopOfLibrary"),
            "{}",
            trace.render()
        );
    }
}
