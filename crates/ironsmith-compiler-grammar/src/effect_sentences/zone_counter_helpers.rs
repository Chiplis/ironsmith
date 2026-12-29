use crate::cards::TextSpan;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::{
    CardTextError, ChoiceCount, ConditionalEffectAst, CounterActionAst, EffectAst, OwnedLexToken,
    PlayerAst, PredicateAst, SubjectAst, SubjectVerbActionAst, SubjectVerbEffectAst, TargetAst,
};
use crate::effect::EventValueSpec;
use crate::target::{ObjectFilter, PlayerFilter, TaggedObjectConstraint, TaggedOpbjectRelation};
use crate::zone::Zone;
use crate::{ChooseSpec, CounterType, TagKey, Value};
use ironsmith_core::ValueSurfaceHint;

use super::super::activation_and_restrictions::parse_devotion_value_from_add_clause;
use super::super::grammar::structure::split_trailing_if_clause_lexed;
use super::super::keyword_static::{
    parse_add_mana_equal_amount_value, parse_dynamic_cost_modifier_value,
};
use super::super::lexer::TokenWordView;
use super::super::object_filters::parse_object_filter;
use super::super::util::{
    parse_counter_type_from_tokens, parse_target_phrase, parse_value, span_from_tokens,
};
use crate::activation_and_restrictions::controller_filter_for_token_player;
use crate::grammar::effects::zone_counter_shapes as shapes;
use crate::grammar::shared_util::value_semantics::{
    parse_equal_to_aggregate_filter_value, parse_equal_to_number_of_filter_value,
};

use super::clause_pattern_helpers::extract_subject_player;
type ZoneCounterCompatWords<'a> = TokenWordView<'a>;

fn render_clause_words(tokens: &[OwnedLexToken]) -> String {
    ZoneCounterCompatWords::new(tokens).to_word_refs().join(" ")
}

fn parse_create_for_each_dynamic_count(tokens: &[OwnedLexToken]) -> Option<Value> {
    // Counter clauses have a few historical/count surfaces whose qualifiers
    // are broader than an object filter (for example, "spells you've cast
    // this turn other than the first"). Recognize those typed values before
    // the generic object-count fallback, which would otherwise retain only
    // "other spell" and silently lose the turn-history semantics.
    match shapes::parse_dynamic_counter_count_shape(tokens) {
        Some(dynamic) => match dynamic {
            shapes::DynamicCounterCountShape::LifeLostThisWay { group_size } => {
                let life_lost = Value::EventValue(EventValueSpec::LifeAmount);
                return Some(if group_size <= 1 {
                    life_lost
                } else {
                    Value::DividedRoundedDown(Box::new(life_lost), group_size)
                });
            }
            shapes::DynamicCounterCountShape::CreaturesDiedThisTurn => {
                return Some(Value::CreaturesDiedThisTurn);
            }
            shapes::DynamicCounterCountShape::SpellsCastThisTurn {
                player,
                other_than_first,
            } => {
                let count = Value::SpellsCastThisTurn(player);
                return Some(if other_than_first {
                    Value::Add(Box::new(count), Box::new(Value::Fixed(-1)))
                } else {
                    count
                });
            }
            shapes::DynamicCounterCountShape::ColorsOfManaSpentToCastThisSpell => {
                return Some(Value::ColorsOfManaSpentToCastThisSpell);
            }
            shapes::DynamicCounterCountShape::BasicLandTypesAmongLandsYouControl => {
                return Some(Value::BasicLandTypesAmong(
                    ObjectFilter::land().you_control(),
                ));
            }
        },
        None => {}
    }

    // Reuse the generic for-each value grammar so a prior-action reference
    // retains its object restriction (for example, creature cards among all
    // cards exiled this way). Reference resolution replaces crate::tag::CompilerReferenceTag::It.as_str() with the
    // concrete snapshot tag emitted by the prior action.
    let mut for_each_words = vec!["for", "each"];
    for_each_words.extend(crate::lexer::token_word_refs(tokens));
    if let Some((value, used)) =
        crate::grammar::shared_util::count_shapes::parse_for_each_count_value_words(&for_each_words)
        && used == for_each_words.len()
    {
        return Some(value);
    }
    None
}

pub fn describe_counter_type_for_mode(counter_type: CounterType) -> String {
    counter_type.description().into_owned()
}

pub fn describe_counter_phrase_for_mode(count: u32, counter_type: CounterType) -> String {
    let counter_name = describe_counter_type_for_mode(counter_type);
    if count == 1 {
        format!("a {counter_name} counter")
    } else {
        format!("{count} {counter_name} counters")
    }
}

pub fn sentence_case_mode_text(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::new();
    out.push(first.to_ascii_uppercase());
    out.extend(chars);
    out
}

pub fn parse_counter_descriptor(
    tokens: &[OwnedLexToken],
) -> Result<(u32, CounterType), CardTextError> {
    let descriptor = shapes::parse_counter_descriptor_shape(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "unsupported counter descriptor (clause: '{}')",
            render_clause_words(tokens)
        ))
    })?;
    Ok((descriptor.count, descriptor.counter_type))
}

pub(crate) fn parse_put_counter_count_value(
    tokens: &[OwnedLexToken],
) -> Result<(Value, usize), CardTextError> {
    let clause = render_clause_words(tokens);
    // "if it had one or more counters on it, you may put that number of +1/+1
    // counters on target creature" (Yuna, Grand Summoner): the count is the
    // number of counters the triggering permanent had.
    if crate::grammar::primitives::parse_prefix(
        tokens,
        crate::grammar::primitives::phrase(&["that", "number", "of"]),
    )
    .is_some()
    {
        let triggering =
            ChooseSpec::Tagged((crate::tag::CompilerReferenceTag::Triggering.bind()).into());
        return Ok((
            Value::CountersOn(Box::new(triggering), None)
                .with_surface_hint(ValueSurfaceHint::TriggeringObjectCountersItHad),
            3,
        ));
    }
    match shapes::parse_counter_count_prefix_shape(tokens) {
        shapes::CounterCountPrefixShape::UpTo { inner_tokens } => {
            let (value, used) = parse_put_counter_count_value(inner_tokens)?;
            let prefix = tokens.len().saturating_sub(inner_tokens.len());
            return Ok((
                value.with_surface_hint(ValueSurfaceHint::UpTo),
                used + prefix,
            ));
        }
        shapes::CounterCountPrefixShape::EventAmount { consumed } => {
            return Ok((Value::EventValue(EventValueSpec::Amount), consumed));
        }
        shapes::CounterCountPrefixShape::Another => return Ok((Value::Fixed(1), 1)),
        shapes::CounterCountPrefixShape::Referential(reference) => {
            let source = shapes::source_spec_for_reference(reference.source);
            return Ok((
                Value::CountersOn(Box::new(source), reference.counter_type),
                reference.consumed,
            ));
        }
        shapes::CounterCountPrefixShape::NumberOf {
            value_tokens,
            equal_to_difference,
            equal_to_after_target,
        } => {
            if equal_to_difference {
                return Ok((Value::Fixed(0), 3));
            }
            let preserve_surface = |value: Value| {
                let value = if value.has_surface_hint(ValueSurfaceHint::EqualTo) {
                    value
                } else {
                    value.with_surface_hint(ValueSurfaceHint::EqualTo)
                };
                if equal_to_after_target {
                    value.with_surface_hint(ValueSurfaceHint::EqualToAfterTarget)
                } else {
                    value
                }
            };
            // "equal to its power on each creature ...": a pronoun amount is
            // complete before the placement target; reading the whole clause
            // would count the recipients instead.
            if let Some(value_tokens) = value_tokens
                && value_tokens
                    .first()
                    .is_some_and(|token| token.as_word() == Some("its"))
                && let Some((value, used)) = parse_value(value_tokens)
                && used == value_tokens.len()
            {
                return Ok((preserve_surface(value), 3));
            }
            if let Some(value) = parse_add_mana_equal_amount_value(tokens)
                .or_else(|| parse_equal_to_aggregate_filter_value(tokens))
                .or_else(|| parse_equal_to_number_of_filter_value(tokens))
            {
                return Ok((preserve_surface(value), 3));
            }
            if let Some(value) = parse_devotion_value_from_add_clause(tokens)? {
                return Ok((preserve_surface(value), 3));
            }
            if let Some(value) = parse_dynamic_cost_modifier_value(tokens)? {
                return Ok((preserve_surface(value), 3));
            }
            if let Some(value_tokens) = value_tokens {
                if let Some((value, used)) = parse_value(value_tokens)
                    && used == value_tokens.len()
                {
                    return Ok((preserve_surface(value), 3));
                }
                if let Some(value) = parse_named_source_power_value(value_tokens) {
                    return Ok((preserve_surface(value), 3));
                }
            }
            return Err(CardTextError::ParseError(format!(
                "missing counter amount (clause: '{}')",
                clause
            )));
        }
        shapes::CounterCountPrefixShape::ExistingCounterEqual { value_tokens } => {
            if let Some((value, used)) = parse_value(value_tokens)
                && used == value_tokens.len()
            {
                return Ok((value, 0));
            }
            if let Some(value) = parse_named_source_power_value(value_tokens) {
                return Ok((value, 0));
            }
        }
        shapes::CounterCountPrefixShape::Plain => {}
    }

    parse_value(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!("missing counter amount (clause: '{}')", clause))
    })
}

fn parse_named_source_power_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    shapes::is_named_source_power_shape(tokens)
        .then(|| Value::PowerOf(Box::new(ChooseSpec::Source)))
}

fn target_from_counter_source_spec(spec: &ChooseSpec, span: Option<TextSpan>) -> Option<TargetAst> {
    match spec {
        ChooseSpec::Source => Some(TargetAst::Source(span)),
        ChooseSpec::Tagged(tag) => {
            Some(TargetAst::Tagged(crate::tag::TagRef::of(tag.clone()), span))
        }
        ChooseSpec::Target(inner) => target_from_counter_source_spec(inner, span),
        _ => None,
    }
}

pub fn target_object_filter_mut(target: &mut TargetAst) -> Option<&mut ObjectFilter> {
    match target {
        TargetAst::Object(filter, _, _) => Some(filter),
        TargetAst::WithCount(inner, _) => target_object_filter_mut(inner),
        _ => None,
    }
}

pub fn merge_it_match_filter_into_target(target: &mut TargetAst, it_filter: &ObjectFilter) -> bool {
    if let TargetAst::Tagged(tag, span) = target {
        let mut filter = ObjectFilter::default();
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: tag.clone().into(),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
        *target = TargetAst::Object(filter, *span, None);
    }

    let Some(filter) = target_object_filter_mut(target) else {
        return false;
    };
    if !it_filter.card_types.is_empty() {
        filter.card_types = it_filter.card_types.clone();
    }
    if !it_filter.subtypes.is_empty() {
        filter.subtypes = it_filter.subtypes.clone();
    }
    if let Some(power) = &it_filter.power {
        filter.power = Some(power.clone());
        filter.power_reference = it_filter.power_reference;
    }
    if let Some(toughness) = &it_filter.toughness {
        filter.toughness = Some(toughness.clone());
        filter.toughness_reference = it_filter.toughness_reference;
    }
    if let Some(mana_value) = &it_filter.mana_value {
        filter.mana_value = Some(mana_value.clone());
    }
    true
}

fn parse_counter_target_phrase(tokens: &[OwnedLexToken]) -> Result<TargetAst, CardTextError> {
    if shapes::is_him_or_her_counter_target(tokens) {
        return Ok(TargetAst::Source(span_from_tokens(tokens)));
    }
    let target = parse_target_phrase(tokens)?;
    if matches!(target, TargetAst::Source(_)) {
        let words = crate::lexer::token_word_refs(tokens);
        if let Some(surface) = crate::util::this_source_surface_for_words(&words) {
            return Ok(TargetAst::Object(
                ObjectFilter::source_with_surface(surface),
                None,
                span_from_tokens(tokens),
            ));
        }
    }
    Ok(target)
}

pub(super) fn has_counter_placement_head(tokens: &[OwnedLexToken]) -> bool {
    let Some(counter) = tokens
        .iter()
        .position(|token| token.matches_any_word(&["counter", "counters"]))
    else {
        return false;
    };
    // A counter on entry belongs to a zone move, not to a counter-placement action.
    !tokens[..counter].iter().any(|token| token.matches_word("onto"))
}

/// "put an everything counter on each of up to one target land and up to one
/// target creature" (Omo, Queen of Vesuva): two independently declared target
/// slots, each receiving the same counters. One "land or creature" target
/// would lose the second slot.
fn parse_put_counters_on_two_independent_targets(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(on_idx) = tokens.iter().position(|token| token.matches_word("on")) else {
        return Ok(None);
    };
    let mut start = on_idx + 1;
    if tokens.get(start).is_some_and(|token| token.is_word("each"))
        && tokens.get(start + 1).is_some_and(|token| token.is_word("of"))
    {
        start += 2;
    }
    let target_phrase = crate::util::trim_edge_punctuation_tokens(&tokens[start..]);
    let opens_target = |segment: &[OwnedLexToken]| {
        let words = crate::lexer::token_word_refs(segment);
        matches!(
            words.as_slice(),
            ["target", ..] | ["another", "target", ..] | ["up", "to", "one", "target", ..]
        )
    };
    let and_positions = target_phrase
        .iter()
        .enumerate()
        .filter(|(_, token)| token.matches_word("and"))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let [and_idx] = and_positions.as_slice() else {
        return Ok(None);
    };
    let first = &target_phrase[..*and_idx];
    let second = &target_phrase[*and_idx + 1..];
    const VERBS: &[&str] = &[
        "gain", "gains", "get", "gets", "deal", "deals", "draw", "draws", "return", "returns",
        "tap", "untap", "destroy", "exile", "sacrifice", "put", "create", "then", "each",
        "or",
    ];
    if first.is_empty()
        || second.is_empty()
        || !opens_target(first)
        || !opens_target(second)
        || target_phrase
            .iter()
            .any(|token| token.is_comma() || token.matches_any_word(VERBS))
    {
        return Ok(None);
    }
    let mut effects = Vec::with_capacity(2);
    for segment in [first, second] {
        let mut clause = tokens[..=on_idx].to_vec();
        clause.extend_from_slice(segment);
        effects.push(parse_put_counters(&clause)?);
    }
    Ok(Some(effects))
}

/// "put a +1/+1 counter on that creature and each other creature you control
/// that shares a creature type with it" (Holy Frazzle-Cannon): one object
/// recipient and a distributive recipient set receive the same counters.
/// Each recipient is its own placement; "other" in the set is relative to
/// the named object, which the set's own filter grammar already reads.
fn parse_put_counters_on_object_and_each_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(on_idx) = tokens.iter().position(|token| token.matches_word("on")) else {
        return Ok(None);
    };
    let target_phrase = crate::util::trim_edge_punctuation_tokens(&tokens[on_idx + 1..]);
    let and_positions = target_phrase
        .iter()
        .enumerate()
        .filter(|(_, token)| token.matches_word("and"))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let [and_idx] = and_positions.as_slice() else {
        return Ok(None);
    };
    let first = &target_phrase[..*and_idx];
    let second = &target_phrase[*and_idx + 1..];
    if first.is_empty()
        || !second.first().is_some_and(|token| token.is_word("each"))
        || second.get(1).is_some_and(|token| token.is_word("of"))
        || first.iter().any(|token| token.matches_any_word(&["each", "for", "then"]))
        || target_phrase.iter().any(|token| {
            token.is_comma() || token.matches_any_word(&["for", "then", "if", "unless", "instead"])
        })
    {
        return Ok(None);
    }
    let mut effects = Vec::with_capacity(2);
    for segment in [first, second] {
        let mut clause = tokens[..=on_idx].to_vec();
        clause.extend_from_slice(segment);
        effects.push(parse_put_counters(&clause)?);
    }
    Ok(Some(effects))
}

/// "that player puts a flood counter on target non-Island land they control
/// of their choice" (Quicksilver Fountain): the subject player announces the
/// target (CR 115.4) through a delegated TargetOnly; the counters go on the
/// declared object through its tag.
pub fn parse_put_counters_with_subject_chosen_target(
    tokens: &[OwnedLexToken],
    chooser: PlayerAst,
) -> Option<EffectAst> {
    let choice = crate::grammar::choices::parse_possessive_object_choice_tokens(tokens)?;
    if choice.actor != crate::grammar::choices::PossessiveObjectChoiceActor::SubjectPlayer
        || !choice.object_tokens.iter().any(|token| token.matches_word("target"))
    {
        return None;
    }
    delegated_target_put_counters(tokens, &choice.object_tokens, chooser)
}

fn delegated_target_put_counters(
    tokens: &[OwnedLexToken],
    object_tokens: &[OwnedLexToken],
    chooser: PlayerAst,
) -> Option<EffectAst> {
    let mut effect = parse_put_counters(object_tokens).ok()?;
    let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Counters(CounterActionAst::PutCounters {
                target,
                target_count: None,
                ..
            }),
        ..
    }) = &mut effect
    else {
        return None;
    };
    if !matches!(target, TargetAst::Object(..)) {
        return None;
    }
    let tag = crate::util::helper_tag_for_tokens(tokens, "chooser_declared_target");
    let declared = std::mem::replace(
        target,
        TargetAst::Tagged(crate::tag::TagRef::of(tag.clone()), span_from_tokens(tokens)),
    );
    Some(EffectAst::Sequence {
        effects: vec![
            EffectAst::TagAffected {
                effect: Box::new(EffectAst::subject_verb_explicit_target_only_for_chooser(
                    declared, chooser,
                )),
                tag: crate::tag::TagRef::of(tag),
            },
            effect,
        ],
    })
}

pub fn parse_put_counters(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    // "put a +1/+1 counter on target creature of defending player's choice"
    // (Erithizon): another player announces the target (CR 115.4, 601.2c).
    // Declare it with that chooser through the delegated TargetOnly, then
    // put the counters on the declared object through its tag.
    if let Some(choice) = crate::grammar::choices::parse_possessive_object_choice_tokens(tokens)
        && choice.object_tokens.iter().any(|token| token.matches_word("target"))
        && let Some(chooser) = match choice.actor {
            crate::grammar::choices::PossessiveObjectChoiceActor::DefendingPlayer => {
                Some(PlayerAst::Defending)
            }
            crate::grammar::choices::PossessiveObjectChoiceActor::Opponent => {
                Some(PlayerAst::Opponent)
            }
            _ => None,
        }
    {
        if let Ok(mut effect) = parse_put_counters(&choice.object_tokens)
            && let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Counters(CounterActionAst::PutCounters {
                    target,
                    target_count: None,
                    ..
                }),
            ..
        }) = &mut effect
            && matches!(target, TargetAst::Object(..))
        {
            let tag = crate::util::helper_tag_for_tokens(tokens, "chooser_declared_target");
            let declared = std::mem::replace(
                target,
                TargetAst::Tagged(crate::tag::TagRef::of(tag.clone()), span_from_tokens(tokens)),
            );
            return Ok(EffectAst::Sequence {
                effects: vec![
                    EffectAst::TagAffected {
                        effect: Box::new(EffectAst::subject_verb_explicit_target_only_for_chooser(
                            declared, chooser,
                        )),
                        tag: crate::tag::TagRef::of(tag),
                    },
                    effect,
                ],
            });
        }
        // Any other shape keeps its ordinary reading below.
    }
    // "put the same number and kind of counters on <target>" (Captain
    // Marvel, Bold Plagiarist): the triggering placement's counters; the
    // "and" belongs to the noun phrase and must not coordinate.
    {
        let body = shapes::strip_optional_put_prefix(tokens);
        let words = crate::lexer::token_word_refs(body);
        const NOUN: usize = 8;
        if words.len() > NOUN
            && (words[..NOUN] == ["the", "same", "number", "and", "kind", "of", "counters", "on"]
                || words[..NOUN]
                    == ["the", "same", "kind", "and", "number", "of", "counters", "on"])
        {
            let body_view = crate::lexer::TokenWordView::new(body);
            let starts = body_view.token_start_indices();
            if let Some(&start) = starts.get(NOUN) {
                let target = parse_counter_target_phrase(&body[start..])?;
                // The exact counter noun phrase before the target.
                crate::word_claims::claim_tokens(&body[..start]);
                return Ok(EffectAst::PutTriggeringCounterKind {
                    target,
                    placer_from_trigger: false,
                    one_of_each: false,
                });
            }
        }
        // "put one of each of those kinds of counters on <target>"
        // (Aragorn, Company Leader).
        const EACH_NOUN: usize = 9;
        if words.len() > EACH_NOUN
            && words[..EACH_NOUN]
                == ["one", "of", "each", "of", "those", "kinds", "of", "counters", "on"]
        {
            let body_view = crate::lexer::TokenWordView::new(body);
            let starts = body_view.token_start_indices();
            if let Some(&start) = starts.get(EACH_NOUN) {
                let target = parse_counter_target_phrase(&body[start..])?;
                // The exact counter noun phrase before the target.
                crate::word_claims::claim_tokens(&body[..start]);
                return Ok(EffectAst::PutTriggeringCounterKind {
                    target,
                    placer_from_trigger: false,
                    one_of_each: true,
                });
            }
        }
    }
    if let Some(effects) = super::subject_verb_primitives::parse_shared_counter_target(tokens)? {
        return Ok(EffectAst::Sequence { effects });
    }
    if let Some(effects) = parse_put_counters_on_two_independent_targets(tokens)? {
        return Ok(EffectAst::Sequence { effects });
    }
    if let Some(effects) = parse_put_counters_on_object_and_each_filter(tokens)? {
        return Ok(EffectAst::Sequence { effects });
    }
    if !has_counter_placement_head(tokens) {
        return Err(CardTextError::ParseError(
            "zone move with entry counters is not counter placement".into(),
        ));
    }

    // Verb dispatch may hand this reader only the complement of "put".
    // Restore that proven grammatical head for coordination recognition, so
    // a following "and tap those creatures" is its own executable action.
    let mut headed_tokens = Vec::new();
    let coordination_tokens = if tokens.first().is_some_and(|token| token.is_word("put")) {
        tokens
    } else {
        headed_tokens.push(OwnedLexToken::word(
            "put".to_string(),
            TextSpan::synthetic(),
        ));
        headed_tokens.extend_from_slice(tokens);
        headed_tokens.as_slice()
    };
    if let crate::recognition::ParseOutcome::Match(matched) =
        crate::grammar::effects::coordination::recognize_coordination(coordination_tokens)
        && matched.value.members.len() > 1
        && (tokens.iter().any(|token| token.matches_word("then"))
            || matched.value.members.iter().skip(1).any(|member| {
                member
                    .tokens
                    .first()
                    .is_some_and(|token| token.matches_any_word(&["tap", "untap", "attach"]))
            }))
        && matched.value.members.iter().skip(1).any(|member| {
            super::find_verb(member.tokens).is_some_and(|(_, index)| {
                index == 0
                    || (index == 1
                        && member
                            .tokens
                            .first()
                            .is_some_and(|token| token.matches_word("then")))
            })
        })
    {
        let plan = matched.value;
        let effects = plan
            .members
            .iter()
            .map(|member| {
                crate::effect_sentences::parse_effect_sentence_lexed(member.tokens)
                    .map(|effects| EffectAst::Sequence { effects })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(coordination) = plan.into_ast(effects) {
            return Ok(EffectAst::Coordination(coordination));
        }
    }
    if let Some(effects) = super::subject_verb_primitives::parse_put_counter_choice_sequence(
        super::SubjectVerbPrimitiveClause::new(coordination_tokens),
    )? {
        return Ok(EffectAst::Sequence { effects });
    }
    let tokens = if let Some(entry) = tokens
        .windows(2)
        .position(|pair| pair[0].matches_word("enters") && pair[1].matches_word("with"))
        && crate::util::is_source_reference_words(&crate::lexer::token_word_refs(&tokens[..entry]))
    {
        &tokens[entry + 2..]
    } else {
        tokens
    };
    if tokens.iter().filter(|token| token.matches_word("if")).count() > 1
        && let crate::recognition::ParseOutcome::Match(matched) =
            crate::grammar::effects::coordination::recognize_coordination(tokens)
        && matched.value.members.len() > 1
    {
        let plan = matched.value;
        let mut members = Vec::new();
        for member in &plan.members {
            let Some(clause) = split_trailing_if_clause_lexed(member.tokens) else {
                break;
            };
            if !clause
                .leading_tokens
                .iter()
                .any(|token| token.matches_any_word(&["counter", "counters"]))
            {
                break;
            }
            let effect = parse_put_counters(clause.leading_tokens)?;
            members.push(EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate: clause.predicate,
                effects: vec![effect],
            }));
        }
        if members.len() == plan.members.len()
            && let Some(coordination) = plan.into_ast(members)
        {
            return Ok(EffectAst::Coordination(coordination));
        }
    }
    let tokens = shapes::strip_optional_put_prefix(tokens);
    let (mut count_value, used) = parse_put_counter_count_value(tokens)?;
    let rest = &tokens[used..];
    let clause_text = render_clause_words(tokens);
    let target_shape = shapes::parse_put_counter_target_shape(rest).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "missing counter target (clause: '{}')",
            clause_text
        ))
    })?;
    let equal_to_difference = target_shape.equal_to_difference;
    let mut target_tokens = target_shape.target_tokens.to_vec();
    let mut trailing_predicate: Option<PredicateAst> = None;
    if let Some(spec) = split_trailing_if_clause_lexed(&target_tokens) {
        trailing_predicate = Some(spec.predicate);
        target_tokens = spec.leading_tokens.to_vec();
    }
    target_tokens = shapes::strip_trailing_instead(&target_tokens).to_vec();

    let wrap_conditional = |effect: EffectAst| {
        if let Some(predicate) = trailing_predicate.clone() {
            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects: vec![effect],
            })
        } else {
            effect
        }
    };

    // An unqualified referential count ("its counters" / "this's counters")
    // names the complete counter collection to put.  Interpret that typed
    // fact before inspecting the remaining target phrase: words in the target
    // such as "creature" are otherwise valid named-counter surfaces and can
    // be mistaken for a counter descriptor.
    // "put that number of +1/+1 counters on target creature" (Yuna) names
    // its own counter kind: the referential value is only the amount.
    let names_own_counter_kind = rest
        .iter()
        .position(|token| token.matches_any_word(&["counter", "counters"]))
        .is_some_and(|index| parse_counter_type_from_tokens(&rest[..=index]).is_some());
    if let Value::CountersOn(spec, None) = count_value.unhinted()
        && !names_own_counter_kind
    {
        let target = parse_counter_target_phrase(&target_tokens)?;
        let from = target_from_counter_source_spec(spec.as_ref(), span_from_tokens(tokens))
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported counter source reference (clause: '{}')",
                    render_clause_words(tokens)
                ))
            })?;
        return Ok(wrap_conditional(
            EffectAst::subject_verb_put_referenced_counters(from, target),
        ));
    }

    // The descriptor belongs to the first counter noun. A later count
    // expression can mention counters again without renaming these counters.
    // "put its +1/+1 counters on target creature" (Selfless Police
    // Captain): the referential count already consumed the typed counter
    // noun, so the remaining words hold no descriptor at all.
    let descriptor_end = rest
        .iter()
        .position(|token| token.matches_any_word(&["counter", "counters"]))
        .map(|index| index + 1)
        .unwrap_or(0);
    let counter_type =
        if let Some(counter_type) = parse_counter_type_from_tokens(&rest[..descriptor_end]) {
            counter_type
        } else if let Value::CountersOn(_, Some(counter_type)) = &count_value {
            *counter_type
        } else {
            return Err(CardTextError::ParseError(format!(
                "unsupported counter type (clause: '{}')",
                render_clause_words(tokens)
            )));
        };

    if let Value::Fixed(fixed_count) = count_value
        && fixed_count >= 0
        && let Some(mut effect) = parse_put_or_remove_counter_choice(
            fixed_count as u32,
            counter_type,
            &target_tokens,
            tokens,
        )?
    {
        let mut predicate = trailing_predicate.clone();
        if let Some(PredicateAst::ItMatches(filter)) = predicate.as_ref()
            && let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Counters(CounterActionAst::PutOrRemoveCounters {
                        target, ..
                    }),
                ..
            }) = &mut effect
            && merge_it_match_filter_into_target(target, filter)
        {
            predicate = None;
        }
        return Ok(if let Some(predicate) = predicate {
            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects: vec![effect],
            })
        } else {
            effect
        });
    }

    if let Some((target_count, used)) = parse_counter_target_count_prefix(&target_tokens)? {
        let target_phrase = &target_tokens[used..];
        if target_phrase.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing counter target after count clause (clause: '{}')",
                render_clause_words(tokens)
            )));
        }
        let mut target = parse_counter_target_phrase(target_phrase)?;
        let mut predicate = trailing_predicate.clone();
        if let Some(PredicateAst::ItMatches(filter)) = predicate.as_ref()
            && merge_it_match_filter_into_target(&mut target, filter)
        {
            predicate = None;
        }
        let effect = EffectAst::subject_verb_put_counters(
            counter_type,
            count_value.clone(),
            target,
            Some(target_count),
            false,
        );
        return Ok(if let Some(predicate) = predicate {
            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects: vec![effect],
            })
        } else {
            effect
        });
    }

    if let Some(filter_tokens) = shapes::strip_each_counter_prefix(&target_tokens) {
        // "put a +1/+1 counter on each of them for every three cards in
        // your graveyard" (Recursive Recruitment): the trailing per-count
        // clause scales the amount; it is not part of the recipient set.
        let mut count_value = count_value;
        let mut filter_tokens = filter_tokens;
        if let Some(for_idx) = filter_tokens.iter().enumerate().position(|(idx, token)| {
            idx > 0
                && token.matches_word("for")
                && filter_tokens
                    .get(idx + 1)
                    .is_some_and(|next| next.matches_any_word(&["each", "every"]))
        }) {
            let count_words = crate::lexer::token_word_refs(&filter_tokens[for_idx..]);
            if let Some((per, used)) = crate::util::parse_for_each_count_value_words(&count_words)
                && used == count_words.len()
                && let Value::Fixed(multiplier) = count_value.unhinted().clone()
                && multiplier >= 1
            {
                count_value = if multiplier == 1 {
                    per
                } else {
                    Value::Scaled(Box::new(per), multiplier)
                };
                filter_tokens = &filter_tokens[..for_idx];
            }
        }
        let filter = parse_object_filter(filter_tokens, false)?;
        return Ok(wrap_conditional(EffectAst::subject_verb_put_counters_all(
            counter_type,
            count_value,
            filter,
        )));
    }
    if let Some((base_target_tokens, count_filter_tokens)) =
        shapes::split_for_each_counter_target(&target_tokens)
    {
        let mut target = parse_counter_target_phrase(base_target_tokens)?;
        let mut predicate = trailing_predicate.clone();
        if let Some(PredicateAst::ItMatches(filter)) = predicate.as_ref()
            && merge_it_match_filter_into_target(&mut target, filter)
        {
            predicate = None;
        }
        let mut count =
            if let Some(dynamic) = parse_create_for_each_dynamic_count(count_filter_tokens) {
                dynamic
            } else {
                // Compound count domains are already canonical lexical
                // filters (`each suspended card ... and each other permanent
                // ...`). The compatibility filter path can commit to the
                // first noun arm and report the suspended-card half as a
                // standalone target. Use the lossless public grammar entry
                // here so both domains remain one inclusive count.
                Value::Count(super::super::object_filters::parse_object_filter_lexed(
                    count_filter_tokens,
                    false,
                )?)
            };
        if let Value::Fixed(multiplier) = count_value.clone()
            && multiplier > 1
        {
            let base = count.clone();
            for _ in 1..multiplier {
                count = Value::Add(Box::new(count), Box::new(base.clone()));
            }
        }
        count = count.with_surface_hint(ValueSurfaceHint::ForEach);
        let effect = EffectAst::subject_verb_put_counters(counter_type, count, target, None, false);
        return Ok(if let Some(predicate) = predicate {
            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects: vec![effect],
            })
        } else {
            effect
        });
    }
    let mut target = parse_counter_target_phrase(&target_tokens)?;
    if equal_to_difference {
        // The enclosing comparison supplies both operands. The counter
        // recipient does not imply that either operand is its current power.
        count_value = Value::PendingComparisonDifference;
    }
    let mut predicate = trailing_predicate.clone();
    if let Some(PredicateAst::ItMatches(filter)) = predicate.as_ref()
        && merge_it_match_filter_into_target(&mut target, filter)
    {
        predicate = None;
    }
    let effect =
        EffectAst::subject_verb_put_counters(counter_type, count_value, target, None, false);
    Ok(if let Some(predicate) = predicate {
        EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
            predicate,
            effects: vec![effect],
        })
    } else {
        effect
    })
}

pub fn parse_sentence_put_multiple_counters_on_target(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(shape) = shapes::parse_shared_counter_target_shape(tokens) else {
        return Ok(None);
    };
    let [first, second] = shape.descriptors.as_slice() else {
        return Ok(None);
    };
    let target = parse_target_phrase(shape.target_tokens)?;
    if matches!(target, TargetAst::WithCount(_, _)) {
        return Ok(None);
    }

    let first_effect = EffectAst::subject_verb_put_counters(
        first.counter_type,
        first.count_value(),
        target.clone(),
        None,
        false,
    );
    let second_effect = EffectAst::subject_verb_put_counters(
        second.counter_type,
        second.count_value(),
        TargetAst::Tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
            span_from_tokens(tokens),
        ),
        None,
        false,
    );

    Ok(Some(vec![first_effect, second_effect]))
}

fn parse_put_or_remove_counter_choice(
    put_count: u32,
    put_counter_type: CounterType,
    target_tokens: &[OwnedLexToken],
    clause_tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = shapes::parse_put_or_remove_counter_shape(target_tokens) else {
        return Ok(None);
    };
    let remove_counter_type = shape.remove_counter_type.unwrap_or(put_counter_type);

    let (target, target_count) = if let Some((target_count, used_target_count)) =
        parse_counter_target_count_prefix(shape.base_target_tokens)?
    {
        let target_phrase = &shape.base_target_tokens[used_target_count..];
        if target_phrase.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing counter target before put-or-remove remove clause (clause: '{}')",
                render_clause_words(clause_tokens)
            )));
        }
        (
            parse_counter_target_phrase(target_phrase)?,
            Some(target_count),
        )
    } else {
        (parse_counter_target_phrase(shape.base_target_tokens)?, None)
    };

    let target_phrase = render_clause_words(shape.base_target_tokens);
    let put_mode_text = format!(
        "Put {} on {}",
        describe_counter_phrase_for_mode(put_count, put_counter_type),
        target_phrase
    );
    let remove_mode_text = sentence_case_mode_text(&render_clause_words(shape.remove_mode_tokens));

    Ok(Some(EffectAst::subject_verb_put_or_remove_counters(
        put_counter_type,
        Value::Fixed(put_count as i32),
        remove_counter_type,
        shape.remove_count,
        put_mode_text,
        remove_mode_text,
        target,
        target_count,
    )))
}

pub fn parse_counter_target_count_prefix(
    tokens: &[OwnedLexToken],
) -> Result<Option<(ChoiceCount, usize)>, CardTextError> {
    Ok(shapes::parse_counter_target_count_shape(tokens))
}

pub fn split_until_source_leaves_tail(tokens: &[OwnedLexToken]) -> (&[OwnedLexToken], bool) {
    shapes::split_until_source_leaves_shape(tokens)
}

pub fn split_until_opponent_becomes_monarch_tail(
    tokens: &[OwnedLexToken],
) -> Option<&[OwnedLexToken]> {
    shapes::split_until_opponent_becomes_monarch_shape(tokens)
}

pub fn split_until_target_leaves_tail(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], &[OwnedLexToken])> {
    shapes::split_until_target_leaves_shape(tokens)
}

pub fn parse_starting_life_total_value(
    tokens: &[OwnedLexToken],
    player: PlayerAst,
) -> Option<Value> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    let words = words.strip_prefix(&["equal", "to"]).unwrap_or(&words);
    let player_filter = shapes::player_filter_for_half_reference(player)?;
    if (words == ["your", "starting", "life", "total"] && player_filter == PlayerFilter::You)
        || words == ["their", "starting", "life", "total"]
    {
        return Some(Value::StartingLifeTotal(player_filter));
    }
    parse_half_starting_life_total_value(tokens, player)
}

pub fn parse_half_starting_life_total_value(
    tokens: &[OwnedLexToken],
    player: PlayerAst,
) -> Option<Value> {
    let shape = shapes::parse_half_starting_life_shape(tokens)?;
    let player_filter = if shape.player == PlayerFilter::IteratedPlayer {
        // "their" names the clause's own subject; keep it relative.
        PlayerFilter::IteratedPlayer
    } else {
        let player_filter = shapes::player_filter_for_half_reference(player)
            .unwrap_or_else(|| shape.player.clone());
        if player_filter != shape.player {
            return None;
        }
        player_filter
    };
    Some(match shape.rounding {
        shapes::HalfStartingLifeRounding::Up => {
            Value::HalfStartingLifeTotalRoundedUp(player_filter)
        }
        shapes::HalfStartingLifeRounding::Down => {
            Value::HalfStartingLifeTotalRoundedDown(player_filter)
        }
    })
}

fn parse_transform_like(
    tokens: &[OwnedLexToken],
    action: fn(TargetAst) -> EffectAst,
) -> Result<EffectAst, CardTextError> {
    // "convert it at end of combat" (Slicer, High-Speed Antagonist): a
    // trailing timing marker schedules the action and belongs to the
    // delayed-timing reading. The object reader would otherwise keep the
    // pronoun and silently drop the timing words.
    if crate::grammar::effects::delayed_step_shapes::parse_delayed_timing_marker_shape(tokens)
        .is_some_and(|marker| marker.start_word > 0)
    {
        return Err(CardTextError::ParseError(format!(
            "transform/convert object carries a delayed timing suffix (clause: '{}')",
            crate::lexer::LexedClause::new(tokens).text(),
        )));
    }
    if let Some((_, filter_tokens)) = crate::grammar::primitives::parse_prefix(
        tokens, crate::grammar::primitives::phrase(&["any", "number", "of"]),
    ) {
        let filter = parse_object_filter(filter_tokens, false)?;
        let tag = crate::util::helper_tag_for_tokens(tokens, "transform_chosen");
        return Ok(EffectAst::Sequence { effects: vec![
            EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
                filter, count: ChoiceCount::any_number(), count_value: None,
                player: PlayerAst::You, tag: tag.clone(),
            }),
            EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                tag, effects: vec![action(TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(), span_from_tokens(tokens),
                ))],
            }),
        ] });
    }
    match shapes::parse_transform_target_shape(tokens) {
        shapes::TransformTargetShape::ImplicitSource => Ok(action(TargetAst::Source(None))),
        shapes::TransformTargetShape::EachObject { filter_tokens } => {
            let filter = parse_object_filter(filter_tokens, false)?;
            Ok(EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                filter,
                effects: vec![action(TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    span_from_tokens(tokens),
                ))],
            }))
        }
        shapes::TransformTargetShape::Source { surface } => {
            // The whole object phrase is the self-reference ("this creature").
            crate::word_claims::claim_tokens(tokens);
            let span = span_from_tokens(tokens);
            Ok(action(match surface {
                Some(surface) => {
                    TargetAst::Object(ObjectFilter::source_with_surface(surface), None, span)
                }
                None => TargetAst::Source(span),
            }))
        }
        shapes::TransformTargetShape::Target {
            target_tokens,
            fallback_to_source,
        } => match parse_target_phrase(target_tokens) {
            Ok(target) => Ok(action(target)),
            Err(_) if fallback_to_source => Ok(action(TargetAst::Source(span_from_tokens(tokens)))),
            Err(err) => Err(err),
        },
    }
}

pub fn parse_transform(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    parse_transform_like(tokens, EffectAst::subject_verb_transform)
}

pub fn parse_convert(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    parse_transform_like(tokens, EffectAst::subject_verb_convert)
}

pub fn exile_subject_owner_filter(subject: Option<SubjectAst>) -> Option<PlayerFilter> {
    extract_subject_player(subject).and_then(controller_filter_for_token_player)
}

pub fn apply_exile_subject_owner_context(filter: &mut ObjectFilter, subject: Option<SubjectAst>) {
    let Some(owner_filter) = exile_subject_owner_filter(subject) else {
        return;
    };
    let direct_zone_ok = matches!(
        filter.zone,
        Some(Zone::Hand) | Some(Zone::Graveyard) | Some(Zone::Library) | Some(Zone::Exile)
    );
    let any_of_zone_ok = filter.any_of.iter().any(|nested| {
        matches!(
            nested.zone,
            Some(Zone::Hand) | Some(Zone::Graveyard) | Some(Zone::Library) | Some(Zone::Exile)
        )
    });
    if !direct_zone_ok && !any_of_zone_ok {
        return;
    }
    match filter.owner {
        // "For each opponent, you put ... from that player's graveyard": a
        // third-person "that player"/"their" never names an explicit "you"
        // subject, so it keeps its own antecedent.
        Some(PlayerFilter::IteratedPlayer) if owner_filter == PlayerFilter::You => {}
        Some(PlayerFilter::Target(_)) | Some(PlayerFilter::IteratedPlayer) | None => {
            filter.owner = Some(owner_filter);
        }
        _ => {}
    }
}

pub fn apply_exile_subject_hand_owner_context(target: &mut TargetAst, subject: Option<SubjectAst>) {
    let Some(filter) = target_object_filter_mut(target) else {
        return;
    };
    if filter.zone != Some(Zone::Hand) {
        return;
    }
    apply_exile_subject_owner_context(filter, subject);
}

pub fn apply_shuffle_subject_graveyard_owner_context(target: &mut TargetAst, subject: SubjectAst) {
    let Some(filter) = target_object_filter_mut(target) else {
        return;
    };
    if filter.zone != Some(Zone::Graveyard) {
        return;
    }

    let owner_filter = match subject {
        SubjectAst::Player(PlayerAst::Target) => Some(PlayerFilter::target_player()),
        SubjectAst::Player(PlayerAst::TargetOpponent) => Some(PlayerFilter::target_opponent()),
        SubjectAst::Player(PlayerAst::You) => Some(PlayerFilter::You),
        _ => None,
    };
    let Some(owner_filter) = owner_filter else {
        return;
    };

    match filter.owner {
        Some(PlayerFilter::IteratedPlayer) | None => {
            filter.owner = Some(owner_filter);
        }
        _ => {}
    }
}

#[cfg(test)]
mod filtered_prior_action_counter_tests {
    use super::*;
    use crate::lexer::lex_line;

    #[test]
    fn counter_count_preserves_exiled_creature_filter() {
        let tokens = lex_line("creature card exiled this way", 0).unwrap();
        let Some(Value::PendingPriorEffectMetric(query)) =
            parse_create_for_each_dynamic_count(&tokens)
        else {
            panic!("expected a typed prior-effect metric");
        };
        assert_eq!(
            query.source,
            ironsmith_core::EffectMetricSource::AffectedObjects
        );
        assert_eq!(query.metric, ironsmith_core::EffectMetric::Count);
        assert_eq!(
            query.action,
            Some(ironsmith_core::PriorEffectAction::Exiled)
        );
        let filter = query
            .filter
            .expect("metric should retain its object filter");
        assert!(
            filter
                .card_types
                .contains(&crate::types::CardType::Creature)
        );
        assert!(filter.union_surface.explicit_card_noun());
    }

    #[test]
    fn counter_count_preserves_destroyed_permanent_action() {
        let tokens = lex_line("permanent destroyed this way", 0).unwrap();
        let Some(Value::PendingPriorEffectMetric(query)) =
            parse_create_for_each_dynamic_count(&tokens)
        else {
            panic!("expected a typed prior-effect metric");
        };
        assert_eq!(
            query.action,
            Some(ironsmith_core::PriorEffectAction::Destroyed)
        );
        let filter = query.filter.expect("metric should retain permanent scope");
        // CR 110.4c: the battlefield noun "permanent" is zone-only.
        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert!(filter.card_types.is_empty(), "{filter:#?}");
    }

    #[test]
    fn counter_count_preserves_named_counters_on_typed_source() {
        let tokens = lex_line("invasion counter on this enchantment", 0).unwrap();
        let value = parse_create_for_each_dynamic_count(&tokens)
            .expect("named counters on a source should be a dynamic count");

        let Value::CountersOn(spec, Some(CounterType::Named(counter_name))) = value else {
            panic!("expected invasion counters on source, got {value:?}");
        };
        assert_eq!(counter_name.as_str(), "invasion");
        assert!(matches!(spec.unhinted(), ChooseSpec::Source));
        assert_eq!(
            spec.source_reference_surface()
                .map(crate::target::SourceReferenceSurface::display_text),
            Some("this enchantment".to_string())
        );
    }

    #[test]
    fn counter_count_preserves_suspended_cards_and_other_permanents() {
        let count_tokens = lex_line(
            "suspended card you own and each other permanent you control with a time counter on it",
            0,
        )
        .unwrap();
        let value = parse_create_for_each_dynamic_count(&count_tokens)
            .expect("compound suspended/permanent domain should be a dynamic count");
        let Value::Count(filter) = value else {
            panic!("expected object count, got {value:#?}");
        };
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");

        let put_tokens = lex_line(
            "a time counter on it for each suspended card you own and each other permanent you control with a time counter on it",
            0,
        )
        .unwrap();
        parse_put_counters(&put_tokens).expect("compound count should remain one counter action");
    }
}

#[cfg(test)]
mod independently_conditioned_counter_tests {
    use super::*;
    #[test]
    fn counter_clauses_keep_separate_type_conditions() {
        let tokens = crate::lexer::lex_line("Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if it's a planeswalker.", 0).unwrap();
        let effect = parse_put_counters(&tokens).unwrap();
        assert!(matches!(effect, EffectAst::Coordination(_)), "{effect:#?}");
    }
}

#[cfg(test)]
mod entry_counter_descriptor_tests {
    use super::*;
    #[test]
    fn entry_counter_descriptor_is_not_taken_from_its_count_expression() {
        for descriptor in ["+1/+1", "charge"] {
            let text = format!(
                "this creature enters with a {descriptor} counter on it for each counter removed this way."
            );
            let tokens = crate::lexer::lex_line(&text, 0).unwrap();
            let body = &tokens[4..];
            let direct = parse_put_counters(body).unwrap();
            assert!(
                format!("{direct:#?}").contains(if descriptor == "charge" {
                    "Charge"
                } else {
                    "PlusOnePlusOne"
                }),
                "body={body:#?} direct={direct:#?}"
            );
            let effects = crate::effect_sentences::parse_effect_sentence_lexed(&tokens).unwrap();
            let debug = format!("{effects:#?}");
            assert!(
                debug.contains(if descriptor == "charge" {
                    "Charge"
                } else {
                    "PlusOnePlusOne"
                }),
                "{debug}"
            );
            assert!(!debug.contains("Named(\"each\")"), "{debug}");
        }
    }
}

#[cfg(test)]
mod coordinated_counter_followup_tests {
    #[test]
    fn reciprocal_combat_selector_does_not_swallow_the_following_tap_action() {
        use crate::cards::builders::{
            EffectAst, PermanentStateActionAst, SubjectVerbActionAst, SubjectVerbEffectAst,
        };
        fn has_tap(effect: &EffectAst) -> bool {
            if matches!(
                effect,
                EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action: SubjectVerbActionAst::PermanentState(
                        PermanentStateActionAst::Tap { .. }
                    ),
                    ..
                })
            ) {
                return true;
            }
            let mut found = false;
            crate::model::visit::for_each_nested_effects(effect, false, |nested| {
                found |= nested.iter().any(has_tap);
            });
            found
        }
        for text in [
            "Put a paralyzation counter on each creature blocking or blocked by this creature and tap those creatures.",
            "a paralyzation counter on each creature blocking or blocked by this creature and tap those creatures.",
            "Put a charge counter on each artifact you control and tap those artifacts.",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let effect = super::parse_put_counters(&tokens).unwrap();
            assert!(
                has_tap(&effect),
                "counter placement must not erase the independent tap instruction: {text}: {effect:#?}"
            );
        }
    }
}
